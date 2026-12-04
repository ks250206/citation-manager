//! #95 (M6-12) Split View: two PDF panes in one tab. The saved per-side view, focus and scroll
//! sync with the tab contract of M6-11 (open, duplicate, close / reopen, restore, a side that is
//! gone), which pane a PDF opened from elsewhere goes to, the partner a new split pairs with, the
//! M6-19 hook that puts a PDF into one side, page-for-page scroll sync, jumps bound to a pane,
//! the shared render cache, and the availability of the Split View commands.
use cm_desktop::annotations::{PaperHistory, PaperNotes};
use cm_desktop::commands::{
    ActionContext, Availability, CommandContext, CommandRegistry, DisabledReason, Invocation,
    OpenPdf, Target, invoke, pdf_ids as pdf_cmd, verify,
};
use cm_desktop::pdf_viewer::{
    PAGE_GAP, RenderCache, RenderKey, page_offsets, page_position, position_offset,
};
use cm_desktop::shell::{
    Kind, MAX_TABS, ObjectRef, OpenMode, PdfRef, RestoreNotice, Scope, TabError, TabView,
    Workspace,
    pdf::{PdfView, PdfZoom, PendingJump, rendering_panes},
    session::{SessionFingerprint, UiSession, restore_text},
    split::{
        SYNC_EPSILON, ScrollSync, Side, SplitView, pane_pdf, partner, split_shows, sync_target,
    },
};
use cm_protocol::annotations::{Anchor, Annotation, AnnotationId, AnnotationKind, Source};
use cm_protocol::domain::{AttachmentId, PaperId};
use std::collections::HashMap;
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
fn at(page: u32) -> PdfView {
    PdfView {
        page,
        ..Default::default()
    }
}
fn split_of(left: PdfView, right: PdfView) -> SplitView {
    SplitView {
        left,
        right,
        ..Default::default()
    }
}
fn split_view(w: &Workspace, index: usize) -> SplitView {
    w.tabs()[index].split_view().expect("a split tab")
}

#[test]
fn opening_a_split_starts_each_side_where_its_tab_was_and_reuses_the_pair() {
    let mut w = Workspace::default();
    let (a, b) = (pdf(1, 1), pdf(2, 2));
    let id = w
        .open_split(a, b, split_of(at(4), at(11)))
        .expect("room for a tab");
    assert_eq!(w.active().id, id);
    assert_eq!(w.active().object, ObjectRef::Split { left: a, right: b });
    assert_eq!(w.active().object.kind(), Kind::Split);
    let view = split_view(&w, 1);
    assert_eq!((view.left.page, view.right.page), (4, 11));
    assert_eq!(
        view.focus,
        Side::Left,
        "the left side starts with the keyboard"
    );
    assert!(!view.sync, "scroll sync starts off");
    // The same pair again is the same tab, with the view it has now (not the new start).
    w.update_split(id, |s| s.right.page = 2).unwrap();
    w.open(ObjectRef::List(Scope::Library), OpenMode::Reuse)
        .unwrap();
    let again = w.open_split(a, b, split_of(at(0), at(0))).unwrap();
    assert_eq!(again, id);
    assert_eq!(split_view(&w, 1).right.page, 2);
    assert_eq!(w.tabs().len(), 2);
    // The other order is another split (left / right are part of the identity).
    let swapped = w.open_split(b, a, SplitView::default()).unwrap();
    assert_ne!(swapped, id);
    // Two places of one paper: both sides the same attachment.
    let same = w.open_split(a, a, split_of(at(1), at(9))).unwrap();
    let t = w.tab(same).unwrap();
    assert_eq!(pane_pdf(&t.object, Side::Left), Some(a));
    assert_eq!(pane_pdf(&t.object, Side::Right), Some(a));
    // A full strip is refused, never a silent close.
    let mut full = Workspace::default();
    for i in 0..(MAX_TABS as u128 - 1) {
        full.open(ObjectRef::Pdf(pdf(10 + i, 10 + i)), OpenMode::Reuse)
            .unwrap();
    }
    assert_eq!(
        full.open_split(a, b, SplitView::default()),
        Err(TabError::Full)
    );
}

#[test]
fn the_focused_side_decides_the_pdf_the_form_and_the_commands_act_on() {
    let mut w = Workspace::default();
    let (a, b) = (pdf(1, 1), pdf(2, 2));
    let id = w.open_split(a, b, SplitView::default()).unwrap();
    let tab = w.tab(id).unwrap();
    assert_eq!(tab.focused_pane(), Some((Side::Left, a)));
    assert_eq!(tab.panes(), vec![(Side::Left, a), (Side::Right, b)]);
    assert_eq!(tab.focus_object(), ObjectRef::Pdf(a));
    assert_eq!(
        cm_desktop::shell::loads::form_paper(&tab.focus_object()),
        Some(a.paper)
    );
    w.update_split(id, |s| s.focus = Side::Right).unwrap();
    let tab = w.tab(id).unwrap();
    assert_eq!(tab.focused_pane(), Some((Side::Right, b)));
    assert_eq!(tab.panes(), vec![(Side::Right, b), (Side::Left, a)]);
    assert_eq!(
        cm_desktop::shell::loads::form_paper(&tab.focus_object()),
        Some(b.paper),
        "annotation writes and undo go to the focused side's paper only"
    );
    // A PDF tab is one pane, the left; other kinds have none.
    let p = w.open(ObjectRef::Pdf(a), OpenMode::Reuse).unwrap();
    assert_eq!(w.tab(p).unwrap().panes(), vec![(Side::Left, a)]);
    assert_eq!(w.tab(p).unwrap().focus_object(), ObjectRef::Pdf(a));
    let l = w
        .open(ObjectRef::List(Scope::Library), OpenMode::Reuse)
        .unwrap();
    assert!(w.tab(l).unwrap().panes().is_empty());
    assert_eq!(
        w.update_split(l, |s| s.sync = true),
        Err(TabError::NotSplit)
    );
}

#[test]
fn only_the_shown_tab_renders_both_panes_of_a_split_share_that() {
    let mut w = Workspace::default();
    let (a, b) = (pdf(1, 1), pdf(2, 2));
    let id = w.open_split(a, b, SplitView::default()).unwrap();
    assert_eq!(
        rendering_panes(w.active(), false),
        vec![(Side::Left, a), (Side::Right, b)]
    );
    assert!(
        rendering_panes(w.active(), true).is_empty(),
        "a route covers it"
    );
    w.open(ObjectRef::List(Scope::Library), OpenMode::Reuse)
        .unwrap();
    assert!(rendering_panes(w.active(), false).is_empty());
    assert!(
        w.tab(id).unwrap().split_view().is_some(),
        "an inactive split keeps its view"
    );
}

#[test]
fn a_pdf_opened_from_elsewhere_goes_to_the_pane_that_shows_it_never_another_paper() {
    let (a, b) = (pdf(1, 1), pdf(2, 2));
    let mut view = SplitView::default();
    assert_eq!(view.side_showing(a, b, b), Some(Side::Right));
    assert_eq!(view.side_showing(a, b, a), Some(Side::Left));
    // Both sides on one PDF: the focused side takes it.
    assert_eq!(view.side_showing(a, a, a), Some(Side::Left));
    view.focus = Side::Right;
    assert_eq!(view.side_showing(a, a, a), Some(Side::Right));
    // Another PDF, or the same attachment ID under another paper, is no pane's.
    assert_eq!(view.side_showing(a, b, pdf(3, 3)), None);
    let wrong_paper = PdfRef {
        paper: paper(9),
        attachment: a.attachment,
    };
    assert_eq!(view.side_showing(a, b, wrong_paper), None);
}

#[test]
fn split_view_pairs_with_the_pdf_tab_used_before_it() {
    let mut w = Workspace::default();
    let (a, b, c) = (pdf(1, 1), pdf(2, 2), pdf(3, 3));
    // Only one PDF tab: nothing to pair with (the split shows it twice).
    let ta = w.open(ObjectRef::Pdf(a), OpenMode::Reuse).unwrap();
    assert_eq!(partner(&w, ta), None);
    let tb = w.open(ObjectRef::Pdf(b), OpenMode::Reuse).unwrap();
    let tc = w.open(ObjectRef::Pdf(c), OpenMode::Reuse).unwrap();
    w.activate(tb).unwrap();
    w.activate(ta).unwrap();
    // From A: B was shown last.
    assert_eq!(partner(&w, ta), Some((tb, b)));
    w.activate(tc).unwrap();
    w.activate(ta).unwrap();
    assert_eq!(partner(&w, ta), Some((tc, c)));
    // A closed tab is not a partner even if it is in the history.
    w.close(tc).unwrap();
    w.activate(ta).unwrap();
    assert_eq!(partner(&w, ta), Some((tb, b)));
    // A duplicate of the same PDF is not a partner; restored tabs (no history) pair with
    // the nearest PDF tab.
    let mut fresh = Workspace::default();
    let x = fresh.open(ObjectRef::Pdf(a), OpenMode::Reuse).unwrap();
    fresh.duplicate(x).unwrap();
    assert_eq!(partner(&fresh, x), None);
    let restored = Workspace::restore(
        &UiSession {
            workspace: {
                let mut s = Workspace::default();
                s.open(ObjectRef::Pdf(a), OpenMode::Reuse).unwrap();
                s.open(ObjectRef::Pdf(b), OpenMode::Reuse).unwrap();
                let mut snap = s.snapshot();
                snap.history.clear();
                snap.history_index = 0;
                snap.active = 1;
                snap
            },
            ..Default::default()
        }
        .workspace,
        |_| true,
        &[],
    )
    .workspace;
    let active = restored.active().id;
    assert_eq!(restored.active().object, ObjectRef::Pdf(a));
    assert_eq!(partner(&restored, active).map(|(_, p)| p), Some(b));
    // Not from a split or a list.
    let s = w.open_split(a, b, SplitView::default()).unwrap();
    assert_eq!(partner(&w, s), None);
}

#[test]
fn the_m6_19_hook_puts_a_pdf_into_one_side_and_keeps_the_other() {
    let mut w = Workspace::default();
    let (a, b, c) = (pdf(1, 1), pdf(2, 2), pdf(3, 3));
    let id = w.open_split(a, b, split_of(at(3), at(8))).unwrap();
    w.update_split(id, |s| s.sync = true).unwrap();
    w.set_split_side(id, Side::Right, c, at(5)).unwrap();
    let tab = w.tab(id).unwrap();
    assert_eq!(tab.object, ObjectRef::Split { left: a, right: c });
    let view = split_view(&w, 1);
    assert_eq!((view.left.page, view.right.page), (3, 5));
    assert_eq!(
        view.focus,
        Side::Right,
        "the side that got the PDF is focused"
    );
    assert!(view.sync, "the split's own setting is kept");
    assert_eq!(
        w.history().current(),
        Some(&ObjectRef::Split { left: a, right: c })
    );
    // Out-of-range views are clamped like any saved view.
    w.set_split_side(
        id,
        Side::Left,
        b,
        PdfView {
            page: u32::MAX,
            zoom: PdfZoom::Percent(9000),
            turns: 7,
            ..Default::default()
        },
    )
    .unwrap();
    let left = split_view(&w, 1).left;
    assert_eq!(left.page, cm_desktop::shell::pdf::MAX_SAVED_PAGE);
    assert_eq!(left.zoom, PdfZoom::Percent(400));
    assert_eq!(left.turns, 3);
    // Only a split takes it.
    let p = w.open(ObjectRef::Pdf(a), OpenMode::Reuse).unwrap();
    assert_eq!(
        w.set_split_side(p, Side::Left, c, at(0)),
        Err(TabError::NotSplit)
    );
    assert_eq!(w.tab(p).unwrap().object, ObjectRef::Pdf(a));
}

/// A highlight `n` on `pdf`'s attachment.
fn mark(n: u128, on: PdfRef) -> Annotation {
    Annotation {
        id: AnnotationId(Uuid::from_u128(5000 + n)),
        attachment_id: on.attachment,
        kind: AnnotationKind::Highlight,
        source: Source::Human,
        anchor: Anchor::Unresolved {
            reason: "test".into(),
        },
        quote: format!("quote {n}"),
        context_before: None,
        context_after: None,
        color: None,
        comment: None,
        confirmed_at: None,
        created_at: "t".into(),
        updated_at: "t".into(),
    }
}

/// The form's annotation state as the desktop drives it: every change of the focused pane
/// (a focus move inside the split, or any workspace change through `shell_go`) ends in
/// `reconcile_focused_paper` → `show_paper` → `reset_annotations`, which opens the focused
/// paper through `PaperNotes::open_paper`; then that paper's list arrives.
#[derive(Default)]
struct Form {
    history: PaperHistory,
    list: Vec<Annotation>,
    loaded: bool,
}
impl Form {
    fn follow(
        &mut self,
        w: &Workspace,
        notes: &mut PaperNotes,
        db: &HashMap<PaperId, Vec<Annotation>>,
    ) {
        let paper = w.active().focused_pane().map(|(_, p)| p.paper);
        let loaded = self.loaded.then_some(self.list.as_slice());
        if notes.open_paper(&mut self.history, paper, loaded, |left| {
            split_shows(w, left)
        }) {
            self.list.clear();
            self.loaded = false;
        }
        if let Some(p) = paper {
            self.list = db.get(&p).cloned().unwrap_or_default();
            self.loaded = true;
        }
    }
    /// What pane `side` of the split shown draws (`pane_annotations`): the form's list for
    /// the focused pane and a pane on the form's paper, else the list last read for its paper.
    fn pane(&self, w: &Workspace, notes: &PaperNotes, side: Side) -> Option<Vec<Annotation>> {
        let tab = w.active();
        let pdf = pane_pdf(&tab.object, side)?;
        let focused = tab.focused_pane().map(|(s, _)| s) == Some(side);
        if focused || self.history.paper() == Some(pdf.paper) {
            return Some(self.list.clone());
        }
        notes.get(&pdf.paper).cloned()
    }
}

#[test]
fn a_pane_that_loses_the_form_on_any_path_draws_its_papers_latest_annotations() {
    // PR #122 review: papers A | B, both lists read (B focused, then A), a highlight added to
    // A and another deleted, then "Show in Right Side of Split View" on B's PDF tab. That
    // moves the focus through `shell_go`, not `focus_split_side`: A's pane must still draw
    // A's latest list (not the one kept when A last lost the focus), and B keeps B's own.
    let (a, b) = (pdf(1, 1), pdf(2, 2));
    let mut db: HashMap<PaperId, Vec<Annotation>> = HashMap::new();
    db.insert(a.paper, vec![mark(1, a)]);
    db.insert(b.paper, vec![mark(2, b)]);
    let mut w = Workspace::default();
    let b_tab = w.open(ObjectRef::Pdf(b), OpenMode::Reuse).unwrap();
    let mut notes = PaperNotes::default();
    let mut form = Form::default();
    let split = w.open_split(a, b, SplitView::default()).unwrap();
    form.follow(&w, &mut notes, &db);
    // The right pane asks for B's list once (`ShellOp::Annotations`).
    notes.insert(b.paper, db[&b.paper].clone());
    w.update_split(split, |s| s.focus = Side::Right).unwrap();
    form.follow(&w, &mut notes, &db);
    assert_eq!(notes.get(&a.paper), Some(&vec![mark(1, a)]));
    w.update_split(split, |s| s.focus = Side::Left).unwrap();
    form.follow(&w, &mut notes, &db);
    assert_eq!(form.history.paper(), Some(a.paper));
    // Edit A: highlight 3 added, highlight 1 deleted; the form reads A's list again.
    db.insert(a.paper, vec![mark(3, a)]);
    form.list = db[&a.paper].clone();
    assert_eq!(form.pane(&w, &notes, Side::Left), Some(vec![mark(3, a)]));
    // "Show in Right Side of Split View" on B's PDF tab (`place_in_split` → `shell_go`).
    let view = w
        .tab(b_tab)
        .and_then(|t| t.view.pdf.clone())
        .unwrap_or_default();
    w.set_split_side(split, Side::Right, b, view).unwrap();
    form.follow(&w, &mut notes, &db);
    assert_eq!(
        form.history.paper(),
        Some(b.paper),
        "the form follows the focus"
    );
    assert_eq!(
        form.pane(&w, &notes, Side::Left),
        Some(vec![mark(3, a)]),
        "A's pane draws A's latest list: the new highlight, without the deleted one"
    );
    assert_eq!(form.pane(&w, &notes, Side::Right), Some(vec![mark(2, b)]));
    assert_eq!(
        notes.get(&b.paper),
        Some(&vec![mark(2, b)]),
        "A's list is never filed under B"
    );
    // Swap sides and Close split keep the focused paper: nothing is written.
    w.swap_split(split).unwrap();
    form.follow(&w, &mut notes, &db);
    assert_eq!(form.pane(&w, &notes, Side::Right), Some(vec![mark(3, a)]));
    // A paper whose list was never read leaves nothing behind; neither does a paper no pane
    // shows and that had no list kept.
    let mut fresh = PaperHistory::default();
    let mut kept = PaperNotes::default();
    assert!(kept.open_paper(&mut fresh, Some(a.paper), None, |_| true));
    assert!(kept.open_paper(&mut fresh, Some(b.paper), None, |_| true));
    assert!(!kept.contains_key(&a.paper));
    assert!(
        kept.open_paper(&mut fresh, Some(a.paper), Some(&[mark(2, b)][..]), |_| {
            false
        })
    );
    assert!(
        !kept.contains_key(&b.paper),
        "no pane shows B and nothing was kept for it"
    );
    // The same paper again is no change.
    assert!(!kept.open_paper(&mut fresh, Some(a.paper), Some(&[mark(1, a)][..]), |_| true));
    assert!(!kept.contains_key(&a.paper));
    // A list kept before is refreshed even when no pane shows the paper now (Note tabs).
    kept.insert(b.paper, vec![]);
    assert!(
        kept.open_paper(&mut fresh, Some(b.paper), Some(&[mark(3, a)][..]), |_| {
            false
        })
    );
    assert_eq!(kept.get(&a.paper), None);
    assert!(kept.open_paper(&mut fresh, None, Some(&[mark(2, b)][..]), |_| false));
    assert_eq!(kept.get(&b.paper), Some(&vec![mark(2, b)]));
}

#[test]
fn swap_sides_and_close_split_keep_each_pdf_with_its_own_view() {
    let (a, b) = (pdf(1, 1), pdf(2, 2));
    let mut w = Workspace::default();
    let id = w.open_split(a, b, split_of(at(3), at(8))).unwrap();
    w.update_split(id, |s| {
        s.focus = Side::Right;
        s.sync = true;
    })
    .unwrap();
    w.swap_split(id).unwrap();
    let tab = w.tab(id).unwrap();
    assert_eq!(tab.object, ObjectRef::Split { left: b, right: a });
    let view = tab.split_view().unwrap();
    assert_eq!((view.left.page, view.right.page), (8, 3));
    assert!(view.sync);
    // The PDF that had the keyboard keeps it (now on the left): the form keeps its paper.
    assert_eq!(tab.focused_pane(), Some((Side::Left, b)));
    assert_eq!(
        w.history().current(),
        Some(&ObjectRef::Split { left: b, right: a })
    );
    // Close split: the tab shows the focused side as a PDF tab, at that side's page.
    w.unsplit(id).unwrap();
    let tab = w.tab(id).unwrap();
    assert_eq!(tab.object, ObjectRef::Pdf(b));
    assert_eq!(tab.view.pdf.as_ref().map(|v| v.page), Some(8));
    assert_eq!(tab.view.split, None);
    assert_eq!(w.active().id, id, "the same tab, in the same place");
    // Back returns to the split (it is in the app-wide history).
    let back = w.back().unwrap();
    assert_eq!(
        w.tab(back).unwrap().object,
        ObjectRef::Split { left: b, right: a }
    );
    // Only splits.
    let p = w.open(ObjectRef::Pdf(a), OpenMode::Reuse).unwrap();
    assert_eq!(w.swap_split(p), Err(TabError::NotSplit));
    assert_eq!(w.unsplit(p), Err(TabError::NotSplit));
}

#[test]
fn a_split_is_saved_as_numbers_and_comes_back_with_both_sides_focus_and_sync() {
    let mut w = Workspace::default();
    let (a, b) = (pdf(1, 1), pdf(2, 2));
    let id = w
        .open_split(
            a,
            b,
            split_of(
                PdfView {
                    page: 6,
                    zoom: PdfZoom::Percent(125),
                    turns: 1,
                    ..Default::default()
                },
                at(2),
            ),
        )
        .unwrap();
    w.update_split(id, |s| {
        s.focus = Side::Right;
        s.sync = true;
        s.right.history.record(0, 2);
    })
    .unwrap();
    let session = UiSession {
        workspace: w.snapshot(),
        ..Default::default()
    };
    let text = session.to_text();
    assert!(text.contains(r#""split":{"left":{"page":6,"zoom":{"Percent":125},"turns":1}"#));
    assert!(text.contains(r#""sync":true"#) && text.contains(r#""focus":"Right""#));
    // IDs and numbers only: no names or paths.
    assert!(!text.contains(".pdf") && !text.contains('/'));
    let restored = restore_text(Some(&text), |_| true, &[]);
    assert!(restored.notices.is_empty());
    let back = &restored.workspace;
    let tab = back.active();
    assert_eq!(tab.object, ObjectRef::Split { left: a, right: b });
    let view = tab.split_view().unwrap();
    assert_eq!(view.left.zoom, PdfZoom::Percent(125));
    assert_eq!(view.left.turns, 1);
    assert_eq!((view.left.page, view.right.page), (6, 2));
    assert!(view.sync);
    assert_eq!(view.focus, Side::Right);
    assert!(view.right.history.can_go_back());
    // Restoring renders nothing until the split is shown (only its panes when it is).
    assert_eq!(rendering_panes(tab, false).len(), 2);
    // The default split view is not written; a session without splits still reads, and an
    // out-of-range split view is clamped.
    let plain = Workspace::default();
    let mut w2 = plain.clone();
    w2.open_split(a, b, SplitView::default()).unwrap();
    assert!(
        !UiSession {
            workspace: w2.snapshot(),
            ..Default::default()
        }
        .to_text()
        .contains("\"view\"")
    );
    let hand = text.replace(r#""page":6"#, r#""page":4000000000"#);
    let clamped = restore_text(Some(&hand), |_| true, &[]);
    assert_eq!(
        clamped.workspace.active().split_view().unwrap().left.page,
        cm_desktop::shell::pdf::MAX_SAVED_PAGE
    );
    // Unknown fields in a split view make the file unreadable (deny_unknown_fields).
    let unknown = text.replace(r#""sync":true"#, r#""sync":true,"x":1"#);
    let bad = restore_text(Some(&unknown), |_| true, &[]);
    assert_eq!(bad.workspace, Workspace::default());
    // A split view never sticks to another kind.
    let mut w3 = Workspace::default();
    let p = w3.open(ObjectRef::Pdf(a), OpenMode::Reuse).unwrap();
    w3.set_view(
        p,
        TabView {
            split: Some(split_of(at(1), at(2))),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(w3.tab(p).unwrap().view.split, None);
}

#[test]
fn a_split_whose_attachment_is_gone_becomes_the_other_sides_pdf_tab_never_another_paper() {
    let (a, b) = (pdf(1, 1), pdf(2, 2));
    let mut w = Workspace::default();
    let id = w.open_split(a, b, split_of(at(7), at(3))).unwrap();
    w.update_split(id, |s| s.sync = true).unwrap();
    let text = UiSession {
        workspace: w.snapshot(),
        ..Default::default()
    }
    .to_text();
    // The right side's attachment was removed while the app was stopped.
    let exists = |o: &ObjectRef| !matches!(o, ObjectRef::Pdf(p) if *p == b);
    let restored = restore_text(Some(&text), exists, &[]);
    let tab = restored.workspace.active();
    assert_eq!(tab.object, ObjectRef::Pdf(a));
    assert_eq!(
        tab.view.pdf.as_ref().map(|v| v.page),
        Some(7),
        "the left side's view"
    );
    assert_eq!(tab.view.split, None);
    assert!(restored.notices.iter().any(|n| matches!(
        n,
        cm_desktop::shell::session::SessionNotice::Tab(RestoreNotice::Replaced(
            ObjectRef::Split { .. },
            ObjectRef::Pdf(p)
        )) if *p == a
    )));
    // Left gone: the right side's PDF with the right side's view.
    let exists = |o: &ObjectRef| !matches!(o, ObjectRef::Pdf(p) if *p == a);
    let restored = restore_text(Some(&text), exists, &[]);
    let tab = restored.workspace.active();
    assert_eq!(tab.object, ObjectRef::Pdf(b));
    assert_eq!(tab.view.pdf.as_ref().map(|v| v.page), Some(3));
    // Both gone: the tab is closed (no paper is guessed).
    let restored = restore_text(Some(&text), |o| !matches!(o, ObjectRef::Pdf(_)), &[]);
    assert!(
        restored
            .workspace
            .tabs()
            .iter()
            .all(|t| t.object.kind() != Kind::Split && t.object.kind() != Kind::Pdf)
    );
    assert!(restored.notices.iter().any(|n| matches!(
        n,
        cm_desktop::shell::session::SessionNotice::Tab(RestoreNotice::Dropped(
            ObjectRef::Split { .. }
        ))
    )));
    // While the window is open (a paper deleted): the same replacement, view kept.
    let mut live = w.clone();
    let notices = live.forget(|o| !matches!(o, ObjectRef::Pdf(p) if *p == b));
    assert_eq!(notices.len(), 1);
    let tab = live.tab(id).unwrap();
    assert_eq!(tab.object, ObjectRef::Pdf(a));
    assert_eq!(tab.view.pdf.as_ref().map(|v| v.page), Some(7));
    // The replacement is only ever one of the split's own PDFs.
    let split = ObjectRef::Split { left: a, right: b };
    assert_eq!(
        split.restore_fallbacks(),
        vec![ObjectRef::Pdf(a), ObjectRef::Pdf(b)]
    );
    let view = TabView {
        split: Some(split_of(at(7), at(3))),
        ..Default::default()
    };
    assert_eq!(
        view.for_replacement(&split, &ObjectRef::Pdf(pdf(5, 5))),
        TabView::default()
    );
}

#[test]
fn duplicate_close_and_reopen_keep_both_sides() {
    let (a, b) = (pdf(1, 1), pdf(2, 2));
    let mut w = Workspace::default();
    let id = w.open_split(a, b, split_of(at(4), at(9))).unwrap();
    w.update_split(id, |s| s.focus = Side::Right).unwrap();
    let copy = w.duplicate(id).unwrap();
    assert_ne!(copy, id);
    assert_eq!(w.tab(copy).unwrap().view, w.tab(id).unwrap().view);
    // Each copy moves alone afterwards.
    w.update_split(copy, |s| s.left.page = 1).unwrap();
    assert_eq!(w.tab(id).unwrap().split_view().unwrap().left.page, 4);
    // Closed and reopened (the copy closed first: reopening never makes a second tab of an
    // object that is open, ADR §6.3), the split comes back with both sides as they were.
    w.close(copy).unwrap();
    w.close(id).unwrap();
    let back = w.reopen_closed().unwrap();
    let view = w.tab(back).unwrap().split_view().unwrap();
    assert_eq!((view.left.page, view.right.page), (4, 9));
    assert_eq!(view.focus, Side::Right);
}

#[test]
fn every_split_view_change_is_seen_by_the_session_fingerprint() {
    let (a, b) = (pdf(1, 1), pdf(2, 2));
    let mut w = Workspace::default();
    let id = w.open_split(a, b, SplitView::default()).unwrap();
    let text = |w: &Workspace| {
        UiSession {
            workspace: w.snapshot(),
            ..Default::default()
        }
        .to_text()
    };
    let mut fp = SessionFingerprint::default();
    fp.record(&text(&w));
    type Change = Box<dyn Fn(&mut SplitView)>;
    let changes: Vec<Change> = vec![
        Box::new(|s| s.left.page = 3),
        Box::new(|s| s.right.page = 5),
        Box::new(|s| s.right.zoom = PdfZoom::Percent(150)),
        Box::new(|s| s.left.turns = 2),
        Box::new(|s| {
            s.left.history.record(3, 8);
        }),
        Box::new(|s| s.sync = true),
        Box::new(|s| s.focus = Side::Right),
    ];
    for change in changes {
        w.update_split(id, |s| change(s)).unwrap();
        assert!(fp.changed(&text(&w)), "a change is seen once");
        assert!(!fp.changed(&text(&w)), "the same state is not seen again");
    }
    // The M6-19 hook changes the identity and the view: seen too.
    w.set_split_side(id, Side::Left, pdf(3, 3), at(2)).unwrap();
    assert!(fp.changed(&text(&w)));
}

#[test]
fn a_jump_belongs_to_the_pane_that_asked_even_on_the_same_pdf() {
    let a = pdf(1, 1);
    let mut w = Workspace::default();
    let id = w.open_split(a, a, SplitView::default()).unwrap();
    let jump = PendingJump {
        tab: id,
        side: Side::Right,
        attachment: a.attachment,
        page: 12,
    };
    assert!(jump.applies_to(id, Side::Right, a.attachment));
    assert!(
        !jump.applies_to(id, Side::Left, a.attachment),
        "the other pane on the same PDF never takes it"
    );
    // Parked into that pane's view when the split is left before the pages load.
    w.update_split(id, |s| s.right.jump(jump.page)).unwrap();
    let view = w.tab(id).unwrap().split_view().unwrap();
    assert_eq!(view.right.page, 12);
    assert!(view.right.history.can_go_back());
    assert_eq!(view.left.page, 0);
}

#[test]
fn scroll_sync_moves_the_other_pane_by_the_same_pages_without_echo() {
    let mut sync = ScrollSync::default();
    let pages = [6, 14];
    // Off: nothing follows.
    assert_eq!(sync.follow([Some(0.0), Some(3.0)], pages, false), None);
    assert_eq!(sync.follow([Some(1.0), Some(3.0)], pages, false), None);
    // On: the panes keep their offset (relative sync).
    sync.reset();
    assert_eq!(sync.follow([Some(1.0), Some(3.0)], pages, true), None);
    assert_eq!(
        sync.follow([Some(2.5), Some(3.0)], pages, true),
        Some((Side::Right, 4.5))
    );
    // The follower is where sync put it: no move back.
    assert_eq!(sync.follow([Some(2.5), Some(4.5)], pages, true), None);
    // The right pane leads now.
    assert_eq!(
        sync.follow([Some(2.5), Some(3.5)], pages, true),
        Some((Side::Left, 1.5))
    );
    // A follower clamped at the end of its document is not read as a move of its own on the
    // next frame (the leader is not pulled back).
    let mut end = ScrollSync::default();
    end.follow([Some(5.0), Some(10.0)], pages, true);
    assert_eq!(
        end.follow([Some(5.0), Some(13.0)], pages, true),
        Some((Side::Left, 6.0))
    );
    assert_eq!(end.follow([Some(5.6), Some(13.0)], pages, true), None);
    assert_eq!(end.follow([Some(5.6), Some(13.0)], pages, true), None);
    // Both moved in one frame (a resize, a jump in each), or a pane not laid out: nothing.
    let mut both = ScrollSync::default();
    both.follow([Some(1.0), Some(1.0)], pages, true);
    assert_eq!(both.follow([Some(2.0), Some(4.0)], pages, true), None);
    assert_eq!(both.follow([Some(3.0), None], pages, true), None);
    assert_eq!(both.follow([Some(4.0), Some(4.0)], pages, true), None);
    // Rounding is not a scroll.
    assert_eq!(
        both.follow([Some(4.0 + SYNC_EPSILON / 2.0), Some(4.0)], pages, true),
        None
    );
    assert_eq!(sync_target(1.0, 3.0, 13.0, 14), 14.0);
    assert_eq!(sync_target(3.0, 1.0, 1.0, 14), 0.0);
    assert_eq!(sync_target(0.0, f32::NAN, 2.0, 14), 2.0);
}

#[test]
fn the_reading_position_is_in_pages_whatever_the_zoom() {
    let sizes: HashMap<u32, (f32, f32)> = (0..5).map(|p| (p, (600.0, 800.0))).collect();
    for scale in [0.5, 1.0, 1.75] {
        let layout = page_offsets(5, &sizes, scale);
        assert_eq!(page_position(&layout, 0.0), Some(0.0));
        let (top2, h2) = layout[2];
        assert_eq!(page_position(&layout, top2), Some(2.0));
        let half = page_position(&layout, top2 + h2 / 2.0).unwrap();
        assert!((half - 2.5).abs() < 1e-4, "{half}");
        // Round trip: position → offset → position.
        for p in [0.0, 1.25, 2.5, 3.9] {
            let back = page_position(&layout, position_offset(&layout, p)).unwrap();
            assert!((back - p).abs() < 1e-3, "{p} at {scale}: {back}");
        }
        // A whole page is shown from its top gap, as a page jump scrolls to it.
        assert_eq!(position_offset(&layout, 2.0), top2 - PAGE_GAP);
        // Past the end: the end of the last page.
        let (top4, h4) = layout[4];
        assert_eq!(position_offset(&layout, 99.0), top4 + h4);
    }
    assert_eq!(page_position(&[], 10.0), None);
    assert_eq!(position_offset(&[], 1.0), 0.0);
}

#[test]
fn both_panes_share_one_render_cache_and_a_rotation_is_its_own_image() {
    let (a, b) = (pdf(1, 1).attachment, pdf(2, 2).attachment);
    let page = RenderKey::new(a, 0, 1.0);
    assert_eq!(page.turns, 0);
    assert_ne!(page, page.turned(1), "another rotation is another bitmap");
    assert_eq!(page.turned(5), page.turned(1));
    let mut cache: RenderCache<u8> = RenderCache::new(100, 10);
    cache.insert(page, 1, 10);
    cache.insert(page.turned(1), 2, 10);
    cache.insert(RenderKey::new(b, 0, 1.0), 3, 10);
    // A pane that goes, or rotates, drops only what no remaining pane shows.
    let gone = cache.retain(|k| !(k.attachment == a && k.turns == 1));
    assert_eq!(gone, vec![2]);
    assert!(cache.contains(&page) && cache.len() == 2 && cache.bytes() == 20);
    let gone = cache.retain(|k| k.attachment == b);
    assert_eq!(gone, vec![1]);
    assert_eq!(cache.len(), 1);
    // One budget for both panes: the default is the single-PDF budget.
    let shared: RenderCache<u8> = RenderCache::default();
    assert_eq!(shared.bytes(), 0);
    assert_eq!(cm_desktop::pdf_viewer::CACHE_BUDGET_BYTES, 64 * 1024 * 1024);
}

// ---- commands ---------------------------------------------------------------------------

fn handlers(registry: &CommandRegistry) -> Vec<&'static str> {
    registry.iter().map(|c| c.id).collect()
}
fn ctx<'a>(handlers: &'a [&'a str], action: &'a ActionContext, busy: bool) -> CommandContext<'a> {
    CommandContext {
        connected_handlers: handlers,
        library_ready: true,
        has_selection: action.open_paper.is_some(),
        busy,
        action,
    }
}
fn pdf_tab(split: bool) -> ActionContext {
    let p = pdf(1, 1);
    ActionContext {
        papers: vec![p.paper],
        open_paper: Some(p.paper),
        pdf: Some(OpenPdf {
            paper: p.paper,
            attachment: p.attachment,
            text: None,
        }),
        split,
        ..Default::default()
    }
}

#[test]
fn split_view_commands_are_available_exactly_when_they_can_act() {
    let registry = CommandRegistry::m1();
    let handlers = handlers(&registry);
    let availability = |id: &str, action: &ActionContext, busy: bool| {
        registry.availability(id, &ctx(&handlers, action, busy))
    };
    let in_pdf = pdf_tab(false);
    let in_split = pdf_tab(true);
    // A split's focused side still loading its paper: no PDF in the Action Context.
    let split_loading = ActionContext {
        pdf: None,
        ..pdf_tab(true)
    };
    let list = ActionContext {
        papers: vec![paper(1)],
        open_paper: Some(paper(1)),
        ..Default::default()
    };
    for id in [pdf_cmd::SPLIT, pdf_cmd::SPLIT_SAME] {
        assert_eq!(availability(id, &in_pdf, false), Availability::Enabled);
        assert_eq!(
            availability(id, &in_split, false),
            Availability::Disabled(DisabledReason::AlreadySplit)
        );
        assert_eq!(
            availability(id, &list, false),
            Availability::Disabled(DisabledReason::PdfRequired)
        );
    }
    for id in [
        pdf_cmd::SPLIT_SYNC,
        pdf_cmd::SPLIT_OTHER_PANE,
        pdf_cmd::SPLIT_SWAP,
        pdf_cmd::SPLIT_CLOSE,
    ] {
        assert_eq!(availability(id, &in_split, false), Availability::Enabled);
        // Pure view operations: also while the side's paper loads and while the library is busy.
        assert_eq!(
            availability(id, &split_loading, false),
            Availability::Enabled
        );
        assert_eq!(availability(id, &in_split, true), Availability::Enabled);
        assert_eq!(
            availability(id, &in_pdf, false),
            Availability::Disabled(DisabledReason::SplitRequired)
        );
        assert_eq!(
            availability(id, &ActionContext::default(), false),
            Availability::Disabled(DisabledReason::SplitRequired)
        );
    }
    // The outline is not drawn in a split: its toggle says so instead of doing nothing.
    assert_eq!(
        availability(pdf_cmd::TOGGLE_OUTLINE, &in_split, false),
        Availability::Disabled(DisabledReason::OutlineInSplit)
    );
    assert_eq!(
        availability(pdf_cmd::TOGGLE_OUTLINE, &in_pdf, false),
        Availability::Enabled
    );
    // The focused side's PDF commands work in a split as in a PDF tab.
    for id in [pdf_cmd::FIND, pdf_cmd::ADD_NOTE, pdf_cmd::FOCUS_MODE] {
        assert_eq!(availability(id, &in_split, false), Availability::Enabled);
    }
    for reason in [
        DisabledReason::AlreadySplit,
        DisabledReason::SplitRequired,
        DisabledReason::OutlineInSplit,
    ] {
        assert!(!reason.text().is_empty());
    }
}

#[test]
fn a_split_invocation_is_refused_when_what_it_captured_changed() {
    let registry = CommandRegistry::m1();
    let handlers = handlers(&registry);
    let in_pdf = pdf_tab(false);
    let invocation = invoke(&registry, pdf_cmd::SPLIT, &ctx(&handlers, &in_pdf, false)).unwrap();
    let p = pdf(1, 1);
    assert_eq!(
        invocation.target,
        Target::Pdf {
            paper: p.paper,
            attachment: p.attachment
        }
    );
    assert_eq!(
        verify(&registry, &invocation, &ctx(&handlers, &in_pdf, false)),
        Ok(())
    );
    // Another PDF shown by the time it runs, or the tab became a split.
    let other = ActionContext {
        pdf: Some(OpenPdf {
            paper: paper(2),
            attachment: pdf(2, 2).attachment,
            text: None,
        }),
        ..pdf_tab(false)
    };
    assert_eq!(
        verify(&registry, &invocation, &ctx(&handlers, &other, false)),
        Err(DisabledReason::TargetChanged)
    );
    assert_eq!(
        verify(
            &registry,
            &invocation,
            &ctx(&handlers, &pdf_tab(true), false)
        ),
        Err(DisabledReason::AlreadySplit)
    );
    // Sync captured in a split, run after the split was left.
    let sync = invoke(
        &registry,
        pdf_cmd::SPLIT_SYNC,
        &ctx(&handlers, &pdf_tab(true), false),
    )
    .unwrap();
    assert_eq!(sync, Invocation::plain(pdf_cmd::SPLIT_SYNC));
    assert_eq!(
        verify(&registry, &sync, &ctx(&handlers, &in_pdf, false)),
        Err(DisabledReason::SplitRequired)
    );
}

// ---- PR #122 review ---------------------------------------------------------------------

#[test]
fn operations_that_reassign_a_sides_view_start_a_new_pane_epoch() {
    // Both sides on one PDF, left at p. 2, right (focused) at p. 10: the slot's attachment
    // does not change, so only the epoch tells a live viewer that its view is not the slot's.
    let a = pdf(1, 1);
    let mut w = Workspace::default();
    let id = w.open_split(a, a, split_of(at(1), at(9))).unwrap();
    w.update_split(id, |s| s.focus = Side::Right).unwrap();
    let epoch = |w: &Workspace| w.tab(id).unwrap().pane_epoch();
    let start = epoch(&w);
    // Saving the live views, moving the focus, sync, set_view: the same views, same epoch.
    w.update_split(id, |s| {
        s.left.page = 2;
        s.sync = true;
        s.focus = Side::Left;
        s.focus = Side::Right;
    })
    .unwrap();
    assert_eq!(epoch(&w), start);
    // Swap sides on one PDF: same attachment on each side, but the pages moved.
    w.swap_split(id).unwrap();
    let swapped = epoch(&w);
    assert_ne!(swapped, start);
    let view = w.tab(id).unwrap().split_view().unwrap();
    assert_eq!((view.left.page, view.right.page), (9, 2));
    assert_eq!(view.focus, Side::Left, "focus stays with the p. 10 view");
    // A PDF of the same attachment put into a side (the M6-19 hook / tab menu).
    w.set_split_side(id, Side::Right, a, at(4)).unwrap();
    let placed = epoch(&w);
    assert_ne!(placed, swapped);
    // Close split: the tab is now the focused side's PDF tab, at that side's page (p. 5).
    w.unsplit(id).unwrap();
    assert_ne!(epoch(&w), placed);
    assert_eq!(
        w.tab(id).unwrap().view.pdf.as_ref().map(|v| v.page),
        Some(4)
    );
    // A replacement after a deletion too.
    let mut live = Workspace::default();
    let s = live
        .open_split(a, pdf(2, 2), split_of(at(3), at(0)))
        .unwrap();
    let before = live.tab(s).unwrap().pane_epoch();
    live.forget(|o| !matches!(o, ObjectRef::Pdf(p) if p.paper == paper(2)));
    assert_ne!(live.tab(s).unwrap().pane_epoch(), before);
    // Navigate (a list tab showing another list) as well; other tabs keep theirs.
    let list = live
        .open(ObjectRef::List(Scope::Library), OpenMode::Reuse)
        .unwrap();
    let e = live.tab(list).unwrap().pane_epoch();
    live.open(ObjectRef::List(Scope::Trash), OpenMode::Navigate)
        .unwrap();
    assert_ne!(live.tab(list).unwrap().pane_epoch(), e);
    assert_eq!(
        live.tab(s).unwrap().pane_epoch(),
        before + 1,
        "only the changed tab"
    );
}

#[test]
fn a_paper_load_for_the_side_that_lost_the_focus_is_never_applied() {
    // Split of two papers, A focused and in the form. Focus B (not on the list page: its load
    // is asked for), then back to A before B arrives: the host invalidates the pending load on
    // every focus change (`PaperLoads::navigated`), so B's late reply is refused, and A needs
    // no load because the form still holds it.
    use cm_desktop::shell::loads::PaperLoads;
    let (a, b) = (paper(1), paper(2));
    let mut loads = PaperLoads::default();
    // Focus → B: invalidate, then B's load.
    loads.navigated();
    loads.request(b);
    // Focus → A (editor still A): invalidate unconditionally, no new load.
    loads.navigated();
    assert_eq!(loads.expected(), None);
    assert!(!loads.accept(Some(b)), "B's late reply does not replace A");
    // A later load the focused side does ask for is still applied.
    loads.navigated();
    loads.request(a);
    assert!(loads.accept(Some(a)));
}

#[test]
fn a_change_of_the_focused_side_alone_is_a_change_of_what_is_shown() {
    // PR #122 review round 2: A (left, focused) | B (right). "Show in Right Side" with B's own
    // PDF tab keeps the split's object but moves the focus to B: the host re-enters the
    // content (form, loads) on any change of `shown_key`, not only of tab or object.
    let (a, b) = (pdf(1, 1), pdf(2, 2));
    let mut w = Workspace::default();
    let id = w.open_split(a, b, split_of(at(0), at(3))).unwrap();
    let key = |w: &Workspace| w.active().shown_key();
    let start = key(&w);
    assert_eq!(start.focus, Some(Side::Left));
    w.set_split_side(id, Side::Right, b, at(6)).unwrap();
    let placed = key(&w);
    assert_eq!(
        placed.object, start.object,
        "the split's identity is unchanged"
    );
    assert_eq!(placed.focus, Some(Side::Right));
    assert_ne!(placed, start);
    assert_eq!(
        cm_desktop::shell::loads::form_paper(&w.active().focus_object()),
        Some(b.paper)
    );
    // Saving a side's view or toggling sync is not a change of what is shown.
    w.update_split(id, |s| {
        s.left.page = 2;
        s.sync = true;
    })
    .unwrap();
    assert_eq!(key(&w), placed);
    // Swap sides (same PDFs, focus moves to the other side) and Close split are.
    w.swap_split(id).unwrap();
    let swapped = key(&w);
    assert_ne!(swapped, placed);
    assert_eq!(swapped.focus, Some(Side::Left));
    w.unsplit(id).unwrap();
    assert_ne!(key(&w), swapped);
    assert_eq!(key(&w).object, ObjectRef::Pdf(b));
    // A PDF tab's key has its one side; a list has none.
    let list = w
        .open(ObjectRef::List(Scope::Library), OpenMode::Reuse)
        .unwrap();
    assert_eq!(w.tab(list).unwrap().shown_key().focus, None);
}
