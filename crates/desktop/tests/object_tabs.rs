//! #94 (M6-11) Universal Object Tabs and the PDF workspace: per-tab view state (PDF page,
//! zoom, rotation, page history) with duplicate / close / reopen / navigate / restore, the
//! page history apart from the app-wide one, Focus mode, the outline's current section,
//! rendering only the active PDF tab, and the saved sort and search of open lists.
use cm_desktop::search::unified::{SearchSpec, SearchViewState};
use cm_desktop::shell::{
    Kind, ObjectRef, OpenMode, PdfRef, RestoreNotice, Scope, TabView, Workspace,
    pdf::{
        FocusMode, MAX_PAGE_HISTORY, MAX_SAVED_PAGE, OutlineRow, PageHistory, PdfView, PdfZoom,
        current_section, move_page, renders, turn_target,
    },
    session::{SavedListView, UiSession, restore_text},
    split::Side,
};
use cm_protocol::{
    domain::{AttachmentId, PaperId},
    library_query::{LibrarySort, SortDirection, SortField},
};
use uuid::Uuid;

fn paper(n: u128) -> PaperId {
    PaperId(Uuid::from_u128(n))
}
fn pdf(p: u128, a: u128) -> PdfRef {
    PdfRef {
        paper: paper(p),
        attachment: AttachmentId(Uuid::from_u128(2000 + a)),
    }
}
fn at_page(page: u32) -> TabView {
    TabView {
        pdf: Some(PdfView {
            page,
            ..Default::default()
        }),
        ..Default::default()
    }
}
fn page_of(w: &Workspace, index: usize) -> Option<u32> {
    w.tabs()[index].view.pdf.as_ref().map(|v| v.page)
}

#[test]
fn library_paper_pdf_search_and_note_share_one_strip_and_reuse_their_tab() {
    let mut w = Workspace::default();
    let a = ObjectRef::Pdf(pdf(1, 1));
    let note = ObjectRef::Note {
        paper: paper(1),
        annotation: cm_protocol::annotations::AnnotationId(Uuid::from_u128(9)),
    };
    for o in [
        ObjectRef::Paper(paper(1)),
        a.clone(),
        ObjectRef::Search(Scope::Library),
        note.clone(),
        ObjectRef::Pdf(pdf(2, 2)),
    ] {
        w.open(o, OpenMode::Reuse).unwrap();
    }
    let kinds: Vec<Kind> = w.tabs().iter().map(|t| t.object.kind()).collect();
    assert_eq!(
        kinds,
        [
            Kind::List,
            Kind::Paper,
            Kind::Pdf,
            Kind::Search,
            Kind::Note,
            Kind::Pdf
        ]
    );
    // Opening the same object again (from a hit, the Inspector, a link) reuses its tab.
    let id = w.find(&a).unwrap();
    assert_eq!(w.open(a.clone(), OpenMode::Reuse).unwrap(), id);
    assert_eq!(w.tabs().len(), 6);
}

#[test]
fn a_pdf_tab_keeps_its_page_while_another_tab_is_shown() {
    let mut w = Workspace::default();
    let first = w.open(ObjectRef::Pdf(pdf(1, 1)), OpenMode::Reuse).unwrap();
    w.set_view(first, at_page(7)).unwrap();
    let second = w.open(ObjectRef::Pdf(pdf(2, 2)), OpenMode::Reuse).unwrap();
    w.set_view(second, at_page(3)).unwrap();
    w.activate(first).unwrap();
    assert_eq!(w.tab(first).unwrap().view.pdf.as_ref().unwrap().page, 7);
    assert_eq!(w.tab(second).unwrap().view.pdf.as_ref().unwrap().page, 3);
    // View state never changes identity: the tab is still found by its object.
    assert_eq!(w.find(&ObjectRef::Pdf(pdf(1, 1))), Some(first));
}

#[test]
fn a_view_only_sticks_to_the_kind_it_belongs_to() {
    let mut w = Workspace::default();
    let library = w.active().id;
    w.set_view(library, at_page(4)).unwrap();
    assert_eq!(w.active().view, TabView::default());
    let paper_tab = w.open(ObjectRef::Paper(paper(1)), OpenMode::Reuse).unwrap();
    w.set_view(paper_tab, at_page(4)).unwrap();
    assert!(w.tab(paper_tab).unwrap().view.is_empty());
}

#[test]
fn duplicating_a_pdf_tab_copies_its_view_and_then_each_moves_alone() {
    let mut w = Workspace::default();
    let a = w.open(ObjectRef::Pdf(pdf(1, 1)), OpenMode::Reuse).unwrap();
    w.set_view(a, at_page(12)).unwrap();
    let b = w.duplicate(a).unwrap();
    assert_ne!(a, b);
    assert_eq!(w.active().id, b);
    // Right after the original, starting on the same page (to compare with another one).
    let ids: Vec<_> = w.tabs().iter().map(|t| t.id).collect();
    assert_eq!(ids.iter().position(|i| *i == b), Some(2));
    assert_eq!(page_of(&w, 2), Some(12));
    w.set_view(b, at_page(40)).unwrap();
    assert_eq!(page_of(&w, 1), Some(12));
    assert_eq!(page_of(&w, 2), Some(40));
    // Papers (one shared draft) are never duplicated: the call shows the existing tab.
    let p = w.open(ObjectRef::Paper(paper(5)), OpenMode::Reuse).unwrap();
    let n = w.tabs().len();
    assert_eq!(w.duplicate(p).unwrap(), p);
    assert_eq!(w.tabs().len(), n);
}

#[test]
fn closing_and_reopening_brings_the_page_back_and_navigating_away_drops_it() {
    let mut w = Workspace::default();
    let a = w.open(ObjectRef::Pdf(pdf(1, 1)), OpenMode::Reuse).unwrap();
    w.set_view(
        a,
        TabView {
            pdf: Some(PdfView {
                page: 9,
                zoom: PdfZoom::Percent(150),
                turns: 1,
                history: PageHistory::default(),
            }),
            ..Default::default()
        },
    )
    .unwrap();
    w.close(a).unwrap();
    let back = w.reopen_closed().unwrap();
    let view = w.tab(back).unwrap().view.pdf.clone().unwrap();
    assert_eq!(
        (view.page, view.zoom, view.turns),
        (9, PdfZoom::Percent(150), 1)
    );
    // A list tab navigated to another scope shows a new object: no state carried over.
    let list = w
        .open(ObjectRef::List(Scope::Trash), OpenMode::Reuse)
        .unwrap();
    w.set_view(list, TabView::default()).unwrap();
    w.open(ObjectRef::List(Scope::Library), OpenMode::Navigate)
        .unwrap();
    assert!(w.active().view.is_empty());
}

#[test]
fn the_session_saves_pdf_views_as_numbers_and_restores_them_without_rendering() {
    let mut w = Workspace::default();
    let mut history = PageHistory::default();
    history.record(0, 5);
    history.record(5, 30);
    let a = w.open(ObjectRef::Pdf(pdf(1, 1)), OpenMode::Reuse).unwrap();
    w.set_view(
        a,
        TabView {
            pdf: Some(PdfView {
                page: 30,
                zoom: PdfZoom::FitPage,
                turns: 0,
                history: history.clone(),
            }),
            ..Default::default()
        },
    )
    .unwrap();
    let b = w.open(ObjectRef::Pdf(pdf(2, 2)), OpenMode::Reuse).unwrap();
    w.set_view(b, at_page(2)).unwrap();
    w.set_pinned(a, true).unwrap();
    let text = serde_json::to_string(&w.snapshot()).unwrap();
    // IDs and numbers only (no titles, paths or text).
    assert!(text.contains("\"page\":30"), "{text}");
    assert!(!text.contains(".pdf"));
    let snapshot = serde_json::from_str(&text).unwrap();
    let restored = Workspace::restore(&snapshot, |_| true, &[]);
    assert!(restored.notices.is_empty());
    let r = restored.workspace;
    let first = &r.tabs()[0];
    assert!(first.pinned);
    let view = first.view.pdf.as_ref().unwrap();
    assert_eq!(
        (view.page, view.zoom, &view.history),
        (30, PdfZoom::FitPage, &history)
    );
    assert_eq!(page_of(&r, 2), Some(2));
    // Restoring renders nothing: only the active tab may draw, every other PDF tab keeps
    // its state until it is shown.
    let active = r.active().id;
    let drawing: Vec<_> = r
        .tabs()
        .iter()
        .filter(|t| t.object.kind() == Kind::Pdf && renders(t.id, active, false))
        .collect();
    assert!(drawing.len() <= 1);
    assert!(
        !renders(active, active, true),
        "a route over the tab hides it"
    );
}

#[test]
fn a_deleted_attachment_restores_as_its_paper_without_the_pdf_state() {
    let mut w = Workspace::default();
    let a = w.open(ObjectRef::Pdf(pdf(1, 1)), OpenMode::Reuse).unwrap();
    w.set_view(a, at_page(8)).unwrap();
    let snapshot = w.snapshot();
    let gone = ObjectRef::Pdf(pdf(1, 1));
    let restored = Workspace::restore(&snapshot, |o| *o != gone, &[]);
    assert_eq!(
        restored.notices,
        [RestoreNotice::Replaced(
            gone.clone(),
            ObjectRef::Paper(paper(1))
        )]
    );
    let tab = &restored.workspace.tabs()[1];
    assert_eq!(tab.object, ObjectRef::Paper(paper(1)));
    assert!(tab.view.is_empty());
    // While the window is open (`forget`), the same replacement drops the state too.
    let mut w = w.clone();
    w.forget(|o| *o != gone);
    assert!(w.tabs().iter().all(|t| t.view.is_empty()));
}

#[test]
fn old_sessions_load_and_out_of_range_views_are_clamped() {
    // A #106 session (no view on the tab) still reads.
    let old = r#"{"version":1,"tabs":[{"object":{"Pdf":{"paper":"00000000-0000-0000-0000-000000000001","attachment":"00000000-0000-0000-0000-0000000007d1"}},"pinned":false}],"active":0,"history":[],"history_index":0}"#;
    let snapshot = serde_json::from_str(old).unwrap();
    let r = Workspace::restore(&snapshot, |_| true, &[]).workspace;
    assert!(r.tabs()[0].view.is_empty());
    // A hand-edited one: page, zoom and rotation are kept within bounds.
    let edited = old.replace(
        "\"pinned\":false",
        "\"pinned\":false,\"view\":{\"pdf\":{\"page\":4000000000,\"zoom\":{\"Percent\":9000},\"turns\":7}}",
    );
    let snapshot = serde_json::from_str(&edited).unwrap();
    let r = Workspace::restore(&snapshot, |_| true, &[]).workspace;
    let v = r.tabs()[0].view.pdf.clone().unwrap();
    assert_eq!(
        (v.page, v.zoom, v.turns),
        (MAX_SAVED_PAGE, PdfZoom::Percent(400), 3)
    );
    // Unknown fields in a view are refused like the rest of the file (`deny_unknown_fields`),
    // so a newer file falls back to the default window instead of half-loading.
    let unknown = old.replace(
        "\"pinned\":false",
        "\"pinned\":false,\"view\":{\"split\":1}",
    );
    assert!(serde_json::from_str::<cm_desktop::shell::SessionSnapshot>(&unknown).is_err());
    // The default view is not written at all (files without PDF state stay pre-#94 shaped).
    let mut w = Workspace::default();
    let a = w.open(ObjectRef::Pdf(pdf(1, 1)), OpenMode::Reuse).unwrap();
    w.set_view(a, at_page(0)).unwrap();
    assert!(
        !serde_json::to_string(&w.snapshot())
            .unwrap()
            .contains("view")
    );
}

#[test]
fn the_page_history_steps_back_and_forward_and_a_new_jump_drops_forward() {
    let mut h = PageHistory::default();
    assert!(!h.record(3, 3), "the page shown is not a step");
    assert!(h.record(0, 10)); // outline → p. 11
    assert!(h.record(10, 42)); // search hit → p. 43
    assert_eq!(h.back(42), Some(10));
    assert_eq!(h.back(10), Some(0));
    assert_eq!(h.back(0), None);
    assert_eq!(h.forward(0), Some(10));
    assert!(h.can_go_forward());
    // Scrolling to p. 15 and jumping to a note drops the forward side.
    assert!(h.record(15, 20));
    assert!(!h.can_go_forward());
    assert_eq!(h.back_pages().collect::<Vec<_>>(), [15, 0]);
    // Bounded: the oldest steps go first.
    let mut h = PageHistory::default();
    for p in 0..(MAX_PAGE_HISTORY as u32 + 10) {
        h.record(p, p + 1);
    }
    assert_eq!(h.back_pages().count(), MAX_PAGE_HISTORY);
    assert_eq!(h.back_pages().last(), Some(10));
}

#[test]
fn the_page_history_is_per_tab_and_separate_from_the_app_history() {
    let mut w = Workspace::default();
    let a = w.open(ObjectRef::Pdf(pdf(1, 1)), OpenMode::Reuse).unwrap();
    let mut view = PdfView::default();
    view.history.record(0, 9);
    view.page = 9;
    w.set_view(
        a,
        TabView {
            pdf: Some(view),
            ..Default::default()
        },
    )
    .unwrap();
    let b = w.duplicate(a).unwrap();
    let mut other = w.tab(b).unwrap().view.pdf.clone().unwrap();
    other.history.record(9, 50);
    w.set_view(
        b,
        TabView {
            pdf: Some(other),
            ..Default::default()
        },
    )
    .unwrap();
    // The original's history did not get the duplicate's step.
    let original = w.tab(a).unwrap().view.pdf.clone().unwrap();
    assert_eq!(original.history.back_pages().collect::<Vec<_>>(), [0]);
    // Page jumps never enter the app-wide history: it has the objects only.
    assert!(
        w.history()
            .entries()
            .iter()
            .all(|o| matches!(o, ObjectRef::List(_) | ObjectRef::Pdf(_)))
    );
    assert_eq!(
        w.history()
            .entries()
            .iter()
            .filter(|o| **o == ObjectRef::Pdf(pdf(1, 1)))
            .count(),
        1
    );
}

#[test]
fn zoom_is_saved_in_whole_percent_within_the_viewer_range() {
    assert_eq!(PdfZoom::from_scale(1.25), PdfZoom::Percent(125));
    assert_eq!(PdfZoom::from_scale(0.1), PdfZoom::Percent(25));
    assert_eq!(PdfZoom::from_scale(9.0), PdfZoom::Percent(400));
    assert_eq!(PdfZoom::from_scale(f32::NAN), PdfZoom::Percent(100));
    assert_eq!(PdfZoom::Percent(150).scale(), Some(1.5));
    assert_eq!(PdfZoom::FitWidth.scale(), None);
}

#[test]
fn focus_mode_belongs_to_one_pdf_tab_and_ends_when_another_is_shown() {
    let mut w = Workspace::default();
    let a = w.open(ObjectRef::Pdf(pdf(1, 1)), OpenMode::Reuse).unwrap();
    let mut focus = FocusMode::default();
    assert!(focus.toggle(a));
    assert!(focus.hides_panes(a));
    let library = w.tabs()[0].id;
    assert!(!focus.hides_panes(library));
    focus.follow(a);
    assert!(focus.hides_panes(a));
    focus.follow(library);
    assert!(!focus.hides_panes(a), "leaving the tab ends Focus mode");
    assert!(focus.toggle(a));
    assert!(!focus.toggle(a), "the same key turns it off");
    assert!(!focus.exit());
    // It is not part of what is saved: the snapshot is the same with it on or off.
    let before = w.snapshot();
    focus.toggle(a);
    assert_eq!(w.snapshot(), before);
}

#[test]
fn the_outline_marks_the_section_being_read() {
    let row = |title: &str, depth: u8, page: Option<u32>| OutlineRow {
        title: title.into(),
        depth,
        page,
    };
    let rows = [
        row("1 Introduction", 0, Some(0)),
        row("2 Methods", 0, Some(2)),
        row("2.1 Synthesis", 1, Some(2)),
        row("Remote", 1, None),
        row("2.2 Impedance", 1, Some(4)),
        row("3 Results", 0, Some(7)),
    ];
    assert_eq!(current_section(&rows, 0), Some(0));
    assert_eq!(current_section(&rows, 1), Some(0));
    // Two entries on one page: the later (deeper) one is the section being read.
    assert_eq!(current_section(&rows, 2), Some(2));
    assert_eq!(current_section(&rows, 5), Some(4));
    assert_eq!(current_section(&rows, 99), Some(5));
    assert_eq!(current_section(&rows[1..], 0), None);
    assert_eq!(current_section(&[], 3), None);
}

#[test]
fn open_lists_and_searches_save_their_sort_and_query_and_restore_them() {
    let mut w = Workspace::default();
    let search = ObjectRef::Search(Scope::Library);
    w.open(search.clone(), OpenMode::Reuse).unwrap();
    let by_year = LibrarySort {
        field: SortField::Year,
        direction: SortDirection::Desc,
    };
    let state = SearchViewState {
        spec: SearchSpec::text("interphase"),
        scroll: 120.0,
        ..Default::default()
    };
    let session = UiSession {
        workspace: w.snapshot(),
        views: vec![
            SavedListView {
                object: ObjectRef::List(Scope::Library),
                sort: Some(by_year),
                search: None,
                confirmed: false,
            },
            SavedListView {
                object: search.clone(),
                sort: None,
                search: Some(state.clone()),
                confirmed: true,
            },
            // A list that is no longer open is not restored.
            SavedListView {
                object: ObjectRef::List(Scope::Trash),
                sort: Some(by_year),
                search: None,
                confirmed: false,
            },
        ],
        ..Default::default()
    };
    let text = session.to_text();
    let restored = restore_text(Some(&text), |_| true, &[]);
    assert_eq!(restored.views.len(), 2);
    assert_eq!(restored.views[0].sort, Some(by_year));
    assert_eq!(restored.views[1].search.as_ref(), Some(&state));
    assert!(restored.views[1].confirmed);
    // A pre-#94 file has no `views`: lists start with the default sort, searches empty.
    let old = text.replace(
        &format!(
            ",\"views\":{}",
            serde_json::to_string(&session.views).unwrap()
        ),
        "",
    );
    assert!(!old.contains("views"));
    assert!(restore_text(Some(&old), |_| true, &[]).views.is_empty());
    // A search state on a list is dropped on read (only Search tabs have one).
    let mut odd = session.clone();
    odd.views[0].search = Some(state);
    let parsed = UiSession::parse(&odd.to_text()).unwrap();
    assert!(parsed.views[0].search.is_none());
    // Nothing is written while no list has its own sort or query.
    assert!(!UiSession::default().to_text().contains("views"));
}

#[test]
fn the_fingerprint_finds_a_change_to_every_persisted_value_once() {
    // PR #121 review: a change to any value the session file holds must schedule a save, also
    // when its handler does not report it (typing a search, a chip, the result cursor, a PDF
    // page or zoom, ...). The host compares the text it would write with the last one.
    use cm_desktop::shell::session::{
        Favorites, SavedPanes, SavedScroll, SavedSelection, SessionFingerprint,
    };
    let mut session = UiSession::default();
    let mut fp = SessionFingerprint::default();
    // Nothing recorded yet (still restoring): never a change.
    assert!(!fp.changed(&session.to_text()));
    fp.record(&session.to_text());
    assert!(!fp.changed(&session.to_text()));
    let mut w = Workspace::default();
    let pdf_tab = w.open(ObjectRef::Pdf(pdf(1, 1)), OpenMode::Reuse).unwrap();
    let search = ObjectRef::Search(Scope::Library);
    type Change = Box<dyn Fn(&mut UiSession)>;
    let mut steps: Vec<(&str, Change)> = vec![];
    let snapshot = w.snapshot();
    steps.push((
        "tabs and history",
        Box::new(move |s| s.workspace = snapshot.clone()),
    ));
    let mut paged = w.clone();
    paged.set_view(pdf_tab, at_page(6)).unwrap();
    let paged = paged.snapshot();
    steps.push(("PDF page", Box::new(move |s| s.workspace = paged.clone())));
    let mut zoomed = w.clone();
    zoomed
        .set_view(
            pdf_tab,
            TabView {
                pdf: Some(PdfView {
                    page: 6,
                    zoom: PdfZoom::Percent(125),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .unwrap();
    let zoomed = zoomed.snapshot();
    steps.push(("PDF zoom", Box::new(move |s| s.workspace = zoomed.clone())));
    steps.push((
        "Recents",
        Box::new(|s| {
            s.recents.record(&ObjectRef::Paper(paper(2)));
        }),
    ));
    steps.push((
        "Favorites",
        Box::new(|s| {
            let mut f = Favorites::default();
            f.add(&ObjectRef::Paper(paper(3))).unwrap();
            s.favorites = f;
        }),
    ));
    steps.push((
        "tree",
        Box::new(|s| s.collapsed = vec![cm_protocol::domain::CollectionId(Uuid::from_u128(9))]),
    ));
    steps.push((
        "selection",
        Box::new(|s| {
            s.selections = vec![SavedSelection {
                object: ObjectRef::List(Scope::Library),
                papers: vec![paper(4)],
            }]
        }),
    ));
    steps.push((
        "list scroll",
        Box::new(|s| {
            s.scroll = vec![SavedScroll {
                object: ObjectRef::List(Scope::Library),
                row: 40,
            }]
        }),
    ));
    steps.push((
        "panes",
        Box::new(|s| {
            s.panes = SavedPanes {
                navigation_open: false,
                inspector_open: true,
            }
        }),
    ));
    steps.push((
        "search history",
        Box::new(|s| s.search_history.record(&SearchSpec::text("interphase"))),
    ));
    steps.push((
        "Inspector sections",
        Box::new(|s| {
            s.inspector.toggle(cm_desktop::inspector::Section::Metadata);
        }),
    ));
    let by_year = LibrarySort {
        field: SortField::Year,
        direction: SortDirection::Asc,
    };
    let s2 = search.clone();
    steps.push((
        "list sort",
        Box::new(move |s| {
            s.views = vec![SavedListView {
                object: s2.clone(),
                sort: Some(by_year),
                search: None,
                confirmed: false,
            }]
        }),
    ));
    for (text, cursor) in [("i", None), ("im", None), ("imp", Some(1u128))] {
        let s3 = search.clone();
        steps.push((
            "search typed / cursor",
            Box::new(move |s| {
                s.views = vec![SavedListView {
                    object: s3.clone(),
                    sort: Some(by_year),
                    search: Some(SearchViewState {
                        spec: SearchSpec::text(text),
                        cursor: cursor
                            .map(|n| cm_desktop::search::unified::RowKey::Paper(paper(n))),
                        ..Default::default()
                    }),
                    confirmed: false,
                }]
            }),
        ));
    }
    for (name, change) in &steps {
        change(&mut session);
        assert!(fp.changed(&session.to_text()), "{name} was not seen");
        // Once seen (a save is scheduled), the same state is not a new change.
        assert!(!fp.changed(&session.to_text()), "{name} seen twice");
    }
}

#[test]
fn a_list_sort_equal_to_the_default_is_still_written() {
    // PR #121 review: "equal to the global default" is not "unset", or a later change of the
    // default would change this list after a restart.
    let session = UiSession {
        views: vec![SavedListView {
            object: ObjectRef::List(Scope::Trash),
            sort: Some(LibrarySort::default()),
            search: None,
            confirmed: false,
        }],
        ..Default::default()
    };
    let parsed = UiSession::parse(&session.to_text()).unwrap();
    assert_eq!(parsed.views[0].sort, Some(LibrarySort::default()));
}

#[test]
fn a_pending_open_pdf_is_finished_only_where_it_was_asked() {
    // PR #121 review: "Open PDF" while the attachments load, then another tab, Settings or a
    // route: the late reply must not pull the user back.
    use cm_desktop::shell::pdf::PendingOpen;
    let mut w = Workspace::default();
    let paper_tab = w.open(ObjectRef::Paper(paper(1)), OpenMode::Reuse).unwrap();
    let pending = PendingOpen::new(paper(1), paper_tab, ObjectRef::Paper(paper(1)));
    assert!(pending.still_wanted(paper_tab, &ObjectRef::Paper(paper(1)), false));
    // A route (Import review, Add PDFs) over the tab.
    assert!(!pending.still_wanted(paper_tab, &ObjectRef::Paper(paper(1)), true));
    // Settings (or any other tab) became active.
    let settings = w.open(ObjectRef::Settings, OpenMode::Reuse).unwrap();
    assert!(!pending.still_wanted(settings, &ObjectRef::Settings, false));
    // The same list tab navigated to another collection.
    let list = w.tabs()[0].id;
    let asked_in_list = PendingOpen::new(paper(1), list, ObjectRef::List(Scope::Library));
    assert!(!asked_in_list.still_wanted(list, &ObjectRef::List(Scope::Trash), false));
}

#[test]
fn a_list_hidden_by_a_route_or_still_restoring_is_saved_as_kept_not_empty() {
    // PR #121 review: an Import / Add PDFs / report route over the active Search tab made the
    // snapshot read the hidden (empty) live list and save the search without its query.
    use cm_desktop::list_layout::saved_top;
    use cm_desktop::shell::session::{ListStateSource, list_state_source};
    assert_eq!(list_state_source(true, true), ListStateSource::Live);
    assert_eq!(
        list_state_source(true, false),
        ListStateSource::Kept,
        "the active tab under a route is read from the view kept when the route came up"
    );
    assert_eq!(list_state_source(false, true), ListStateSource::Kept);
    assert_eq!(list_state_source(false, false), ListStateSource::Kept);
    // While a restored scroll position is still loading, the saved one is kept, not the top
    // the half-loaded list shows.
    assert_eq!(saved_top(Some(420), 0), 420);
    assert_eq!(saved_top(None, 37), 37);
    // The kept search state is what the session writes and restores.
    let search = ObjectRef::Search(Scope::Library);
    let mut w = Workspace::default();
    w.open(search.clone(), OpenMode::Reuse).unwrap();
    let kept = SearchViewState {
        spec: SearchSpec::text("interphase"),
        ..Default::default()
    };
    let session = UiSession {
        workspace: w.snapshot(),
        views: vec![SavedListView {
            object: search,
            sort: None,
            search: Some(kept.clone()),
            confirmed: true,
        }],
        ..Default::default()
    };
    let restored = restore_text(Some(&session.to_text()), |_| true, &[]);
    assert_eq!(restored.views[0].search.as_ref(), Some(&kept));
}

#[test]
fn a_pdf_tab_names_its_own_paper_and_writes_only_once_that_paper_is_loaded() {
    // PR #121 review: while the PDF tab's paper loads (or another paper's edits hold the form)
    // the form still has the previous paper. A copied link names the tab's paper with the
    // tab's attachment; annotation writes and their undo wait for the tab's paper.
    use cm_desktop::shell::pdf::{PdfAction, pdf_action_paper};
    let (tab, other) = (paper(1), paper(2));
    assert_eq!(
        pdf_action_paper(PdfAction::Names, tab, Some(other)),
        Some(tab)
    );
    assert_eq!(pdf_action_paper(PdfAction::Names, tab, None), Some(tab));
    assert_eq!(pdf_action_paper(PdfAction::Writes, tab, Some(other)), None);
    assert_eq!(pdf_action_paper(PdfAction::Writes, tab, None), None);
    assert_eq!(
        pdf_action_paper(PdfAction::Writes, tab, Some(tab)),
        Some(tab)
    );
}

#[test]
fn a_pending_jump_belongs_to_the_tab_that_asked_even_on_a_duplicate() {
    // PR #121 review: tab A asks for p. 30 (a link, an annotation, a hit); the user switches
    // to B, a duplicate on the same PDF, before A's pages load. B keeps its own page; the jump
    // goes into A's saved view, as a step of A's page history.
    use cm_desktop::shell::pdf::PendingJump;
    let mut w = Workspace::default();
    let a = w.open(ObjectRef::Pdf(pdf(1, 1)), OpenMode::Reuse).unwrap();
    w.set_view(a, at_page(3)).unwrap();
    let b = w.duplicate(a).unwrap();
    w.set_view(b, at_page(12)).unwrap();
    let jump = PendingJump {
        tab: a,
        side: Side::Left,
        attachment: pdf(1, 1).attachment,
        page: 29,
    };
    assert!(jump.applies_to(a, Side::Left, pdf(1, 1).attachment));
    assert!(
        !jump.applies_to(b, Side::Left, pdf(1, 1).attachment),
        "never the duplicate"
    );
    assert!(!jump.applies_to(a, Side::Left, pdf(1, 2).attachment));
    // Parked into A's view when A is not shown.
    let mut view = w.tab(a).unwrap().view.pdf.clone().unwrap();
    view.jump(jump.page);
    w.set_view(
        a,
        TabView {
            pdf: Some(view),
            ..Default::default()
        },
    )
    .unwrap();
    let a_view = w.tab(a).unwrap().view.pdf.clone().unwrap();
    assert_eq!(a_view.page, 29);
    assert_eq!(a_view.history.back_pages().collect::<Vec<_>>(), [3]);
    let b_view = w.tab(b).unwrap().view.pdf.clone().unwrap();
    assert_eq!(b_view.page, 12);
    assert!(b_view.history.is_empty());
}

#[test]
fn a_page_history_step_keeps_the_deferred_page_when_that_side_is_empty() {
    // PR #121 review: Back before the first render, with nothing behind, used to consume the
    // tab's saved page, and the tab then opened at page 1.
    let mut h = PageHistory::default();
    let mut deferred = Some(17);
    assert_eq!(h.step_from(false, &mut deferred, 0), None);
    assert_eq!(h.step_from(true, &mut deferred, 0), None);
    assert_eq!(deferred, Some(17), "kept for when the pages are laid out");
    // With a page behind, the deferred page is where Back leaves from.
    h.record(3, 17);
    assert_eq!(h.step_from(false, &mut deferred, 0), Some(3));
    assert_eq!(deferred, None);
    assert_eq!(h.forward_pages().collect::<Vec<_>>(), [17]);
}

#[test]
fn a_page_turn_before_the_pages_are_laid_out_moves_the_deferred_page() {
    // PR #121 review: Previous Page clicked before the first render scrolled a pane with no
    // pages and left the saved page in place, so the turn was lost; keys and vim J / K also
    // turned from page 0 (the pane's page before layout) instead of the saved page.
    let mut deferred = Some(5);
    // No page count yet: the turn starts from the deferred page and replaces it.
    let shown = deferred.unwrap_or(0);
    assert_eq!(
        move_page(&mut deferred, None, turn_target(shown, false)),
        None
    );
    assert_eq!(deferred, Some(4));
    assert_eq!(move_page(&mut deferred, None, turn_target(4, true)), None);
    assert_eq!(deferred, Some(5), "page count unknown: kept until it is");
    assert_eq!(turn_target(0, false), 0);
    assert_eq!(turn_target(MAX_SAVED_PAGE, true), MAX_SAVED_PAGE);
    // Page count known while the deferred page still waits for the first page's geometry:
    // replaced and clamped to the document, nothing scrolled now.
    assert_eq!(move_page(&mut deferred, Some(3), 9), None);
    assert_eq!(deferred, Some(2));
    // Count known with nothing deferred: the move happens now, clamped, and nothing is deferred.
    let mut deferred = None;
    assert_eq!(move_page(&mut deferred, Some(6), 9), Some(5));
    assert_eq!(move_page(&mut deferred, Some(6), 2), Some(2));
    assert_eq!(deferred, None);
    // Before the count is known no page is kept beyond the saved-page bound.
    assert_eq!(move_page(&mut deferred, None, u32::MAX), None);
    assert_eq!(deferred, Some(MAX_SAVED_PAGE));
}
