//! #94 (M6-11) the PDF workspace: PDF tabs as object tabs. The active PDF tab draws the
//! viewer in the main pane, with the outline beside the pages and the annotation sidebar in
//! the Inspector's place (ADR §2 ⑧); inactive PDF tabs keep their view state only. Opening a
//! PDF from anywhere (the Inspector, a search hit, an annotation, a `paper://` link, a row
//! double-click) goes through `open_pdf`, so every path reuses the tab of that attachment and
//! records the jump in that tab's page history. Rules: `crate::shell::pdf`; ADR §22.
use super::*;
use crate::shell::{ObjectRef, OpenMode, PdfRef, TabId, pdf::FocusMode, split::Side};

/// Width of the outline beside the pages (wireframe `pdf-dark.svg`).
const OUTLINE_WIDTH: f32 = 200.;

/// Window-wide PDF workspace state (not saved: the per-tab state is in `Tab::view`).
pub(super) struct PdfWorkspace {
    /// Focus mode: hides the navigation, the outline and the sidebar of one PDF tab.
    pub(super) focus: FocusMode,
    /// The outline beside the pages (shown when the document has one).
    pub(super) outline_open: bool,
    /// The sidebar lists the current page's annotations only (else the whole PDF's).
    pub(super) sidebar_page_only: bool,
    /// Outlines read with the first page of each document this session (cleared when the
    /// window closes; a document without bookmarks has an empty list).
    pub(super) outlines: HashMap<AttachmentId, Vec<crate::shell::pdf::OutlineRow>>,
    /// "Open PDF" for a paper whose attachments were still loading.
    pub(super) pending_open: Option<crate::shell::pdf::PendingOpen>,
    /// File names of attachments seen this session, for PDF tab titles and breadcrumbs
    /// (display only: the saved session keeps IDs).
    pub(super) names: HashMap<AttachmentId, String>,
    /// A PDF was opened: the pages take the keyboard on the next frame (opening can happen
    /// outside a window update, e.g. when a paper's attachments arrive).
    pub(super) focus_viewer: bool,
    /// #95 scroll sync between the two panes of the split shown (positions of the last frame).
    pub(super) sync: crate::shell::split::ScrollSync,
    /// #95 PDF attachments of each paper as last listed this session (the form's paper, and
    /// the papers of Split View panes): a pane whose attachment is not listed any more shows
    /// "no longer attached", whichever pane has the form.
    pub(super) attached: HashMap<PaperId, Vec<AttachmentId>>,
    /// #95 papers whose annotations were asked for to draw an unfocused split pane.
    pub(super) notes_requested: std::collections::HashSet<PaperId>,
}

impl Default for PdfWorkspace {
    fn default() -> Self {
        Self {
            focus: FocusMode::default(),
            outline_open: true,
            sidebar_page_only: false,
            outlines: HashMap::new(),
            pending_open: None,
            names: HashMap::new(),
            focus_viewer: false,
            sync: Default::default(),
            attached: HashMap::new(),
            notes_requested: std::collections::HashSet::new(),
        }
    }
}

impl LibraryView {
    /// The focused pane of the active tab shown without a route over it: a PDF tab's only
    /// pane, or (#95) a Split View's focused side. Everything that acts on "the open PDF"
    /// (commands, find, annotations, jumps, the sidebar) acts on this pane only.
    pub(super) fn active_pane(&self) -> Option<(TabId, Side, PdfRef)> {
        if self.shell.route.is_some() {
            return None;
        }
        let tab = self.shell.workspace.active();
        tab.focused_pane().map(|(side, pdf)| (tab.id, side, pdf))
    }
    /// The active tab's focused PDF (see `active_pane`), without the side.
    pub(super) fn active_pdf(&self) -> Option<(TabId, PdfRef)> {
        self.active_pane().map(|(tab, _, pdf)| (tab, pdf))
    }
    /// #95 the active tab is a Split View shown without a route over it.
    pub(super) fn active_split(&self) -> Option<(TabId, PdfRef, PdfRef)> {
        if self.shell.route.is_some() {
            return None;
        }
        let tab = self.shell.workspace.active();
        match tab.object {
            ObjectRef::Split { left, right } => Some((tab.id, left, right)),
            _ => None,
        }
    }
    /// The viewer is drawing the active PDF tab's focused pane (what "a PDF is open" means
    /// for commands).
    pub(super) fn pdf_shown(&self) -> bool {
        match (self.active_pane(), &self.viewer) {
            (Some((tab, side, pdf)), Some(v)) => v.is_pane(
                tab,
                side,
                pdf.attachment,
                self.shell.workspace.active().pane_epoch(),
            ),
            _ => false,
        }
    }
    /// PR #121 review: whether annotation writes (and their undo / redo) may run now. Outside
    /// a PDF tab they act on the paper the Inspector shows, as before; in a PDF tab only once
    /// that tab's paper is the one loaded (form, annotation list and history).
    pub(super) fn pdf_tab_writable(&self) -> bool {
        match self.active_pdf() {
            None => true,
            Some((_, pdf)) => {
                let loaded = self
                    .ann
                    .history
                    .paper()
                    .filter(|p| self.editor.as_ref().map(|e| e.id) == Some(*p));
                crate::shell::pdf::pdf_action_paper(
                    crate::shell::pdf::PdfAction::Writes,
                    pdf.paper,
                    loaded,
                )
                .is_some()
            }
        }
    }
    /// PR #121 review: a page jump for the active PDF tab showing `attachment` (nothing when
    /// another tab or document is shown); it belongs to that tab only.
    pub(super) fn request_jump(&mut self, attachment: AttachmentId, page: u32) {
        // #95 the focused pane's (a Split View's other pane never takes it).
        self.pending_jump = self
            .active_pane()
            .filter(|(_, _, pdf)| pdf.attachment == attachment)
            .map(|(tab, side, _)| crate::shell::pdf::PendingJump {
                tab,
                side,
                attachment,
                page,
            });
    }
    /// Focus mode is on for the tab shown now.
    pub(super) fn focus_mode(&self) -> bool {
        self.active_pdf()
            .is_some_and(|(tab, _)| self.shell.pdf.focus.hides_panes(tab))
    }
    /// Show `pdf` in its tab (reused, ADR §6.2) and, with `page`, jump there once the
    /// document is ready; the jump is a step of that tab's page history.
    pub(super) fn open_pdf(
        &mut self,
        pdf: PdfRef,
        page: Option<u32>,
        mode: OpenMode,
        cx: &mut Context<Self>,
    ) {
        self.remember_names();
        // #95 a Split View that shows this PDF keeps it: the pane showing it (the focused one
        // first) takes the keyboard and the jump, instead of a separate PDF tab.
        let pane = self.active_split().and_then(|(tab, left, right)| {
            self.shell
                .workspace
                .tab(tab)
                .and_then(|t| t.split_view())
                .and_then(|view| view.side_showing(left, right, pdf))
        });
        match pane {
            Some(side) if mode != OpenMode::NewTab => self.focus_split_side(side, cx),
            _ => self.shell_open(ObjectRef::Pdf(pdf), mode, cx),
        }
        if self.active_pdf().is_some_and(|(_, p)| p == pdf) {
            if let Some(page) = page {
                self.request_jump(pdf.attachment, page);
            }
            self.shell.pdf.focus_viewer = true;
        }
        cx.notify();
    }
    /// Render-time half of `open_pdf`: give the pages the keyboard.
    pub(super) fn focus_opened_pdf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shell.pdf.focus_viewer && self.pdf_shown() {
            self.shell.pdf.focus_viewer = false;
            self.focus_layout = (self.screen, self.settings.details_tab.clone());
            let focus = self.viewer_focus.clone();
            window.defer(cx, move |window, cx| focus.focus(window, cx));
        } else if self.shell.pdf.focus_viewer && self.active_pdf().is_none() {
            self.shell.pdf.focus_viewer = false;
        }
    }
    /// "Open PDF" for a paper: `attachment`, else the first PDF. A paper without a PDF opens
    /// its Paper tab, which says that no PDF is attached (#94). When the paper's attachments
    /// are not loaded yet, the paper is shown and the choice is made when they arrive.
    pub(super) fn open_paper_pdf(
        &mut self,
        paper: PaperId,
        attachment: Option<AttachmentId>,
        cx: &mut Context<Self>,
    ) {
        if let Some(attachment) = attachment {
            return self.open_pdf(PdfRef { paper, attachment }, None, OpenMode::Reuse, cx);
        }
        if self.host.paper == Some(paper) && !self.busy(Lane::Attachments) {
            let first = self.host.attachments.first().map(|(a, _)| a.id);
            match first {
                Some(attachment) => {
                    self.open_pdf(PdfRef { paper, attachment }, None, OpenMode::Reuse, cx)
                }
                None => {
                    self.open_paper_tab_for(paper, cx);
                    // The Paper tab says so at the top; its Attachments section is open.
                    if self
                        .inspector
                        .sections
                        .open(crate::inspector::Section::Attachments)
                    {
                        self.session_changed();
                    }
                    self.status(
                        "No PDF is attached to this paper — its page is open instead",
                        false,
                        cx,
                    );
                }
            }
            return;
        }
        // Not loaded yet: show the paper (it loads its attachments) and decide then, if the
        // window still shows that navigation (PR #121 review).
        if self.editor.as_ref().map(|p| p.id) != Some(paper) {
            self.open_paper_tab_for(paper, cx);
        }
        let tab = self.shell.workspace.active();
        self.shell.pdf.pending_open = Some(crate::shell::pdf::PendingOpen::new(
            paper,
            tab.id,
            tab.object.clone(),
        ));
        self.status("Opening the PDF…", false, cx);
    }
    /// The open paper's attachments arrived: finish a pending "Open PDF", and point the
    /// Inspector's attachment choice at the PDF tab's document.
    pub(super) fn pdf_attachments_loaded(&mut self, cx: &mut Context<Self>) {
        for (a, _) in &self.host.attachments {
            self.shell.pdf.names.insert(a.id, a.original_name.clone());
        }
        if let Some(paper) = self.host.paper
            && !self.busy(Lane::Attachments)
        {
            let ids = self.host.attachments.iter().map(|(a, _)| a.id).collect();
            self.shell.pdf.attached.insert(paper, ids);
        }
        if let Some((_, pdf)) = self.active_pdf()
            && self.host.paper == Some(pdf.paper)
            && self
                .host
                .attachments
                .iter()
                .any(|(a, _)| a.id == pdf.attachment)
        {
            self.host.selected = Some(pdf.attachment);
        }
        // Any attachment list settles it: this paper's (open it if the window still shows the
        // navigation that asked), or another paper's (the editor moved on: drop it).
        if let Some(pending) = self.shell.pdf.pending_open.take() {
            let tab = self.shell.workspace.active();
            let wanted = self.host.paper == Some(pending.paper)
                && pending.still_wanted(tab.id, &tab.object, self.shell.route.is_some());
            if wanted {
                self.open_paper_pdf(pending.paper, None, cx);
            } else if self.host.paper != Some(pending.paper)
                && self.shell.loads.expected() == Some(pending.paper)
            {
                // The previous paper's list, while the paper asked for is still loading.
                self.shell.pdf.pending_open = Some(pending);
            }
        }
    }
    /// The page field, the outline, first / last page: a jump Back can undo.
    pub(super) fn viewer_jump_recorded(&mut self, page: u32, cx: &mut Context<Self>) {
        if let Some(v) = &mut self.viewer {
            v.jump_recorded(page);
            self.session_changed();
        }
        cx.notify();
    }
    /// ⌥← / ⌥→: Back / Forward in the active PDF tab's page history (not the app-wide one).
    pub(super) fn page_history_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let moved = self.pdf_shown()
            && self
                .viewer
                .as_mut()
                .is_some_and(|v| v.history_step(forward));
        if moved {
            self.session_changed();
        } else {
            self.status(
                if forward {
                    "No later page in this PDF's history"
                } else {
                    "No earlier page in this PDF's history"
                },
                false,
                cx,
            );
        }
        cx.notify();
    }
    /// Focus mode on / off for the active PDF tab (ADR §9). Saved pane state is untouched.
    pub(super) fn toggle_focus_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((tab, _)) = self.active_pdf() else {
            return self.status("Focus mode is for PDF tabs", false, cx);
        };
        let on = self.shell.pdf.focus.toggle(tab);
        self.status(
            if on {
                "Focus mode: only the PDF is shown (same key or Exit focus to leave)"
            } else {
                "Focus mode off"
            },
            false,
            cx,
        );
        self.viewer_focus.focus(window, cx);
        cx.notify();
    }
    pub(super) fn toggle_outline(&mut self, cx: &mut Context<Self>) {
        self.shell.pdf.outline_open = !self.shell.pdf.outline_open;
        cx.notify();
    }

    // ---- drawing -------------------------------------------------------------------------

    /// ⑦ A PDF tab: the viewer (with its outline), or why the PDF cannot be shown.
    pub(super) fn pdf_tab(
        &mut self,
        pdf: PdfRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // The attachment was removed while the tab was open (its paper's list says so).
        if self.pane_detached(pdf) {
            return self.detached_pane(pdf, cx);
        }
        self.viewer_panel(window, cx)
    }
    /// #95 whether `pdf` is no longer one of its paper's attachments: from the form's list
    /// when that paper is the one loaded, else from the list last read for it this session.
    /// Unknown (never listed) is not "detached".
    pub(super) fn pane_detached(&self, pdf: PdfRef) -> bool {
        if self.host.paper == Some(pdf.paper) {
            // Still loading: unknown until the list arrives (never a stale "detached").
            return !self.busy(Lane::Attachments)
                && !self
                    .host
                    .attachments
                    .iter()
                    .any(|(a, _)| a.id == pdf.attachment);
        }
        self.shell
            .pdf
            .attached
            .get(&pdf.paper)
            .is_some_and(|ids| !ids.contains(&pdf.attachment))
    }
    /// "This PDF is no longer attached" with the way to its paper (a PDF tab, or one pane).
    pub(super) fn detached_pane(&self, pdf: PdfRef, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .child(
                empty_state(
                    "pdf-detached",
                    Icon::FileText,
                    "This PDF is no longer attached to the paper.",
                )
                .hint("The paper and its other attachments are unaffected.")
                .build(),
            )
            .child(
                button("pdf-detached-paper", "Open paper", true).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.shell_open(ObjectRef::Paper(pdf.paper), OpenMode::Reuse, cx)
                    },
                )),
            )
            .into_any_element()
    }

    /// The outline beside the pages: one row per bookmark, indented by depth; the current
    /// section is marked; a click (or ↩ on the focused row) jumps there (a page-history step).
    pub(super) fn outline_panel(
        &self,
        attachment: AttachmentId,
        current: u32,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.shell.pdf.outline_open || self.focus_mode() {
            return None;
        }
        let rows = self.shell.pdf.outlines.get(&attachment);
        let section = rows.and_then(|r| crate::shell::pdf::current_section(r, current));
        let body: Vec<AnyElement> = match rows {
            None => vec![hint("Reading the outline…").into_any_element()],
            Some(rows) if rows.is_empty() => {
                vec![hint("This PDF has no outline.").into_any_element()]
            }
            Some(rows) => rows
                .iter()
                .enumerate()
                .map(|(i, row)| {
                    let page = row.page;
                    let chosen = section == Some(i);
                    let label = row.title.clone();
                    div()
                        .id(("outline-row", i))
                        .flex()
                        .items_start()
                        .gap_1()
                        .pl(px(6. + 12. * f32::from(row.depth.min(6))))
                        .pr_1()
                        .py(px(dims().item_py))
                        .rounded(px(RADIUS.md))
                        .tab_index(0)
                        .role(Role::TreeItem)
                        .aria_label(label.clone())
                        .aria_selected(chosen)
                        .focus_visible(crate::ui::components::focus_style)
                        .when(chosen, |el| {
                            el.bg(rgb(tok().accent_soft))
                                .text_color(rgb(tok().accent_text))
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(page.is_some() && !chosen, |el| {
                            el.cursor_pointer().hover(|s| s.bg(rgb(tok().nav_hover)))
                        })
                        .when(page.is_none(), |el| el.text_color(rgb(tok().muted)))
                        .text_size(px(dims().font_small))
                        .child(div().flex_1().min_w_0().child(label))
                        .when_some(page, |el, p| {
                            el.child(hint(format!("{}", p + 1)).flex_none())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.viewer_jump_recorded(p, cx);
                                    this.viewer_focus.focus(window, cx);
                                }))
                        })
                        .into_any_element()
                })
                .collect(),
        };
        Some(
            div()
                .id("pdf-outline")
                .w(px(OUTLINE_WIDTH))
                .flex_shrink_0()
                .h_full()
                .min_h_0()
                .overflow_y_scroll()
                .role(Role::Tree)
                .aria_label("Outline")
                .key_context(crate::ui::shortcuts::contexts::TREE)
                .on_action(|_: &crate::ui::components::FocusNext, window, cx| window.focus_next(cx))
                .on_action(|_: &crate::ui::components::FocusPrevious, window, cx| {
                    window.focus_prev(cx)
                })
                .bg(rgb(tok().surface))
                .border_r_1()
                .border_color(rgb(tok().border))
                .p_2()
                .flex()
                .flex_col()
                .gap(px(1.))
                .child(section_header("Outline"))
                .children(body),
        )
    }

    /// ⑧ The annotation sidebar of a PDF tab (in the Inspector's place): the same list and
    /// state as the Inspector's Notes & annotations section, for this PDF, optionally only the
    /// page being read.
    pub(super) fn pdf_sidebar(
        &self,
        pdf: PdfRef,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let page = self
            .viewer
            .as_ref()
            .filter(|v| v.attachment_id() == pdf.attachment)
            .map(|v| v.shown_page());
        let page_only = self.shell.pdf.sidebar_page_only;
        let loading = self.editor.as_ref().map(|p| p.id) != Some(pdf.paper);
        let body = if loading {
            loading_state("pdf-sidebar-loading", "Loading annotations…").into_any_element()
        } else {
            self.notes_tab(Some((pdf.attachment, page.filter(|_| page_only))), cx)
                .into_any_element()
        };
        div()
            .id("pdf-sidebar")
            .track_focus(&self.shell.inspector_focus)
            .role(Role::Complementary)
            .aria_label("Annotations")
            .w(px(width))
            .flex_shrink_0()
            .h_full()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(rgb(tok().surface))
            .border_l_1()
            .border_color(rgb(tok().border))
            .child(
                toolbar("pdf-sidebar-bar", "Annotations", Edge::Top)
                    .px_2()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Annotations"),
                    )
                    .child(
                        segmented("pdf-sidebar-filter", "Show annotations of")
                            .child(tab("pdf-sidebar-page", "Page", page_only).build().on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.shell.pdf.sidebar_page_only = true;
                                    cx.notify();
                                }),
                            ))
                            .child(tab("pdf-sidebar-all", "All", !page_only).build().on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.shell.pdf.sidebar_page_only = false;
                                    cx.notify();
                                }),
                            )),
                    ),
            )
            .child(
                div()
                    .id("pdf-sidebar-list")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .p_3()
                    // Cards wrap their text inside the sidebar's width.
                    .child(div().w_full().min_w_0().child(body)),
            )
    }
}
