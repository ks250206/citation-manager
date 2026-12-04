//! #96 (M6-13) smart collections in the desktop, framework-free: a smart collection's tab,
//! Favorite, Recents entry and saved list view are keyed by its ID and restored after a
//! restart; a deleted one closes cleanly; a change to its saved view is a session change;
//! and rows loaded for an edited definition are never shown or completed again.
use cm_desktop::{
    library::Library,
    shell::{
        ObjectRef, OpenMode, RestoreNotice, Scope, Workspace,
        session::{
            Favorites, Recents, SESSION_VERSION, SavedListView, SavedScroll, SavedSelection,
            SessionFingerprint, SessionNotice, UiSession, restore,
        },
    },
    smart,
};
use cm_protocol::{
    domain::{Bibliography, Paper, PaperId, SmartCollectionId},
    library_query::{
        LibraryCursor, LibraryFilter, LibraryPage, LibrarySort, SortDirection, SortField, SortValue,
    },
    organization::{SmartCollection, SmartQuery},
};
use uuid::Uuid;

fn paper_id(n: u128) -> PaperId {
    PaperId(Uuid::from_u128(n))
}
fn paper(n: u128) -> Paper {
    Paper {
        id: paper_id(n),
        title: format!("paper {n}"),
        external_ids: vec![],
        bibliography: Bibliography::default(),
        created_at: None,
        updated_at: None,
        deleted_at: None,
    }
}
fn smart_id(n: u128) -> SmartCollectionId {
    SmartCollectionId(Uuid::from_u128(0x5000 + n))
}
fn tab(n: u128) -> ObjectRef {
    ObjectRef::List(Scope::Smart(smart_id(n)))
}
fn definition(n: u128, text: &str) -> SmartCollection {
    SmartCollection {
        id: smart_id(n),
        name: format!("smart {n}"),
        sort_order: 0,
        revision: 1,
        query: SmartQuery::new(text, Default::default(), Default::default()).unwrap(),
        error: None,
    }
}
fn page(ids: &[u128]) -> LibraryPage {
    LibraryPage {
        papers: ids.iter().map(|n| paper(*n)).collect(),
        next: None,
        with_pdf: vec![],
    }
}
const YEAR_DESC: LibrarySort = LibrarySort {
    field: SortField::Year,
    direction: SortDirection::Desc,
};

fn session_with_smart() -> UiSession {
    let mut w = Workspace::default();
    w.open(tab(1), OpenMode::Navigate).unwrap();
    w.open(tab(2), OpenMode::NewTab).unwrap();
    let mut recents = Recents::default();
    recents.record(&tab(1));
    recents.record(&tab(2));
    let mut favorites = Favorites::default();
    favorites.add(&tab(1)).unwrap();
    UiSession {
        version: SESSION_VERSION,
        workspace: w.snapshot(),
        recents,
        favorites,
        selections: vec![SavedSelection {
            object: tab(1),
            papers: vec![paper_id(7)],
        }],
        scroll: vec![SavedScroll {
            object: tab(1),
            row: 30,
        }],
        views: vec![SavedListView {
            object: tab(1),
            sort: Some(YEAR_DESC),
            search: None,
            confirmed: false,
        }],
        ..Default::default()
    }
}

#[test]
fn a_smart_tab_and_its_list_view_survive_a_restart_by_id() {
    let session = session_with_smart();
    let text = session.to_text();
    // IDs only: never the name or the query.
    assert!(!text.contains("smart 1") && !text.contains("query"));
    assert_eq!(UiSession::parse(&text), Ok(session.clone()));
    let all = [definition(1, "graph"), definition(2, "nets")];
    let exists = |o: &ObjectRef| smart::object_exists(o, &all).unwrap_or(true);
    let r = restore(&session, exists, &[]);
    assert!(r.notices.is_empty(), "{:?}", r.notices);
    let objects: Vec<_> = r
        .workspace
        .tabs()
        .iter()
        .map(|t| t.object.clone())
        .collect();
    assert_eq!(objects, [tab(1), tab(2)]);
    assert_eq!(r.favorites.entries(), [tab(1)]);
    assert_eq!(r.recents.entries(), [tab(2), tab(1)]);
    assert_eq!(r.views[0].sort, Some(YEAR_DESC), "its own sort");
    assert_eq!(r.scroll[0].row, 30, "its own scroll position");
    assert_eq!(r.selections[0].papers, [paper_id(7)]);
}

#[test]
fn a_deleted_smart_collection_closes_its_tab_and_is_forgotten() {
    let session = session_with_smart();
    // Smart collection 1 was deleted while the app was closed.
    let left = [definition(2, "nets")];
    let exists = |o: &ObjectRef| smart::object_exists(o, &left).unwrap_or(true);
    let r = restore(&session, exists, &[]);
    let objects: Vec<_> = r
        .workspace
        .tabs()
        .iter()
        .map(|t| t.object.clone())
        .collect();
    assert_eq!(objects, [tab(2)], "never widened to the whole library");
    assert!(
        r.notices
            .contains(&SessionNotice::Tab(RestoreNotice::Dropped(tab(1))))
    );
    assert!(r.favorites.entries().is_empty());
    assert_eq!(r.recents.entries(), [tab(2)]);
    assert!(r.views.is_empty() && r.scroll.is_empty() && r.selections.is_empty());

    // While the window is open: the tab closes, the other tab stays active.
    let mut w = Workspace::default();
    w.open(tab(1), OpenMode::Navigate).unwrap();
    w.open(tab(2), OpenMode::NewTab).unwrap();
    w.open(tab(1), OpenMode::Reuse).unwrap();
    let notices = w.forget(|o| smart::object_exists(o, &left).unwrap_or(true));
    assert_eq!(notices, [RestoreNotice::Dropped(tab(1))]);
    assert_eq!(w.active().object, tab(2));
    assert!(!w.history().entries().contains(&tab(1)));

    // A Search tab is never keyed by a smart collection (a hand-edited file): dropped.
    let search = ObjectRef::Search(Scope::Smart(smart_id(2)));
    assert_eq!(smart::object_exists(&search, &left), Some(false));
}

#[test]
fn a_smart_views_sort_scroll_and_selection_are_session_changes() {
    let mut fp = SessionFingerprint::default();
    let base = session_with_smart();
    fp.record(&base.to_text());
    assert!(!fp.changed(&base.to_text()));
    let mut sorted = base.clone();
    sorted.views[0].sort = Some(LibrarySort::default());
    assert!(fp.changed(&sorted.to_text()), "its sort");
    let mut scrolled = sorted.clone();
    scrolled.scroll[0].row = 31;
    assert!(fp.changed(&scrolled.to_text()), "its scroll");
    let mut selected = scrolled.clone();
    selected.selections[0].papers = vec![paper_id(8)];
    assert!(fp.changed(&selected.to_text()), "its selection");
    // Another smart collection's view is another object.
    let mut other = selected.clone();
    other.views[0].object = tab(2);
    assert!(
        fp.changed(&other.to_text()),
        "views are keyed by the smart ID"
    );
    assert!(!fp.changed(&other.to_text()), "recorded once");
}

#[test]
fn rows_of_an_edited_definition_are_dropped_and_a_late_reply_is_stale() {
    let mut library = Library::default();
    Scope::Smart(smart_id(1)).apply(&mut library.query.filter);
    library.reload();
    assert!(library.complete(library.generation, page(&[1, 2])));
    assert!(library.same_list());
    // A refresh of the unchanged definition keeps the rows on screen until the new ones …
    let before = library.generation;
    library.refresh(2);
    assert_eq!(library.papers.len(), 2);
    // … but the query was edited meanwhile: same filter (same ID), other members.
    library.invalidate();
    assert!(!library.same_list(), "the next load is a new list");
    assert!(
        !library.complete(before + 1, page(&[1, 2])),
        "the refresh asked for the old definition: stale"
    );
    assert!(!library.loading());
    let query = library.reload();
    assert_eq!(query.filter.smart_collection, Some(smart_id(1)));
    assert!(library.papers.is_empty(), "never the old definition's rows");
    assert!(library.complete(library.generation, page(&[3])));
    assert_eq!(library.papers[0].id, paper_id(3));

    // A next page in flight when the definition changes is stale too.
    library.next =
        Some(LibraryCursor::from_position(&library.query, paper_id(3), SortValue::Id).unwrap());
    let more = library.load_more().expect("a next page");
    assert!(more.after.is_some());
    let asked = library.generation;
    library.invalidate();
    assert!(!library.complete(asked, page(&[4])));
    assert_eq!(library.papers.len(), 1, "nothing appended to the old rows");
}

#[test]
fn smart_and_collection_filters_never_mix() {
    let c = cm_protocol::domain::CollectionId(Uuid::from_u128(9));
    let mut filter = LibraryFilter::default();
    Scope::Collection(c).apply(&mut filter);
    Scope::Smart(smart_id(1)).apply(&mut filter);
    assert_eq!(filter.collection, None);
    Scope::Collection(c).apply(&mut filter);
    assert_eq!(filter.smart_collection, None);
    assert_eq!(Scope::of(&filter), Scope::Collection(c));
}
