//! #94 (M6-11) Universal Object Tabs and the PDF workspace: per-tab view state (PDF page,
//! zoom, rotation, page history) with duplicate / close / reopen / navigate / restore, the
//! page history apart from the app-wide one, Focus mode, the outline's current section,
//! rendering only the active PDF tab, and the saved sort and search of open lists.
use cm_desktop::search::unified::{SearchSpec, SearchViewState};
use cm_desktop::shell::{
    Kind, ObjectRef, OpenMode, PdfRef, RestoreNotice, Scope, TabView, Workspace,
    pdf::{
        FocusMode, MAX_PAGE_HISTORY, MAX_SAVED_PAGE, OutlineRow, PageHistory, PdfView, PdfZoom,
        SavedViewTracker, current_section, renders,
    },
    session::{SavedListView, UiSession, restore_text},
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
    w.set_view(a, TabView { pdf: Some(view) }).unwrap();
    let b = w.duplicate(a).unwrap();
    let mut other = w.tab(b).unwrap().view.pdf.clone().unwrap();
    other.history.record(9, 50);
    w.set_view(b, TabView { pdf: Some(other) }).unwrap();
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
fn each_different_pdf_view_schedules_one_save_and_scrolling_within_a_page_none() {
    // PR #121 review: page turns, scrolling to another page, zoom, rotation and page-history
    // steps must reach the saved session even when the tab is never left.
    let opened = PdfView {
        page: 4,
        ..Default::default()
    };
    let mut tracker = SavedViewTracker::new(opened.clone());
    // The view it was opened with (restored) is already saved.
    assert!(!tracker.changed(&opened));
    // Scrolled to page 6: one save; the frames that follow on the same page: none.
    let scrolled = PdfView {
        page: 5,
        ..opened.clone()
    };
    assert!(tracker.changed(&scrolled));
    assert!(!tracker.changed(&scrolled));
    assert!(!tracker.changed(&scrolled));
    let zoomed = PdfView {
        zoom: PdfZoom::Percent(150),
        ..scrolled.clone()
    };
    assert!(tracker.changed(&zoomed));
    let fit = PdfView {
        zoom: PdfZoom::FitPage,
        ..zoomed.clone()
    };
    assert!(tracker.changed(&fit));
    let rotated = PdfView {
        turns: 1,
        ..fit.clone()
    };
    assert!(tracker.changed(&rotated));
    let mut stepped = rotated.clone();
    stepped.history.record(5, 9);
    stepped.page = 9;
    assert!(tracker.changed(&stepped));
    assert!(!tracker.changed(&stepped));
}
