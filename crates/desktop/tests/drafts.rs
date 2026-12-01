//! #89 (M6-6) per-paper editing drafts: kept per paper across moves, conflicts with newer
//! stored versions (field diff, rebase), save previews, the private file and its bounds.
//! All framework-free.
use cm_desktop::{
    details::FIELDS,
    drafts::{
        DRAFTS_VERSION, Draft, DraftError, DraftStore, DraftsError, FieldChange, MAX_DRAFTS,
        MAX_DRAFTS_BYTES, Prefer, Recorded, SaveIntent, SaveStep, Side, form_values, save_step,
        saved_paper,
    },
    library::{is_newer, newer_row},
};
use cm_protocol::domain::{Bibliography, Contributor, ExternalId, Paper, PaperId};

const T0: &str = "2026-11-30T09:00:00.000Z";
const T1: &str = "2026-11-30T09:05:00.000Z";

fn id(n: u128) -> PaperId {
    PaperId(uuid::Uuid::from_u128(n))
}
fn paper(n: u128, title: &str, updated: &str) -> Paper {
    Paper {
        id: id(n),
        title: title.into(),
        external_ids: vec![ExternalId {
            namespace: "arxiv".into(),
            value: format!("2101.{n:05}"),
        }],
        bibliography: Bibliography {
            year: Some(2020),
            journal: Some("Scientometrics".into()),
            authors: vec![Contributor {
                given_name: Some("Mei".into()),
                family_name: Some("Suzuki".into()),
                literal_name: None,
                orcid: Some("0000-0002-1825-0097".into()),
                role: "author".into(),
            }],
            ..Default::default()
        },
        created_at: Some(T0.into()),
        updated_at: Some(updated.into()),
        deleted_at: None,
    }
}
/// The form values of `p` with field `index` set to `value`.
fn edited(p: &Paper, edits: &[(usize, &str)]) -> Vec<String> {
    let mut values = form_values(p);
    for (index, value) in edits {
        values[*index] = (*value).into();
    }
    values
}
const TITLE: usize = 0;
const YEAR: usize = 3;
const JOURNAL: usize = 5;
const PAGES: usize = 10;

#[test]
fn edits_stay_with_their_paper_when_moving_between_papers() {
    let a = paper(1, "Alpha", T0);
    let b = paper(2, "Beta", T0);
    let mut store = DraftStore::default();
    // Edit A, move to B (A's draft stays), edit B, move back to A.
    let a_values = edited(&a, &[(TITLE, "Alpha (revised)")]);
    assert_eq!(store.record(&a, a_values.clone()), Ok(Recorded::Kept));
    let b_values = edited(&b, &[(YEAR, "2024")]);
    assert_eq!(store.record(&b, b_values.clone()), Ok(Recorded::Kept));
    assert_eq!(store.len(), 2);
    assert_eq!(store.get(a.id).unwrap().values, a_values);
    assert_eq!(store.get(b.id).unwrap().values, b_values);
    assert_eq!(store.get(a.id).unwrap().title(), "Alpha (revised)");
    // Neither is a conflict: nothing changed elsewhere.
    assert!(!store.conflicts(&a) && !store.conflicts(&b));
}

#[test]
fn reverting_every_edit_removes_the_draft() {
    let a = paper(1, "Alpha", T0);
    let mut store = DraftStore::default();
    store.record(&a, edited(&a, &[(TITLE, "Alpha!")])).unwrap();
    assert_eq!(store.record(&a, form_values(&a)), Ok(Recorded::Clean));
    assert!(store.is_empty());
    assert_eq!(
        store.record(&a, vec!["too few".into()]),
        Err(DraftError::Invalid)
    );
}

#[test]
fn editing_a_draft_again_keeps_its_base_so_a_conflict_stays_one() {
    let a = paper(1, "Alpha", T0);
    let mut store = DraftStore::default();
    store.record(&a, edited(&a, &[(TITLE, "Alpha!")])).unwrap();
    // The paper changed elsewhere; the form now shows the newer version with the draft.
    let newer = paper(1, "Alpha", T1);
    store
        .record(&newer, edited(&a, &[(TITLE, "Alpha!!")]))
        .unwrap();
    let draft = store.get(a.id).unwrap();
    assert_eq!(draft.base_updated_at.as_deref(), Some(T0));
    assert_eq!(draft.base, form_values(&a));
    assert!(store.conflicts(&newer));
}

#[test]
fn a_newer_stored_version_is_a_conflict_by_the_84_text_comparison() {
    let a = paper(1, "Alpha", T0);
    let mut store = DraftStore::default();
    store.record(&a, edited(&a, &[(TITLE, "Alpha!")])).unwrap();
    assert!(!store.conflicts(&a));
    assert!(store.conflicts(&paper(1, "Alpha", T1)));
    // An older stored version (a stale page) is not a conflict.
    assert!(!store.conflicts(&paper(1, "Alpha", "2026-11-30T08:00:00.000Z")));
    // Another paper never conflicts with this draft.
    assert!(
        !store
            .get(a.id)
            .unwrap()
            .conflicts_with(&paper(2, "Alpha", T1))
    );
    // The same rule #84 uses to refresh a clean editor.
    assert!(is_newer(&Some(T1.into()), &Some(T0.into())));
    assert!(!is_newer(&Some(T0.into()), &Some(T0.into())));
    let page = [paper(1, "Alpha (other client)", T1)];
    assert!(newer_row(Some(&a), &page).is_some());
}

#[test]
fn the_conflict_diff_shows_each_field_and_the_side_that_changed_it() {
    let base = paper(1, "Alpha", T0);
    let draft = Draft {
        paper: base.id,
        base_updated_at: base.updated_at.clone(),
        base: form_values(&base),
        values: edited(
            &base,
            &[(TITLE, "Alpha (mine)"), (JOURNAL, "JASIST"), (PAGES, "1-9")],
        ),
    };
    let mut stored = paper(1, "Alpha", T1);
    stored.bibliography.year = Some(2021); // theirs only
    stored.bibliography.journal = Some("ACM TOIS".into()); // both, different
    stored.bibliography.pages = Some("1-9".into()); // both, same
    let diff = draft.conflict_diff(&stored);
    let rows: Vec<(&str, Side, &str, &str)> = diff
        .iter()
        .map(|d| (d.field, d.side, d.stored.as_str(), d.draft.as_str()))
        .collect();
    assert_eq!(
        rows,
        vec![
            (FIELDS[TITLE], Side::Draft, "Alpha", "Alpha (mine)"),
            (FIELDS[YEAR], Side::Stored, "2021", "2020"),
            (FIELDS[JOURNAL], Side::Both, "ACM TOIS", "JASIST"),
            (FIELDS[PAGES], Side::Agree, "1-9", "1-9"),
        ]
    );
    assert_eq!(diff[1].base, "2020");
}

#[test]
fn rebasing_keeps_the_drafts_edits_on_the_new_version() {
    let base = paper(1, "Alpha", T0);
    let draft = Draft {
        paper: base.id,
        base_updated_at: base.updated_at.clone(),
        base: form_values(&base),
        values: edited(&base, &[(TITLE, "Alpha (mine)"), (JOURNAL, "JASIST")]),
    };
    let mut stored = paper(1, "Alpha", T1);
    stored.bibliography.year = Some(2021);
    stored.bibliography.journal = Some("ACM TOIS".into());

    // Keep my draft: my title and journal; their year. Based on the new version.
    let mine = draft.rebase(&stored, Prefer::Draft).unwrap();
    assert_eq!(mine.values[TITLE], "Alpha (mine)");
    assert_eq!(mine.values[YEAR], "2021");
    assert_eq!(mine.values[JOURNAL], "JASIST");
    assert_eq!(mine.base, form_values(&stored));
    assert_eq!(mine.base_updated_at.as_deref(), Some(T1));
    assert!(!mine.conflicts_with(&stored));

    // Take stored: the field changed on both sides takes the stored value; my title stays.
    let theirs = draft.rebase(&stored, Prefer::Stored).unwrap();
    assert_eq!(theirs.values[TITLE], "Alpha (mine)");
    assert_eq!(theirs.values[JOURNAL], "ACM TOIS");
    assert_eq!(theirs.values[YEAR], "2021");

    // When nothing of the draft is left, there is no draft.
    let only_journal = Draft {
        values: edited(&base, &[(JOURNAL, "JASIST")]),
        ..draft.clone()
    };
    assert_eq!(only_journal.rebase(&stored, Prefer::Stored), None);
}

#[test]
fn the_save_preview_lists_what_the_update_would_change() {
    let stored = paper(1, "Alpha", T0);
    let draft = Draft {
        paper: stored.id,
        base_updated_at: stored.updated_at.clone(),
        base: form_values(&stored),
        values: edited(&stored, &[(TITLE, "Alpha (revised)"), (YEAR, "")]),
    };
    assert_eq!(
        draft.changes(&stored),
        vec![
            FieldChange {
                index: TITLE,
                field: FIELDS[TITLE],
                stored: "Alpha".into(),
                draft: "Alpha (revised)".into(),
            },
            FieldChange {
                index: YEAR,
                field: FIELDS[YEAR],
                stored: "2020".into(),
                draft: String::new(),
            },
        ]
    );
    // The Update keeps everything the form does not edit (identifiers, ORCID, given names).
    let saved = saved_paper(&stored, &draft.values).unwrap();
    assert_eq!(saved.title, "Alpha (revised)");
    assert_eq!(saved.bibliography.year, None);
    assert_eq!(saved.external_ids, stored.external_ids);
    assert_eq!(saved.bibliography.authors, stored.bibliography.authors);
    assert_eq!(saved.updated_at, stored.updated_at);
    // Invalid values are reported, not saved.
    let bad = edited(&stored, &[(YEAR, "twenty")]);
    assert!(saved_paper(&stored, &bad).is_err());
}

#[test]
fn drafts_round_trip_through_the_private_file() {
    let a = paper(1, "Alpha", T0);
    let b = paper(2, "Beta", T0);
    let mut store = DraftStore::default();
    store.record(&a, edited(&a, &[(TITLE, "Alpha!")])).unwrap();
    store.record(&b, edited(&b, &[(PAGES, "3–4")])).unwrap();
    let mut new = vec![String::new(); FIELDS.len()];
    new[TITLE] = "A paper not saved yet".into();
    assert_eq!(store.record_new(new.clone()), Ok(Recorded::Kept));
    let text = store.to_text();
    assert!(text.contains(&format!("\"version\":{DRAFTS_VERSION}")));
    let loaded = DraftStore::parse(&text).unwrap();
    assert_eq!(loaded.dropped, 0);
    assert_eq!(loaded.store, store);
    assert_eq!(loaded.store.new_paper(), Some(new.as_slice()));
    // No draft at all: an all-empty new-paper form is not kept.
    let mut empty = DraftStore::default();
    assert_eq!(
        empty.record_new(vec![String::new(); FIELDS.len()]),
        Ok(Recorded::Clean)
    );
    assert!(empty.is_empty());
}

#[test]
fn corrupt_old_future_and_oversized_files_are_handled_safely() {
    assert_eq!(DraftStore::parse("{not json"), Err(DraftsError::Invalid));
    assert_eq!(
        DraftStore::parse(r#"{"version":1,"papers":[],"extra":true}"#),
        Err(DraftsError::Invalid)
    );
    // Corrupt or older files hold nothing usable: the next change may replace them.
    assert!(!DraftsError::Invalid.keep_file());
    assert_eq!(
        DraftStore::parse(r#"{"version":0}"#),
        Err(DraftsError::UnsupportedVersion(0))
    );
    assert!(!DraftsError::UnsupportedVersion(0).keep_file());
    // A newer build's file, or one too large to read, is never overwritten.
    let future = DraftStore::parse(r#"{"version":9,"papers":"anything"}"#);
    assert_eq!(future, Err(DraftsError::UnsupportedVersion(9)));
    assert!(future.unwrap_err().keep_file());
    let big = format!(
        r#"{{"version":1,"pad":"{}"}}"#,
        "x".repeat(MAX_DRAFTS_BYTES)
    );
    assert_eq!(DraftStore::parse(&big), Err(DraftsError::TooLarge));
    assert!(DraftsError::TooLarge.keep_file());
}

#[test]
fn malformed_and_duplicate_entries_are_left_out_and_counted() {
    let a = paper(1, "Alpha", T0);
    let good = Draft {
        paper: a.id,
        base_updated_at: a.updated_at.clone(),
        base: form_values(&a),
        values: edited(&a, &[(TITLE, "Alpha!")]),
    };
    let short = Draft {
        paper: id(2),
        values: vec!["only one".into()],
        ..good.clone()
    };
    let text = serde_json::json!({
        "version": 1,
        "papers": [good, short, good],
        "new": ["too", "short"],
    })
    .to_string();
    let loaded = DraftStore::parse(&text).unwrap();
    assert_eq!(loaded.dropped, 3);
    assert_eq!(loaded.store.drafts(), std::slice::from_ref(&good));
    assert_eq!(loaded.store.new_paper(), None);
}

#[test]
fn the_number_and_size_of_drafts_are_bounded() {
    let mut store = DraftStore::default();
    for n in 0..MAX_DRAFTS as u128 {
        let p = paper(n + 1, "Paper", T0);
        store.record(&p, edited(&p, &[(TITLE, "edited")])).unwrap();
    }
    let one_more = paper(10_000, "Paper", T0);
    let before = store.clone();
    assert_eq!(
        store.record(&one_more, edited(&one_more, &[(TITLE, "edited")])),
        Err(DraftError::Full)
    );
    // Editing a paper that already has a draft still works when the store is full.
    let first = paper(1, "Paper", T0);
    assert_eq!(
        store.record(&first, edited(&first, &[(TITLE, "edited again")])),
        Ok(Recorded::Kept)
    );
    assert_ne!(store, before);
    assert!(store.to_text().len() <= MAX_DRAFTS_BYTES);

    let mut small = DraftStore::default();
    let huge = "x".repeat(70 * 1024);
    let a = paper(1, "Alpha", T0);
    assert_eq!(
        small.record(&a, edited(&a, &[(1, huge.as_str())])),
        Err(DraftError::TooLarge)
    );
    assert!(small.is_empty());
    let mut new = vec![String::new(); FIELDS.len()];
    new[1] = huge;
    assert_eq!(small.record_new(new), Err(DraftError::TooLarge));
}

#[test]
fn merging_a_read_file_keeps_edits_made_before_it_arrived() {
    let a = paper(1, "Alpha", T0);
    let b = paper(2, "Beta", T0);
    let mut saved = DraftStore::default();
    saved
        .record(&a, edited(&a, &[(TITLE, "from the file")]))
        .unwrap();
    saved
        .record(&b, edited(&b, &[(TITLE, "Beta (file)")]))
        .unwrap();
    let mut live = DraftStore::default();
    live.record(&a, edited(&a, &[(TITLE, "typed just now")]))
        .unwrap();
    assert_eq!(live.merge(saved), 0);
    assert_eq!(live.get(a.id).unwrap().values[TITLE], "typed just now");
    assert_eq!(live.get(b.id).unwrap().values[TITLE], "Beta (file)");
    // Removing (save / discard) returns the draft, e.g. for Undo.
    let removed = live.remove(b.id).unwrap();
    assert!(!live.contains(b.id));
    live.insert(removed).unwrap();
    assert!(live.contains(b.id));
}

/// #115 review (P1): a paper has a kept draft, and the next edits are too large to keep.
/// ⌘S / Save (preview) must save what the form shows, never the older kept draft (which
/// the editor would then show as saved, losing the latest edits).
#[test]
fn a_save_sends_the_forms_values_even_when_they_cannot_be_kept_as_a_draft() {
    let a = paper(1, "Alpha", T0);
    let mut store = DraftStore::default();
    let older = edited(&a, &[(TITLE, "Alpha, edited")]);
    store.record(&a, older.clone()).unwrap();
    let huge = "x".repeat(70 * 1024);
    let form = edited(&a, &[(TITLE, "Alpha, edited"), (1, huge.as_str())]);
    assert_eq!(store.record(&a, form.clone()), Err(DraftError::TooLarge));
    assert_eq!(
        store.get(a.id).unwrap().values,
        older,
        "the older draft is left"
    );

    // What a save is about: the form's values on the kept draft's base.
    let target = store.form_draft(&a, form.clone());
    assert_eq!(target.values, form);
    assert_eq!(target.base, store.get(a.id).unwrap().base);
    assert_eq!(target.base_updated_at.as_deref(), Some(T0));
    assert!(
        !store.holds(&target),
        "the store does not hold the form's values"
    );

    // The paper did not change elsewhere: the form's values are saved (⌘S) or previewed.
    assert_eq!(
        save_step(&target, false, &a, &SaveIntent::Save),
        SaveStep::Commit
    );
    assert_eq!(
        save_step(&target, false, &a, &SaveIntent::Preview),
        SaveStep::Preview
    );
    let changed: Vec<usize> = target.changes(&a).iter().map(|c| c.index).collect();
    assert_eq!(
        changed,
        vec![TITLE, 1],
        "the preview shows the latest edits"
    );
    let update = saved_paper(&a, &target.values).unwrap();
    assert_eq!(update.title, "Alpha, edited");
    assert_eq!(
        update.bibliography.abstract_text.as_deref(),
        Some(huge.as_str())
    );

    // After the save, the older draft the form replaced leaves the store, so the saved
    // version is shown, not the older draft over it.
    let held = store.get(a.id).map(|d| d.values.clone());
    assert!(store.settle_saved(a.id, &target.values, held.as_deref()));
    assert!(!store.contains(a.id));

    // The paper changed elsewhere: the diff works on the kept draft and would replace the
    // form, so an unkept form is refused (nothing written, the form keeps its values);
    // a kept one opens the diff as before.
    let mut store = DraftStore::default();
    store.record(&a, older.clone()).unwrap();
    let newer = paper(1, "Alpha (elsewhere)", T1);
    let target = store.form_draft(&a, form);
    for intent in [SaveIntent::Save, SaveIntent::Preview, SaveIntent::Resolve] {
        assert_eq!(
            save_step(&target, false, &newer, &intent),
            SaveStep::Refused
        );
    }
    let kept = store.get(a.id).unwrap().clone();
    assert!(store.holds(&kept));
    assert_eq!(
        save_step(&kept, true, &newer, &SaveIntent::Save),
        SaveStep::Conflict
    );
    assert_eq!(
        save_step(&kept, true, &a, &SaveIntent::Resolve),
        SaveStep::NoConflict
    );

    // No kept draft at all (a first edit already too large): based on the shown version.
    let fresh = DraftStore::default().form_draft(&a, edited(&a, &[(1, "y")]));
    assert_eq!(fresh.base, form_values(&a));
    assert_eq!(fresh.base_updated_at.as_deref(), Some(T0));
    assert_eq!(
        save_step(&fresh, false, &a, &SaveIntent::Save),
        SaveStep::Commit
    );
    assert_eq!(
        save_step(&fresh, false, &a, &SaveIntent::Preview),
        SaveStep::Preview
    );
    let same = DraftStore::default().form_draft(&a, form_values(&a));
    assert_eq!(
        save_step(&same, false, &a, &SaveIntent::Save),
        SaveStep::Unchanged
    );
}

/// #115 review (P1): Save pressed in a preview reads the paper again. A version saved
/// elsewhere while the preview was open opens the field diff instead of being written over.
#[test]
fn confirming_a_preview_never_writes_over_a_version_saved_while_it_was_open() {
    let a = paper(1, "Alpha", T0);
    let mut store = DraftStore::default();
    store.record(&a, edited(&a, &[(YEAR, "2021")])).unwrap();
    let draft = store.get(a.id).unwrap().clone();
    assert_eq!(
        save_step(&draft, true, &a, &SaveIntent::Preview),
        SaveStep::Preview
    );
    let seen = SaveIntent::Confirm(a.updated_at.clone());
    // Read again, unchanged: the previewed values are written.
    assert_eq!(save_step(&draft, true, &a, &seen), SaveStep::Commit);
    // Read again, another client saved it (another field): the diff, no write.
    let mut elsewhere = paper(1, "Alpha", T1);
    elsewhere.bibliography.journal = Some("Other journal".into());
    assert_eq!(
        save_step(&draft, true, &elsewhere, &seen),
        SaveStep::Conflict
    );
    let diff = draft.conflict_diff(&elsewhere);
    assert_eq!(
        diff.iter().map(|d| (d.index, d.side)).collect::<Vec<_>>(),
        vec![(YEAR, Side::Draft), (JOURNAL, Side::Stored)]
    );
    // The check is against the version previewed, not only the draft's base: a preview
    // whose version is unknown is not trusted even when the base matches.
    assert_eq!(
        save_step(&draft, true, &a, &SaveIntent::Confirm(None)),
        SaveStep::Conflict,
        "a preview made against an unknown version is not trusted"
    );
    assert_eq!(
        save_step(&draft, true, &elsewhere, &SaveIntent::Save),
        SaveStep::Conflict
    );
}

#[test]
fn a_saved_draft_leaves_the_store_but_later_edits_stay() {
    let a = paper(1, "Alpha", T0);
    let sent = edited(&a, &[(TITLE, "Sent")]);
    let mut store = DraftStore::default();
    store.record(&a, sent.clone()).unwrap();
    assert!(store.settle_saved(a.id, &sent, Some(&sent)));
    assert!(!store.contains(a.id));

    store.record(&a, sent.clone()).unwrap();
    store
        .record(&a, edited(&a, &[(TITLE, "Edited after sending")]))
        .unwrap();
    assert!(!store.settle_saved(a.id, &sent, Some(&sent)));
    assert_eq!(store.get(a.id).unwrap().title(), "Edited after sending");
    assert!(!store.settle_saved(id(2), &sent, None));
}

/// #115 review: undoing an old discard never replaces edits made after it.
#[test]
fn an_undone_discard_never_replaces_newer_edits() {
    let a = paper(1, "Alpha", "2026-11-01T00:00:00.000Z");
    let mut store = DraftStore::default();
    store.record(&a, edited(&a, &[(TITLE, "First")])).unwrap();
    let discarded = store.remove(a.id).unwrap();
    assert!(
        store.can_restore(Some(a.id)),
        "nothing newer yet: Undo may restore"
    );
    // The paper is edited again after the discard: its newer draft must win.
    store.record(&a, edited(&a, &[(TITLE, "Second")])).unwrap();
    assert!(!store.can_restore(Some(a.id)));
    assert_eq!(store.get(a.id).unwrap().title(), "Second");
    drop(discarded);
    // The same rule for the new-paper form.
    assert!(store.can_restore(None));
    let mut values = vec![String::new(); cm_desktop::details::FIELDS.len()];
    values[0] = "Draft of a new paper".into();
    store.record_new(values).unwrap();
    assert!(!store.can_restore(None));
}

/// #108 (PR #120 review): after a kept draft, an edit too large to keep leaves the older
/// draft in the store. The Inspector must not call the form "kept" (its banner offers Save /
/// Discard instead): only the store's values survive a restart.
#[test]
fn the_form_counts_as_kept_only_when_the_store_holds_its_values() {
    let a = paper(1, "Alpha", T0);
    let mut store = DraftStore::default();
    assert!(!store.keeps_form(a.id, &form_values(&a)));
    let older = edited(&a, &[(TITLE, "Alpha, edited")]);
    store.record(&a, older.clone()).unwrap();
    assert!(store.keeps_form(a.id, &older));
    let huge = "x".repeat(70 * 1024);
    let form = edited(&a, &[(TITLE, "Alpha, edited"), (1, huge.as_str())]);
    assert_eq!(store.record(&a, form.clone()), Err(DraftError::TooLarge));
    assert!(store.contains(a.id), "the older draft is left");
    assert!(
        !store.keeps_form(a.id, &form),
        "the form's edits are not kept"
    );
    assert!(store.keeps_form(a.id, &older));
    // Another paper's draft never counts for this one.
    assert!(!store.keeps_form(id(2), &older));
}
