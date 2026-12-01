//! #108 (M6-18) the Inspector: what it shows for no / one / several selected papers, its
//! sections and their saved state, inline editing bound to the paper it started on, the
//! summary of a multiple selection, its commands and the 320 px default width. Pure: the
//! drawing, focus and the running app are the Xvfb evidence in `docs/validation/ISSUE_108.md`.
use cm_desktop::commands::{
    ActionContext, CommandContext, CommandRegistry, DisabledReason, Requirement, Target, ids,
    inspector_ids as ins, invoke, verify,
};
use cm_desktop::details::{self, FIELDS};
use cm_desktop::inspector::{
    COLLAPSED_BY_DEFAULT, Common, EDIT_ORDER, EditCheck, EditRefusal, Field, Mode, Section,
    Sections, authors_line, begin_edit, collection_path, metadata_fields, mode, next_field, shown,
    summary, year_journal,
};
use cm_desktop::list_layout::compact_toolbar;
use cm_desktop::shell::layout::{self, INSPECTOR_DEFAULT, Inspector, PanePrefs};
use cm_desktop::shell::session::{UiSession, restore_text};
use cm_protocol::domain::{Bibliography, Collection, CollectionId, Paper, PaperId};
use cm_protocol::settings::Settings;
use std::collections::HashSet;
use uuid::Uuid;

fn paper(n: u128) -> PaperId {
    PaperId(Uuid::from_u128(n))
}
fn row(n: u128, year: Option<i32>, kind: Option<&str>, journal: Option<&str>) -> Paper {
    Paper {
        id: paper(n),
        title: format!("Paper {n}"),
        external_ids: vec![],
        bibliography: Bibliography {
            year,
            paper_type: kind.map(str::to_owned),
            journal: journal.map(str::to_owned),
            ..Default::default()
        },
        created_at: None,
        updated_at: None,
        deleted_at: None,
    }
}

// ---- modes --------------------------------------------------------------------------------

#[test]
fn nothing_one_or_several_selected_each_have_their_own_view() {
    let (a, b) = (paper(1), paper(2));
    // Nothing selected and nothing open: the empty state, not an empty New paper form.
    assert_eq!(mode(&[], None, false), Mode::Empty);
    // ⌘N (or a DOI lookup's manual form) asks for the New paper form explicitly.
    assert_eq!(mode(&[], None, true), Mode::NewPaper);
    // One paper, shown.
    assert_eq!(mode(&[a], Some(a), false), Mode::One(a));
    // A paper opened without a list selection (a search hit, a link).
    assert_eq!(mode(&[], Some(a), false), Mode::One(a));
    // Selected but another paper is still in the form: loading, never the other paper.
    assert_eq!(mode(&[b], Some(a), false), Mode::Loading);
    // Several: the summary, whatever paper the form still holds.
    assert_eq!(mode(&[a, b], Some(b), false), Mode::Several(2));
    // ⌘N with rows still selected: the New paper form it asked for, not "loading" one of them.
    assert_eq!(mode(&[a], None, true), Mode::NewPaper);
    assert_eq!(mode(&[a, b], None, true), Mode::NewPaper);
    // A stored paper shown again ends the New paper form (the host clears the flag too).
    assert_eq!(mode(&[a], Some(a), true), Mode::One(a));
}

#[test]
fn only_a_paper_tab_forces_its_paper_the_reading_layout_keeps_the_list_states() {
    let (a, b) = (paper(1), paper(2));
    // A Paper tab shows its paper (loading until it is in the form), whatever the list has.
    assert_eq!(shown(true, &[], Some(a), false, false), Mode::One(a));
    assert_eq!(shown(true, &[a, b], Some(a), false, false), Mode::One(a));
    assert_eq!(shown(true, &[], None, false, false), Mode::Loading);
    // The reading layout (Expand) of a List / Search tab is that tab's Inspector, full width:
    // a New paper form is not "Loading paper…" (PR #120 review) …
    assert_eq!(shown(false, &[], None, true, false), Mode::NewPaper);
    assert_eq!(shown(false, &[a], None, true, false), Mode::NewPaper);
    // … several selected papers keep their summary …
    assert_eq!(
        shown(false, &[a, b], Some(b), false, false),
        Mode::Several(2)
    );
    // … one paper is shown, and nothing selected is the empty state.
    assert_eq!(shown(false, &[a], Some(a), false, false), Mode::One(a));
    assert_eq!(shown(false, &[], None, false, false), Mode::Empty);
}

#[test]
fn edits_that_could_not_be_kept_as_a_draft_keep_their_paper_shown() {
    // PR #120 review: A has edits #89 could not keep as a draft; a tab switch restored B's
    // selection. The Inspector keeps A (its fields, Save / Discard), not "Loading paper…".
    let (a, b, c) = (paper(1), paper(2), paper(3));
    assert_eq!(shown(false, &[b], Some(a), false, false), Mode::Loading);
    assert_eq!(shown(false, &[b], Some(a), false, true), Mode::One(a));
    assert_eq!(shown(false, &[b, c], Some(a), false, true), Mode::One(a));
    // Nothing held: the selection decides as before; a held new paper stays the form.
    assert_eq!(
        shown(false, &[b, c], Some(a), false, false),
        Mode::Several(2)
    );
    assert_eq!(shown(false, &[b], None, true, true), Mode::NewPaper);
    // A kept draft restored into the form is dirty too, but the selection still includes its
    // paper: ⌘-clicking A (with a draft) beside B keeps the multi-selection (PR #120 review).
    assert_eq!(
        shown(false, &[b, a], Some(a), false, true),
        Mode::Several(2)
    );
    assert_eq!(shown(false, &[a], Some(a), false, true), Mode::One(a));
    // A Paper tab is unchanged (its blocked state is drawn by the tab itself).
    assert_eq!(shown(true, &[], Some(b), false, true), Mode::One(b));
}

// ---- sections -----------------------------------------------------------------------------

#[test]
fn sections_are_in_the_wireframe_order_and_abstract_and_notes_start_collapsed() {
    assert_eq!(
        Section::ALL.map(Section::title),
        [
            "Metadata",
            "Abstract",
            "Attachments",
            "Collections",
            "Tags",
            "Notes & annotations",
            "Related papers",
        ]
    );
    let s = Sections::default();
    assert!(s.is_default());
    for section in Section::ALL {
        assert_eq!(
            s.is_open(section),
            !COLLAPSED_BY_DEFAULT.contains(&section),
            "{section:?}"
        );
    }
    // Keys are stable and unique; every section has its own command.
    let keys: HashSet<&str> = Section::ALL.iter().map(|s| s.key()).collect();
    assert_eq!(keys.len(), Section::ALL.len());
    for section in Section::ALL {
        assert_eq!(Section::from_key(section.key()), Some(section));
        assert_eq!(Section::for_command(section.command()), Some(section));
    }
}

#[test]
fn toggling_opening_and_expanding_all_change_only_what_they_name() {
    let mut s = Sections::default();
    assert!(!s.toggle(Section::Metadata));
    assert!(!s.is_open(Section::Metadata));
    assert!(s.toggle(Section::Metadata));
    // A jump opens a collapsed section and reports the change once.
    assert!(s.open(Section::Notes));
    assert!(!s.open(Section::Notes));
    assert!(s.is_open(Section::Notes));
    assert!(s.is_open(Section::Attachments));
    s.set_all(false);
    assert!(Section::ALL.iter().all(|x| !s.is_open(*x)));
    s.set_all(true);
    assert!(Section::ALL.iter().all(|x| s.is_open(*x)));
    assert!(!s.is_default());
}

#[test]
fn section_state_is_saved_in_the_session_by_name_and_old_or_newer_files_still_load() {
    // Default: nothing is written (old files and new ones look the same).
    let session = UiSession::default();
    assert!(!session.to_text().contains(r#""inspector":"#));
    // Changed: saved as the collapsed sections' names, read back as they were.
    let mut session = UiSession::default();
    session.inspector.set_all(true);
    session.inspector.toggle(Section::Tags);
    let text = session.to_text();
    assert!(
        text.contains(r#""inspector":{"collapsed":["tags"]}"#),
        "{text}"
    );
    let back = UiSession::parse(&text).unwrap();
    assert_eq!(back.inspector, session.inspector);
    // And a restore hands it to the window unchanged.
    let restored = restore_text(Some(&text), |_| true, &[]);
    assert_eq!(restored.inspector, session.inspector);
    assert!(!restored.inspector.is_open(Section::Tags));
    // A file written before #108 has no `inspector`: the default sections.
    let old = text.replace(r#","inspector":{"collapsed":["tags"]}"#, "");
    assert_ne!(old, text);
    assert_eq!(
        UiSession::parse(&old).unwrap().inspector,
        Sections::default()
    );
    // A section a newer build added is ignored, not a reason to drop the whole session.
    let newer = text.replace(r#"["tags"]"#, r#"["tags","figures"]"#);
    let parsed = UiSession::parse(&newer).unwrap();
    assert!(!parsed.inspector.is_open(Section::Tags));
    assert!(parsed.inspector.is_open(Section::Metadata));
    // The session still holds IDs and names only: no titles, values or paths.
    assert!(!text.contains("Paper "));
}

// ---- fields and inline editing --------------------------------------------------------------

#[test]
fn every_form_field_is_shown_once_in_the_header_metadata_or_abstract() {
    // `Field` follows the details form exactly (`details::FIELDS` / `details::values`).
    assert_eq!(Field::ALL.len(), FIELDS.len());
    for (i, f) in Field::ALL.iter().enumerate() {
        assert_eq!(f.index(), i);
        assert_eq!(Field::from_index(i), Some(*f));
        assert_eq!(f.form_label(), FIELDS[i]);
    }
    let order: HashSet<Field> = EDIT_ORDER.into_iter().collect();
    assert_eq!(order.len(), Field::ALL.len());
    // Header first (title, authors, year, journal), then Metadata, abstract last.
    assert_eq!(
        EDIT_ORDER[..4],
        [Field::Title, Field::Authors, Field::Year, Field::Journal]
    );
    assert!(EDIT_ORDER[..4].iter().all(|f| f.section().is_none()));
    assert_eq!(EDIT_ORDER[13], Field::Abstract);
    assert_eq!(Field::Abstract.section(), Some(Section::Abstract));
    assert_eq!(metadata_fields().count(), 9);
    assert!(metadata_fields().all(|f| f.section() == Some(Section::Metadata)));
    // The form's values line up with the fields (the Inspector reads them by index).
    let mut p = row(1, Some(2024), Some("article"), Some("Joule"));
    p.bibliography.doi = Some("10.5555/x".into());
    let values = details::values(&details::paper_draft(&p));
    assert_eq!(values[Field::Year.index()], "2024");
    assert_eq!(values[Field::Journal.index()], "Joule");
    assert_eq!(values[Field::Doi.index()], "10.5555/x");
    assert_eq!(values[Field::Type.index()], "article");
}

#[test]
fn tab_and_shift_tab_walk_the_values_in_display_order_and_wrap() {
    assert_eq!(next_field(Field::Title, false), Field::Authors);
    assert_eq!(next_field(Field::Journal, false), Field::Type);
    assert_eq!(next_field(Field::Abstract, false), Field::Title);
    assert_eq!(next_field(Field::Title, true), Field::Abstract);
    let mut f = Field::Title;
    for _ in 0..EDIT_ORDER.len() {
        f = next_field(f, false);
    }
    assert_eq!(f, Field::Title);
}

#[test]
fn an_inline_edit_only_starts_on_the_paper_it_was_chosen_on() {
    let (a, b) = (paper(1), paper(2));
    let shown_a = EditCheck {
        open: Some(a),
        selected: 1,
        busy: false,
    };
    let edit = begin_edit(a, Field::Year, "2024".into(), shown_a).unwrap();
    assert_eq!(
        (edit.paper, edit.field, edit.before.as_str()),
        (a, Field::Year, "2024")
    );
    assert!(edit.still_valid(Some(a)));
    // The selection moved to B before the click arrived: nothing is edited.
    let shown_b = EditCheck {
        open: Some(b),
        ..shown_a
    };
    assert_eq!(
        begin_edit(a, Field::Year, String::new(), shown_b),
        Err(EditRefusal::TargetChanged)
    );
    assert_eq!(
        begin_edit(
            a,
            Field::Year,
            String::new(),
            EditCheck {
                open: None,
                ..shown_a
            }
        ),
        Err(EditRefusal::TargetChanged)
    );
    // An edit in progress ends when the Inspector shows another paper.
    assert!(!edit.still_valid(Some(b)));
    assert!(!edit.still_valid(None));
    // Several selected: single-paper editing is not offered.
    assert_eq!(
        begin_edit(
            a,
            Field::Title,
            String::new(),
            EditCheck {
                selected: 3,
                ..shown_a
            }
        ),
        Err(EditRefusal::SeveralSelected)
    );
    // A running request locks the form.
    assert_eq!(
        begin_edit(
            a,
            Field::Title,
            String::new(),
            EditCheck {
                busy: true,
                ..shown_a
            }
        ),
        Err(EditRefusal::Busy)
    );
    // A paper open without a list selection (a Paper tab, a search hit) can be edited.
    assert!(
        begin_edit(
            a,
            Field::Title,
            String::new(),
            EditCheck {
                selected: 0,
                ..shown_a
            }
        )
        .is_ok()
    );
    // Every refusal says what happened.
    for r in [
        EditRefusal::TargetChanged,
        EditRefusal::SeveralSelected,
        EditRefusal::Busy,
    ] {
        assert!(!r.text().is_empty());
    }
}

// ---- several papers -----------------------------------------------------------------------

#[test]
fn a_multiple_selection_summarises_only_what_the_loaded_rows_say() {
    let rows = vec![
        row(1, Some(2018), Some("article"), Some("Joule")),
        row(2, Some(2024), Some("article"), Some("Electrochimica Acta")),
        row(3, None, Some("article"), None),
        row(4, Some(2020), None, Some("Joule")),
    ];
    let with_pdf: HashSet<PaperId> = [paper(1), paper(3)].into_iter().collect();
    let drafts: HashSet<PaperId> = [paper(2)].into_iter().collect();
    let s = summary(&[paper(1), paper(2), paper(3)], &rows, &with_pdf, &drafts);
    assert_eq!(s.count, 3);
    assert_eq!(s.years, Some((2018, 2024)));
    assert_eq!(s.years_text(), "2018–2024 (1 without)");
    assert_eq!(s.types, Common::Same("article".into()));
    assert_eq!(s.journals, Common::Mixed(2));
    assert_eq!(s.journals.text("journals"), "2 different journals");
    assert_eq!((s.with_pdf, s.drafts, s.missing), (2, 1, 0));
    // Some have a value and some not: not "the same".
    let s = summary(&[paper(3), paper(4)], &rows, &with_pdf, &drafts);
    assert_eq!(s.types, Common::Mixed(2));
    assert_eq!(s.journals, Common::Mixed(2));
    assert_eq!(s.years_text(), "2020 (1 without)");
    // Nobody has one.
    let s = summary(&[paper(3)], &rows, &with_pdf, &drafts);
    assert_eq!(s.journals, Common::Missing);
    assert_eq!(s.journals.text("journals"), "—");
    // A selected paper that is no longer loaded is counted, not invented.
    let s = summary(&[paper(1), paper(9)], &rows, &with_pdf, &drafts);
    assert_eq!((s.count, s.missing), (2, 1));
    assert_eq!(s.types, Common::Same("article".into()));
}

// ---- header text --------------------------------------------------------------------------

#[test]
fn the_header_lines_say_what_is_missing_instead_of_leaving_gaps() {
    assert_eq!(authors_line("A; B; C", 3), "A, B, C");
    assert_eq!(authors_line("A; B; C; D", 3), "A, B, C et al.");
    assert_eq!(authors_line(" ; ", 3), "No authors");
    assert_eq!(year_journal("2024", "Joule"), "2024 · Joule");
    assert_eq!(year_journal("", "Joule"), "Joule");
    assert_eq!(year_journal("2024", " "), "2024");
    assert_eq!(year_journal("", ""), "No year or journal");
}

#[test]
fn collection_paths_name_the_parents_and_stop_at_cycles() {
    let id = |n: u128| CollectionId(Uuid::from_u128(0x2000 + n));
    let c = |n: u128, parent: Option<u128>, name: &str| Collection {
        id: id(n),
        parent: parent.map(id),
        name: name.into(),
        sort_order: 0,
    };
    let all = vec![
        c(1, None, "Thesis"),
        c(2, Some(1), "Chapter 2"),
        c(3, Some(4), "Loop A"),
        c(4, Some(3), "Loop B"),
        c(5, Some(99), "Orphan"),
    ];
    assert_eq!(collection_path(id(2), &all), "Thesis › Chapter 2");
    assert_eq!(collection_path(id(1), &all), "Thesis");
    assert_eq!(collection_path(id(3), &all), "Loop B › Loop A");
    assert_eq!(collection_path(id(5), &all), "Orphan");
}

// ---- commands -----------------------------------------------------------------------------

fn handlers(registry: &CommandRegistry) -> Vec<&'static str> {
    registry.iter().map(|c| c.id).collect()
}
fn ctx<'a>(handlers: &'a [&'a str], action: &'a ActionContext) -> CommandContext<'a> {
    CommandContext {
        connected_handlers: handlers,
        library_ready: true,
        has_selection: action.open_paper.is_some(),
        busy: false,
        action,
    }
}

#[test]
fn inspector_commands_are_registered_and_open_pdf_keeps_its_paper() {
    let registry = CommandRegistry::m1();
    let h = handlers(&registry);
    for section in Section::ALL {
        let c = registry.get(section.command()).unwrap();
        assert_eq!(c.requirement, Requirement::Ui, "{}", c.id);
        assert!(c.title.starts_with("Inspector: "), "{}", c.title);
    }
    for id in [ins::EXPAND_ALL, ins::COLLAPSE_ALL, ins::SECTIONS] {
        assert_eq!(registry.get(id).unwrap().requirement, Requirement::Ui);
    }
    let open = registry.get(ins::OPEN_PDF).unwrap();
    assert_eq!(open.title, "Open PDF");
    assert_eq!(open.requirement, Requirement::OnePaper);
    // One paper: Open PDF captures it …
    let a = ActionContext {
        papers: vec![paper(1)],
        open_paper: Some(paper(1)),
        ..Default::default()
    };
    let invocation = invoke(&registry, ins::OPEN_PDF, &ctx(&h, &a)).unwrap();
    assert_eq!(invocation.target, Target::Papers(vec![paper(1)]));
    // … and never runs on another paper shown when it arrives.
    let b = ActionContext {
        papers: vec![paper(2)],
        open_paper: Some(paper(2)),
        ..Default::default()
    };
    assert_eq!(
        verify(&registry, &invocation, &ctx(&h, &b)),
        Err(DisabledReason::TargetChanged)
    );
    // Several selected: Open PDF and Edit are single-paper actions.
    let several = ActionContext {
        papers: vec![paper(1), paper(2)],
        open_paper: Some(paper(2)),
        ..Default::default()
    };
    for id in [ins::OPEN_PDF, ids::OPEN] {
        assert_eq!(
            invoke(&registry, id, &ctx(&h, &several)),
            Err(DisabledReason::SinglePaperOnly),
            "{id}"
        );
    }
    // The bulk actions the Inspector offers for several papers capture all of them.
    for id in [ids::COPY, ids::TAG] {
        let inv = invoke(&registry, id, &ctx(&h, &several)).unwrap();
        assert_eq!(inv.target, Target::Papers(vec![paper(1), paper(2)]), "{id}");
    }
    // A section jump needs no paper (the empty Inspector says so).
    let nothing = ActionContext::default();
    assert!(invoke(&registry, ins::NOTES, &ctx(&h, &nothing)).is_ok());
    // No default key: no new binding in the fixed table.
    assert!(cm_desktop::ui::shortcuts::FIXED.iter().all(|f| {
        f.command
            .is_none_or(|c| !c.starts_with("inspector.") && c != ins::OPEN_PDF)
    }));
}

// ---- width ----------------------------------------------------------------------------------

#[test]
fn the_inspector_defaults_to_320_and_becomes_a_drawer_below_1020() {
    assert_eq!(Settings::default().details_width, 320);
    assert_eq!(Settings::default().details_width as f32, INSPECTOR_DEFAULT);
    assert!(Settings::default().valid());
    // A saved width is kept (the range did not change, so no migration).
    let saved = Settings {
        details_width: 380,
        ..Settings::default()
    };
    assert!(saved.valid());
    let prefs = PanePrefs::default();
    assert_eq!(prefs.inspector_width, 320.);
    assert_eq!(
        layout::layout(1020., &prefs).inspector,
        Inspector::Docked(320.)
    );
    assert!(matches!(
        layout::layout(1019., &prefs).inspector,
        Inspector::Overlay(_)
    ));
}

#[test]
fn the_context_toolbar_drops_its_labels_earlier_when_a_draft_adds_actions() {
    // Open / Cite / Edit fit from 720 (the #93 rule) …
    assert!(compact_toolbar(719., 3));
    assert!(!compact_toolbar(720., 3));
    // … a paper with a draft adds Save draft… and Discard draft.
    assert!(compact_toolbar(780., 5));
    assert!(!compact_toolbar(960., 5));
    assert!(!compact_toolbar(720., 2));
}
