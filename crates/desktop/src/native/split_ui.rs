//! #95 (M6-12) Split View: two PDF panes side by side in one tab (`ObjectRef::Split`). Each
//! pane is a full viewer (page, zoom, rotation, page history and find of its own); both draw
//! from the window's one render cache. The focused pane (`LibraryView::viewer`) has the
//! keyboard, the find bar, the annotation bar and the form: its paper is the one loaded, so
//! annotation writes and their undo only ever reach that pane's paper (`pdf_tab_writable`).
//! The other pane (`split_peer`) is drawn with its own viewer, focus handle and page field
//! swapped into place; any press in it moves the focus there first. Rules: `crate::shell::split`;
//! ADR §23.
use super::pdf_viewer_ui::PaneRole;
use super::*;
use crate::shell::{
    ObjectRef, PdfRef, TabError, TabId,
    split::{Side, SplitView, pane_pdf, partner},
};

impl LibraryView {
    /// The split shown now and its state.
    fn shown_split(&self) -> Option<(TabId, PdfRef, PdfRef, SplitView)> {
        let (tab, left, right) = self.active_split()?;
        let view = self.shell.workspace.tab(tab)?.split_view()?;
        Some((tab, left, right, view))
    }
    /// A file name for a pane or a split's title: the attachment's file, else its paper.
    pub(super) fn pdf_label(&self, pdf: PdfRef) -> String {
        self.shell
            .pdf
            .names
            .get(&pdf.attachment)
            .cloned()
            .unwrap_or_else(|| format!("{} (PDF)", self.paper_name(pdf.paper)))
    }

    // ---- opening ---------------------------------------------------------------------------

    /// `pdf.split` / `pdf.split_same`: a Split View of the active PDF tab (left, where that
    /// tab is) and — unless `same` — the PDF tab used before it (right, where that tab is);
    /// with no other PDF tab open, or with `same`, the same PDF on both sides (to compare two
    /// places of one paper). An open split of the same pair is reused (ADR §6.2).
    pub(super) fn open_split(&mut self, same: bool, cx: &mut Context<Self>) {
        let Some((tab, pdf)) = self.active_pdf() else {
            return self.status("Open a PDF tab first", true, cx);
        };
        if self.active_split().is_some() {
            return self.status("This tab is already a Split View", false, cx);
        }
        // Both sides start where their tabs are now.
        self.capture_pdf_view();
        let view_of = |this: &Self, id: TabId| {
            this.shell
                .workspace
                .tab(id)
                .and_then(|t| t.view.pdf.clone())
                .unwrap_or_default()
        };
        let left_view = view_of(self, tab);
        let (right, right_view) = match (same, partner(&self.shell.workspace, tab)) {
            (false, Some((other, other_pdf))) => (other_pdf, view_of(self, other)),
            _ => (pdf, left_view.clone()),
        };
        let view = SplitView {
            left: left_view,
            right: right_view,
            ..SplitView::default()
        };
        self.remember_names();
        if let Err(TabError::Full) = self.shell_go(cx, |w| w.open_split(pdf, right, view)) {
            return self.status(
                format!(
                    "{} tabs are open. Close a tab (⌘W) first",
                    crate::shell::MAX_TABS
                ),
                true,
                cx,
            );
        }
        self.request_pane_attachments(right);
        self.shell.pdf.focus_viewer = true;
        let text = if right == pdf {
            format!(
                "Split View: {} twice — each side has its own page and zoom",
                self.pdf_label(pdf)
            )
        } else {
            format!(
                "Split View: {} | {}",
                self.pdf_label(pdf),
                self.pdf_label(right)
            )
        };
        self.status(text, false, cx);
    }
    /// The tab menu's "Split View with Current PDF": the active PDF tab (left) beside the PDF
    /// of tab `other` (right), each where its tab is.
    pub(super) fn split_with_tab(&mut self, other: TabId, cx: &mut Context<Self>) {
        let Some((tab, pdf)) = self.active_pdf().filter(|_| self.active_split().is_none()) else {
            return self.status(
                "Show a PDF tab first, then choose the PDF to put beside it",
                true,
                cx,
            );
        };
        let Some(ObjectRef::Pdf(right)) = self.shell.workspace.tab(other).map(|t| t.object.clone())
        else {
            return self.status("Only a PDF tab can go beside it", true, cx);
        };
        self.capture_pdf_view();
        let view_of = |this: &Self, id: TabId| {
            this.shell
                .workspace
                .tab(id)
                .and_then(|t| t.view.pdf.clone())
                .unwrap_or_default()
        };
        let view = SplitView {
            left: view_of(self, tab),
            right: view_of(self, other),
            ..SplitView::default()
        };
        self.remember_names();
        if let Err(TabError::Full) = self.shell_go(cx, |w| w.open_split(pdf, right, view)) {
            return self.status(
                format!(
                    "{} tabs are open. Close a tab (⌘W) first",
                    crate::shell::MAX_TABS
                ),
                true,
                cx,
            );
        }
        self.request_pane_attachments(right);
        self.shell.pdf.focus_viewer = true;
    }
    /// #95 the hook M6-19 (#109) wires drag and drop to: show the PDF of tab `source` in pane
    /// `side` of the split shown now (where that tab is; the other pane is kept), and give that
    /// pane the focus. The tab menu's "Show in Left / Right Pane" uses it today. Nothing
    /// happens unless a split is shown and `source` is a PDF tab.
    pub(super) fn place_in_split(&mut self, source: TabId, side: Side, cx: &mut Context<Self>) {
        let Some((split, _, _)) = self.active_split() else {
            return self.status("Show a Split View first", true, cx);
        };
        let Some(t) = self.shell.workspace.tab(source) else {
            return;
        };
        let ObjectRef::Pdf(pdf) = t.object else {
            return self.status("Only a PDF tab can be shown in a Split View pane", true, cx);
        };
        self.capture_pdf_view();
        let view = self
            .shell
            .workspace
            .tab(source)
            .and_then(|t| t.view.pdf.clone())
            .unwrap_or_default();
        self.remember_names();
        let _ = self.shell_go(cx, |w| w.set_split_side(split, side, pdf, view));
        self.request_pane_attachments(pdf);
        self.shell.pdf.focus_viewer = true;
    }
    /// A pane's paper that is not the form's: list its attachments once, so the pane can say
    /// when its PDF is no longer attached and the title has its file name.
    fn request_pane_attachments(&mut self, pdf: PdfRef) {
        if self.host.paper != Some(pdf.paper) && !self.shell.pdf.attached.contains_key(&pdf.paper) {
            self.shell_call(shell_ui::ShellOp::Attachments(pdf.paper));
        }
    }

    // ---- focus and sync --------------------------------------------------------------------

    /// Give pane `side` of the split shown the keyboard, the find bar, the annotation bar and
    /// the form. The pane that loses it keeps its find (marked, searched again when it gets
    /// the focus back) and draws its paper's annotations from the last list read (the form's
    /// list, kept when the form leaves that paper: `reset_annotations`). When the
    /// panes show different papers the form loads the newly focused pane's paper; until it
    /// has, annotation writes are refused (`pdf_tab_writable`), as in a PDF tab.
    pub(super) fn focus_split_side(&mut self, side: Side, cx: &mut Context<Self>) {
        let Some((tab, _, _, view)) = self.shown_split() else {
            return;
        };
        if view.focus == side {
            return;
        }
        self.park_find(cx);
        self.capture_pdf_view();
        let _ = self.shell.workspace.update_split(tab, |s| s.focus = side);
        self.sync_viewer();
        self.unpark_find(cx);
        self.reconcile_focused_paper(cx);
        self.action_focus = crate::commands::Focus::Pdf;
        self.session_changed();
        cx.notify();
    }
    /// A control of pane `(tab, side)` was used (a click that the press did not route, or the
    /// keyboard: Tab into the other side's toolbar, then ↩ / Space): that side gets the focus
    /// first, so the control acts on its own side. No-op for a PDF tab or the focused side.
    pub(super) fn ensure_pane(&mut self, (tab, side): (TabId, Side), cx: &mut Context<Self>) {
        if self
            .shown_split()
            .is_some_and(|(t, _, _, view)| t == tab && view.focus != side)
        {
            self.focus_split_side(side, cx);
        }
    }
    /// The other side gets the focus (no keyboard move; the caller acts next).
    pub(super) fn focus_other_side(&mut self, cx: &mut Context<Self>) {
        if let Some((_, _, _, view)) = self.shown_split() {
            self.focus_split_side(view.focus.other(), cx);
        }
    }
    /// #95 (PR #122 review) the one routine every change of the focused pane ends in — a
    /// focus move inside a split (`focus_split_side`) and every workspace change that alters
    /// `Tab::shown_key` (another tab, another object, or only another focused side: Swap
    /// sides, Close split, a PDF put into a side; `shell_go` → `enter_active`). Work started
    /// for the pane that was focused is invalidated first and unconditionally — the paper
    /// load (`PaperLoads::navigated`), an Open PDF or a hit / link waiting for attachments —
    /// then the form shows the focused pane's paper (loaded if needed; until then annotation
    /// writes are refused, `pdf_tab_writable`) and its attachment is the chosen one. The paper
    /// left keeps its latest annotation list for the pane that still shows it, on every path
    /// (`show_paper` → `reset_annotations` → `PaperNotes::open_paper`).
    pub(super) fn reconcile_focused_paper(&mut self, cx: &mut Context<Self>) {
        self.shell.loads.navigated();
        self.shell.pdf.pending_open = None;
        self.find_search.open = None;
        let Some((_, pdf)) = self.shell.workspace.active().focused_pane() else {
            return;
        };
        if self.editor.as_ref().map(|p| p.id) != Some(pdf.paper) {
            self.show_paper(pdf.paper, cx);
        }
        if self.host.paper == Some(pdf.paper)
            && self
                .host
                .attachments
                .iter()
                .any(|(a, _)| a.id == pdf.attachment)
        {
            self.host.selected = Some(pdf.attachment);
        }
    }
    /// `pdf.split_other_pane` (⌥⌘O): the other pane, with the keyboard on its pages.
    pub(super) fn focus_other_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, _, _, view)) = self.shown_split() else {
            return self.status("Open a Split View first", true, cx);
        };
        self.focus_split_side(view.focus.other(), cx);
        self.viewer_focus.focus(window, cx);
    }
    /// `pdf.split_sync` (⌥⌘S): scroll sync on or off for the split shown (saved with it).
    pub(super) fn toggle_split_sync(&mut self, cx: &mut Context<Self>) {
        let Some((tab, _, _, view)) = self.shown_split() else {
            return self.status("Open a Split View first", true, cx);
        };
        let on = !view.sync;
        let _ = self.shell.workspace.update_split(tab, |s| s.sync = on);
        // Positions are read afresh: turning it on keeps the panes' current offset.
        self.shell.pdf.sync.reset();
        self.status(
            if on {
                "Scroll sync on: scrolling one side scrolls the other by the same pages"
            } else {
                "Scroll sync off: each side scrolls on its own"
            },
            false,
            cx,
        );
        self.session_changed();
        cx.notify();
    }
    /// `pdf.split_swap`: the two PDFs trade sides (each keeps its page and zoom; the PDF with
    /// the keyboard keeps it).
    pub(super) fn swap_split_sides(&mut self, cx: &mut Context<Self>) {
        let Some((tab, _, _)) = self.active_split() else {
            return self.status("Open a Split View first", true, cx);
        };
        self.capture_pdf_view();
        let _ = self.shell_go(cx, |w| w.swap_split(tab));
        self.shell.pdf.focus_viewer = true;
    }
    /// `pdf.split_close`: this tab shows only the side with the keyboard (as a PDF tab, at its
    /// page and zoom); Back returns to the split.
    pub(super) fn close_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((tab, _, _)) = self.active_split() else {
            return self.status("Open a Split View first", true, cx);
        };
        self.capture_pdf_view();
        let _ = self.shell_go(cx, |w| w.unsplit(tab));
        self.viewer_focus.focus(window, cx);
    }
    /// The focused pane's find goes into its viewer while the other pane is focused.
    fn park_find(&mut self, cx: &mut Context<Self>) {
        let Some(v) = &mut self.viewer else { return };
        let mine = self.find.attachment == Some(v.attachment_id())
            && self.find.pane == Some((v.tab_id(), v.side()));
        if mine && (!self.find.query.is_empty() || self.find.open) {
            v.parked_find = Some(super::pdf_viewer_ui::ParkedFind {
                query: self.find.query.clone(),
                open: self.find.open,
                anchor: self.find.pages.get(self.find.current).map(|(p, _)| *p),
            });
        } else if self.find.open && self.find.attachment.is_none() {
            // The bar was open with nothing searched yet: it stays with this pane.
            v.parked_find = Some(super::pdf_viewer_ui::ParkedFind {
                query: String::new(),
                open: true,
                anchor: None,
            });
        }
        self.reset_find();
        self.find.open = false;
        self.find
            .input
            .update(cx, |f, cx| f.set_text(String::new(), cx));
    }
    /// The newly focused pane's parked find comes back (searched again from its match).
    fn unpark_find(&mut self, cx: &mut Context<Self>) {
        let Some((attachment, parked, shown)) = self.viewer.as_mut().and_then(|v| {
            let parked = v.parked_find.take()?;
            Some((v.attachment_id(), parked, v.shown_page()))
        }) else {
            return;
        };
        self.find.open = parked.open;
        let query = parked.query.clone();
        self.find
            .input
            .update(cx, |f, cx| f.set_text(query.clone(), cx));
        if !query.is_empty() {
            self.start_find(attachment, query, Some(parked.anchor.unwrap_or(shown)), cx);
        }
    }
    /// The annotations a pane draws: the form's list for the focused pane (as a PDF tab) and
    /// for a pane on the same paper; for a pane on another paper, the list last read for that
    /// paper (asked for once when there is none).
    pub(super) fn pane_annotations(
        &mut self,
        attachment: AttachmentId,
        tab: TabId,
        side: Side,
    ) -> Vec<cm_protocol::annotations::Annotation> {
        let focused = self
            .active_pane()
            .is_some_and(|(t, s, _)| t == tab && s == side);
        let paper = self
            .shell
            .workspace
            .tab(tab)
            .and_then(|t| pane_pdf(&t.object, side))
            .map(|p| p.paper);
        if focused || paper.is_none() || paper == self.ann.history.paper() {
            return self.ann.for_attachment(attachment).cloned().collect();
        }
        let paper = paper.expect("checked above");
        match self.shell.notes.get(&paper) {
            Some(list) => list
                .iter()
                .filter(|a| a.attachment_id == attachment)
                .cloned()
                .collect(),
            None => {
                if self.shell.pdf.notes_requested.insert(paper) {
                    self.shell_call(shell_ui::ShellOp::Annotations(paper));
                }
                vec![]
            }
        }
    }

    // ---- drawing ---------------------------------------------------------------------------

    /// ⑦ A Split View tab: the split's bar, then the two panes side by side (each with its
    /// own toolbar, the focused one with the annotation and find bars).
    pub(super) fn split_tab(
        &mut self,
        left: PdfRef,
        right: PdfRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.sync_viewer();
        // Tab (or anything else) moved the keyboard into the other pane: it becomes focused.
        if self.peer_focus.contains_focused(window, cx)
            && let Some((_, _, _, view)) = self.shown_split()
        {
            self.focus_split_side(view.focus.other(), cx);
        }
        self.prepare_panes(window, cx);
        let Some((_, _, _, view)) = self.shown_split() else {
            return div().into_any_element();
        };
        self.follow_scroll(view.sync, window, cx);
        let focus_mode = self.focus_mode();
        let mut panes: Vec<(Side, AnyElement)> = vec![];
        for (side, pdf) in [(Side::Left, left), (Side::Right, right)] {
            let focused = side == view.focus;
            let content = if self.pane_detached(pdf) {
                self.detached_pane(pdf, cx)
            } else if focused {
                self.pane_panel(PaneRole::SplitFocused, cx)
            } else {
                self.swap_peer();
                let el = self.pane_panel(PaneRole::SplitPeer, cx);
                self.swap_peer();
                el
            };
            panes.push((side, self.split_pane(side, pdf, focused, content, cx)));
        }
        let bar = toolbar("split-bar", "Split View", Edge::Top)
            .px_2()
            .gap_1()
            .child(icon(Icon::Columns, tok().muted))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Split View"))
            .child(div().flex_1())
            .child(
                Button::new("split-sync", "Sync scrolling")
                    .icon(if view.sync { Icon::Check } else { Icon::Square })
                    .toggle(view.sync)
                    .tip(Tip::command(crate::commands::pdf_ids::SPLIT_SYNC))
                    .build()
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.run_command(crate::commands::pdf_ids::SPLIT_SYNC, w, cx)
                    })),
            )
            .child(
                Button::new("split-swap", "Swap sides")
                    .ghost()
                    .tip(Tip::command(crate::commands::pdf_ids::SPLIT_SWAP))
                    .build()
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.run_command(crate::commands::pdf_ids::SPLIT_SWAP, w, cx)
                    })),
            )
            .child(
                Button::new("split-close", "Close split")
                    .ghost()
                    .tip(Tip::command(crate::commands::pdf_ids::SPLIT_CLOSE))
                    .build()
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.run_command(crate::commands::pdf_ids::SPLIT_CLOSE, w, cx)
                    })),
            )
            .child(
                Button::new("split-other", "Other side")
                    .ghost()
                    .tip(Tip::command(crate::commands::pdf_ids::SPLIT_OTHER_PANE))
                    .build()
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.run_command(crate::commands::pdf_ids::SPLIT_OTHER_PANE, w, cx)
                    })),
            )
            .child(toolbar_separator())
            .child(
                Button::new(
                    "split-focus-mode",
                    if focus_mode { "Exit focus" } else { "" },
                )
                .icon(if focus_mode {
                    Icon::Minimize
                } else {
                    Icon::Maximize
                })
                .aria_label(if focus_mode {
                    "Exit focus mode"
                } else {
                    "Focus mode"
                })
                .toggle(focus_mode)
                .tip(Tip::command(crate::commands::pdf_ids::FOCUS_MODE))
                .build()
                .on_click(cx.listener(|this, _, w, cx| {
                    this.run_command(crate::commands::pdf_ids::FOCUS_MODE, w, cx)
                })),
            )
            .when(!focus_mode, |el| {
                el.child(
                    Button::icon_only("split-sidebar-toggle", Icon::PanelRight, "Annotations")
                        .ghost()
                        .tip(Tip::command(crate::commands::shell_ids::TOGGLE_INSPECTOR))
                        .build()
                        .on_click(cx.listener(|this, _, w, cx| this.toggle_inspector(w, cx))),
                )
            });
        let mut row = div().flex_1().min_h_0().flex();
        for (i, (_, pane)) in panes.into_iter().enumerate() {
            if i == 1 {
                row = row.child(div().w(px(1.)).h_full().flex_none().bg(rgb(tok().border)));
            }
            row = row.child(pane);
        }
        div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .child(bar)
            .child(row)
            .into_any_element()
    }
    /// One side: its title (file — paper; the focused side marked) above its content. A press
    /// anywhere in the other side gives it the focus before the press does anything else.
    fn split_pane(
        &self,
        side: Side,
        pdf: PdfRef,
        focused: bool,
        content: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = match side {
            Side::Left => "split-left",
            Side::Right => "split-right",
        };
        let title = format!("{} — {}", self.pdf_label(pdf), self.paper_name(pdf.paper));
        let header = div()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .py(px(dims().item_py))
            .border_t_2()
            .border_color(rgb(if focused {
                tok().accent
            } else {
                tok().surface_alt
            }))
            .bg(rgb(if focused {
                tok().accent_soft
            } else {
                tok().surface_alt
            }))
            .text_size(px(dims().font_small))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .when(focused, |el| {
                        el.font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(tok().accent_text))
                    })
                    .child(title),
            )
            .child(hint(match side {
                Side::Left => "Left",
                Side::Right => "Right",
            }));
        div()
            .id(id)
            .flex_1()
            .min_w_0()
            .h_full()
            .min_h_0()
            .flex()
            .flex_col()
            .role(Role::Region)
            .aria_label(match side {
                Side::Left => "Left side of the Split View",
                Side::Right => "Right side of the Split View",
            })
            .when(!focused, |el| {
                el.capture_any_mouse_down(cx.listener(move |this, _: &MouseDownEvent, w, cx| {
                    this.focus_split_side(side, cx);
                    this.viewer_focus.focus(w, cx);
                }))
            })
            // #109 a PDF tab dragged here is shown in this side (`place_in_split`, the hook
            // #95 left for it); the side says what the drop would do while it is over it.
            .relative()
            .on_drag_move(cx.listener(
                move |this, e: &DragMoveEvent<super::dnd_ui::TabDrag>, _, cx| {
                    this.side_hover(side, e, cx)
                },
            ))
            .on_drop(cx.listener(move |this, _: &super::dnd_ui::TabDrag, _, cx| {
                this.drop_tab(crate::dnd::TabTarget::Side(side), cx)
            }))
            .child(header)
            .child(content)
            .children(self.side_drop_overlay(side))
            .into_any_element()
    }
    /// #109 over a side while a tab is dragged onto it: what the drop would do.
    fn side_drop_overlay(&self, side: Side) -> Option<Div> {
        let hover = self.dnd.hover.as_ref().filter(|h| {
            h.target == super::dnd_ui::HoverTarget::Tab(crate::dnd::TabTarget::Side(side))
        })?;
        let (fg, bg) = if hover.allowed {
            (tok().accent, tok().accent_soft)
        } else {
            (tok().danger, tok().danger_soft)
        };
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .border_2()
                .border_color(rgb(fg))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .px_3()
                        .py_2()
                        .rounded(px(RADIUS.md))
                        .bg(rgb(bg))
                        .text_color(rgb(fg))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if hover.allowed {
                            format!("✓ {}", hover.label)
                        } else {
                            format!("⊘ {}", hover.label)
                        }),
                ),
        )
    }
    /// Put the other pane's viewer, focus handle and page field in the focused pane's place
    /// (and back): `pane_panel` draws whichever is there.
    fn swap_peer(&mut self) {
        std::mem::swap(&mut self.viewer, &mut self.split_peer);
        std::mem::swap(&mut self.viewer_focus, &mut self.peer_focus);
        std::mem::swap(&mut self.page_input, &mut self.peer_page_input);
    }
    /// Scroll sync, once per frame: when exactly one side moved, the other follows by the
    /// same number of pages (`shell::split::ScrollSync`).
    fn follow_scroll(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        fn by_side(
            v: &Option<super::pdf_viewer_ui::Viewer>,
            side: Side,
        ) -> Option<&super::pdf_viewer_ui::Viewer> {
            v.as_ref().filter(|v| v.side() == side)
        }
        let pane =
            |side: Side| by_side(&self.viewer, side).or_else(|| by_side(&self.split_peer, side));
        let now = [Side::Left, Side::Right].map(|s| pane(s).and_then(|v| v.position()));
        let pages = [Side::Left, Side::Right].map(|s| pane(s).map_or(1, |v| v.page_total()));
        let Some((side, target)) = self.shell.pdf.sync.follow(now, pages, on) else {
            return;
        };
        for v in [&mut self.viewer, &mut self.split_peer]
            .into_iter()
            .flatten()
        {
            if v.side() == side {
                v.set_position(target);
            }
        }
        cx.on_next_frame(window, |_, _, cx| cx.notify());
    }
}

/// Whether `object` can be shown beside the active PDF (the tab menu's split entries).
pub(super) fn splittable(object: &ObjectRef) -> bool {
    matches!(object, ObjectRef::Pdf(_))
}

/// The pane-placing entries of a tab's menu (`shell_ui::tab_entries`): with a PDF tab shown,
/// "Split View with Current PDF" on another PDF tab; with a split shown, "Show in Left / Right
/// Pane" on a PDF tab (M6-19's drop targets do the same, `place_in_split`).
pub(super) fn split_menu_entries(
    active: &ObjectRef,
    active_id: TabId,
    target: &crate::shell::Tab,
) -> Vec<crate::menu::Entry<super::menu_ui::MenuAction>> {
    use crate::menu::Entry;
    if !splittable(&target.object) || target.id == active_id {
        return vec![];
    }
    match active {
        ObjectRef::Pdf(_) => vec![Entry::item(
            "Split View with Current PDF",
            super::menu_ui::MenuAction::SplitWith(target.id),
        )],
        ObjectRef::Split { .. } => vec![
            Entry::item(
                "Show in Left Side of Split View",
                super::menu_ui::MenuAction::PlaceInSplit(target.id, Side::Left),
            ),
            Entry::item(
                "Show in Right Side of Split View",
                super::menu_ui::MenuAction::PlaceInSplit(target.id, Side::Right),
            ),
        ],
        _ => vec![],
    }
}
