//! #96 (M6-13) smart collections in the desktop, without GPUI: turning the Search tab's
//! query into a saved definition and back (Save as Smart Collection, Edit Query), when those
//! commands are available, what a drop or "Add to collection" onto a smart collection does
//! (refused: membership is computed), how an organization reply changed the smart
//! collections (the one reconcile routine acts on it) and the text the tree and the tab
//! header show.
//!
//! A smart collection is keyed by its ID everywhere (tabs, Favorites, Recents, saved list
//! views); its name is display only. Design: `docs/ADR/library-organization-query.md` (§ smart
//! collections) and `docs/ADR/application-shell.md`.
use crate::commands::DisabledReason;
use crate::search::unified::{Chip, SearchSpec, Target};
use crate::shell::{ObjectRef, RestoreNotice, Scope};
use cm_protocol::{
    domain::{CollectionId, PaperId, SmartCollectionId},
    library::ServiceError,
    organization::{Organization, SMART_QUERY_VERSION, SmartCollection, SmartFilter, SmartQuery},
    search::query,
};

/// Collections the Search tab can show for one query: its scope and one collection chip.
const EDITABLE_COLLECTIONS: usize = 2;

/// Whether the active tab's query can be saved as a smart collection (the facts the
/// `search.save_smart` command's availability is decided from).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchSave {
    /// The active tab is not a Search tab.
    #[default]
    NoSearch,
    /// No text and no filter: it would list every paper.
    Empty,
    /// A search of the Trash: smart collections list active papers only.
    InTrash,
    /// The text is not a valid search (an open quote, `tag:` without a value, too long).
    Invalid,
    Ready,
}

impl SearchSave {
    /// The command's disabled reason, if it is disabled.
    pub fn blocked(self) -> Option<DisabledReason> {
        match self {
            SearchSave::NoSearch => Some(DisabledReason::SearchRequired),
            SearchSave::Empty => Some(DisabledReason::EmptySearch),
            SearchSave::InTrash => Some(DisabledReason::SearchInTrash),
            SearchSave::Invalid => Some(DisabledReason::InvalidSearch),
            SearchSave::Ready => None,
        }
    }
}

/// What "Save as Smart Collection…" would save from `active` with the query `spec`.
pub fn search_save(active: &ObjectRef, spec: &SearchSpec) -> SearchSave {
    let ObjectRef::Search(scope) = active else {
        return SearchSave::NoSearch;
    };
    if *scope == Scope::Trash {
        return SearchSave::InTrash;
    }
    if spec.is_empty() {
        return SearchSave::Empty;
    }
    match definition(spec, *scope) {
        Ok(_) => SearchSave::Ready,
        Err(_) => SearchSave::Invalid,
    }
}

fn invalid_text(error: ServiceError) -> String {
    match error {
        ServiceError::InvalidInput(reason) => reason,
        other => other.to_string(),
    }
}

/// The definition a Search tab's query saves: the DSL text (canonicalized), the target as
/// the sources, and every chip and the tab's collection scope as ID conditions. The same
/// conditions the Search tab applies, so the saved collection lists what the search found.
pub fn definition(spec: &SearchSpec, scope: Scope) -> Result<SmartQuery, String> {
    if scope == Scope::Trash {
        return Err(DisabledReason::SearchInTrash.text());
    }
    let mut filter = SmartFilter::default();
    if let Scope::Collection(c) = scope {
        filter.collections.push(c);
    }
    for chip in &spec.chips {
        match chip {
            Chip::Year { from, to } => {
                filter.year_from = *from;
                filter.year_to = *to;
            }
            Chip::HasPdf(has) => filter.has_pdf = Some(*has),
            Chip::Type(t) => filter.paper_type = Some(t.clone()),
            Chip::Author(a) => filter.author = Some(a.clone()),
            Chip::Tag { id, .. } => {
                if !filter.tags.contains(id) {
                    filter.tags.push(*id);
                }
            }
            Chip::Collection { id, .. } => {
                if !filter.collections.contains(id) {
                    filter.collections.push(*id);
                }
            }
        }
    }
    SmartQuery::new(spec.text.trim(), spec.target.sources(), filter).map_err(invalid_text)
}

/// A smart collection's query as the Search tab shows it (Edit Query).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub spec: SearchSpec,
    /// The Search tab's scope: the library, or the first collection condition.
    pub scope: Scope,
    /// A tag or collection the definition names was deleted and is left out: saving the
    /// edited query drops it (the editor says so).
    pub dropped: bool,
}

/// The Search tab's query for `smart`, or why it cannot be shown there.
pub fn edit(smart: &SmartCollection, organization: &Organization) -> Result<Edit, DisabledReason> {
    let q = &smart.query;
    if q.version != SMART_QUERY_VERSION {
        return Err(DisabledReason::SmartNotEditable);
    }
    let target = if q.query.is_empty() {
        Target::All
    } else {
        *Target::ALL
            .iter()
            .find(|t| t.sources() == q.sources)
            .ok_or(DisabledReason::SmartNotEditable)?
    };
    let mut dropped = false;
    let collections: Vec<(CollectionId, String)> = q
        .filter
        .collections
        .iter()
        .filter_map(|id| {
            let found = organization.collections.iter().find(|c| c.id == *id);
            dropped |= found.is_none();
            found.map(|c| (c.id, c.name.clone()))
        })
        .collect();
    if collections.len() > EDITABLE_COLLECTIONS {
        return Err(DisabledReason::SmartNotEditable);
    }
    let mut chips = Vec::new();
    let f = &q.filter;
    if f.year_from.is_some() || f.year_to.is_some() {
        chips.push(Chip::Year {
            from: f.year_from,
            to: f.year_to,
        });
    }
    if let Some(has) = f.has_pdf {
        chips.push(Chip::HasPdf(has));
    }
    if let Some(t) = &f.paper_type {
        chips.push(Chip::Type(t.clone()));
    }
    if let Some(a) = &f.author {
        chips.push(Chip::Author(a.clone()));
    }
    for id in &f.tags {
        match organization.tags.iter().find(|t| t.id == *id) {
            Some(tag) => chips.push(Chip::Tag {
                id: *id,
                name: tag.name.clone(),
            }),
            None => dropped = true,
        }
    }
    let scope = match collections.first() {
        Some((id, _)) => Scope::Collection(*id),
        None => Scope::Library,
    };
    if let Some((id, name)) = collections.get(1) {
        chips.push(Chip::Collection {
            id: *id,
            name: name.clone(),
        });
    }
    if chips.len() > crate::search::unified::MAX_CHIPS {
        return Err(DisabledReason::SmartNotEditable);
    }
    Ok(Edit {
        spec: SearchSpec {
            text: q.query.clone(),
            target,
            chips,
        },
        scope,
        dropped,
    })
}

/// Where papers are dropped (or "Add to collection" points): a collection row or a smart
/// collection row of the tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileTarget {
    Collection(CollectionId),
    Smart(SmartCollectionId),
}

/// The collection `papers` are added to, or why nothing is added. A smart collection never
/// takes papers: they appear when they match its query.
pub fn file_into(
    target: FileTarget,
    papers: &[PaperId],
    trash: bool,
) -> Result<CollectionId, DisabledReason> {
    match target {
        FileTarget::Smart(_) => Err(DisabledReason::SmartMembership),
        _ if papers.is_empty() => Err(DisabledReason::SelectionRequired),
        _ if trash => Err(DisabledReason::InTrash),
        FileTarget::Collection(c) => Ok(c),
    }
}

/// The reason a paper menu's disabled "Add to collection" row shows beside a smart
/// collection's name: the full text of `reason` does not fit next to the name in a menu
/// row, so `SmartMembership` is said briefly there (the drop and the palette say it in full).
pub fn menu_reason(reason: DisabledReason) -> String {
    match reason {
        DisabledReason::SmartMembership => "Saved search: lists what matches it".into(),
        other => other.text(),
    }
}

/// How one smart collection changed between two organization replies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Only the name: the tab, Favorites and Recents keep it (keyed by ID); the list is
    /// refreshed in place.
    Renamed,
    /// What it matches changed (its query was edited, or it became or stopped being
    /// invalid): its loaded rows, scroll and selection belong to the old definition.
    Redefined,
    /// Deleted: its tabs close (papers are never deleted with it).
    Deleted,
}

/// The smart collections that changed from `before` to `after`, by ID.
pub fn changes(
    before: &[SmartCollection],
    after: &[SmartCollection],
) -> Vec<(SmartCollectionId, Change)> {
    let mut out = Vec::new();
    for old in before {
        match after.iter().find(|s| s.id == old.id) {
            None => out.push((old.id, Change::Deleted)),
            Some(new) if new.query != old.query || new.error != old.error => {
                out.push((old.id, Change::Redefined))
            }
            Some(new) if new.name != old.name => out.push((old.id, Change::Renamed)),
            Some(_) => {}
        }
    }
    out
}

/// Whether `object` still exists for a session or a workspace with these smart
/// collections. A Search tab is never keyed by a smart collection.
pub fn object_exists(object: &ObjectRef, smart: &[SmartCollection]) -> Option<bool> {
    match object {
        ObjectRef::List(Scope::Smart(id)) => Some(smart.iter().any(|s| s.id == *id)),
        ObjectRef::Search(Scope::Smart(_)) => Some(false),
        _ => None,
    }
}

/// The smart collection's error box: why it lists nothing and what can be done about it
/// (Edit Query only when the definition can be shown in the Search tab).
pub fn error_text(reason: &str, editable: bool) -> String {
    let next = if editable {
        "Edit its query or delete it."
    } else {
        "Delete it and save a new search."
    };
    format!("This smart collection cannot list its papers: {reason}. {next}")
}

/// Whether tabs closed by a library change (`Workspace::forget`) need the "a deleted
/// collection's tab was closed" notice: a smart collection's tab closes only after its own
/// Delete, whose dialog and reply already say so, so its tabs alone need no second notice.
pub fn closed_tabs_need_notice(notices: &[RestoreNotice]) -> bool {
    notices.iter().any(|n| {
        !matches!(
            n,
            RestoreNotice::Dropped(ObjectRef::List(Scope::Smart(_)))
                | RestoreNotice::Dropped(ObjectRef::Search(Scope::Smart(_)))
        )
    })
}

/// One line describing what the smart collection matches (tree tooltip, tab header).
pub fn summary(smart: &SmartCollection, organization: &Organization) -> String {
    let mut parts = Vec::new();
    let q = &smart.query;
    if !q.query.is_empty() {
        let target = Target::ALL
            .iter()
            .find(|t| t.sources() == q.sources)
            .copied()
            .unwrap_or_default();
        parts.push(if target == Target::All {
            format!("“{}”", q.query)
        } else {
            format!("“{}” in {}", q.query, target.label())
        });
    }
    let f = &q.filter;
    if f.year_from.is_some() || f.year_to.is_some() {
        parts.push(
            Chip::Year {
                from: f.year_from,
                to: f.year_to,
            }
            .label(),
        );
    }
    if let Some(has) = f.has_pdf {
        parts.push(Chip::HasPdf(has).label());
    }
    if let Some(t) = &f.paper_type {
        parts.push(Chip::Type(t.clone()).label());
    }
    if let Some(a) = &f.author {
        parts.push(Chip::Author(a.clone()).label());
    }
    for id in &f.tags {
        parts.push(match organization.tags.iter().find(|t| t.id == *id) {
            Some(t) => format!("#{}", t.name),
            None => "#(deleted tag)".into(),
        });
    }
    for id in &f.collections {
        parts.push(
            match organization.collections.iter().find(|c| c.id == *id) {
                Some(c) => format!("Collection: {}", c.name),
                None => "Collection: (deleted)".into(),
            },
        );
    }
    if parts.is_empty() {
        "No conditions".into()
    } else {
        parts.join(" · ")
    }
}

/// A name typed into the Save / Rename dialog: whitespace collapsed (the organization name
/// rule), or why it cannot be used.
pub fn name_input(raw: &str) -> Result<String, &'static str> {
    if raw.chars().any(|c| c.is_control() && !c.is_whitespace()) {
        return Err("The name cannot contain control characters");
    }
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    match name.chars().count() {
        0 => Err("Type a name"),
        n if n > 256 => Err("Use at most 256 characters"),
        _ => Ok(name),
    }
}

/// The text a fresh Save dialog proposes: the search text, else the chips, shortened.
pub fn suggested_name(spec: &SearchSpec) -> String {
    let text = spec.text.split_whitespace().collect::<Vec<_>>().join(" ");
    let base = if text.is_empty() {
        spec.chips
            .iter()
            .map(Chip::label)
            .collect::<Vec<_>>()
            .join(" · ")
    } else {
        text
    };
    let short: String = base.chars().take(60).collect();
    if short.chars().count() < base.chars().count() {
        format!("{short}…")
    } else {
        short
    }
}

/// Whether the text parses as a search (cheap check for the Search tab's own diagnostics).
pub fn parses(text: &str) -> bool {
    text.trim().is_empty() || query::parse(text.trim()).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cm_protocol::domain::{Collection, Tag, TagId, TagKey};
    use uuid::Uuid;

    fn tag(name: &str) -> Tag {
        Tag {
            id: TagId(Uuid::now_v7()),
            name: name.into(),
            key: TagKey::new(name).unwrap(),
            color: None,
        }
    }
    fn collection(name: &str) -> Collection {
        Collection {
            id: CollectionId(Uuid::now_v7()),
            parent: None,
            name: name.into(),
            sort_order: 0,
        }
    }
    fn smart(query: SmartQuery) -> SmartCollection {
        SmartCollection {
            id: SmartCollectionId(Uuid::now_v7()),
            name: "S".into(),
            sort_order: 0,
            revision: 1,
            query,
            error: None,
        }
    }

    #[test]
    fn save_availability_and_reasons() {
        let spec = SearchSpec::text("graph");
        assert_eq!(
            search_save(&ObjectRef::List(Scope::Library), &spec),
            SearchSave::NoSearch
        );
        assert_eq!(
            search_save(&ObjectRef::Search(Scope::Trash), &spec),
            SearchSave::InTrash
        );
        assert_eq!(
            search_save(&ObjectRef::Search(Scope::Library), &SearchSpec::default()),
            SearchSave::Empty
        );
        assert_eq!(
            search_save(
                &ObjectRef::Search(Scope::Library),
                &SearchSpec::text("\"open")
            ),
            SearchSave::Invalid
        );
        assert_eq!(
            search_save(&ObjectRef::Search(Scope::Library), &spec),
            SearchSave::Ready
        );
        // Chips alone are a query.
        let chips = SearchSpec {
            chips: vec![Chip::HasPdf(false)],
            ..Default::default()
        };
        assert_eq!(
            search_save(&ObjectRef::Search(Scope::Library), &chips),
            SearchSave::Ready
        );
        for state in [
            SearchSave::NoSearch,
            SearchSave::Empty,
            SearchSave::InTrash,
            SearchSave::Invalid,
        ] {
            assert!(!state.blocked().unwrap().text().is_empty());
        }
        assert_eq!(SearchSave::Ready.blocked(), None);
    }

    #[test]
    fn a_search_round_trips_through_its_definition() {
        let t = tag("ml");
        let (a, b) = (collection("A"), collection("B"));
        let organization = Organization {
            collections: vec![a.clone(), b.clone()],
            tags: vec![t.clone()],
            ..Default::default()
        };
        let spec = SearchSpec {
            text: "  graph   \"neural net\" ".into(),
            target: Target::PdfText,
            chips: vec![
                Chip::Year {
                    from: Some(2018),
                    to: None,
                },
                Chip::HasPdf(false),
                Chip::Type("article".into()),
                Chip::Author("Lovelace".into()),
                Chip::Tag {
                    id: t.id,
                    name: "ml".into(),
                },
                Chip::Collection {
                    id: b.id,
                    name: "B".into(),
                },
            ],
        };
        let q = definition(&spec, Scope::Collection(a.id)).unwrap();
        assert_eq!(q.query, "graph \"neural net\"", "canonical text");
        assert_eq!(q.sources, Target::PdfText.sources());
        assert_eq!(q.filter.collections, vec![a.id, b.id]);
        assert_eq!(q.filter.tags, vec![t.id], "tags by ID");
        let s = smart(q.clone());
        let e = edit(&s, &organization).unwrap();
        assert_eq!(e.scope, Scope::Collection(a.id));
        assert!(!e.dropped);
        assert_eq!(e.spec.target, Target::PdfText);
        // Editing and saving without a change stores the same definition.
        assert_eq!(definition(&e.spec, e.scope).unwrap(), q);
        // A renamed tag is still the same condition (keyed by ID).
        let mut renamed = organization.clone();
        renamed.tags[0].name = "machine learning".into();
        let e2 = edit(&s, &renamed).unwrap();
        assert_eq!(definition(&e2.spec, e2.scope).unwrap(), q);
        assert!(summary(&s, &renamed).contains("#machine learning"));
    }

    #[test]
    fn trash_and_empty_searches_are_not_definitions() {
        assert!(definition(&SearchSpec::text("x"), Scope::Trash).is_err());
        assert!(definition(&SearchSpec::default(), Scope::Library).is_err());
        // A collection scope alone is a condition.
        let c = CollectionId(Uuid::now_v7());
        let q = definition(&SearchSpec::default(), Scope::Collection(c)).unwrap();
        assert_eq!(q.filter.collections, vec![c]);
    }

    #[test]
    fn deleted_references_are_dropped_when_editing_and_shown_in_the_summary() {
        let t = tag("gone");
        let q = SmartQuery::new(
            "graph",
            Default::default(),
            SmartFilter {
                tags: vec![t.id],
                ..Default::default()
            },
        )
        .unwrap();
        let s = smart(q);
        let e = edit(&s, &Organization::default()).unwrap();
        assert!(e.dropped);
        assert!(e.spec.chips.is_empty());
        assert!(summary(&s, &Organization::default()).contains("deleted tag"));
    }

    #[test]
    fn definitions_the_search_tab_cannot_show_are_not_editable() {
        let mut future =
            smart(SmartQuery::new("x", Default::default(), Default::default()).unwrap());
        future.query.version = SMART_QUERY_VERSION + 1;
        assert_eq!(
            edit(&future, &Organization::default()),
            Err(DisabledReason::SmartNotEditable)
        );
        let cs: Vec<Collection> = (0..3).map(|i| collection(&i.to_string())).collect();
        let organization = Organization {
            collections: cs.clone(),
            ..Default::default()
        };
        let three = smart(
            SmartQuery::new(
                "",
                Default::default(),
                SmartFilter {
                    collections: cs.iter().map(|c| c.id).collect(),
                    ..Default::default()
                },
            )
            .unwrap(),
        );
        assert_eq!(
            edit(&three, &organization),
            Err(DisabledReason::SmartNotEditable)
        );
        let odd = smart(
            SmartQuery::new(
                "x",
                cm_protocol::search::SourceSet {
                    bibliographic: true,
                    annotations: true,
                    pages: false,
                },
                Default::default(),
            )
            .unwrap(),
        );
        assert_eq!(
            edit(&odd, &organization),
            Err(DisabledReason::SmartNotEditable)
        );
        assert!(!DisabledReason::SmartNotEditable.text().is_empty());
    }

    #[test]
    fn papers_are_never_added_to_a_smart_collection() {
        let p = [PaperId(Uuid::now_v7())];
        let c = CollectionId(Uuid::now_v7());
        let s = SmartCollectionId(Uuid::now_v7());
        assert_eq!(
            file_into(FileTarget::Smart(s), &p, false),
            Err(DisabledReason::SmartMembership)
        );
        assert_eq!(
            file_into(FileTarget::Smart(s), &[], true),
            Err(DisabledReason::SmartMembership),
            "the smart reason wins: it is why the target refuses"
        );
        assert_eq!(file_into(FileTarget::Collection(c), &p, false), Ok(c));
        assert_eq!(
            file_into(FileTarget::Collection(c), &p, true),
            Err(DisabledReason::InTrash)
        );
        assert_eq!(
            file_into(FileTarget::Collection(c), &[], false),
            Err(DisabledReason::SelectionRequired)
        );
        let reason = DisabledReason::SmartMembership.text();
        assert!(reason.contains("match"), "{reason}");
        // The menu row says it briefly (it must fit beside the name); others in full.
        let brief = menu_reason(DisabledReason::SmartMembership);
        assert!(brief.contains("matches") && brief.len() < 40, "{brief}");
        assert_eq!(
            menu_reason(DisabledReason::InTrash),
            DisabledReason::InTrash.text()
        );
    }

    #[test]
    fn the_error_box_offers_only_what_is_available() {
        assert!(error_text("x", true).ends_with("Edit its query or delete it."));
        let text = error_text("saved with definition version 2", false);
        assert!(text.contains("version 2") && text.ends_with("Delete it and save a new search."));
    }

    #[test]
    fn only_closed_tabs_of_other_objects_get_the_collection_notice() {
        let smart = ObjectRef::List(Scope::Smart(SmartCollectionId(Uuid::now_v7())));
        let collection = ObjectRef::List(Scope::Collection(CollectionId(Uuid::now_v7())));
        assert!(!closed_tabs_need_notice(&[]));
        assert!(!closed_tabs_need_notice(&[RestoreNotice::Dropped(
            smart.clone()
        )]));
        assert!(closed_tabs_need_notice(&[
            RestoreNotice::Dropped(smart),
            RestoreNotice::Dropped(collection)
        ]));
    }

    #[test]
    fn changes_are_keyed_by_id() {
        let a = smart(SmartQuery::new("x", Default::default(), Default::default()).unwrap());
        let b = smart(SmartQuery::new("y", Default::default(), Default::default()).unwrap());
        let c = smart(SmartQuery::new("z", Default::default(), Default::default()).unwrap());
        let mut a2 = a.clone();
        a2.name = "renamed".into();
        a2.revision += 1;
        let mut b2 = b.clone();
        b2.query = SmartQuery::new("y2", Default::default(), Default::default()).unwrap();
        b2.revision += 1;
        let mut c2 = c.clone();
        c2.revision += 1; // an update that changed nothing visible
        let got = changes(&[a.clone(), b.clone(), c.clone()], &[c2, b2, a2]);
        assert_eq!(
            got,
            vec![(a.id, Change::Renamed), (b.id, Change::Redefined)]
        );
        let mut broken = c.clone();
        broken.error = Some("a tag this smart collection requires was deleted".into());
        assert_eq!(
            changes(std::slice::from_ref(&c), &[broken]),
            vec![(c.id, Change::Redefined)]
        );
        // Renamed and redefined at once: redefined (its rows are stale too).
        let mut both = a.clone();
        both.name = "n".into();
        both.query = b.query.clone();
        assert_eq!(
            changes(std::slice::from_ref(&a), &[both]),
            vec![(a.id, Change::Redefined)]
        );
        assert_eq!(
            changes(std::slice::from_ref(&a), &[]),
            vec![(a.id, Change::Deleted)]
        );
        assert_eq!(
            object_exists(
                &ObjectRef::List(Scope::Smart(a.id)),
                std::slice::from_ref(&a)
            ),
            Some(true)
        );
        assert_eq!(
            object_exists(
                &ObjectRef::List(Scope::Smart(b.id)),
                std::slice::from_ref(&a)
            ),
            Some(false)
        );
        assert_eq!(
            object_exists(&ObjectRef::Search(Scope::Smart(a.id)), &[a]),
            Some(false)
        );
        assert_eq!(object_exists(&ObjectRef::Settings, &[]), None);
    }

    #[test]
    fn names_follow_the_organization_rule() {
        assert_eq!(name_input("  Recent   ML  "), Ok("Recent ML".into()));
        assert!(name_input("   ").is_err());
        assert!(name_input(&"x".repeat(257)).is_err());
        assert!(name_input("a\u{7}b").is_err());
        assert_eq!(
            suggested_name(&SearchSpec::text("  graph  nets ")),
            "graph nets"
        );
        let long = suggested_name(&SearchSpec::text("x".repeat(100)));
        assert_eq!(long.chars().count(), 61);
        let chips = SearchSpec {
            chips: vec![Chip::HasPdf(true)],
            ..Default::default()
        };
        assert_eq!(suggested_name(&chips), "Has PDF");
    }

    #[test]
    fn scope_round_trips_through_the_library_filter() {
        use cm_protocol::library_query::{LibraryFilter, PaperVisibility};
        let s = SmartCollectionId(Uuid::now_v7());
        let mut filter = LibraryFilter {
            collection: Some(CollectionId(Uuid::now_v7())),
            visibility: PaperVisibility::Deleted,
            ..Default::default()
        };
        Scope::Smart(s).apply(&mut filter);
        assert_eq!(filter.smart_collection, Some(s));
        assert_eq!(filter.collection, None);
        assert_eq!(filter.visibility, PaperVisibility::Active);
        assert_eq!(Scope::of(&filter), Scope::Smart(s));
        Scope::Library.apply(&mut filter);
        assert_eq!(filter.smart_collection, None, "other scopes clear it");
        assert_eq!(Scope::Smart(s).searchable(), Scope::Library);
        assert_eq!(Scope::Trash.searchable(), Scope::Trash);
    }
}
