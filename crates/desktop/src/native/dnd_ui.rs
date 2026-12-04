//! #109 (M6-19) drag and drop in the window. Paper rows drag onto the collection tree and the
//! tags (add memberships), tabs drag along the strip (reorder) and onto a side of the Split
//! View shown, and files from the operating system drop into Add Papers' review. Every
//! decision is the pure `crate::dnd` (the same one the menus and keys use); this file starts
//! drags, follows the pointer over targets, draws what a drop would do, and runs the result
//! through the command each menu row runs. ADR §26 (application-shell).
use super::*;
use crate::dnd::{
    self, DragEnd, DragKind, FilingPlan, Known, PaperPayload, PaperTarget, Refusal, Resolution,
    TabPlan, TabTarget,
};
use crate::shell::{TabId, split::Side};
use crate::universal_add::DroppedPath;

/// Drag value of a paper row: the row the drag started on. What the drag carries (the
/// selection it belongs to, in list order) is taken when the drag starts and kept in the
/// tracker, so a selection changed during the drag changes nothing.
#[derive(Debug, Clone, Copy)]
pub(super) struct PaperDrag(pub PaperId);

/// Drag value of a tab of the strip.
#[derive(Debug, Clone, Copy)]
pub(super) struct TabDrag(pub TabId);

/// What the pointer is over during a drag of ours, and what a drop there would do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HoverTarget {
    Paper(PaperTarget),
    Tab(TabTarget),
    Files,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Hover {
    pub(super) target: HoverTarget,
    pub(super) label: String,
    pub(super) allowed: bool,
}

/// The drag in progress and the target under the pointer.
#[derive(Default)]
pub(super) struct DndState {
    pub(super) tracker: dnd::DragTracker,
    pub(super) hover: Option<Hover>,
}

/// The image that follows the pointer: what is carried and, over a target, what dropping
/// there would do (✓ or the reason it would not).
pub(super) struct DropGhost {
    host: WeakEntity<LibraryView>,
    title: SharedString,
    /// Where the pointer grabbed the dragged element: GPUI draws the image at the pointer
    /// minus this, so the card is padded by it to sit just below-right of the pointer, not
    /// at the grabbed element's far left.
    grab: Point<Pixels>,
}

impl Render for DropGhost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hover = self
            .host
            .upgrade()
            .and_then(|h| h.read(cx).dnd.hover.clone())
            .filter(|h| h.target != HoverTarget::Files);
        let (line, color) = match &hover {
            Some(h) if h.allowed => (Some(format!("✓ {}", h.label)), tok().accent_text),
            Some(h) => (Some(format!("⊘ {}", h.label)), tok().error_text),
            None => (None, tok().muted),
        };
        let card = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .max_w(px(420.))
            .px_2()
            .py_1()
            .rounded(px(RADIUS.md))
            .border_1()
            .border_color(rgb(match &hover {
                Some(h) if !h.allowed => tok().danger,
                _ => tok().accent,
            }))
            .bg(rgb(tok().surface))
            .text_size(px(dims().font_small))
            .shadow(shadow_of(crate::ui::theme::Elevation::Floating))
            .child(
                div()
                    .text_color(rgb(tok().accent_text))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_ellipsis()
                    .child(self.title.clone()),
            )
            .when_some(line, |el, line| {
                el.child(div().text_color(rgb(color)).child(line))
            });
        div()
            .pl(self.grab.x + px(14.))
            .pt(self.grab.y + px(12.))
            .child(card)
    }
}

impl LibraryView {
    // ---- the drag's life -------------------------------------------------------------------

    /// What is known about papers for counting those that already have a membership and
    /// refusing a drag out of the Trash: the current list's facts for its loaded rows only
    /// (a PDF tab keeps the hidden list's filter, but its paper need not be in that list), the
    /// Inspector's paper from its own memberships and deletion date.
    fn drag_known(&self) -> Known {
        let filter = &self.library.query.filter;
        let tags = if filter.tag_match == TagMatch::All || filter.tags.len() == 1 {
            filter.tags.clone()
        } else {
            vec![]
        };
        let rows: &[Paper] = if self.library.same_list() {
            &self.library.papers
        } else {
            &[]
        };
        let trash_list = filter.visibility == PaperVisibility::Deleted;
        let trashed = rows
            .iter()
            .filter(|p| trash_list || p.deleted_at.is_some())
            .chain(self.editor.iter().filter(|p| p.deleted_at.is_some()))
            .map(|p| p.id)
            .collect();
        Known {
            rows: rows.iter().map(|p| p.id).collect(),
            collection: filter.collection,
            tags,
            paper: self.membership_for.map(|p| {
                (
                    p,
                    self.membership.collections.iter().map(|c| c.id).collect(),
                    self.membership.tags.iter().map(|t| t.id).collect(),
                )
            }),
            trashed,
        }
    }
    /// The drag image's title for what a drag carries.
    fn drag_title(&self, kind: &DragKind) -> String {
        match kind {
            DragKind::Papers(p) => match p.papers.as_slice() {
                [one] => self
                    .library
                    .papers
                    .iter()
                    .find(|x| x.id == *one)
                    .map_or_else(|| "1 paper".into(), |x| format!("1 paper: {}", x.title)),
                many => format!("{} papers", many.len()),
            },
            DragKind::Tab(id) => self
                .shell
                .workspace
                .tab(*id)
                .map_or_else(String::new, |t| self.object_title(&t.object)),
            DragKind::Files(n) => format!("{n} file(s)"),
        }
    }
    /// A drag starts: fix what it carries and say so.
    fn drag_started(&mut self, kind: DragKind, cx: &mut Context<Self>) -> SharedString {
        let title = self.drag_title(&kind);
        let text = dnd::start_text(&kind);
        self.dnd.tracker.start(kind);
        self.dnd.hover = None;
        self.status(text, false, cx);
        title.into()
    }
    /// The drag image for a drag just started from this view.
    pub(super) fn ghost(
        host: WeakEntity<Self>,
        title: SharedString,
        grab: Point<Pixels>,
        cx: &mut App,
    ) -> Entity<DropGhost> {
        cx.new(|_| DropGhost { host, title, grab })
    }
    /// A paper row's drag starts (`on_drag`'s constructor): the payload is the selection the
    /// row belongs to, in list order, or the row alone — taken now.
    pub(super) fn paper_drag_started(
        &mut self,
        row: PaperId,
        cx: &mut Context<Self>,
    ) -> SharedString {
        let payload =
            PaperPayload::snapshot(row, &self.library.selected_in_order(), self.drag_known());
        self.drag_started(DragKind::Papers(Box::new(payload)), cx)
    }
    pub(super) fn tab_drag_started(&mut self, tab: TabId, cx: &mut Context<Self>) -> SharedString {
        self.drag_started(DragKind::Tab(tab), cx)
    }
    /// From every frame (render): a drag of ours the pointer no longer carries ended without
    /// a drop — released outside any target. Nothing changed; say so.
    pub(super) fn drag_settle(&mut self, dragging: bool, cx: &mut Context<Self>) {
        match self.dnd.tracker.settle(dragging) {
            None => {}
            // Files may have been taken by a target of its own (the Inspector's attach area,
            // the PDF screen): only the hover goes.
            Some(DragKind::Files(_)) => self.dnd.hover = None,
            Some(_) => self.drag_ended(DragEnd::Cancelled, None, cx),
        }
    }
    /// Esc during a drag of ours: stop it here; nothing changes.
    pub(super) fn drag_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.dnd.tracker.active().is_none() {
            return false;
        }
        cx.stop_active_drag(window);
        self.dnd.tracker.cancel();
        self.drag_ended(DragEnd::Cancelled, None, cx);
        true
    }
    fn drag_ended(&mut self, end: DragEnd, refusal: Option<&Refusal>, cx: &mut Context<Self>) {
        self.dnd.hover = None;
        match end {
            DragEnd::Dropped => {}
            DragEnd::Cancelled => self.status(dnd::end_text(end, None), false, cx),
            DragEnd::Refused => {
                let text = dnd::end_text(end, refusal);
                self.status(text.clone(), true, cx);
                self.toast(ToastKind::Info, text, None, cx);
            }
        }
        cx.notify();
    }
    fn set_hover(&mut self, hover: Option<Hover>, cx: &mut Context<Self>) {
        if self.dnd.hover != hover {
            self.dnd.hover = hover;
            cx.notify();
        }
    }
    /// The pointer moved during a drag of ours, as seen by one target (`inside`: over it).
    /// Leaving it clears the hover only if it was this target's.
    fn hover_target(
        &mut self,
        target: HoverTarget,
        inside: bool,
        resolve: impl FnOnce(&Self) -> (String, bool),
        cx: &mut Context<Self>,
    ) {
        if inside {
            let (label, allowed) = resolve(self);
            self.set_hover(
                Some(Hover {
                    target,
                    label,
                    allowed,
                }),
                cx,
            );
        } else if self.dnd.hover.as_ref().is_some_and(|h| h.target == target) {
            self.set_hover(None, cx);
        }
    }
    /// How a target shows itself while it is hovered: Some(allowed).
    pub(super) fn drop_state(&self, target: HoverTarget) -> Option<bool> {
        self.dnd
            .hover
            .as_ref()
            .filter(|h| h.target == target)
            .map(|h| h.allowed)
    }

    // ---- papers ----------------------------------------------------------------------------

    fn busy_verb(&self) -> Option<String> {
        self.active_bulk().map(|r| r.verb.clone())
    }
    fn resolve_paper_drop(
        &self,
        payload: &PaperPayload,
        target: PaperTarget,
    ) -> Resolution<FilingPlan> {
        dnd::resolve_papers(
            payload,
            target,
            &self.organization,
            self.busy_verb().as_deref(),
        )
    }
    /// A paper drag moves over a navigation row.
    pub(super) fn paper_hover(
        &mut self,
        target: PaperTarget,
        event: &DragMoveEvent<PaperDrag>,
        cx: &mut Context<Self>,
    ) {
        let inside = event.bounds.contains(&event.event.position);
        self.hover_target(
            HoverTarget::Paper(target),
            inside,
            |this| match this.dnd.tracker.active() {
                Some(DragKind::Papers(payload)) => match this.resolve_paper_drop(payload, target) {
                    Resolution::Allowed(plan) => (plan.label(), true),
                    Resolution::Refused(r) => (r.text(), false),
                },
                _ => (String::new(), false),
            },
            cx,
        );
    }
    /// Make a navigation row a paper drop target: it follows the pointer (what a drop would
    /// do) and takes the drop.
    pub(super) fn paper_drop_target<E: InteractiveElement>(
        &self,
        el: E,
        target: PaperTarget,
        cx: &mut Context<Self>,
    ) -> E {
        el.on_drag_move(
            cx.listener(move |this, e: &DragMoveEvent<PaperDrag>, _, cx| {
                this.paper_hover(target, e, cx)
            }),
        )
        .on_drop(cx.listener(move |this, _: &PaperDrag, _, cx| this.drop_papers(target, cx)))
    }
    /// Papers dropped on a navigation row: the payload taken when the drag started.
    pub(super) fn drop_papers(&mut self, target: PaperTarget, cx: &mut Context<Self>) {
        let Some(DragKind::Papers(payload)) = self.dnd.tracker.drop() else {
            return self.drag_ended(DragEnd::Cancelled, None, cx);
        };
        self.file_papers(&payload, target, cx);
    }
    /// The one command behind a paper drop, "Add to collection" and "Add #tag" in the menus:
    /// resolve, then add (never move, never remove) or say why nothing happens.
    pub(super) fn file_papers(
        &mut self,
        payload: &PaperPayload,
        target: PaperTarget,
        cx: &mut Context<Self>,
    ) {
        match self.resolve_paper_drop(payload, target) {
            Resolution::Allowed(plan) => {
                self.drag_ended(DragEnd::Dropped, None, cx);
                self.run_filing(plan, cx);
            }
            Resolution::Refused(refusal) => self.drag_ended(DragEnd::Refused, Some(&refusal), cx),
        }
    }
    /// A menu row's availability: the drop's resolution for its papers and target.
    pub(super) fn resolve_menu_filing(
        &self,
        payload: &PaperPayload,
        target: PaperTarget,
    ) -> Resolution<FilingPlan> {
        self.resolve_paper_drop(payload, target)
    }
    /// The papers a menu row acts on (captured when the menu was built), with what is known
    /// about them (the current list's facts only for its rows; see `drag_known`).
    pub(super) fn menu_payload(&self, papers: &[PaperId]) -> PaperPayload {
        PaperPayload::of(papers, self.drag_known())
    }
    /// One add per paper (each reads the paper's memberships first), then one report with
    /// Undo of exactly the papers that were added.
    fn run_filing(&mut self, plan: FilingPlan, cx: &mut Context<Self>) {
        let steps = plan
            .papers
            .iter()
            .map(|&p| crate::bulk::add_member_step(p, plan.op))
            .collect();
        let verb = match plan.op {
            dnd::FilingOp::Collection(_) => format!("Added to {}:", plan.name),
            dnd::FilingOp::Tag(_) => format!("Tagged #{}:", plan.name),
        };
        // The plan goes with this run's lane and ticket (`BulkSlot`): another run's reply
        // never takes it.
        self.run_bulk_undoable(
            Lane::Organization,
            verb,
            steps,
            Some(crate::bulk::RunUndo::Filing(plan)),
            cx,
        );
    }

    // ---- tabs ------------------------------------------------------------------------------

    fn shown_split_tab(&self) -> Option<TabId> {
        self.active_split().map(|(tab, ..)| tab)
    }
    fn resolve_tab(&self, target: TabTarget) -> Resolution<TabPlan> {
        match self.dnd.tracker.active() {
            Some(DragKind::Tab(tab)) => {
                dnd::resolve_tab_drop(&self.shell.workspace, *tab, target, self.shown_split_tab())
            }
            _ => Resolution::Refused(Refusal::TabGone),
        }
    }
    /// A tab drag moves over a tab of the strip: before or after it by the half it is on.
    pub(super) fn tab_hover(
        &mut self,
        over: TabId,
        event: &DragMoveEvent<TabDrag>,
        cx: &mut Context<Self>,
    ) {
        let inside = event.bounds.contains(&event.event.position);
        let after = event.event.position.x > event.bounds.center().x;
        let target = if after {
            TabTarget::After(over)
        } else {
            TabTarget::Before(over)
        };
        if !inside {
            // Leaving this tab clears either half.
            for t in [TabTarget::Before(over), TabTarget::After(over)] {
                self.hover_target(HoverTarget::Tab(t), false, |_| (String::new(), false), cx);
            }
            return;
        }
        self.hover_target(
            HoverTarget::Tab(target),
            true,
            |this| match this.resolve_tab(target) {
                Resolution::Allowed(plan) => (plan.label(), true),
                Resolution::Refused(r) => (r.text(), false),
            },
            cx,
        );
    }
    /// A tab drag moves over a side of the Split View shown.
    pub(super) fn side_hover(
        &mut self,
        side: Side,
        event: &DragMoveEvent<TabDrag>,
        cx: &mut Context<Self>,
    ) {
        let target = TabTarget::Side(side);
        self.hover_target(
            HoverTarget::Tab(target),
            event.bounds.contains(&event.event.position),
            |this| match this.resolve_tab(target) {
                Resolution::Allowed(plan) => (plan.label(), true),
                Resolution::Refused(r) => (r.text(), false),
            },
            cx,
        );
    }
    /// A tab dropped on tab `over` (the half last hovered) or on a side of the split.
    pub(super) fn drop_tab(&mut self, target: TabTarget, cx: &mut Context<Self>) {
        let target = match (target, self.dnd.hover.as_ref().map(|h| h.target)) {
            (TabTarget::Before(t), Some(HoverTarget::Tab(TabTarget::After(h)))) if h == t => {
                TabTarget::After(t)
            }
            (t, _) => t,
        };
        let resolution = self.resolve_tab(target);
        let Some(DragKind::Tab(_)) = self.dnd.tracker.drop() else {
            return self.drag_ended(DragEnd::Cancelled, None, cx);
        };
        self.run_tab_plan(resolution, cx);
    }
    /// The one command behind a tab drop, Move Tab Left / Right and the tab menu's moves.
    pub(super) fn run_tab_plan(&mut self, resolution: Resolution<TabPlan>, cx: &mut Context<Self>) {
        match resolution {
            Resolution::Allowed(TabPlan::Move { tab, to }) => {
                self.drag_ended(DragEnd::Dropped, None, cx);
                // Through the one routine that changes the workspace (it saves the session).
                let _ = self.shell_go(cx, |w| w.move_tab(tab, to));
                self.status("Tab moved", false, cx);
            }
            Resolution::Allowed(TabPlan::Place { tab, side, .. }) => {
                self.drag_ended(DragEnd::Dropped, None, cx);
                self.place_in_split(tab, side, cx);
                self.status(
                    match side {
                        Side::Left => "Shown on the left of the Split View",
                        Side::Right => "Shown on the right of the Split View",
                    },
                    false,
                    cx,
                );
            }
            Resolution::Refused(refusal) => self.drag_ended(DragEnd::Refused, Some(&refusal), cx),
        }
    }
    /// `tab.move_left` / `tab.move_right` and the tab menu: one place within its group.
    pub(super) fn move_tab_step(&mut self, tab: TabId, right: bool, cx: &mut Context<Self>) {
        let resolution = dnd::tab_step(&self.shell.workspace, tab, right);
        self.run_tab_plan(resolution, cx);
    }

    // ---- files from the operating system ---------------------------------------------------

    fn dropped(paths: &ExternalPaths) -> Vec<DroppedPath> {
        paths
            .paths()
            .iter()
            .map(|p| DroppedPath {
                is_dir: p.is_dir(),
                path: p.clone(),
            })
            .collect()
    }
    fn add_busy(&self) -> bool {
        self.add.open && !self.add_can_take_files()
    }
    /// Files from the operating system move over the window.
    pub(super) fn files_hover(
        &mut self,
        event: &DragMoveEvent<ExternalPaths>,
        cx: &mut Context<Self>,
    ) {
        let paths = Self::dropped(event.drag(cx));
        if self.dnd.tracker.active().is_none() {
            let _ = self.drag_started(DragKind::Files(paths.len()), cx);
        }
        let inside = event.bounds.contains(&event.event.position);
        let busy = self.add_busy();
        self.hover_target(
            HoverTarget::Files,
            inside,
            |_| match dnd::resolve_files(&paths, busy) {
                Resolution::Allowed(route) => (dnd::files_label(&route), true),
                Resolution::Refused(r) => (r.text(), false),
            },
            cx,
        );
    }
    /// Files dropped on the window (outside the targets that take them for their own use):
    /// Add Papers opens with them for its review. Nothing is copied, moved or sent here.
    pub(super) fn drop_files(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dnd.tracker.drop();
        let dropped = Self::dropped(paths);
        match dnd::resolve_files(&dropped, self.add_busy()) {
            Resolution::Allowed(route) => {
                self.drag_ended(DragEnd::Dropped, None, cx);
                self.status(dnd::files_label(&route), false, cx);
                // The dialog routes them again (the same `route_files`) and shows its review.
                let files = dropped.into_iter().map(|d| d.path).collect();
                self.add_open_with_paths(files, window, cx);
            }
            Resolution::Refused(refusal) => self.drag_ended(DragEnd::Refused, Some(&refusal), cx),
        }
    }
    /// The banner over the window while files from the operating system are dragged over it.
    pub(super) fn files_banner(&self) -> Option<Div> {
        let hover = self
            .dnd
            .hover
            .as_ref()
            .filter(|h| h.target == HoverTarget::Files)?;
        let (fg, bg) = if hover.allowed {
            (tok().accent_text, tok().accent_soft)
        } else {
            (tok().danger, tok().danger_soft)
        };
        Some(
            div()
                .absolute()
                .top(px(dims().toolbar_height + 8.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .px_3()
                        .py_2()
                        .rounded(px(RADIUS.md))
                        .border_1()
                        .border_color(rgb(fg))
                        .bg(rgb(bg))
                        .text_color(rgb(fg))
                        .shadow(shadow_of(crate::ui::theme::Elevation::Floating))
                        .child(if hover.allowed {
                            format!("✓ {}", hover.label)
                        } else {
                            format!("⊘ {}", hover.label)
                        }),
                ),
        )
    }
}

/// The decorations of a hovered drop target: accent when the drop would act, danger when it
/// would be refused.
pub(super) fn drop_highlight<E: Styled>(el: E, state: Option<bool>) -> E {
    match state {
        Some(true) => el.bg(rgb(tok().accent_soft)),
        Some(false) => el
            .bg(rgb(tok().danger_soft))
            .cursor(CursorStyle::OperationNotAllowed),
        None => el,
    }
}

#[cfg(test)]
mod tests {
    use super::super::palette_ui::CONNECTED;
    use crate::commands::{shell_commands, shell_ids as sh};

    /// The keyboard path of a tab drag reaches `dispatch`: registered, and connected in the
    /// palette (so none shows as "not available here").
    #[test]
    fn the_tab_move_commands_are_registered_and_connected() {
        for id in [sh::MOVE_TAB_LEFT, sh::MOVE_TAB_RIGHT] {
            assert!(shell_commands().iter().any(|c| c.id == id), "{id}");
            assert!(CONNECTED.contains(&id), "{id}");
        }
    }
}
