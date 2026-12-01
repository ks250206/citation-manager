//! #105 Application Shell contract: tab identity and duplicates, navigation, history,
//! closing/reopening, pinning, session restore and the narrow-window layout.
use cm_desktop::shell::{
    ExtensionRef, MAX_HISTORY, MAX_TABS, ObjectRef, OpenMode, PdfRef, RestoreNotice,
    SNAPSHOT_VERSION, SavedTab, Scope, SessionSnapshot, TabError, Workspace,
    layout::{
        INSPECTOR_DEFAULT, Inspector, MAIN_MIN, NAVIGATION_DEFAULT, Navigation, PanePrefs, RAIL,
        Region, WINDOW_MIN_WIDTH, layout,
    },
};
use cm_protocol::{
    annotations::AnnotationId,
    domain::{AttachmentId, CollectionId, PaperId},
};
use uuid::Uuid;

fn paper(n: u128) -> PaperId {
    PaperId(Uuid::from_u128(n))
}
fn collection(n: u128) -> CollectionId {
    CollectionId(Uuid::from_u128(1000 + n))
}
fn pdf(p: u128, a: u128) -> PdfRef {
    PdfRef {
        paper: paper(p),
        attachment: AttachmentId(Uuid::from_u128(2000 + a)),
    }
}
fn objects(w: &Workspace) -> Vec<ObjectRef> {
    w.tabs().iter().map(|t| t.object.clone()).collect()
}
const LIBRARY: ObjectRef = ObjectRef::List(Scope::Library);

#[test]
fn starts_with_the_library_list() {
    let w = Workspace::default();
    assert_eq!(objects(&w), [LIBRARY]);
    assert_eq!(w.history().entries(), [LIBRARY]);
}

#[test]
fn opening_an_open_object_focuses_its_tab() {
    let mut w = Workspace::default();
    let first = w.open(ObjectRef::Paper(paper(1)), OpenMode::Reuse).unwrap();
    w.open(ObjectRef::Pdf(pdf(2, 1)), OpenMode::Reuse).unwrap();
    // NewTab does not duplicate a paper: papers share one draft.
    let again = w
        .open(ObjectRef::Paper(paper(1)), OpenMode::NewTab)
        .unwrap();
    assert_eq!(again, first);
    assert_eq!(w.active().id, first);
    assert_eq!(w.tabs().len(), 3);
}

#[test]
fn explicit_duplicates_are_allowed_for_pdf_search_and_split() {
    let mut w = Workspace::default();
    let a = w.open(ObjectRef::Pdf(pdf(1, 1)), OpenMode::Reuse).unwrap();
    let b = w.open(ObjectRef::Pdf(pdf(1, 1)), OpenMode::NewTab).unwrap();
    assert_ne!(a, b);
    let split = ObjectRef::Split {
        left: pdf(1, 1),
        right: pdf(1, 1),
    };
    let s1 = w.open(split.clone(), OpenMode::Reuse).unwrap();
    assert_eq!(w.open(split.clone(), OpenMode::Reuse).unwrap(), s1);
    assert_ne!(w.open(split, OpenMode::NewTab).unwrap(), s1);
    assert!(!LIBRARY.duplicable() && !ObjectRef::Settings.duplicable());
    assert!(ObjectRef::Search(Scope::Library).duplicable());
}

#[test]
fn tree_navigation_replaces_the_active_browsing_tab_unless_pinned() {
    let mut w = Workspace::default();
    let list = w.active().id;
    let reading = ObjectRef::List(Scope::Collection(collection(1)));
    assert_eq!(w.open(reading.clone(), OpenMode::Navigate).unwrap(), list);
    assert_eq!(objects(&w), std::slice::from_ref(&reading));
    w.set_pinned(list, true).unwrap();
    let thesis = ObjectRef::List(Scope::Collection(collection(2)));
    let new = w.open(thesis.clone(), OpenMode::Navigate).unwrap();
    assert_ne!(new, list);
    assert_eq!(objects(&w), [reading, thesis]);
    // From a paper tab, navigation opens (or focuses) a list tab instead of replacing it.
    w.open(ObjectRef::Paper(paper(1)), OpenMode::Reuse).unwrap();
    assert_eq!(w.open(LIBRARY, OpenMode::Navigate).unwrap().0, 4);
    assert_eq!(w.tabs().len(), 4);
}

#[test]
fn search_scope_follows_the_active_list() {
    let c = Scope::Collection(collection(1));
    assert_eq!(ObjectRef::List(c).search_scope(), c);
    assert_eq!(ObjectRef::Search(c).search_scope(), c);
    assert_eq!(ObjectRef::Paper(paper(1)).search_scope(), Scope::Library);
    assert_eq!(ObjectRef::Pdf(pdf(1, 1)).paper(), Some(paper(1)));
}

#[test]
fn tabs_are_bounded() {
    let mut w = Workspace::default();
    for n in 1..MAX_TABS as u128 {
        w.open(ObjectRef::Paper(paper(n)), OpenMode::Reuse).unwrap();
    }
    assert_eq!(
        w.open(ObjectRef::Paper(paper(999)), OpenMode::Reuse),
        Err(TabError::Full)
    );
    // An open object is still reachable.
    assert!(w.open(ObjectRef::Paper(paper(3)), OpenMode::Reuse).is_ok());
}

#[test]
fn closing_activates_the_right_neighbour_and_reopen_restores_position() {
    let mut w = Workspace::default();
    let p1 = w.open(ObjectRef::Paper(paper(1)), OpenMode::Reuse).unwrap();
    let p2 = w.open(ObjectRef::Paper(paper(2)), OpenMode::Reuse).unwrap();
    w.activate(p1).unwrap();
    w.close(p1).unwrap();
    assert_eq!(w.active().id, p2);
    let back = w.reopen_closed().unwrap();
    assert_eq!(objects(&w)[1], ObjectRef::Paper(paper(1)));
    assert_eq!(w.active().id, back);
    // Closing everything leaves the Library list.
    for id in w.tabs().iter().map(|t| t.id).collect::<Vec<_>>() {
        w.close(id).unwrap();
    }
    assert_eq!(objects(&w), [LIBRARY]);
    assert_eq!(w.close(p1), Err(TabError::UnknownTab));
}

#[test]
fn reopening_an_object_that_is_open_again_focuses_it() {
    let mut w = Workspace::default();
    let p1 = w.open(ObjectRef::Paper(paper(1)), OpenMode::Reuse).unwrap();
    w.close(p1).unwrap();
    let again = w.open(ObjectRef::Paper(paper(1)), OpenMode::Reuse).unwrap();
    assert_eq!(w.reopen_closed(), Some(again));
    assert_eq!(w.tabs().len(), 2);
    // The same holds for kinds that allow an explicit duplicate (PDF, search, split,
    // extension): reopening never duplicates them either.
    let doc = w.open(ObjectRef::Pdf(pdf(1, 1)), OpenMode::Reuse).unwrap();
    w.close(doc).unwrap();
    let doc_again = w.open(ObjectRef::Pdf(pdf(1, 1)), OpenMode::Reuse).unwrap();
    let before = w.tabs().len();
    assert_eq!(w.reopen_closed(), Some(doc_again));
    assert_eq!(w.tabs().len(), before);
    assert_eq!(w.active().id, doc_again);
}

#[test]
fn pinned_tabs_stay_first() {
    let mut w = Workspace::default();
    let p1 = w.open(ObjectRef::Paper(paper(1)), OpenMode::Reuse).unwrap();
    let p2 = w.open(ObjectRef::Paper(paper(2)), OpenMode::Reuse).unwrap();
    w.set_pinned(p2, true).unwrap();
    assert_eq!(w.tabs()[0].id, p2);
    w.move_tab(p1, 0).unwrap();
    assert_eq!(
        w.tabs()[0].id,
        p2,
        "an unpinned tab cannot move before a pinned one"
    );
    // New tabs open after the pinned group even when a pinned tab is active.
    w.activate(p2).unwrap();
    w.open(ObjectRef::Paper(paper(3)), OpenMode::Reuse).unwrap();
    assert_eq!(w.tabs()[1].object, ObjectRef::Paper(paper(3)));
}

#[test]
fn back_and_forward_cross_tabs_and_reopen_closed_objects() {
    let mut w = Workspace::default();
    let c1 = ObjectRef::List(Scope::Collection(collection(1)));
    w.open(c1.clone(), OpenMode::Navigate).unwrap();
    let search = ObjectRef::Search(Scope::Collection(collection(1)));
    w.open(search.clone(), OpenMode::Reuse).unwrap();
    let p = w.open(ObjectRef::Pdf(pdf(1, 1)), OpenMode::Reuse).unwrap();
    w.close(p).unwrap();
    // Closing shows the left neighbour, which is a step like any other activation.
    assert_eq!(w.active().object, search);
    let pdf_ref = ObjectRef::Pdf(pdf(1, 1));
    assert_eq!(
        w.history().entries(),
        [
            LIBRARY,
            c1.clone(),
            search.clone(),
            pdf_ref.clone(),
            search.clone()
        ]
    );
    // Back to the closed PDF reopens it as a tab.
    w.back().unwrap();
    assert_eq!(w.active().object, pdf_ref);
    w.back().unwrap();
    assert_eq!(w.active().object, search);
    w.back().unwrap();
    assert_eq!(w.active().object, c1);
    // The first tab was navigated from Library to c1, so Library comes back in a new tab.
    w.back().unwrap();
    assert_eq!(w.active().object, LIBRARY);
    assert_eq!(w.tabs().len(), 4);
    assert_eq!(w.back(), None);
    let entries = w.history().entries().len();
    for _ in 0..4 {
        w.forward().unwrap();
    }
    assert_eq!(w.active().object, search);
    assert_eq!(w.forward(), None);
    assert_eq!(
        w.history().entries().len(),
        entries,
        "stepping records nothing"
    );
    // A new step drops the forward entries.
    w.back();
    w.open(ObjectRef::Settings, OpenMode::Reuse).unwrap();
    assert_eq!(w.history().entries().len(), entries);
    assert_eq!(w.history().entries().last(), Some(&ObjectRef::Settings));
    assert!(!w.history().can_go_forward());
}

#[test]
fn history_is_bounded_and_skips_repeats() {
    let mut w = Workspace::default();
    for n in 0..(MAX_HISTORY as u128 + 10) {
        w.open(ObjectRef::Paper(paper(n % 20)), OpenMode::Reuse)
            .unwrap();
        w.open(ObjectRef::Paper(paper(n % 20)), OpenMode::Reuse)
            .unwrap();
    }
    assert_eq!(w.history().entries().len(), MAX_HISTORY);
    let e = w.history().entries();
    assert!(e.windows(2).all(|p| p[0] != p[1]));
}

fn snapshot(tabs: Vec<(ObjectRef, bool)>, active: usize) -> SessionSnapshot {
    SessionSnapshot {
        version: SNAPSHOT_VERSION,
        tabs: tabs
            .into_iter()
            .map(|(object, pinned)| SavedTab {
                object,
                pinned,
                view: Default::default(),
            })
            .collect(),
        active,
        history: vec![],
        history_index: 0,
    }
}

#[test]
fn snapshot_round_trips_through_json() {
    let mut w = Workspace::default();
    w.open(ObjectRef::Pdf(pdf(1, 1)), OpenMode::Reuse).unwrap();
    w.open(
        ObjectRef::Note {
            paper: paper(1),
            annotation: AnnotationId(Uuid::from_u128(77)),
        },
        OpenMode::Reuse,
    )
    .unwrap();
    let id = w.tabs()[1].id;
    w.set_pinned(id, true).unwrap();
    let saved = w.snapshot();
    let json = serde_json::to_string(&saved).unwrap();
    assert!(
        !json.contains("title") && !json.contains('/'),
        "IDs only: {json}"
    );
    let back: SessionSnapshot = serde_json::from_str(&json).unwrap();
    let restored = Workspace::restore(&back, |_| true, &[]);
    assert!(restored.notices.is_empty());
    assert_eq!(objects(&restored.workspace), objects(&w));
    assert_eq!(restored.workspace.active().object, w.active().object);
    assert_eq!(
        restored.workspace.history().entries(),
        w.history().entries()
    );
}

#[test]
fn restore_falls_back_within_the_same_paper_only() {
    let gone_pdf = pdf(1, 1);
    let split = ObjectRef::Split {
        left: pdf(2, 2),
        right: pdf(3, 3),
    };
    let saved = snapshot(
        vec![
            (ObjectRef::Pdf(gone_pdf), false),
            (split.clone(), false),
            (ObjectRef::Search(Scope::Collection(collection(9))), false),
            (ObjectRef::Paper(paper(4)), false),
        ],
        2,
    );
    let exists = |o: &ObjectRef| match o {
        ObjectRef::Pdf(p) => *p == pdf(3, 3),
        ObjectRef::Paper(p) => *p == paper(1),
        ObjectRef::Search(Scope::Collection(_)) => false,
        _ => true,
    };
    let r = Workspace::restore(&saved, exists, &[]);
    assert_eq!(
        objects(&r.workspace),
        [ObjectRef::Paper(paper(1)), ObjectRef::Pdf(pdf(3, 3))]
    );
    assert_eq!(
        r.notices,
        [
            RestoreNotice::Replaced(ObjectRef::Pdf(gone_pdf), ObjectRef::Paper(paper(1))),
            RestoreNotice::Replaced(split, ObjectRef::Pdf(pdf(3, 3))),
            RestoreNotice::Dropped(ObjectRef::Search(Scope::Collection(collection(9)))),
            RestoreNotice::Dropped(ObjectRef::Paper(paper(4))),
        ]
    );
    // The saved active tab was dropped: the first tab becomes active, never another paper.
    assert_eq!(r.workspace.active().object, ObjectRef::Paper(paper(1)));
}

#[test]
fn restore_merges_duplicates_and_keeps_pinned_first() {
    let saved = snapshot(
        vec![
            (ObjectRef::Paper(paper(1)), false),
            (ObjectRef::Pdf(pdf(2, 2)), false),
            (ObjectRef::Paper(paper(1)), true),
            (ObjectRef::Pdf(pdf(2, 2)), false),
        ],
        3,
    );
    let r = Workspace::restore(&saved, |_| true, &[]);
    let w = &r.workspace;
    assert_eq!(
        objects(w),
        [
            ObjectRef::Paper(paper(1)),
            ObjectRef::Pdf(pdf(2, 2)),
            ObjectRef::Pdf(pdf(2, 2)),
        ]
    );
    assert!(w.tabs()[0].pinned);
    assert_eq!(w.active().id, w.tabs()[2].id);
}

#[test]
fn restore_without_usable_tabs_or_with_another_version_shows_the_library() {
    let saved = snapshot(vec![(ObjectRef::Paper(paper(1)), false)], 0);
    let r = Workspace::restore(&saved, |_| false, &[]);
    assert_eq!(objects(&r.workspace), [LIBRARY]);
    let mut other = saved.clone();
    other.version = 9;
    let r = Workspace::restore(&other, |_| true, &[]);
    assert_eq!(objects(&r.workspace), [LIBRARY]);
    assert_eq!(r.notices, [RestoreNotice::UnsupportedVersion(9)]);
    let r = Workspace::restore(&snapshot(vec![], 5), |_| true, &[]);
    assert_eq!(objects(&r.workspace), [LIBRARY]);
}

#[test]
fn restore_drops_unregistered_or_invalid_extensions() {
    let matrix = ExtensionRef::new("m7.literature_matrix", "matrix-1").unwrap();
    let graph = ExtensionRef::new("m7.citation_graph", "g1").unwrap();
    let forged = ExtensionRef {
        kind: "m7.citation_graph".into(),
        key: "../../etc".into(),
    };
    let saved = snapshot(
        vec![
            (ObjectRef::Extension(matrix.clone()), false),
            (ObjectRef::Extension(graph.clone()), false),
            (ObjectRef::Extension(forged), false),
        ],
        0,
    );
    let r = Workspace::restore(&saved, |_| true, &["m7.literature_matrix"]);
    assert_eq!(objects(&r.workspace), [ObjectRef::Extension(matrix)]);
    assert_eq!(r.notices.len(), 2);
    assert!(ExtensionRef::new("nodot", "k").is_none());
    assert!(ExtensionRef::new("m7.x", "").is_none());
    assert!(ExtensionRef::new("M7.X", "k").is_none());
}

#[test]
fn restore_prunes_history_of_deleted_objects() {
    let mut saved = snapshot(vec![(LIBRARY, false)], 0);
    saved.history = vec![
        LIBRARY,
        ObjectRef::Paper(paper(1)),
        LIBRARY,
        ObjectRef::Paper(paper(2)),
    ];
    saved.history_index = 3;
    let r = Workspace::restore(&saved, |o| *o != ObjectRef::Paper(paper(1)), &[]);
    // Library, (paper 1 gone, the two Library entries merge), paper 2, then the shown tab.
    assert_eq!(
        r.workspace.history().entries(),
        [LIBRARY, ObjectRef::Paper(paper(2)), LIBRARY]
    );
}

#[test]
fn restore_is_bounded() {
    let tabs = (0..(MAX_TABS as u128 + 5))
        .map(|n| (ObjectRef::Paper(paper(n)), false))
        .collect();
    let r = Workspace::restore(&snapshot(tabs, 0), |_| true, &[]);
    assert_eq!(r.workspace.tabs().len(), MAX_TABS);
    assert_eq!(r.notices.len(), 5);
}

#[test]
fn wide_windows_dock_both_panes_at_their_defaults() {
    let l = layout(1280., &PanePrefs::default());
    assert_eq!(l.navigation, Navigation::Docked(NAVIGATION_DEFAULT));
    assert_eq!(l.inspector, Inspector::Docked(INSPECTOR_DEFAULT));
    assert_eq!(l.main, 1280. - 220. - 320.);
}

#[test]
fn narrowing_turns_the_inspector_into_an_overlay_then_the_navigation_into_a_rail() {
    let prefs = PanePrefs::default();
    // 220 + 320 + 480: the last width with both docked.
    assert!(matches!(
        layout(1020., &prefs).inspector,
        Inspector::Docked(_)
    ));
    let l = layout(1019., &prefs);
    assert_eq!(l.navigation, Navigation::Docked(220.));
    assert_eq!(l.inspector, Inspector::Overlay(320.));
    assert_eq!(layout(700., &prefs).navigation, Navigation::Docked(220.));
    let l = layout(699., &prefs);
    assert_eq!(l.navigation, Navigation::Rail);
    assert_eq!(l.main, 699. - RAIL);
    // Below the window minimum the layout is the minimum's.
    assert_eq!(layout(100., &prefs), layout(WINDOW_MIN_WIDTH, &prefs));
    assert!(layout(WINDOW_MIN_WIDTH, &prefs).main >= MAIN_MIN);
}

#[test]
fn layout_respects_closed_panes_and_clamps_saved_widths() {
    let prefs = PanePrefs {
        navigation_open: false,
        navigation_width: 9999.,
        inspector_open: false,
        inspector_width: 1.,
    };
    let l = layout(1400., &prefs);
    assert_eq!(l.navigation, Navigation::Rail);
    assert_eq!(l.inspector, Inspector::Hidden);
    let open = PanePrefs {
        navigation_open: true,
        inspector_open: true,
        ..prefs
    };
    let l = layout(1400., &open);
    assert_eq!(l.navigation, Navigation::Docked(360.));
    assert_eq!(l.inspector, Inspector::Docked(300.));
}

#[test]
fn f6_cycles_visible_regions() {
    let all = |_| true;
    assert_eq!(Region::Header.cycle(false, all), Some(Region::Navigation));
    assert_eq!(Region::Inspector.cycle(false, all), Some(Region::Header));
    assert_eq!(Region::Header.cycle(true, all), Some(Region::Inspector));
    let no_inspector = |r| r != Region::Inspector;
    assert_eq!(
        Region::Main.cycle(false, no_inspector),
        Some(Region::Header)
    );
    assert_eq!(Region::Main.cycle(false, |r| r == Region::Main), None);
}
