//! #89 (M6-6) per-paper editing drafts in the native host (ADR `application-shell.md` §4,
//! §10). The rules are `crate::drafts`; this file keeps the details form and the draft store
//! in step, saves the store privately (`ui-drafts.json`, through the worker), shows the
//! "Draft" / "Conflict" badges and runs the draft actions: Save (preview), Discard and
//! Resolve conflict.
//!
//! - Every edit of the form is kept as the open paper's draft. Moving to another paper
//!   (selection, tab switch, Back, a search hit) leaves it in the store; showing the paper
//!   again puts it back into the form. Nothing is confirmed or discarded by moving.
//! - Saving reads the stored paper first. A newer version than the draft's base is a
//!   conflict: the field diff is shown and nothing is written until the person chooses.
//!   Otherwise Save (preview) shows what would change and sends the existing Update only
//!   when confirmed. ⌘S in the form saves without the preview, after the same check.
//! - Restoring the file at start reads it only; the library is never written from it.
use super::*;
use crate::commands::{ActionContext, draft_ids};
use crate::drafts::{Draft, DraftError, DraftStore, Prefer, Recorded, SaveStep, Side};
use crate::ui::components::{Dialog, Tone, badge};
use std::sync::atomic::{AtomicBool, Ordering};

/// How long the store waits after the last edit before it is written.
const SAVE_DELAY_MS: u64 = 400;
/// How long quitting waits for a pending write of the drafts (GPUI allows 200 ms).
const QUIT_WAIT_MS: u64 = 180;

/// Why a paper was read before a draft action (the rule is [`crate::drafts::save_step`]).
pub(super) use crate::drafts::SaveIntent as Intent;

pub(super) enum DraftReply {
    Loaded(Result<Option<String>, ServiceError>),
    Saved(Result<(), ServiceError>),
    /// The stored paper was read for a draft action about these values.
    Fetched(Box<Draft>, Intent, Result<LibraryReply, ServiceError>),
    /// The Update for these values finished (with what the store held when it was sent).
    Committed(
        PaperId,
        Vec<String>,
        Option<Vec<String>>,
        Result<LibraryReply, ServiceError>,
    ),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DialogKind {
    Preview,
    Conflict,
}

/// The open draft dialog: the paper, the stored version read for it, and what it shows.
pub(super) struct DraftDialog {
    paper: PaperId,
    /// The values the dialog shows and Save sends (the form's values for the open paper).
    target: Draft,
    stored: Paper,
    kind: DialogKind,
    error: Option<String>,
}

pub(super) struct DraftState {
    pub(super) store: DraftStore,
    /// The file was read (or could not be): writing may start. Until then nothing is written,
    /// so a file not read yet is never replaced by an empty store.
    loaded: bool,
    /// Why the file is left alone this session (a newer version, larger than this build
    /// reads, refused by the worker). Drafts still work in memory.
    keep_file: Option<String>,
    save_due: Option<u64>,
    /// The draft read or save in flight (its serial); replies of older ones are dropped.
    in_flight: Option<u64>,
    serial: u64,
    dialog: Option<DraftDialog>,
    pub(super) dialog_focus: FocusHandle,
    dialog_restore: Option<FocusHandle>,
    /// Why the last edit could not be kept as a draft (the form still holds it).
    pub(super) overflow: Option<DraftError>,
    /// The last write finished (quitting waits for it briefly).
    flushed: Arc<AtomicBool>,
}

impl DraftState {
    pub(super) fn new(cx: &mut Context<LibraryView>) -> Self {
        Self {
            store: DraftStore::default(),
            loaded: false,
            keep_file: None,
            save_due: None,
            in_flight: None,
            serial: 0,
            dialog: None,
            dialog_focus: cx.focus_handle(),
            dialog_restore: None,
            overflow: None,
            flushed: Arc::new(AtomicBool::new(true)),
        }
    }
    /// A draft read or save is in flight (the form and the draft actions wait for it).
    pub(super) fn busy(&self) -> bool {
        self.in_flight.is_some()
    }
}

impl LibraryView {
    /// Start reading the saved drafts, and flush a pending write when the app quits.
    pub(super) fn start_drafts(&mut self, cx: &mut Context<Self>) {
        self.drafts_load();
        cx.on_app_quit(|this, cx| {
            let executor = cx.background_executor().clone();
            let flushed = this.drafts.flushed.clone();
            if this.drafts.save_due.is_some() && this.drafts_writable() {
                this.drafts_save();
            }
            async move {
                let mut waited = 0;
                while !flushed.load(Ordering::Acquire) && waited < QUIT_WAIT_MS {
                    executor.timer(Duration::from_millis(10)).await;
                    waited += 10;
                }
            }
        })
        .detach();
    }
    fn drafts_writable(&self) -> bool {
        self.drafts.loaded && self.drafts.keep_file.is_none()
    }
    fn drafts_send(&self, serial: u64, reply: DraftReply) {
        let _ = self.sender.send(Message {
            lane: Lane::SaveSettings,
            ticket: serial,
            event: Event::Draft(Box::new(reply)),
        });
    }
    fn drafts_load(&mut self) {
        let sender = self.sender.clone();
        let sent = self.client.load_drafts(Box::new(move |r| {
            let _ = sender.send(Message {
                lane: Lane::SaveSettings,
                ticket: 0,
                event: Event::Draft(Box::new(DraftReply::Loaded(r))),
            });
        }));
        if let Err(e) = sent {
            self.drafts_send(0, DraftReply::Loaded(Err(e)));
        }
    }
    fn drafts_save(&mut self) {
        self.drafts.save_due = None;
        let text = self.drafts.store.to_text();
        let flushed = self.drafts.flushed.clone();
        flushed.store(false, Ordering::Release);
        let sender = self.sender.clone();
        let sent = self.client.save_drafts(
            text,
            Box::new(move |r| {
                flushed.store(true, Ordering::Release);
                let _ = sender.send(Message {
                    lane: Lane::SaveSettings,
                    ticket: 0,
                    event: Event::Draft(Box::new(DraftReply::Saved(r))),
                });
            }),
        );
        if let Err(e) = sent {
            self.drafts.flushed.store(true, Ordering::Release);
            self.drafts_send(0, DraftReply::Saved(Err(e)));
        }
    }
    /// Write the store once it has been quiet for a moment (called from the message pump).
    pub(super) fn save_drafts_if_due(&mut self) {
        if self.drafts.save_due.is_some_and(|due| self.now_ms() >= due) && self.drafts_writable() {
            self.drafts_save();
        }
    }
    pub(super) fn drafts_changed(&mut self) {
        self.drafts.save_due = Some(self.now_ms() + SAVE_DELAY_MS);
    }
    /// A library request for a draft action. The reply always comes back (a dropped
    /// completion answers `Unavailable`), so the draft actions never stay locked.
    fn draft_request(
        &mut self,
        request: LibraryRequest,
        reply: impl Fn(Result<LibraryReply, ServiceError>) -> DraftReply + Send + Sync + 'static,
    ) {
        self.drafts.serial += 1;
        let serial = self.drafts.serial;
        self.drafts.in_flight = Some(serial);
        let reply = Arc::new(reply);
        let (lost_reply, lost_sender) = (reply.clone(), self.sender.clone());
        let mut lost = LostReply(Some(Box::new(move || {
            let _ = lost_sender.send(Message {
                lane: Lane::SaveSettings,
                ticket: serial,
                event: Event::Draft(Box::new(lost_reply(Err(ServiceError::Unavailable)))),
            });
        })));
        let sender = self.sender.clone();
        let done = Box::new(move |result| {
            lost.disarm();
            let _ = sender.send(Message {
                lane: Lane::SaveSettings,
                ticket: serial,
                event: Event::Draft(Box::new(reply(result))),
            });
        });
        let _ = self.client.submit(request, done);
    }

    // ── The form and the store ────────────────────────────────────────────────────────

    /// The form's values as typed.
    pub(super) fn form_values(&self, cx: &App) -> Vec<String> {
        self.fields
            .iter()
            .map(|f| f.read(cx).content.to_string())
            .collect()
    }
    /// A plain new-paper form (not one filled from a DOI lookup): its edits can be kept.
    fn plain_new_form(&self) -> bool {
        self.editor.is_none() && self.draft == crate::drafts::new_paper_base()
    }
    /// A field of the details form was edited: keep the values as the open paper's draft.
    pub(super) fn form_edited(&mut self, cx: &mut Context<Self>) {
        self.invalidate_doi();
        // #108 edits #89 could not keep as a draft hold their paper in the Inspector while the
        // list selects another (`inspector::shown`).
        let held = self.dirty
            && self.shell.browsing()
            && self
                .editor
                .as_ref()
                .is_some_and(|p| !self.library.selected.contains(&p.id));
        match self.keep_form_draft(cx) {
            Some(Ok(Recorded::Clean)) => {
                self.dirty = false;
                self.status(
                    "No unsaved changes: the form matches the stored paper",
                    false,
                    cx,
                );
                // Edited back to the stored values: nothing holds that paper any more, so the
                // list's selected paper is shown (as after Save / Discard).
                if held {
                    self.resume_blocked_paper(cx);
                }
            }
            Some(Err(e)) => {
                self.dirty = true;
                self.status(
                    format!("Unsaved metadata changes (not kept as a draft: {e})"),
                    true,
                    cx,
                );
            }
            Some(Ok(Recorded::Kept)) | None => {
                self.dirty = true;
                self.message = "Unsaved metadata changes".into();
                self.error = false;
            }
        }
        cx.notify();
    }
    /// Put the form's values into the store. `None` for a form whose edits cannot be kept
    /// (a new paper filled from a DOI lookup): it keeps the earlier rule (save or discard).
    fn keep_form_draft(&mut self, cx: &Context<Self>) -> Option<Result<Recorded, DraftError>> {
        let values = self.form_values(cx);
        let result = match &self.editor {
            Some(p) => self.drafts.store.record(p, values),
            None if self.plain_new_form() => self.drafts.store.record_new(values),
            None => return None,
        };
        self.drafts.overflow = result.err();
        if result.is_ok() {
            self.drafts_changed();
        }
        Some(result)
    }
    /// The form is about to show another paper: its unsaved edits stay as this paper's
    /// draft. Refused (the form keeps them, as before #89) only when they cannot be kept.
    pub(super) fn park_draft(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.dirty {
            return true;
        }
        if self.fields.iter().any(|f| f.read(cx).is_composing()) {
            self.status(
                "Finish text conversion before moving to another paper",
                true,
                cx,
            );
            return false;
        }
        match self.keep_form_draft(cx) {
            Some(Ok(_)) => {
                let message = match &self.editor {
                    Some(p) => {
                        let title = self
                            .drafts
                            .store
                            .get(p.id)
                            .map_or(p.title.as_str(), |d| d.title());
                        format!("Draft of “{title}” kept — it is marked Draft in the list; return to it any time")
                    }
                    None => "The unsaved new paper is kept — New (or the drafts list in the status bar) brings it back".into(),
                };
                self.status(message, false, cx);
                true
            }
            Some(Err(e)) => {
                self.status(
                    format!("Unsaved edits stay in the form: {e}. Save or discard them to move on"),
                    true,
                    cx,
                );
                false
            }
            None => self.can_replace_editor(cx),
        }
    }
    /// After `set_editor`: put the shown paper's kept draft back into the form.
    pub(super) fn apply_kept_draft(&mut self, new_form: bool, cx: &mut Context<Self>) {
        let (values, message, conflict) = match &self.editor {
            Some(p) => match self.drafts.store.get(p.id) {
                Some(d) => {
                    let conflict = self.draft_conflict(d);
                    let title = d.title();
                    let message = if conflict {
                        format!(
                            "“{title}” changed elsewhere after you edited it: Resolve the conflict before saving"
                        )
                    } else {
                        format!("Unsaved draft of “{title}” restored")
                    };
                    (d.values.clone(), message, conflict)
                }
                None => return,
            },
            None if new_form => match self.drafts.store.new_paper() {
                Some(values) => (
                    values.to_vec(),
                    "Unsaved new paper restored — preview to save it".to_string(),
                    false,
                ),
                None => return,
            },
            None => return,
        };
        for (field, value) in self.fields.iter().zip(values) {
            field.update(cx, |f, cx| f.set_text(value, cx));
        }
        self.dirty = true;
        self.status(message, conflict, cx);
    }
    /// The newest stored version of `paper` this window has seen (the open paper or its
    /// list row).
    fn known_stored(&self, paper: PaperId) -> Option<&Paper> {
        let open = self.editor.as_ref().filter(|p| p.id == paper);
        let row = self.library.papers.iter().find(|p| p.id == paper);
        match (open, row) {
            (Some(a), Some(b)) if crate::library::is_newer(&b.updated_at, &a.updated_at) => Some(b),
            (Some(a), _) => Some(a),
            (None, b) => b,
        }
    }
    /// Whether `draft` conflicts with the newest stored version seen.
    pub(super) fn draft_conflict(&self, draft: &Draft) -> bool {
        self.known_stored(draft.paper)
            .is_some_and(|p| draft.conflicts_with(p))
    }
    /// The draft and conflict facts of `papers`, for the Action Context.
    pub(super) fn draft_facts(&self, papers: &[PaperId]) -> (Vec<PaperId>, Vec<PaperId>) {
        let drafts: Vec<PaperId> = papers
            .iter()
            .copied()
            .filter(|p| self.drafts.store.contains(*p))
            .collect();
        let conflicts = drafts
            .iter()
            .copied()
            .filter(|p| {
                self.drafts
                    .store
                    .get(*p)
                    .is_some_and(|d| self.draft_conflict(d))
            })
            .collect();
        (drafts, conflicts)
    }
    /// The badge a list row shows for `row` (the stored version the list read), if any.
    pub(super) fn row_badge(&self, row: &Paper) -> Option<(&'static str, Tone)> {
        let draft = self.drafts.store.get(row.id)?;
        Some(if draft.conflicts_with(row) || self.draft_conflict(draft) {
            ("Conflict", Tone::Danger)
        } else {
            ("Draft", Tone::Warn)
        })
    }

    // ── Persistence replies ───────────────────────────────────────────────────────────

    pub(super) fn draft_reply(&mut self, serial: u64, reply: DraftReply, cx: &mut Context<Self>) {
        match reply {
            DraftReply::Loaded(result) => self.drafts_loaded(result, cx),
            DraftReply::Saved(Ok(())) => {}
            DraftReply::Saved(Err(e)) => self.status(
                format!("Drafts kept in this window only (not saved: {e})"),
                true,
                cx,
            ),
            DraftReply::Fetched(target, intent, result) => {
                if self.drafts.in_flight == Some(serial) {
                    self.drafts.in_flight = None;
                    self.draft_fetched(*target, intent, result, cx);
                }
            }
            DraftReply::Committed(paper, values, held, result) => {
                if self.drafts.in_flight == Some(serial) {
                    self.drafts.in_flight = None;
                }
                self.draft_committed(paper, values, held, result, cx);
            }
        }
        self.lock_fields(cx);
        cx.notify();
    }
    fn drafts_loaded(
        &mut self,
        result: Result<Option<String>, ServiceError>,
        cx: &mut Context<Self>,
    ) {
        self.drafts.loaded = true;
        let text = match result {
            Ok(None) => return,
            Ok(Some(text)) => text,
            Err(e) => {
                // The worker refused the file (too large, not private, a link): leave it.
                self.drafts.keep_file = Some(e.to_string());
                return self.status(
                    format!("Saved drafts not read ({e}); the file is left as it is and new drafts stay in this window"),
                    true,
                    cx,
                );
            }
        };
        match DraftStore::parse(&text) {
            Ok(loaded) => {
                let skipped = self.drafts.store.merge(loaded.store) + loaded.dropped;
                if skipped > 0 {
                    self.status(
                        format!("{skipped} saved draft(s) could not be used and were left out"),
                        true,
                        cx,
                    );
                } else if !self.drafts.store.is_empty() {
                    let n = self.drafts.store.len()
                        + usize::from(self.drafts.store.new_paper().is_some());
                    self.status(
                        format!(
                            "{n} unsaved draft{} restored — nothing was saved; open a paper marked Draft to continue",
                            if n == 1 { "" } else { "s" }
                        ),
                        false,
                        cx,
                    );
                }
                // A paper shown before the file arrived gets its draft now.
                if !self.dirty && self.editor.is_some() {
                    self.apply_kept_draft(false, cx);
                }
            }
            Err(e) => {
                if e.keep_file() {
                    self.drafts.keep_file = Some(e.to_string());
                }
                let what = if e.keep_file() {
                    "the file is left as it is and new drafts stay in this window"
                } else {
                    "starting without them"
                };
                self.status(format!("Saved drafts not used: {e}; {what}"), true, cx);
            }
        }
    }

    // ── Draft actions ─────────────────────────────────────────────────────────────────

    /// The open form's latest values are in the store before an action reads it (when
    /// they can be kept; the action itself uses [`Self::save_target`]).
    fn sync_open_draft(&mut self, paper: PaperId, cx: &Context<Self>) {
        if self.dirty && self.editor.as_ref().map(|p| p.id) == Some(paper) {
            let _ = self.keep_form_draft(cx);
        }
    }
    /// What a draft action on `paper` is about: the values the form shows when `paper` is
    /// open with edits (whether or not the store could keep them, #115 review), else the
    /// kept draft.
    fn save_target(&self, paper: PaperId, cx: &Context<Self>) -> Option<Draft> {
        match &self.editor {
            Some(p) if p.id == paper && self.dirty => {
                Some(self.drafts.store.form_draft(p, self.form_values(cx)))
            }
            _ => self.drafts.store.get(paper).cloned(),
        }
    }
    /// Save (preview) / Resolve: read the stored paper, then show the preview or the diff.
    pub(super) fn draft_check(&mut self, paper: PaperId, intent: Intent, cx: &mut Context<Self>) {
        self.sync_open_draft(paper, cx);
        let Some(target) = self.save_target(paper, cx) else {
            let id = match intent {
                Intent::Resolve => draft_ids::RESOLVE,
                _ => draft_ids::SAVE,
            };
            return self.refuse(id, crate::commands::DisabledReason::NoDraft, cx);
        };
        if self.locked() {
            return self.status("Wait for the current operation", true, cx);
        }
        self.draft_read(target, intent, cx);
        self.status("Reading the stored paper…", false, cx);
    }
    /// Read the stored paper for a draft action about `target`.
    fn draft_read(&mut self, target: Draft, intent: Intent, cx: &mut Context<Self>) {
        let paper = target.paper;
        let target = Box::new(target);
        self.draft_request(LibraryRequest::Get(paper), move |r| {
            DraftReply::Fetched(target.clone(), intent.clone(), r)
        });
        self.lock_fields(cx);
    }
    fn draft_fetched(
        &mut self,
        target: Draft,
        intent: Intent,
        result: Result<LibraryReply, ServiceError>,
        cx: &mut Context<Self>,
    ) {
        let paper = target.paper;
        let stored = match result {
            Ok(LibraryReply::Paper(p)) => *p,
            Ok(_) => return self.status("Unexpected reply; draft retained", true, cx),
            Err(e) => {
                return self.status(
                    format!("Could not read the stored paper: {e}. Draft retained, nothing saved"),
                    true,
                    cx,
                );
            }
        };
        let kept = self.drafts.store.holds(&target);
        if !kept && self.save_target(paper, cx).as_ref() != Some(&target) {
            self.close_dialog_quietly(cx);
            return self.status("That draft changed or is gone; nothing saved", false, cx);
        }
        // The list may show an older row: keep what was read for the badge.
        if let Some(row) = self.library.papers.iter_mut().find(|p| p.id == paper)
            && crate::library::is_newer(&stored.updated_at, &row.updated_at)
        {
            *row = stored.clone();
        }
        match crate::drafts::save_step(&target, kept, &stored, &intent) {
            SaveStep::Conflict => {
                self.status(
                    match intent {
                        Intent::Resolve => {
                            "Compare the stored paper with your draft, then choose (nothing is saved)"
                        }
                        Intent::Confirm(_) => {
                            "The paper was saved elsewhere while the preview was open: nothing was saved. Choose how to settle it"
                        }
                        _ => {
                            "The paper changed elsewhere since you edited it: nothing was saved. Choose how to settle it"
                        }
                    },
                    intent != Intent::Resolve,
                    cx,
                );
                self.open_draft_dialog(target, stored, DialogKind::Conflict, cx)
            }
            SaveStep::Refused => {
                self.close_dialog_quietly(cx);
                let why = self.drafts.overflow.map_or_else(
                    || "they are not the kept draft".to_string(),
                    |e| e.to_string(),
                );
                self.status(
                    format!(
                        "Nothing saved: the paper changed elsewhere, and your latest edits cannot be kept as a draft to compare ({why}). The form keeps them; shorten them (or save or discard another draft) and save again"
                    ),
                    true,
                    cx,
                );
            }
            SaveStep::NoConflict => self.status(
                "The paper did not change elsewhere; nothing to resolve",
                false,
                cx,
            ),
            SaveStep::Unchanged => {
                self.close_dialog_quietly(cx);
                self.drafts.store.remove(paper);
                self.drafts_changed();
                if self.editor.as_ref().map(|p| p.id) == Some(paper) {
                    self.set_editor(Some(stored), None, cx);
                }
                self.status(
                    "The draft matches the stored paper; nothing to save",
                    false,
                    cx,
                );
            }
            SaveStep::Preview => {
                self.status(
                    "Review what saving changes, then Save (nothing is saved before)",
                    false,
                    cx,
                );
                self.open_draft_dialog(target, stored, DialogKind::Preview, cx)
            }
            SaveStep::Commit => self.draft_commit(target, stored, cx),
        }
    }
    /// The open draft dialog goes away without a message (the next step replaces it).
    fn close_dialog_quietly(&mut self, cx: &mut Context<Self>) {
        if self.drafts.dialog.is_some() {
            self.close_draft_dialog(None, cx);
        }
    }
    /// Save pressed in the preview: read the stored paper again first, so a version saved
    /// elsewhere while the preview was open opens the field diff instead of being written
    /// over (#115 review). The preview stays open (Save disabled) while it is read.
    fn draft_confirm(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        let Some(dialog) = &mut self.drafts.dialog else {
            return;
        };
        dialog.error = None;
        let (target, seen) = (dialog.target.clone(), dialog.stored.updated_at.clone());
        self.draft_read(target, Intent::Confirm(seen), cx);
        self.status("Checking the stored paper before saving…", false, cx);
    }
    /// Send the existing Update for `target`'s values on top of `stored` (just read).
    fn draft_commit(&mut self, target: Draft, stored: Paper, cx: &mut Context<Self>) {
        let (paper, values) = (target.paper, target.values);
        let update = match crate::drafts::saved_paper(&stored, &values) {
            Ok(p) => p,
            Err(e) => {
                let text = format!("Not saved: {e}");
                if let Some(dialog) = &mut self.drafts.dialog {
                    dialog.error = Some(text.clone());
                }
                return self.status(text, true, cx);
            }
        };
        self.close_dialog_quietly(cx);
        let held = self.drafts.store.get(paper).map(|d| d.values.clone());
        self.draft_request(LibraryRequest::Update(Box::new(update)), move |r| {
            DraftReply::Committed(paper, values.clone(), held.clone(), r)
        });
        self.lock_fields(cx);
        self.status("Saving…", false, cx);
    }
    fn draft_committed(
        &mut self,
        paper: PaperId,
        values: Vec<String>,
        held: Option<Vec<String>>,
        result: Result<LibraryReply, ServiceError>,
        cx: &mut Context<Self>,
    ) {
        let saved = match result {
            Ok(LibraryReply::Paper(p)) => *p,
            Ok(_) => return self.status("Unexpected save reply; draft retained", true, cx),
            Err(e) => return self.status(format!("Save failed: {e}. Draft retained"), true, cx),
        };
        // Only the values that were saved (or the older draft they replaced) leave the
        // store, never edits made after them.
        if self
            .drafts
            .store
            .settle_saved(paper, &values, held.as_deref())
        {
            self.drafts_changed();
        }
        if self.editor.as_ref().map(|p| p.id) == Some(paper) {
            self.drafts.overflow = None;
            self.set_editor(Some(saved.clone()), None, cx);
        }
        if let Some(row) = self.library.papers.iter_mut().find(|p| p.id == paper) {
            *row = saved;
        }
        self.toast(ToastKind::Success, "Saved locally", None, cx);
        self.status("Saved locally", false, cx);
        self.reload(cx);
        self.resume_blocked_paper(cx);
    }
    /// A new paper from the form was saved (its preview committed): the form's values are
    /// no longer an unsaved new paper.
    pub(super) fn settle_new_draft(&mut self) {
        if self.plain_new_form() && self.drafts.store.clear_new().is_some() {
            self.dirty = false;
            self.drafts_changed();
        }
    }
    /// ⌘S on an existing paper: save what the form shows, after checking that the paper did
    /// not change elsewhere. The form's values are sent even when they could not be kept as
    /// a draft (too large): an older kept draft is never saved in their place (#115 review).
    /// `false` (the caller sends the plain Update) only for a clean form without a draft.
    pub(super) fn save_open_paper(&mut self, paper: PaperId, cx: &mut Context<Self>) -> bool {
        if !self.dirty && !self.drafts.store.contains(paper) {
            return false;
        }
        self.draft_check(paper, Intent::Save, cx);
        true
    }
    /// Discard: drop the paper's draft (the stored paper is unchanged); Undo puts it back.
    pub(super) fn draft_discard(&mut self, paper: PaperId, cx: &mut Context<Self>) {
        if self.editor.as_ref().map(|p| p.id) == Some(paper) && self.dirty {
            return self.discard_edits(cx);
        }
        let Some(draft) = self.drafts.store.remove(paper) else {
            return self.refuse(
                draft_ids::DISCARD,
                crate::commands::DisabledReason::NoDraft,
                cx,
            );
        };
        self.drafts_changed();
        let title = draft.title().to_owned();
        self.toast(
            ToastKind::Info,
            format!("Draft of “{title}” discarded"),
            Some(Undo::Draft(Box::new(draft))),
            cx,
        );
        self.status(
            format!("Draft of “{title}” discarded; the stored paper is unchanged"),
            false,
            cx,
        );
    }
    /// Discarding the open form's edits removes its draft too (Undo puts it back).
    pub(super) fn forget_open_draft(&mut self) -> Option<Undo> {
        let undo = match &self.editor {
            Some(p) => self
                .drafts
                .store
                .remove(p.id)
                .map(|d| Undo::Draft(Box::new(d))),
            None if self.plain_new_form() => self.drafts.store.clear_new().map(Undo::NewDraft),
            None => None,
        };
        self.drafts.overflow = None;
        self.drafts_changed();
        undo
    }
    /// Undo a discard: the draft is kept again (and shown, when its paper is open and clean).
    pub(super) fn undo_discard(&mut self, undo: Undo, cx: &mut Context<Self>) {
        // Never put an older snapshot over edits made after the discard: those are either
        // a newer kept draft or unsaved edits in the open form (#115 review).
        let target = match &undo {
            Undo::Draft(draft) => Some(draft.paper),
            Undo::NewDraft(_) => None,
            _ => return,
        };
        let open_edits = self.dirty
            && match target {
                Some(paper) => self.editor.as_ref().map(|p| p.id) == Some(paper),
                None => self.plain_new_form(),
            };
        if open_edits || !self.drafts.store.can_restore(target) {
            return self.status(
                "Not restored: this paper has newer edits since the discard",
                true,
                cx,
            );
        }
        let restored = match undo {
            Undo::Draft(draft) => {
                let paper = draft.paper;
                self.drafts.store.insert(*draft).map(|()| Some(paper))
            }
            Undo::NewDraft(values) => self.drafts.store.record_new(values).map(|_| None),
            _ => return,
        };
        match restored {
            Ok(paper) => {
                self.drafts_changed();
                let open = self.editor.as_ref().map(|p| p.id);
                if !self.dirty
                    && (open == paper && paper.is_some()
                        || paper.is_none() && self.plain_new_form())
                {
                    self.apply_kept_draft(paper.is_none(), cx);
                }
                self.status("Draft restored", false, cx);
            }
            Err(e) => self.status(format!("Draft not restored: {e}"), true, cx),
        }
    }
    /// Settle a conflict: rebase the draft onto `stored` (`Some`), or drop it (`None`).
    fn resolve_draft(&mut self, prefer: Option<Prefer>, cx: &mut Context<Self>) {
        let Some(dialog) = self.drafts.dialog.as_ref() else {
            return;
        };
        let (paper, stored) = (dialog.paper, dialog.stored.clone());
        let Some(draft) = self.drafts.store.get(paper).cloned() else {
            return self.close_draft_dialog(Some("That draft is gone; nothing to do".into()), cx);
        };
        let open = self.editor.as_ref().map(|p| p.id) == Some(paper);
        let message = match prefer
            .and_then(|prefer| draft.rebase(&stored, prefer).map(|d| (prefer, d)))
        {
            Some((prefer, rebased)) => match self.drafts.store.insert(rebased) {
                Ok(()) => match prefer {
                    Prefer::Draft => {
                        "Draft kept on top of the newer version — nothing saved yet; Save (preview) when ready"
                    }
                    Prefer::Stored => {
                        "Stored values taken where both changed; your other edits stay in the draft (not saved)"
                    }
                },
                Err(e) => {
                    if let Some(d) = &mut self.drafts.dialog {
                        d.error = Some(e.to_string());
                    }
                    return cx.notify();
                }
            },
            None => {
                self.drafts.store.remove(paper);
                if prefer.is_none() {
                    self.toast(
                        ToastKind::Info,
                        format!("Draft of “{}” discarded", draft.title()),
                        Some(Undo::Draft(Box::new(draft))),
                        cx,
                    );
                    "Draft discarded; the stored version is shown"
                } else {
                    "Nothing of the draft differs from the stored version any more; no draft is left"
                }
            }
        };
        self.drafts_changed();
        if let Some(row) = self.library.papers.iter_mut().find(|p| p.id == paper) {
            *row = stored.clone();
        }
        if open {
            // The form shows the newer version, with the rebased draft (if any) on top.
            self.dirty = false;
            self.set_editor(Some(stored), None, cx);
        }
        self.close_draft_dialog(Some(message.into()), cx);
    }

    // ── The dialog ────────────────────────────────────────────────────────────────────

    fn open_draft_dialog(
        &mut self,
        target: Draft,
        stored: Paper,
        kind: DialogKind,
        cx: &mut Context<Self>,
    ) {
        self.drafts.dialog = Some(DraftDialog {
            paper: target.paper,
            target,
            stored,
            kind,
            error: None,
        });
        cx.notify();
    }
    /// From `render`: focus the dialog on the frame it appears (remembering where focus
    /// was), and give focus back there on the frame after it closed (ADR §7 rule 2).
    pub(super) fn focus_draft_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.drafts.dialog.is_none() {
            if let Some(focus) = self.drafts.dialog_restore.take() {
                window.defer(cx, move |window, cx| focus.focus(window, cx));
            }
            return;
        }
        if self.drafts.dialog_restore.is_none()
            && !self.drafts.dialog_focus.contains_focused(window, cx)
        {
            self.drafts.dialog_restore =
                Some(window.focused(cx).unwrap_or_else(|| self.main_focus()));
            let focus = self.drafts.dialog_focus.clone();
            window.defer(cx, move |window, cx| focus.focus(window, cx));
        }
    }
    fn close_draft_dialog(&mut self, message: Option<String>, cx: &mut Context<Self>) {
        self.drafts.dialog = None;
        // The dialog acted (saved, settled): the control it was opened from may be gone
        // (a toolbar or menu row of the old state), so focus returns to the main pane.
        if self.drafts.dialog_restore.is_some() {
            self.drafts.dialog_restore = Some(self.main_focus());
        }
        if let Some(message) = message {
            self.status(message, false, cx);
        }
        cx.notify();
    }
    /// The Save (preview) or conflict dialog, over the window.
    pub(super) fn draft_dialog_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.drafts.dialog.as_ref()?;
        let draft = &dialog.target;
        let title = draft.title().to_owned();
        let dismiss =
            cx.listener(|this, _: &ClickEvent, window, cx| this.dismiss_draft_dialog(window, cx));
        let mut d = match dialog.kind {
            DialogKind::Preview => {
                let changes = draft.changes(&dialog.stored);
                Dialog::new("draft-preview", format!("Save “{title}”?"))
                    .body(hint(format!(
                        "{} field{} will change in the stored paper. Nothing is saved until you press Save.",
                        changes.len(),
                        if changes.len() == 1 { "" } else { "s" }
                    )))
                    .body(diff_table(
                        ["Field", "Stored now", "After saving"],
                        changes
                            .iter()
                            .map(|c| (c.field, c.stored.clone(), c.draft.clone(), None))
                            .collect(),
                    ))
                    .action(Button::new("draft-preview-cancel", "Cancel").build().on_click(dismiss))
                    .action(
                        Button::new("draft-preview-save", "Save")
                            .primary()
                            .enabled(!self.locked())
                            .build()
                            .on_click(cx.listener(|this, _, _, cx| this.draft_confirm(cx))),
                    )
            }
            DialogKind::Conflict => {
                let diff = draft.conflict_diff(&dialog.stored);
                let overlap = diff.iter().filter(|d| d.side == Side::Both).count();
                let elsewhere = diff
                    .iter()
                    .any(|d| matches!(d.side, Side::Stored | Side::Both | Side::Agree));
                Dialog::new("draft-conflict", format!("“{title}” changed elsewhere"))
                    .width(px(640.))
                    .body(hint(
                        "Another client saved this paper after you started editing it. Nothing has been written; compare and choose.",
                    ))
                    .body(diff_table(
                        ["Field", "Stored now", "Your draft"],
                        diff.iter()
                            .map(|d| {
                                (
                                    d.field,
                                    d.stored.clone(),
                                    d.draft.clone(),
                                    Some(match d.side {
                                        Side::Draft => ("Changed here", Tone::Accent),
                                        Side::Stored => ("Changed elsewhere", Tone::Neutral),
                                        Side::Both => ("Changed in both", Tone::Danger),
                                        Side::Agree => ("Same change", Tone::Neutral),
                                    }),
                                )
                            })
                            .collect(),
                    ))
                    .body(hint(if !elsewhere {
                        "No field of this form changed elsewhere (only the paper's other data or its Trash state). Keeping your draft is safe."
                            .to_string()
                    } else if overlap == 0 {
                        "No field changed in both places: keeping your draft takes the other changes as well."
                            .to_string()
                    } else {
                        format!(
                            "{overlap} field{} changed in both places. Keep my draft uses your values there; Take stored uses the stored ones. Fields changed on one side only keep that change either way.",
                            if overlap == 1 { "" } else { "s" }
                        )
                    }))
                    .action(
                        Button::new("draft-conflict-discard", "Discard draft")
                            .danger()
                            .build()
                            .on_click(cx.listener(|this, _, _, cx| this.resolve_draft(None, cx))),
                    )
                    .action(Button::new("draft-conflict-cancel", "Later").build().on_click(dismiss))
                    .action(
                        Button::new("draft-conflict-stored", "Take stored")
                            .build()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.resolve_draft(Some(Prefer::Stored), cx)
                            })),
                    )
                    .action(
                        Button::new("draft-conflict-keep", "Keep my draft")
                            .primary()
                            .build()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.resolve_draft(Some(Prefer::Draft), cx)
                            })),
                    )
            }
        };
        if let Some(error) = &dialog.error {
            d = d.body(div().text_color(rgb(tok().danger)).child(error.clone()));
        }
        let entity = cx.entity().downgrade();
        Some(
            d.focus(&self.drafts.dialog_focus)
                .on_dismiss(move |window, cx| {
                    let _ = entity.update(cx, |this, cx| this.dismiss_draft_dialog(window, cx));
                })
                .build()
                .into_any_element(),
        )
    }
    fn dismiss_draft_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let restore = self.drafts.dialog_restore.take();
        self.drafts.dialog = None;
        // A Save already pressed in this dialog may still be re-reading the stored paper:
        // drop that read, so its reply can no longer commit after "Nothing saved" (#115
        // review). The dialog is closed before any Update is sent, so only reads are here.
        if self.drafts.in_flight.take().is_some() {
            self.lock_fields(cx);
        }
        match restore {
            Some(focus) => focus.focus(window, cx),
            None => self.main_focus().focus(window, cx),
        }
        self.status("Nothing saved; the draft is kept", false, cx);
    }

    // ── Badges and the drafts menu ────────────────────────────────────────────────────

    /// The Action Context for one paper's badge (its draft actions, whatever is selected).
    fn badge_context(&self, paper: PaperId) -> ActionContext {
        let (drafts, conflicts) = self.draft_facts(&[paper]);
        ActionContext {
            papers: vec![paper],
            open_paper: self.editor.as_ref().map(|p| p.id),
            drafts,
            conflicts,
            ..Default::default()
        }
    }
    /// The draft rows of a menu for `paper` (row menu, badge menu, drafts list).
    pub(super) fn draft_entries_for(
        &self,
        paper: PaperId,
    ) -> Vec<crate::menu::Entry<menu_ui::MenuAction>> {
        let context = self.badge_context(paper);
        let mut entries = Vec::new();
        if context.conflicts.contains(&paper) {
            entries.push(self.command_entry_in(&context, "Resolve conflict…", draft_ids::RESOLVE));
        } else {
            entries.push(self.command_entry_in(&context, "Save draft (preview)…", draft_ids::SAVE));
        }
        entries.push(self.command_entry_in(&context, "Discard draft", draft_ids::DISCARD));
        entries
    }
    /// Every draft: open, save (preview) or discard it; the new-paper form's too.
    pub(super) fn drafts_menu_entries(&self) -> Vec<crate::menu::Entry<menu_ui::MenuAction>> {
        use crate::menu::Entry;
        let mut entries: Vec<Entry<menu_ui::MenuAction>> = self
            .drafts
            .store
            .drafts()
            .iter()
            .map(|d| {
                let paper = d.paper;
                let mut rows = vec![Entry::item(
                    "Open in Tab",
                    menu_ui::MenuAction::OpenInTab(crate::shell::ObjectRef::Paper(paper)),
                )];
                rows.extend(self.draft_entries_for(paper));
                let conflict = self.draft_conflict(d);
                Entry::submenu(
                    format!("{}{}", if conflict { "⚠ " } else { "" }, d.title()),
                    rows,
                )
            })
            .collect();
        if self.drafts.store.new_paper().is_some() {
            entries.push(self.command_entry("New paper (unsaved)…", crate::commands::ids::NEW));
        }
        if entries.is_empty() {
            entries.push(Entry::Note("No unsaved drafts".into()));
        }
        entries
    }
    /// The status bar's drafts count (opens the drafts menu).
    pub(super) fn drafts_indicator(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let n = self.drafts.store.len() + usize::from(self.drafts.store.new_paper().is_some());
        if n == 0 {
            return None;
        }
        let conflict = self
            .drafts
            .store
            .drafts()
            .iter()
            .any(|d| self.draft_conflict(d));
        let label = if n == 1 {
            "1 draft".to_string()
        } else {
            format!("{n} drafts")
        };
        Some(
            div()
                .id("drafts-indicator")
                .flex_none()
                .cursor_pointer()
                .role(Role::Button)
                .aria_label("Unsaved drafts")
                .child(badge(
                    label,
                    if conflict { Tone::Danger } else { Tone::Warn },
                ))
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    this.action_anchor = Some(event.position());
                    this.run_command(draft_ids::LIST, window, cx);
                    this.action_anchor = None;
                })),
        )
    }
    /// The list row's "Draft" / "Conflict" badge; a click opens that paper's draft actions.
    pub(super) fn row_badge_element(
        &self,
        row: &Paper,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (label, tone) = self.row_badge(row)?;
        let paper = row.id;
        Some(
            div()
                .id(("draft-badge", index))
                .flex_none()
                .mr_1()
                .cursor_pointer()
                .child(badge(label, tone))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_menu(
                        menu_ui::MenuKind::Draft(paper),
                        event.position(),
                        window,
                        cx,
                    );
                })),
        )
    }
    /// The Inspector heading's badge and, for a conflict, the banner with Resolve.
    pub(super) fn open_draft_banner(&self, cx: &mut Context<Self>) -> Option<Div> {
        let paper = self.editor.as_ref()?.id;
        let draft = self.drafts.store.get(paper)?;
        if !self.draft_conflict(draft) {
            return None;
        }
        Some(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .rounded(px(RADIUS.md))
                .bg(rgb(tok().danger_soft))
                .text_color(rgb(tok().danger))
                .child(icon(Icon::TriangleAlert, tok().danger))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child("This paper changed elsewhere after you edited it. Saving is paused until you resolve it."),
                )
                .child(
                    Button::new("resolve-open-draft", "Resolve…")
                        .tip(Tip::command(draft_ids::RESOLVE))
                        .build()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.run_command(draft_ids::RESOLVE, window, cx)
                        })),
                ),
        )
    }
    /// Whether the open paper's draft conflicts (⌘S is paused).
    pub(super) fn open_draft_conflict(&self) -> bool {
        self.editor
            .as_ref()
            .and_then(|p| self.drafts.store.get(p.id))
            .is_some_and(|d| self.draft_conflict(d))
    }
    pub(super) fn open_draft_badge(&self) -> Option<Div> {
        let paper = self.editor.as_ref()?.id;
        let draft = self.drafts.store.get(paper)?;
        Some(if self.draft_conflict(draft) {
            badge("Conflict", Tone::Danger)
        } else {
            badge("Draft", Tone::Warn)
        })
    }
}

/// One row of [`diff_table`]: field, stored value, draft value and the side badge.
type DiffRow = (&'static str, String, String, Option<(&'static str, Tone)>);
/// A three-column comparison (field, stored, draft) with an optional side badge per row.
fn diff_table(heads: [&'static str; 3], rows: Vec<DiffRow>) -> Stateful<Div> {
    let cell = |text: String, muted: bool| {
        div()
            .flex_1()
            .min_w_0()
            .px_2()
            .overflow_hidden()
            .when(muted, |el| el.text_color(rgb(tok().muted)))
            .child(if text.is_empty() {
                "—".to_string()
            } else {
                text
            })
    };
    div()
        .id("draft-diff")
        .max_h(px(360.))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .rounded(px(RADIUS.md))
        .border_1()
        .border_color(rgb(tok().border))
        .child(
            div()
                .flex()
                .py_1()
                .bg(rgb(tok().surface_alt))
                .text_size(px(dims().font_small))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(tok().muted))
                .child(div().w(px(150.)).flex_none().px_2().child(heads[0]))
                .child(cell(heads[1].into(), true))
                .child(cell(heads[2].into(), true)),
        )
        .children(rows.into_iter().map(|(field, stored, draft, side)| {
            div()
                .flex()
                .items_center()
                .py_1()
                .border_t_1()
                .border_color(rgb(tok().border))
                .child(
                    div()
                        .w(px(150.))
                        .flex_none()
                        .px_2()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(field),
                        )
                        .when_some(side, |el, (label, tone)| {
                            el.child(div().flex().child(badge(label, tone)))
                        }),
                )
                .child(cell(stored, false))
                .child(cell(draft, false))
        }))
}
