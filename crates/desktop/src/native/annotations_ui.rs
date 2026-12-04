//! #19 highlights, comments and notes: requests, undo/redo history and (#108) the Inspector's
//! Notes & annotations section.
use super::*;
use crate::annotations::{
    PaperHistory, PendingSelection, Step, StepOutcome, pending_selection, place_on_page, placement,
};
use cm_protocol::annotations::{
    Anchor, Annotation, AnnotationId, AnnotationKind, AnnotationPatch, AnnotationReply,
    AnnotationRequest, COLORS, Edit, NewAnnotation, Proposal, Source, pending_carry_over,
};
use cm_protocol::attachments::Cancellation;

/// What to do with a reply; replies bypass the single-ticket lanes like page renders.
/// Every op names the paper it was sent for: a reply that arrives after the person switched
/// papers must not touch the new paper's history, selection or proposal.
pub(super) enum AnnOp {
    List(PaperId),
    /// A new user edit: record it for undo, then refresh.
    Record(PaperId),
    RecordMany(PaperId),
    Undo(PaperId, Box<Edit>),
    Redo(PaperId, Box<Edit>),
    /// Serial of the search, so a cancelled search's late reply is ignored.
    Propose(PaperId, AnnotationId, u64),
}

pub(super) struct AnnotationState {
    pub(super) list: Vec<Annotation>,
    /// Open paper and its undo/redo history (one step in flight at a time).
    pub(super) history: PaperHistory,
    pub(super) selected: Option<AnnotationId>,
    pub(super) color: &'static str,
    pub(super) comment: Entity<TextInput>,
    pub(super) note: Entity<TextInput>,
    pub(super) note_open: bool,
    pub(super) proposal: Option<(AnnotationId, Option<Proposal>)>,
    /// The running position search (serial, cancellation).
    pub(super) search: Option<(u64, Cancellation)>,
    search_serial: u64,
    /// After an undo/redo, the next list refresh also refreshes the comment box.
    refresh_comment: bool,
    /// The open paper's list has arrived at least once (cleared when the paper changes).
    pub(super) loaded: bool,
    /// Annotation a search hit or deep link asked for, selected once the list is loaded.
    pending: Option<AnnotationId>,
}
impl AnnotationState {
    pub(super) fn new(cx: &mut Context<LibraryView>) -> Self {
        Self {
            list: vec![],
            history: PaperHistory::default(),
            selected: None,
            color: "yellow",
            comment: cx.new(|cx| TextInput::new("Comment", cx)),
            note: cx.new(|cx| TextInput::new("Note text", cx)),
            note_open: false,
            proposal: None,
            search: None,
            search_serial: 0,
            refresh_comment: false,
            loaded: false,
            pending: None,
        }
    }
    fn cancel_search(&mut self) {
        if let Some((_, cancel)) = self.search.take() {
            cancel.cancel();
        }
    }
    pub(super) fn for_attachment(&self, id: AttachmentId) -> impl Iterator<Item = &Annotation> {
        self.list.iter().filter(move |a| a.attachment_id == id)
    }
    pub(super) fn selected(&self) -> Option<&Annotation> {
        self.selected
            .and_then(|id| self.list.iter().find(|a| a.id == id))
    }
}

pub(super) fn page_of(a: &Annotation) -> Option<u32> {
    match a.anchor {
        Anchor::Resolved { page_index, .. } => Some(page_index),
        Anchor::Unresolved { .. } => None,
    }
}

impl LibraryView {
    /// Returns false when the request could not be queued (its reply will never arrive).
    pub(super) fn ann_send(&mut self, request: AnnotationRequest, op: AnnOp) -> bool {
        let sender = self.sender.clone();
        let sent = self.client.annotations(
            request,
            Box::new(move |result| {
                let _ = sender.send(Message {
                    lane: Lane::Pdf,
                    ticket: 0,
                    event: Event::Annotation(Box::new(op), result),
                });
            }),
        );
        if sent.is_err() {
            self.message = "Annotation service unavailable".into();
            self.error = true;
        }
        sent.is_ok()
    }
    /// Called whenever the open paper changes.
    pub(super) fn reset_annotations(&mut self) {
        let paper = self.editor.as_ref().map(|p| p.id);
        // #95 (PR #122 review) every change of the form's paper passes here, whatever started
        // it: a Split View pane that still shows the paper being left draws the list the form
        // read for it (with its latest edits) from now on.
        let workspace = &self.shell.workspace;
        let loaded = self.ann.loaded.then_some(self.ann.list.as_slice());
        if self
            .shell
            .notes
            .open_paper(&mut self.ann.history, paper, loaded, |left| {
                crate::shell::split::split_shows(workspace, left)
            })
        {
            self.ann.refresh_comment = false;
            self.ann.loaded = false;
            self.ann.pending = None;
            self.ann.selected = None;
            self.ann.proposal = None;
            self.ann.cancel_search();
            self.ann.list.clear();
        }
        if let Some(id) = paper {
            self.ann_send(AnnotationRequest::ForPaper(id), AnnOp::List(id));
        }
    }
    fn reload_annotations(&mut self) {
        if let Some(id) = self.ann.history.paper() {
            self.ann_send(AnnotationRequest::ForPaper(id), AnnOp::List(id));
        }
    }
    pub(super) fn annotation_reply(
        &mut self,
        op: AnnOp,
        result: Result<AnnotationReply, ServiceError>,
        cx: &mut Context<Self>,
    ) {
        let current = self.ann.history.paper();
        let mine = |paper: PaperId| current == Some(paper);
        match (op, result) {
            (AnnOp::List(paper), Ok(AnnotationReply::List(list))) => {
                if mine(paper) {
                    self.ann.list = list;
                    if self.ann.selected().is_none() {
                        self.ann.selected = None;
                    }
                    if std::mem::take(&mut self.ann.refresh_comment) {
                        let text = self
                            .ann
                            .selected()
                            .and_then(|a| a.comment.clone())
                            .unwrap_or_default();
                        self.ann.comment.update(cx, |f, cx| f.set_text(text, cx));
                    }
                    self.ann.loaded = true;
                    self.ann_resolve_pending(cx);
                }
            }
            // Late replies for another paper: the change is stored, but it is not part of
            // this paper's history.
            (AnnOp::Record(paper) | AnnOp::RecordMany(paper) | AnnOp::Propose(paper, ..), _)
                if !mine(paper) => {}
            (AnnOp::Record(paper), Ok(AnnotationReply::Edit(edit))) => {
                // #88 an annotation Undo toast always reverses the newest edit; any newer
                // edit makes older ones stale.
                self.toasts.remove_where(|u| *u == Undo::Annotation);
                if let Edit::Deleted(_) = edit.as_ref() {
                    self.toast(
                        ToastKind::Info,
                        "Annotation deleted",
                        Some(Undo::Annotation),
                        cx,
                    );
                }
                if let Edit::Created(a) = edit.as_ref() {
                    self.ann.pending = None;
                    self.ann.selected = Some(a.id);
                    let text = a.comment.clone().unwrap_or_default();
                    self.ann.comment.update(cx, |f, cx| f.set_text(text, cx));
                }
                self.ann.history.record(paper, *edit);
                self.reload_annotations();
            }
            (AnnOp::RecordMany(paper), Ok(AnnotationReply::Edits(edits))) => {
                let count = edits.len();
                // Same rule as a single edit: a delete toast's Undo reverses the newest
                // edit, so any newly recorded edit makes it stale (#88 review).
                if count > 0 {
                    self.toasts.remove_where(|u| *u == Undo::Annotation);
                }
                for edit in edits {
                    self.ann.history.record(paper, edit);
                }
                self.status(
                    if count == 0 {
                        "Nothing left to copy: those annotations are already on this PDF".into()
                    } else {
                        format!("Copied {count} annotation(s) as unresolved; place each from Notes")
                    },
                    false,
                    cx,
                );
                self.reload_annotations();
            }
            (AnnOp::Undo(paper, edit), result) => {
                self.history_reply(Step::Undo, paper, *edit, result.map(|_| ()), cx)
            }
            (AnnOp::Redo(paper, edit), result) => {
                self.history_reply(Step::Redo, paper, *edit, result.map(|_| ()), cx)
            }
            (AnnOp::Propose(_, id, serial), result) => {
                if self.ann.search.as_ref().is_some_and(|(s, _)| *s == serial) {
                    self.ann.search = None;
                    match result {
                        Ok(AnnotationReply::Proposal(proposal)) => {
                            self.ann.proposal = Some((id, proposal));
                            self.status("Search finished", false, cx);
                        }
                        Ok(_) => {}
                        Err(e) => self.status(format!("Search failed: {e}"), true, cx),
                    }
                }
            }
            (_, Err(e)) => {
                self.status(format!("Annotation change failed: {e}"), true, cx);
                self.reload_annotations();
            }
            _ => {}
        }
        cx.notify();
    }
    fn history_reply(
        &mut self,
        step: Step,
        paper: PaperId,
        edit: Edit,
        result: Result<(), ServiceError>,
        cx: &mut Context<Self>,
    ) {
        let error = result.as_ref().err().map(ToString::to_string);
        let (done, verb) = match step {
            Step::Undo => ("Undone", "undo"),
            Step::Redo => ("Redone", "redo"),
        };
        match self.ann.history.finish(step, paper, edit, result) {
            StepOutcome::Ignored => return,
            StepOutcome::Applied => {
                self.ann.refresh_comment = true;
                self.status(done, false, cx);
            }
            StepOutcome::Skipped => self.status(
                format!("This annotation changed since; {verb} history skipped that step"),
                true,
                cx,
            ),
            StepOutcome::Retained => self.status(
                format!(
                    "Could not {verb} ({}); the step is kept, try again",
                    error.unwrap_or_default()
                ),
                true,
                cx,
            ),
        }
        self.reload_annotations();
    }
    /// An edit to record in the open paper's history (no paper open: nothing to edit).
    pub(super) fn ann_record(&mut self, request: AnnotationRequest) {
        // PR #121 review: the last line of defence for every annotation write from a PDF tab
        // (each entry point refuses earlier with its reason).
        if !self.pdf_tab_writable() {
            return;
        }
        if let Some(paper) = self.ann.history.paper() {
            self.ann_send(request, AnnOp::Record(paper));
        }
    }
    pub(super) fn ann_create(&mut self, input: NewAnnotation) {
        self.ann_record(AnnotationRequest::Create(Box::new(input)));
    }
    pub(super) fn ann_update(&mut self, id: AnnotationId, patch: AnnotationPatch) {
        self.ann_record(AnnotationRequest::Update(id, patch));
    }
    pub(super) fn ann_delete(&mut self, id: AnnotationId) {
        if self.ann.selected == Some(id) {
            self.ann.selected = None;
        }
        self.ann_record(AnnotationRequest::Delete(id));
    }
    pub(super) fn ann_can_undo(&self) -> bool {
        self.ann.history.can_undo()
    }
    pub(super) fn ann_can_redo(&self) -> bool {
        self.ann.history.can_redo()
    }
    pub(super) fn ann_undo(&mut self, cx: &mut Context<Self>) {
        self.toasts.remove_where(|u| *u == Undo::Annotation);
        self.ann_step(Step::Undo, cx)
    }
    pub(super) fn ann_redo(&mut self, cx: &mut Context<Self>) {
        self.ann_step(Step::Redo, cx)
    }
    fn ann_step(&mut self, step: Step, cx: &mut Context<Self>) {
        // PR #121 review: in a PDF tab, never undo / redo another paper's annotation change.
        if !self.pdf_tab_writable() {
            return self.status("The PDF's paper is still loading; try again", false, cx);
        }
        if self.ann.history.busy() {
            return self.status("Waiting for the previous undo/redo", false, cx);
        }
        let Some((paper, edit)) = self.ann.history.begin(step) else {
            let nothing = match step {
                Step::Undo => "Nothing to undo",
                Step::Redo => "Nothing to redo",
            };
            return self.status(nothing, false, cx);
        };
        let (request, op) = match step {
            Step::Undo => (
                AnnotationRequest::Undo(Box::new(edit.clone())),
                AnnOp::Undo(paper, Box::new(edit.clone())),
            ),
            Step::Redo => (
                AnnotationRequest::Redo(Box::new(edit.clone())),
                AnnOp::Redo(paper, Box::new(edit.clone())),
            ),
        };
        if !self.ann_send(request, op) {
            self.ann.history.unsent(step, edit);
        }
        cx.notify();
    }
    /// Search the annotation's PDF; a newer search or a paper switch cancels this one.
    fn ann_propose(&mut self, id: AnnotationId, cx: &mut Context<Self>) {
        let Some(paper) = self.ann.history.paper() else {
            return;
        };
        self.ann.cancel_search();
        self.ann.proposal = None;
        self.ann.search_serial += 1;
        let serial = self.ann.search_serial;
        let cancel = Cancellation::default();
        self.ann.search = Some((serial, cancel.clone()));
        if self.ann_send(
            AnnotationRequest::Propose { id, cancel },
            AnnOp::Propose(paper, id, serial),
        ) {
            self.status("Searching the PDF for the quoted text…", false, cx);
        } else {
            self.ann.search = None;
        }
    }
    pub(super) fn ann_select(&mut self, id: Option<AnnotationId>, cx: &mut Context<Self>) {
        // An explicit selection replaces one still waiting for the list.
        self.ann.pending = None;
        self.ann.selected = id;
        let comment = self
            .ann
            .selected()
            .and_then(|a| a.comment.clone())
            .unwrap_or_default();
        self.ann.comment.update(cx, |f, cx| f.set_text(comment, cx));
        cx.notify();
    }
    /// Select an annotation of the open paper (search hit, deep link) through `ann_select`,
    /// so the comment editor shows its comment. Until the paper's list has arrived nothing is
    /// selected and the editor is empty, so Save cannot write a stale comment over it.
    pub(super) fn ann_select_when_loaded(&mut self, id: AnnotationId, cx: &mut Context<Self>) {
        self.ann_select(None, cx);
        self.ann.pending = Some(id);
        self.ann_resolve_pending(cx);
    }
    /// #106 select `id` in the Notes list once the paper's annotations are loaded (a Note
    /// tab's “Show in paper”).
    pub(super) fn ann_request_selection(&mut self, id: AnnotationId) {
        self.ann.pending = Some(id);
    }
    fn ann_resolve_pending(&mut self, cx: &mut Context<Self>) {
        let list = self.ann.loaded.then_some(self.ann.list.as_slice());
        match pending_selection(self.ann.pending, list) {
            PendingSelection::Idle | PendingSelection::Wait => {}
            PendingSelection::Select(id) => self.ann_select(Some(id), cx),
            PendingSelection::Missing(_) => {
                self.ann.pending = None;
                self.status("That annotation no longer exists on this paper", true, cx);
            }
        }
    }
    pub(super) fn ann_save_comment(&mut self, cx: &mut Context<Self>) {
        let Some(current) = self.ann.selected() else {
            return;
        };
        let id = current.id;
        let text = self.ann.comment.read(cx).content.to_string();
        let comment = (!text.trim().is_empty()).then_some(text);
        if current.comment == comment {
            return; // nothing changed: no history step
        }
        self.ann_update(
            id,
            AnnotationPatch {
                comment: Some(comment),
                color: None,
            },
        );
    }
    pub(super) fn ann_save_note(&mut self, page: u32, cx: &mut Context<Self>) {
        // #94 the note goes on the PDF tab's document, and only while that tab's paper is the
        // one loaded (its annotation list and undo history are the ones that change).
        let Some((_, pdf)) = self.active_pdf() else {
            return self.status("Open the PDF to add a note to one of its pages", true, cx);
        };
        if !self.pdf_tab_writable() {
            return self.status("The PDF's paper is still loading; try again", false, cx);
        }
        let attachment = pdf.attachment;
        let text = self.ann.note.read(cx).content.to_string();
        if text.trim().is_empty() {
            self.status("Write the note text first", true, cx);
            return;
        }
        self.ann_create(NewAnnotation {
            attachment_id: attachment,
            kind: AnnotationKind::Note,
            source: Source::Human,
            anchor: Anchor::Resolved {
                page_index: page,
                page_label: None,
                quads: vec![],
            },
            quote: String::new(),
            context_before: None,
            context_after: None,
            color: None,
            comment: Some(text),
        });
        self.ann
            .note
            .update(cx, |f, cx| f.set_text(String::new(), cx));
        self.ann.note_open = false;
        cx.notify();
    }
    /// Manual placement: put an unresolved note (e.g. a page note copied from a replaced PDF,
    /// which has no quote to search for) on a page of its PDF, as a page note. Undoable.
    pub(super) fn ann_place_on_page(
        &mut self,
        id: AnnotationId,
        page: u32,
        cx: &mut Context<Self>,
    ) {
        let Some(a) = self.ann.list.iter().find(|a| a.id == id) else {
            return;
        };
        let label = self
            .viewer
            .as_ref()
            .filter(|v| v.attachment_id() == a.attachment_id)
            .and_then(|v| v.page_label(page));
        let Some(request) = place_on_page(a, page, label) else {
            return self.status("Only unresolved notes can be placed on a page", true, cx);
        };
        if self
            .ann
            .proposal
            .as_ref()
            .is_some_and(|(pid, _)| *pid == id)
        {
            self.ann.proposal = None;
        }
        self.ann_record(request);
        self.status(format!("Placed the note on p. {}", page + 1), false, cx);
    }
    /// Palette entry: place the selected unresolved note on the page the viewer shows.
    pub(super) fn ann_place_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self
            .ann
            .selected()
            .filter(|a| placement(a).is_some_and(|p| p.manual))
            .map(|a| (a.id, a.attachment_id));
        let Some((id, attachment)) = target else {
            return self.status(
                "Select an unresolved note first (Inspector › Notes & annotations › Place in PDF…)",
                true,
                cx,
            );
        };
        let page = self
            .viewer
            .as_ref()
            .filter(|v| v.attachment_id() == attachment && self.pdf_shown())
            .map(|v| v.shown_page());
        match page {
            Some(page) => {
                self.ann_place_on_page(id, page, cx);
                // Keep paging and Ctrl+Z on the viewer after the palette closes.
                self.viewer_focus.focus(window, cx);
            }
            // Not looking at its PDF yet: open it first, the person then picks the page.
            None => {
                if let Some(a) = self.ann.selected().cloned() {
                    self.ann_open(&a, window, cx);
                }
                self.status(
                    "Go to the note's page, then run Place Note on Current Page again",
                    false,
                    cx,
                );
            }
        }
    }
    /// Jump from the list to the annotation's page in its PDF tab (#94: the tab of that
    /// attachment, opened or reused; the jump is a step of the tab's page history).
    pub(super) fn ann_open(&mut self, a: &Annotation, window: &mut Window, cx: &mut Context<Self>) {
        let Some(paper) = self.ann.history.paper() else {
            return;
        };
        self.ann_select(Some(a.id), cx);
        // An unresolved note has no page: start from the top of the page the viewer already
        // shows for that PDF (or its first page), never from a leftover offset that may sit
        // in a blank margin or past a page the person never saw at this width.
        let page = page_of(a).unwrap_or_else(|| {
            self.viewer
                .as_ref()
                .filter(|v| v.attachment_id() == a.attachment_id)
                .map_or(0, |v| v.shown_page())
        });
        let pdf = crate::shell::PdfRef {
            paper,
            attachment: a.attachment_id,
        };
        self.open_pdf(pdf, Some(page), crate::shell::OpenMode::Reuse, cx);
        // The viewer takes the keyboard, so the page can be chosen with J/K or the page field
        // and placed with Place Note on Current Page without clicking the page first. Marking
        // the PDF layout as already focused stops render from moving focus back to the list.
        self.focus_layout = (self.screen, self.settings.details_tab.clone());
        self.viewer_focus.focus(window, cx);
        cx.notify();
    }
    pub(super) fn subscribe_annotation_inputs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.subscribe_in(
            &self.ann.comment,
            window,
            |this, _, _: &text_input::Submitted, _, cx| this.ann_save_comment(cx),
        )
        .detach();
        cx.subscribe_in(
            &self.ann.note,
            window,
            |this, _, _: &text_input::Submitted, _, cx| {
                let page = this.viewer.as_ref().map_or(0, |v| v.shown_page());
                this.ann_save_note(page, cx)
            },
        )
        .detach();
    }
    /// #108 the Inspector's Notes & annotations section (the Notes tab before): every
    /// annotation on the paper's PDFs, in page order, with review actions. Selecting one
    /// opens its PDF at its page (`ann_open`). #94 the PDF tab's annotation sidebar is the same
    /// list (same state, so both always agree) limited to `only`: one attachment, and with a
    /// page, only that page's annotations (unresolved ones are always listed).
    pub(super) fn notes_tab(
        &self,
        only: Option<(AttachmentId, Option<u32>)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut panel = div().flex().flex_col().gap_2();
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                // #108 inside the Inspector's "Notes & annotations" section (its heading).
                .child(div().flex_1().min_w_0().child(hint(if only.is_some() {
                    "Select one to go to its page (Back returns)."
                } else {
                    "Select one to open its PDF there."
                })))
                .child(
                    Button::new("ann-undo", "Undo")
                        .icon(Icon::Undo)
                        .enabled(self.ann_can_undo())
                        .tip(Tip::text("Undo annotation change").action(Bound::AnnotationUndo))
                        .build()
                        .on_click(cx.listener(|this, _, _, cx| this.ann_undo(cx))),
                )
                .child(
                    Button::new("ann-redo", "Redo")
                        .icon(Icon::Redo)
                        .enabled(self.ann_can_redo())
                        .tip(Tip::text("Redo annotation change").action(Bound::AnnotationRedo))
                        .build()
                        .on_click(cx.listener(|this, _, _, cx| this.ann_redo(cx))),
                ),
        );
        if self.editor.is_none() {
            return panel.child(hint("Select a paper to see its highlights and notes."));
        }
        let shown = |a: &Annotation| match only {
            None => true,
            Some((attachment, page)) => {
                a.attachment_id == attachment
                    && (page.is_none() || page_of(a).is_none() || page_of(a) == page)
            }
        };
        if !self.ann.list.iter().any(shown) {
            panel = panel.child(hint(match only {
                Some((_, Some(_))) => "No highlights or notes on this page.",
                Some((_, None)) => {
                    "No highlights or notes in this PDF yet. Drag across text and choose Highlight, or add a page Note."
                }
                None => {
                    "No highlights or notes yet. Open the PDF, drag across text and choose Highlight, or add a page Note."
                }
            }));
        }
        // PDF replaced: copy annotations from another attachment as unresolved.
        let target = match only {
            Some((attachment, _)) => Some(attachment),
            None => self.host.selected,
        };
        if let Some(target) = target {
            // Only sources with something not yet on this PDF (same rule as the service).
            let sources: Vec<(AttachmentId, String, usize)> = self
                .host
                .attachments
                .iter()
                .filter(|(a, _)| a.id != target)
                .map(|(a, _)| {
                    let pending = pending_carry_over(
                        self.ann.for_attachment(a.id),
                        self.ann.for_attachment(target),
                    )
                    .len();
                    (a.id, a.original_name.clone(), pending)
                })
                .filter(|(_, _, pending)| *pending > 0)
                .collect();
            for (i, (from, name, pending)) in sources.into_iter().enumerate() {
                // #108 the button fits the 320 px Inspector: a long file name is shortened
                // on it and given in full by its tooltip.
                let short = if name.chars().count() > 22 {
                    format!("{}…", name.chars().take(21).collect::<String>())
                } else {
                    name.clone()
                };
                panel = panel.child(
                    Button::new(("ann-carry", i), format!("Copy {pending} from {short}"))
                        .tip(
                            Tip::text(format!(
                                "Copy {pending} annotation(s) from {name} (unresolved)"
                            ))
                            .describe("Copied as unresolved: place them in this PDF afterwards"),
                        )
                        .build()
                        .on_click(cx.listener(move |this, _, _, _| {
                            if let Some(paper) = this.ann.history.paper() {
                                this.ann_send(
                                    AnnotationRequest::CarryOver { from, to: target },
                                    AnnOp::RecordMany(paper),
                                );
                            }
                        })),
                );
            }
        }
        let names: HashMap<AttachmentId, String> = self
            .host
            .attachments
            .iter()
            .map(|(a, _)| (a.id, a.original_name.clone()))
            .collect();
        for (i, a) in self.ann.list.iter().enumerate() {
            if !shown(a) {
                continue;
            }
            let id = a.id;
            let selected = self.ann.selected == Some(id);
            let place = placement(a);
            let unresolved = place.is_some();
            let ai_pending = a.source == Source::Ai && a.confirmed_at.is_none();
            let location = match page_of(a) {
                Some(p) => format!("p. {}", p + 1),
                None => "Unresolved".into(),
            };
            let excerpt: String = if a.kind == AnnotationKind::Note {
                a.comment.clone().unwrap_or_default()
            } else {
                let q: String = a.quote.chars().take(140).collect();
                format!("“{q}”")
            };
            let item = a.clone();
            let mut row = div()
                .id(("ann-row", i))
                .p_2()
                .rounded(px(RADIUS.md))
                .border_1()
                .border_color(rgb(if selected { tok().accent } else { tok().border }))
                .bg(rgb(if selected {
                    tok().accent_soft
                } else {
                    tok().surface
                }))
                .flex()
                .flex_col()
                .gap_1()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| this.ann_open(&item, window, cx)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .w(px(10.))
                                .h(px(10.))
                                .flex_none()
                                .rounded_full()
                                .bg(rgb(crate::annotations::rgb(a.color.as_deref()))),
                        )
                        .child(hint(location).flex_none())
                        // #108 the PDF's name wraps (never pushes the row's buttons out).
                        .when(names.len() > 1, |el| {
                            el.child(
                                hint(names.get(&a.attachment_id).cloned().unwrap_or_default())
                                    .min_w_0(),
                            )
                        })
                        .child(div().flex_1())
                        .when_some(self.editor.as_ref().map(|p| p.id), |el, paper| {
                            // #106 a note or highlight in its own tab (ADR §14.6).
                            el.child(
                                Button::icon_only(("ann-tab", i), Icon::Maximize, "Open in tab")
                                    .ghost()
                                    .tip(
                                        Tip::text("Open in tab").describe(
                                            "Read this note in its own tab beside the paper",
                                        ),
                                    )
                                    .build()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.open_note_tab(paper, id, cx);
                                    })),
                            )
                        })
                        .when(a.source == Source::Ai, |el| {
                            el.child(
                                div()
                                    .px_1()
                                    .rounded(px(RADIUS.md))
                                    .text_size(px(dims().font_caption))
                                    .bg(rgb(if ai_pending {
                                        tok().warn_bg
                                    } else {
                                        tok().success_bg
                                    }))
                                    .child(if ai_pending {
                                        "AI · review"
                                    } else {
                                        "AI · confirmed"
                                    }),
                            )
                        })
                        .when(unresolved, |el| {
                            el.child(
                                div()
                                    .px_1()
                                    .rounded(px(RADIUS.md))
                                    .text_size(px(dims().font_caption))
                                    .bg(rgb(tok().error_bg))
                                    .child("needs placement"),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_size(px(dims().font_small))
                        .when(a.kind == AnnotationKind::Note, |el| {
                            el.child(icon(Icon::StickyNote, tok().muted))
                        })
                        // #94 long quotes wrap within the card (sidebar and Inspector).
                        .child(div().flex_1().min_w_0().child(excerpt)),
                )
                .when(a.kind == AnnotationKind::Highlight, |el| {
                    el.when_some(a.comment.clone(), |el, c| el.child(hint(c)))
                });
            if ai_pending {
                row = row.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            button(("ann-ai-ok", i), "Confirm", true).on_click(cx.listener(
                                move |this, _, _, _| {
                                    this.ann_record(AnnotationRequest::ConfirmAi(id))
                                },
                            )),
                        )
                        .child(
                            button(("ann-ai-no", i), "Remove", true)
                                .on_click(cx.listener(move |this, _, _, _| this.ann_delete(id))),
                        ),
                );
            }
            if let Some(place) = place {
                let proposal = self
                    .ann
                    .proposal
                    .as_ref()
                    .filter(|(pid, _)| *pid == id)
                    .map(|(_, p)| p.clone());
                // Notes can also be placed by hand on a page chosen in the viewer.
                let manual = place.manual.then(|| {
                    let item = a.clone();
                    button(("ann-manual", i), "Place in PDF…", true).on_click(
                        cx.listener(move |this, _, window, cx| this.ann_open(&item, window, cx)),
                    )
                });
                row = row.child(match (place.search, proposal) {
                    (false, _) => div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            hint(
                                "No quoted text to search for: open it in the PDF, go to its page and choose Place on p. N (palette: Place Note on Current Page).",
                            )
                            .w_full(),
                        )
                        .children(manual),
                    (true, None) => div()
                        .flex()
                        .gap_2()
                        .child(
                            button(("ann-find", i), "Find position in this PDF", true).on_click(
                                cx.listener(move |this, _, _, cx| this.ann_propose(id, cx)),
                            ),
                        )
                        .children(manual),
                    (true, Some(None)) => div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            hint(if place.manual {
                                "The quoted text was not found in this PDF. Place it by hand, keep it unresolved or delete it."
                            } else {
                                "The quoted text was not found in this PDF. Keep it unresolved or delete it."
                            })
                            .w_full(),
                        )
                        .children(manual),
                    (true, Some(Some(p))) => {
                        let place = p.clone();
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(hint(format!(
                                "Found on p. {}{}{}",
                                p.page_index + 1,
                                if p.context_match { " (context matches)" } else { " (context differs)" },
                                if p.matches > 1 { format!(", {} matches", p.matches) } else { String::new() }
                            )))
                            .child(
                                primary_button(("ann-place", i), "Place here", true).on_click(
                                    cx.listener(move |this, _, _, _| {
                                        this.ann.proposal = None;
                                        this.ann_record(AnnotationRequest::Resolve {
                                            id,
                                            page_index: place.page_index,
                                            page_label: place.page_label.clone(),
                                            quads: place.quads.clone(),
                                        })
                                    }),
                                ),
                            )
                    }
                });
            }
            panel = panel.child(row);
        }
        panel.child(hint(format!(
            "Highlights are stored with their text and position; {} undoes, {} redoes.",
            keys_of(Bound::AnnotationUndo),
            keys_of(Bound::AnnotationRedo),
        )))
    }
    /// Colour swatches shared by the viewer's highlight and annotation bars.
    pub(super) fn color_swatches(
        &self,
        prefix: &'static str,
        current: Option<&str>,
        cx: &mut Context<Self>,
        on_pick: fn(&mut LibraryView, &'static str, &mut Context<LibraryView>),
    ) -> Div {
        div()
            .flex()
            .gap_1()
            .children(COLORS.iter().enumerate().map(|(i, color)| {
                let chosen = current == Some(*color);
                div()
                    .id((prefix, i))
                    .w(px(18.))
                    .h(px(18.))
                    .rounded_full()
                    .cursor_pointer()
                    .border_2()
                    .border_color(rgb(if chosen { tok().text } else { tok().surface }))
                    .bg(rgb(crate::annotations::rgb(Some(color))))
                    .on_click(cx.listener(move |this, _, _, cx| on_pick(this, color, cx)))
            }))
    }
}
