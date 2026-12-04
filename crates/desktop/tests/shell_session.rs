//! #106 (M6-16) the saved window session: Recents, Favorites, tree, selection and panes in
//! `ui-session.json`, restore with deleted objects, corrupt and old files, and the
//! workspace operations the shell adds (tab cycling, forgetting deleted objects).
use cm_desktop::shell::{
    MAX_TABS, ObjectRef, OpenMode, PdfRef, RestoreNotice, SavedTab, Scope, SessionSnapshot,
    Workspace,
    session::{
        FavoriteError, Favorites, MAX_FAVORITES, MAX_RECENTS, MAX_SAVED_SELECTION,
        MAX_SESSION_BYTES, Recents, SESSION_VERSION, SavedPanes, SavedSelection, SessionError,
        SessionNotice, UiSession, restore, restore_text,
    },
};
use cm_protocol::{
    annotations::AnnotationId,
    domain::{AttachmentId, CollectionId, PaperId},
    library_query::{LibraryFilter, PaperVisibility},
};
use uuid::Uuid;

fn paper(n: u128) -> PaperId {
    PaperId(Uuid::from_u128(n))
}
fn collection(n: u128) -> CollectionId {
    CollectionId(Uuid::from_u128(1000 + n))
}
fn list(n: u128) -> ObjectRef {
    ObjectRef::List(Scope::Collection(collection(n)))
}
fn pdf(p: u128, a: u128) -> PdfRef {
    PdfRef {
        paper: paper(p),
        attachment: AttachmentId(Uuid::from_u128(2000 + a)),
    }
}
const LIBRARY: ObjectRef = ObjectRef::List(Scope::Library);

#[test]
fn recents_keep_opened_objects_newest_first_without_places() {
    let mut r = Recents::default();
    assert!(r.record(&ObjectRef::Paper(paper(1))));
    assert!(r.record(&list(1)));
    assert!(
        !r.record(&LIBRARY),
        "the Library is a place, not an opened object"
    );
    assert!(!r.record(&ObjectRef::List(Scope::Trash)));
    assert!(!r.record(&ObjectRef::Search(Scope::Library)));
    assert!(!r.record(&ObjectRef::Settings));
    assert!(!r.record(&list(1)), "already newest");
    assert!(r.record(&ObjectRef::Paper(paper(1))));
    assert_eq!(r.entries(), [ObjectRef::Paper(paper(1)), list(1)]);
    for n in 0..(MAX_RECENTS as u128 + 5) {
        r.record(&ObjectRef::Paper(paper(100 + n)));
    }
    assert_eq!(r.entries().len(), MAX_RECENTS);
    r.clear();
    assert!(r.is_empty());
}

#[test]
fn favorites_are_explicit_papers_and_collections_only() {
    let mut f = Favorites::default();
    assert_eq!(f.add(&ObjectRef::Paper(paper(1))), Ok(true));
    assert_eq!(f.add(&ObjectRef::Paper(paper(1))), Ok(false));
    assert_eq!(f.toggle(&list(1)), Ok(true));
    assert!(f.contains(&list(1)));
    assert_eq!(f.toggle(&list(1)), Ok(false));
    assert!(!f.contains(&list(1)));
    for other in [
        LIBRARY,
        ObjectRef::List(Scope::Trash),
        ObjectRef::Search(Scope::Library),
        ObjectRef::Settings,
        ObjectRef::Pdf(pdf(1, 1)),
    ] {
        assert_eq!(f.add(&other), Err(FavoriteError::NotAllowed), "{other:?}");
    }
    for n in 1..MAX_FAVORITES as u128 {
        f.add(&ObjectRef::Paper(paper(100 + n))).unwrap();
    }
    assert_eq!(
        f.add(&ObjectRef::Paper(paper(9999))),
        Err(FavoriteError::Full),
        "never drops an older favorite silently"
    );
    assert!(f.remove(&ObjectRef::Paper(paper(1))));
    f.clear();
    assert!(f.is_empty());
}

fn saved() -> UiSession {
    let mut w = Workspace::default();
    w.open(list(1), OpenMode::Navigate).unwrap();
    w.open(
        ObjectRef::Search(Scope::Collection(collection(1))),
        OpenMode::Reuse,
    )
    .unwrap();
    w.open(ObjectRef::Paper(paper(1)), OpenMode::Reuse).unwrap();
    w.open(ObjectRef::Settings, OpenMode::Reuse).unwrap();
    let mut recents = Recents::default();
    recents.record(&list(1));
    recents.record(&ObjectRef::Paper(paper(1)));
    recents.record(&ObjectRef::Paper(paper(2)));
    let mut favorites = Favorites::default();
    favorites.add(&list(2)).unwrap();
    favorites.add(&ObjectRef::Paper(paper(1))).unwrap();
    UiSession {
        version: SESSION_VERSION,
        workspace: w.snapshot(),
        recents,
        favorites,
        collapsed: vec![collection(1), collection(2)],
        selections: vec![SavedSelection {
            object: list(1),
            papers: vec![paper(1), paper(3)],
        }],
        panes: SavedPanes {
            navigation_open: false,
            inspector_open: true,
        },
        search_history: Default::default(),
        scroll: vec![],
        inspector: Default::default(),
        views: vec![],
        citation: Default::default(),
    }
}

#[test]
fn a_session_round_trips_as_ids_only() {
    let session = saved();
    let text = session.to_text();
    assert!(!text.contains("title") && !text.contains('/'));
    assert_eq!(UiSession::parse(&text), Ok(session.clone()));
    let all = restore(&session, |_| true, &[]);
    assert!(all.notices.is_empty());
    assert_eq!(all.workspace.snapshot(), session.workspace);
    assert_eq!(all.recents, session.recents);
    assert_eq!(all.favorites, session.favorites);
    assert_eq!(all.collapsed.len(), 2);
    assert_eq!(all.selections, session.selections);
    assert!(!all.panes.navigation_open);
    // Back/forward survive the restart (owner decision §14.5).
    assert_eq!(
        all.workspace.history().entries(),
        session.workspace.history.as_slice()
    );
}

#[test]
fn the_last_citation_format_is_saved_flushed_and_restored() {
    // #97: "Copy Citation" (⌘⇧C, `y`) keeps the format chosen last across restarts.
    use cm_desktop::shell::session::SessionFingerprint;
    use cm_protocol::citation::CitationFormat;
    let mut session = saved();
    // The default (ACS) is not written, so files from before #97 read the same.
    let text = session.to_text();
    assert!(!text.contains("citation"), "{text}");
    assert_eq!(
        UiSession::parse(&text).unwrap().citation,
        CitationFormat::Acs
    );
    let mut fp = SessionFingerprint::default();
    fp.record(&text);
    session.citation = CitationFormat::Ieee;
    let text = session.to_text();
    assert!(text.contains("\"citation\":\"ieee\""), "{text}");
    // A changed format is a change to save (and to flush on quit).
    assert!(fp.changed(&text));
    assert!(!fp.changed(&text));
    let parsed = UiSession::parse(&text).unwrap();
    assert_eq!(parsed, session);
    assert_eq!(
        restore(&parsed, |_| true, &[]).citation,
        CitationFormat::Ieee
    );
    // An unknown format (a newer build's) falls back to the whole file being unreadable
    // like any other bad value, never to a wrong format.
    let bad = text.replace("\"ieee\"", "\"chicago\"");
    assert!(UiSession::parse(&bad).is_err());
    assert_eq!(
        restore_text(Some(&bad), |_| true, &[]).citation,
        CitationFormat::Acs
    );
}

#[test]
fn deleted_collection_and_paper_fall_back_safely() {
    let session = saved();
    // Collection 1 and paper 1 were deleted while the app was closed.
    let exists = |o: &ObjectRef| match o {
        ObjectRef::List(Scope::Collection(c)) | ObjectRef::Search(Scope::Collection(c)) => {
            *c != collection(1)
        }
        ObjectRef::Paper(p) => *p != paper(1),
        _ => true,
    };
    let r = restore(&session, exists, &[]);
    let objects: Vec<_> = r
        .workspace
        .tabs()
        .iter()
        .map(|t| t.object.clone())
        .collect();
    // The collection's list and search are closed (never widened to the whole library),
    // the paper tab is closed; Settings stays and is active.
    assert_eq!(objects, [ObjectRef::Settings]);
    assert_eq!(r.workspace.active().object, ObjectRef::Settings);
    assert!(
        r.notices
            .contains(&SessionNotice::Tab(RestoreNotice::Dropped(list(1))))
    );
    assert!(
        r.notices
            .contains(&SessionNotice::Tab(RestoreNotice::Dropped(
                ObjectRef::Paper(paper(1))
            )))
    );
    assert!(r.notices.contains(&SessionNotice::Pruned {
        recents: 2,
        favorites: 1
    }));
    assert_eq!(r.recents.entries(), [ObjectRef::Paper(paper(2))]);
    assert_eq!(r.favorites.entries(), [list(2)]);
    assert!(r.collapsed.len() == 1 && r.collapsed.contains(&collection(2)));
    assert!(
        r.selections.is_empty(),
        "the list is gone, so is its selection"
    );
    assert!(r.workspace.history().entries().iter().all(exists));

    // Everything gone: the window still opens on the Library.
    let r = restore(&session, |o| *o == LIBRARY, &[]);
    assert_eq!(r.workspace.tabs().len(), 1);
    assert_eq!(r.workspace.active().object, LIBRARY);
}

#[test]
fn corrupt_old_and_oversized_files_restore_the_library() {
    for (text, error) in [
        ("not json", SessionError::Invalid),
        ("{}", SessionError::Invalid),
        (
            r#"{"version":9,"workspace":null}"#,
            SessionError::UnsupportedVersion(9),
        ),
        (
            r#"{"version":1,"workspace":{"version":1,"tabs":[],"active":0,"history":[],"history_index":0},"surprise":1}"#,
            SessionError::Invalid,
        ),
    ] {
        let r = restore_text(Some(text), |_| true, &[]);
        assert_eq!(r.workspace.active().object, LIBRARY, "{text}");
        assert_eq!(r.notices, [SessionNotice::Unreadable(error)], "{text}");
    }
    let huge = format!(
        "{{\"version\":1,\"x\":\"{}\"}}",
        "a".repeat(MAX_SESSION_BYTES)
    );
    assert_eq!(UiSession::parse(&huge), Err(SessionError::TooLarge));
    // No file yet: nothing to report.
    let r = restore_text(None, |_| true, &[]);
    assert!(r.notices.is_empty());
    assert_eq!(r.workspace.tabs().len(), 1);
    // An old tab snapshot inside a current session: tabs reset, private lists stay.
    let mut session = saved();
    session.workspace.version = 0;
    let r = restore_text(Some(&session.to_text()), |_| true, &[]);
    assert_eq!(r.workspace.active().object, LIBRARY);
    assert_eq!(
        r.notices.first(),
        Some(&SessionNotice::Tab(RestoreNotice::UnsupportedVersion(0)))
    );
    assert_eq!(r.favorites, session.favorites);
}

#[test]
fn oversized_lists_are_cut_to_their_bounds() {
    let mut session = saved();
    session.selections = (0..40)
        .map(|n| SavedSelection {
            object: list(n),
            papers: (0..(MAX_SAVED_SELECTION as u128 + 10)).map(paper).collect(),
        })
        .collect();
    let parsed = UiSession::parse(&session.to_text()).unwrap();
    assert_eq!(parsed.selections.len(), MAX_TABS);
    assert!(
        parsed
            .selections
            .iter()
            .all(|s| s.papers.len() == MAX_SAVED_SELECTION)
    );
    // A hand-edited favorite of a kind that cannot be one is ignored.
    let text = session
        .to_text()
        .replace(r#""favorites":["#, r#""favorites":["Settings","#);
    let parsed = UiSession::parse(&text).unwrap();
    assert!(!parsed.favorites.contains(&ObjectRef::Settings));
}

#[test]
fn referenced_papers_cover_tabs_history_and_lists() {
    let mut session = saved();
    session.workspace.tabs.push(SavedTab {
        object: ObjectRef::Note {
            paper: paper(7),
            annotation: AnnotationId(Uuid::from_u128(1)),
        },
        pinned: false,
        view: Default::default(),
    });
    session.workspace.history.push(ObjectRef::Pdf(pdf(8, 1)));
    let r = session.referenced();
    // Tabs first, then history, Recents and Favorites; each paper once.
    assert_eq!(r.papers, [paper(1), paper(7), paper(8), paper(2)]);
    assert_eq!(r.annotations, [paper(7)]);
    assert_eq!(r.attachments, [paper(8)]);
}

#[test]
fn ctrl_tab_cycles_and_records_history() {
    let mut w = Workspace::default();
    let a = w.active().id;
    let b = w.open(ObjectRef::Paper(paper(1)), OpenMode::Reuse).unwrap();
    let c = w.open(ObjectRef::Settings, OpenMode::Reuse).unwrap();
    assert_eq!(w.cycle(false), a, "wraps to the first tab");
    assert_eq!(w.cycle(false), b);
    assert_eq!(w.cycle(true), a);
    assert_eq!(w.cycle(true), c, "wraps to the last tab");
    assert_eq!(w.history().current(), Some(&ObjectRef::Settings));
}

#[test]
fn forgetting_a_deleted_collection_closes_its_tabs_and_history() {
    let mut w = Workspace::default();
    w.open(list(1), OpenMode::Navigate).unwrap();
    let paper_tab = w.open(ObjectRef::Paper(paper(1)), OpenMode::Reuse).unwrap();
    w.open(ObjectRef::Pdf(pdf(1, 1)), OpenMode::Reuse).unwrap();
    w.open(list(2), OpenMode::Reuse).unwrap();
    let notices = w.forget(|o| *o != list(1) && *o != ObjectRef::Pdf(pdf(1, 1)));
    assert_eq!(
        notices,
        [
            RestoreNotice::Dropped(list(1)),
            // The paper already has a tab: the PDF tab closes instead of duplicating it.
            RestoreNotice::Replaced(ObjectRef::Pdf(pdf(1, 1)), ObjectRef::Paper(paper(1))),
        ]
    );
    let objects: Vec<_> = w.tabs().iter().map(|t| t.object.clone()).collect();
    assert_eq!(objects, [ObjectRef::Paper(paper(1)), list(2)]);
    assert_eq!(w.active().object, list(2));
    assert!(!w.history().entries().contains(&list(1)));
    assert!(w.tab(paper_tab).is_some());
    // Deleting what every tab shows still leaves the Library.
    w.forget(|o| *o == LIBRARY);
    assert_eq!(w.tabs().len(), 1);
    assert_eq!(w.active().object, LIBRARY);
}

#[test]
fn scopes_map_to_library_filters() {
    let mut filter = LibraryFilter {
        keyword: Some("graph".into()),
        ..Default::default()
    };
    Scope::Collection(collection(1)).apply(&mut filter);
    assert_eq!(filter.collection, Some(collection(1)));
    assert_eq!(
        filter.keyword.as_deref(),
        Some("graph"),
        "other conditions kept"
    );
    assert_eq!(Scope::of(&filter), Scope::Collection(collection(1)));
    Scope::Trash.apply(&mut filter);
    assert_eq!(filter.visibility, PaperVisibility::Deleted);
    assert_eq!(filter.collection, None);
    assert_eq!(Scope::of(&filter), Scope::Trash);
    Scope::Library.apply(&mut filter);
    assert_eq!(Scope::of(&filter), Scope::Library);
}

#[test]
fn snapshot_tabs_cap_is_shared_with_the_contract() {
    // A session file is never larger than the worker accepts.
    let mut w = Workspace::default();
    for n in 0..(MAX_TABS as u128) {
        let _ = w.open(ObjectRef::Paper(paper(n)), OpenMode::Reuse);
    }
    for n in 0..200 {
        w.open(ObjectRef::Paper(paper(n % 30)), OpenMode::Reuse)
            .unwrap();
    }
    let session = UiSession {
        workspace: w.snapshot(),
        ..UiSession::default()
    };
    assert!(session.to_text().len() < MAX_SESSION_BYTES / 4);
    let _: SessionSnapshot = session.workspace;
}
