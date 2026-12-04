//! #92 (M6-9) Universal Add: one dialog for every way of adding papers. A paste or typed
//! text (DOI, link, title, BibTeX, RIS) or dropped / picked files (PDFs, a folder, a .bib /
//! .ris file) is classified by `crate::universal_add` and sent to the existing flow: DOI
//! lookup, #33 preview / commit, bibliography parse and batches, PDF inspection. A clean
//! preview is saved at once; a duplicate or a problem opens the existing Import review.
//!
//! The clipboard is read only by the field's own paste (⌘V). The network is used only by
//! "Fetch", for DOIs. Nothing is written before the person presses the main button.
use super::*;
use crate::ui::components::Dialog;
use crate::universal_add::{
    self as ua, DoiFetch, DroppedPath, FileFacts, FileRoute, Input, Primary, Settle,
};
use std::path::PathBuf;

/// What the dialog is doing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) enum Stage {
    #[default]
    Ready,
    /// A request of this dialog is running (what it is, for the progress line).
    Working(String),
    /// The last attempt did not add anything; why.
    Problem(String),
}

/// The replies the dialog waits for (taken by the reply handlers).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Flow {
    /// DOIs being looked up one after another (Lane::Doi).
    Fetch(DoiFetch),
    /// A pasted or dropped bibliography being parsed (Lane::Import).
    Parse,
    /// A preview of the dialog's candidates (Lane::Import).
    Preview { file: Option<FileFacts> },
    /// The commit of a clean preview (Lane::Import); the title of a single paper.
    Saving { title: Option<String> },
}

pub(super) struct AddState {
    pub open: bool,
    pub input: Entity<TextInput>,
    /// A pasted block (lines kept), shown under the field.
    pub block: Option<String>,
    /// Dropped or picked paths.
    pub files: Vec<DroppedPath>,
    /// Where the papers go (collection and tags), chosen in the dialog.
    pub destination: ImportDestination,
    pub stage: Stage,
    pub flow: Option<Flow>,
    /// A multi-DOI fetch where some DOIs had no metadata: why, and those DOIs (left in the
    /// dialog after the others are saved, so Fetch retries only them).
    pub partial: Option<(String, Vec<String>)>,
    /// Why the last preview went to the Import review (its banner).
    pub review_note: Option<String>,
    /// The dialog's destination, kept for the New paper form "Enter details manually…" /
    /// "Create with this link…" opened (its save files the paper there, not in the list
    /// being viewed). Cleared by another New paper or when an existing paper is edited.
    pub manual_destination: Option<ImportDestination>,
    pub focus: FocusHandle,
    restore: Option<FocusHandle>,
    picker_generation: u64,
}

impl AddState {
    pub fn new(cx: &mut Context<LibraryView>) -> Self {
        let input = cx.new(|cx| {
            let mut input = TextInput::new("Paste or type a DOI, link, title, BibTeX or RIS…", cx);
            input.block_paste = true;
            input
        });
        Self {
            open: false,
            input,
            block: None,
            files: vec![],
            destination: ImportDestination::default(),
            stage: Stage::Ready,
            flow: None,
            partial: None,
            review_note: None,
            manual_destination: None,
            focus: cx.focus_handle(),
            restore: None,
            picker_generation: 0,
        }
    }
}

/// What the dialog currently holds, classified.
enum Content {
    Text(Input),
    Files(FileRoute),
}

impl LibraryView {
    pub(super) fn subscribe_add_inputs(&mut self, cx: &mut Context<Self>) {
        let input = self.add.input.clone();
        cx.subscribe(&input, |this, _, _: &text_input::Edited, cx| {
            // Typing replaces a pasted block or dropped files.
            if !this.add.input.read(cx).content.trim().is_empty() {
                this.add.block = None;
                this.add.files.clear();
            }
            if !matches!(this.add.stage, Stage::Working(_)) {
                this.add.stage = Stage::Ready;
            }
            cx.notify();
        })
        .detach();
        cx.subscribe(&input, |this, _, pasted: &text_input::PastedBlock, cx| {
            if matches!(this.add.stage, Stage::Working(_)) {
                return;
            }
            this.add.block = Some(pasted.0.clone());
            this.add.files.clear();
            this.add
                .input
                .update(cx, |i, cx| i.set_text(String::new(), cx));
            this.add.stage = Stage::Ready;
            cx.notify();
        })
        .detach();
        cx.subscribe(&input, |this, _, _: &text_input::Submitted, cx| {
            this.add_primary(cx)
        })
        .detach();
    }

    /// Open the dialog (the ＋ Add button, ⇧⌘N, the palette, the toolbar's Add). The
    /// destination starts as the list being viewed (its collection and tags).
    pub(super) fn add_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.add.open {
            self.add.open = true;
            self.add.block = None;
            self.add.files.clear();
            self.add.stage = Stage::Ready;
            self.add.partial = None;
            self.add.destination = self.destination();
            self.add
                .input
                .update(cx, |i, cx| i.set_text(String::new(), cx));
            self.add.restore = Some(
                window
                    .focused(cx)
                    .filter(|f| *f != self.menu_focus)
                    .unwrap_or_else(|| self.main_focus()),
            );
        }
        let focus = self.add.input.focus_handle(cx);
        window.defer(cx, move |window, cx| focus.focus(window, cx));
        cx.notify();
    }

    /// Open the dialog with dropped or picked paths in it.
    pub(super) fn add_open_with_paths(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add_open(window, cx);
        self.add_set_paths(paths, cx);
    }

    /// #109 whether dropped files would be taken now (not while it reads or saves).
    pub(super) fn add_can_take_files(&self) -> bool {
        !matches!(self.add.stage, Stage::Working(_))
    }

    fn add_set_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if matches!(self.add.stage, Stage::Working(_)) {
            return;
        }
        self.add.files = paths
            .into_iter()
            .map(|path| DroppedPath {
                is_dir: path.is_dir(),
                path,
            })
            .collect();
        self.add.block = None;
        self.add
            .input
            .update(cx, |i, cx| i.set_text(String::new(), cx));
        self.add.stage = Stage::Ready;
        cx.notify();
    }

    /// Close the dialog. A running lookup is cancelled; local work that is already running
    /// (parse, preview, save) keeps the dialog open until it ends.
    pub(super) fn add_close(&mut self, cx: &mut Context<Self>) -> bool {
        match self.add.flow {
            Some(Flow::Fetch(_)) => {
                self.invalidate_doi();
                self.add.flow = None;
            }
            Some(_) => return false,
            None => {}
        }
        self.add.open = false;
        self.add.stage = Stage::Ready;
        cx.notify();
        true
    }

    /// From `render`: give focus back to where it was once the dialog has closed.
    pub(super) fn focus_add_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.add.open
            && let Some(focus) = self.add.restore.take()
        {
            window.defer(cx, move |window, cx| focus.focus(window, cx));
        }
    }

    /// From the message pump: a lookup or import request the dialog waits for was replaced
    /// by another operation (its reply will never be handled): say so.
    pub(super) fn add_tick(&mut self, cx: &mut Context<Self>) {
        let lost = match &self.add.flow {
            Some(Flow::Fetch(_)) => !self.busy(Lane::Doi),
            Some(_) => !self.busy(Lane::Import),
            None => false,
        };
        if lost {
            self.add.flow = None;
            self.add.stage = Stage::Problem(
                "Another operation took over before this one finished; nothing was saved. Press the button again to retry."
                    .into(),
            );
            cx.notify();
        }
    }

    fn add_content(&self, cx: &App) -> Content {
        if !self.add.files.is_empty() {
            return Content::Files(ua::route_files(&self.add.files));
        }
        let text = match &self.add.block {
            Some(block) => block.clone(),
            None => self.add.input.read(cx).content.to_string(),
        };
        Content::Text(ua::classify(&text))
    }

    /// The text of the input (block or field), for the flows that send it.
    fn add_text(&self, cx: &App) -> String {
        match &self.add.block {
            Some(block) => block.clone(),
            None => self.add.input.read(cx).content.to_string(),
        }
    }

    /// The field is read-only while an operation runs: what it sends was read when it
    /// started, and a later edit would otherwise be dropped when the dialog closes.
    pub(super) fn add_sync_input(&mut self, cx: &mut Context<Self>) {
        let enabled = !matches!(self.add.stage, Stage::Working(_));
        if self.add.input.read(cx).enabled != enabled {
            self.add.input.update(cx, |input, cx| {
                input.enabled = enabled;
                cx.notify();
            });
        }
    }

    /// The main button: Fetch, Add or Add PDFs.
    pub(super) fn add_primary(&mut self, cx: &mut Context<Self>) {
        if !self.add.open || matches!(self.add.stage, Stage::Working(_)) {
            return;
        }
        // An unfinished IME conversion is not the text yet (as Enter, and the other forms).
        if self.add.input.read(cx).is_composing() {
            self.add.stage = Stage::Problem(
                "Finish the input conversion (IME), then press the button again.".into(),
            );
            cx.notify();
            return;
        }
        if self.locked() || self.busy(Lane::Doi) {
            self.add.stage = Stage::Problem(
                "Wait for the current operation to finish, then press the button again.".into(),
            );
            cx.notify();
            return;
        }
        self.add.partial = None;
        self.add.review_note = None;
        let destination = self.add.destination.clone();
        match self.add_content(cx) {
            Content::Text(Input::Dois(items)) => {
                self.add.flow = Some(Flow::Fetch(DoiFetch::new(items)));
                self.add_fetch_next(cx);
            }
            Content::Text(Input::Title(title)) => {
                self.add_preview(vec![ua::title_draft(&title)], cx);
            }
            Content::Text(Input::Bibliography { format, .. }) => {
                let text = self.add_text(cx);
                self.add_parse(ImportRequestUi::ParseText { text, format }, destination, cx);
            }
            Content::Files(FileRoute::Bibliography { path, format }) => {
                self.add_parse(ImportRequestUi::Parse { path, format }, destination, cx);
            }
            Content::Files(FileRoute::Pdfs(paths)) => {
                self.add_inspect(Selection::Files(paths), destination, cx)
            }
            Content::Files(FileRoute::Folder(path)) => {
                let recursive = self.recursive;
                self.add_inspect(Selection::Folder { path, recursive }, destination, cx)
            }
            Content::Text(input) => {
                self.add.stage = Stage::Problem(ua::describe(&input));
            }
            Content::Files(route) => {
                self.add.stage = Stage::Problem(ua::describe_files(&route));
            }
        }
        cx.notify();
    }

    /// Look up the next DOI of the fetch (one request at a time on the lookup lane).
    fn add_fetch_next(&mut self, cx: &mut Context<Self>) {
        let Some(Flow::Fetch(fetch)) = &self.add.flow else {
            return;
        };
        let Some(item) = fetch.current().cloned() else {
            return;
        };
        let progress = if fetch.total() > 1 {
            format!(" ({} of {})", fetch.done() + 1, fetch.total())
        } else {
            String::new()
        };
        self.add.stage = Stage::Working(format!(
            "Fetching metadata for {}{progress} from Crossref / DataCite…",
            item.doi
        ));
        let cancel = self.cancels.start_doi();
        let doi = item.doi.clone();
        self.call(
            Lane::Doi,
            |result| Event::Doi(Box::new(result)),
            |c, done| c.resolve(doi, cancel, done),
        );
        self.status(
            format!("Network: looking up {} (read-only)…", item.doi),
            false,
            cx,
        );
    }

    /// A lookup reply for the dialog's fetch. Returns false when the reply is not the
    /// dialog's (the Inspector's DOI lookup handles it).
    pub(super) fn add_doi_reply(
        &mut self,
        result: &mut Option<Result<MetadataResolution, ServiceError>>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Flow::Fetch(fetch)) = &mut self.add.flow else {
            return false;
        };
        if let Some(result) = result.take() {
            fetch.record(result);
        }
        if !fetch.finished() {
            self.add_fetch_next(cx);
            return true;
        }
        let Some(Flow::Fetch(fetch)) = self.add.flow.take() else {
            return true;
        };
        self.add.partial = fetch.problem().map(|problem| {
            (
                problem,
                fetch.failed().iter().map(|(doi, _)| doi.clone()).collect(),
            )
        });
        if fetch.fetched().is_empty() {
            let problem = fetch
                .problem()
                .unwrap_or_else(|| "No metadata was found; nothing was saved.".into());
            self.add.stage = Stage::Problem(problem.clone());
            self.status(problem, true, cx);
            return true;
        }
        self.add_preview(fetch.fetched().to_vec(), cx);
        true
    }

    /// Preview candidates (title, fetched DOIs) with the dialog's destination.
    fn add_preview(&mut self, candidates: Vec<PaperDraft>, cx: &mut Context<Self>) {
        // The preview replaces an unconfirmed one (a paused bibliography stays paused).
        if !self.pause_file_review() {
            self.add.stage = Stage::Problem(self.message.clone());
            return;
        }
        let destination = self.bind(self.add.destination.clone());
        let n = candidates.len();
        self.add.flow = Some(Flow::Preview { file: None });
        self.add.stage = Stage::Working(if n == 1 {
            "Checking the library for duplicates…".into()
        } else {
            format!("Checking {n} papers against the library for duplicates…")
        });
        self.call(Lane::Import, Event::Import, |c, done| {
            c.import(
                ImportRequestUi::Preview(ImportRequest {
                    candidates,
                    destination,
                }),
                done,
            )
        });
        self.lock_fields(cx);
    }

    /// Parse a pasted or dropped bibliography into a new file review.
    fn add_parse(
        &mut self,
        request: ImportRequestUi,
        destination: ImportDestination,
        cx: &mut Context<Self>,
    ) {
        self.invalidate_doi();
        let client = self.client.clone();
        let result = self.reviews.replace_file(|id| {
            client.import(ImportRequestUi::Cancel(id.clone()), Box::new(|_| {}))
        });
        if let Err(error) = result {
            self.add.stage = Stage::Problem(format!(
                "Cannot release the current import preview: {error}. Retry."
            ));
            return;
        }
        self.reviews.active.destination = Some(destination);
        self.parsed = None;
        self.diagnostics.clear();
        self.add.flow = Some(Flow::Parse);
        self.add.stage = Stage::Working("Reading the entries…".into());
        self.call(Lane::Import, Event::Import, |c, done| {
            c.import(request, done)
        });
        self.lock_fields(cx);
    }

    /// Hand PDFs or a folder to the existing inspection (its per-file review follows).
    fn add_inspect(
        &mut self,
        selection: Selection,
        destination: ImportDestination,
        cx: &mut Context<Self>,
    ) {
        self.add_close(cx);
        self.inspect(selection, PdfIntent::RegisterNew, cx);
        // After `inspect`, which forgets an earlier inspection's destination.
        self.pdf_destination = Some(destination);
    }

    /// The bibliography was parsed: preview its first batch.
    pub(super) fn add_parsed(&mut self, records: usize, errors: usize, cx: &mut Context<Self>) {
        if records == 0 {
            let first = self
                .parsed
                .as_ref()
                .and_then(|p| p.diagnostics.iter().find(|d| d.error))
                .map(|d| format!(" Line {}: {}.", d.line, d.message))
                .unwrap_or_default();
            self.add.stage = Stage::Problem(format!(
                "No entry could be read, so nothing was added.{first}"
            ));
            return;
        }
        let count = records.min(self.batch_size);
        let destination = self.bind(
            self.reviews
                .active
                .destination
                .clone()
                .unwrap_or_else(|| self.add.destination.clone()),
        );
        self.add.flow = Some(Flow::Preview {
            file: Some(FileFacts {
                errors,
                total: records,
            }),
        });
        self.add.stage = Stage::Working(format!(
            "Checking {} against the library for duplicates…",
            if count == 1 {
                "1 entry".to_string()
            } else {
                format!("{count} entries")
            }
        ));
        self.call(Lane::Import, Event::Import, |c, done| {
            c.import(
                ImportRequestUi::PreviewFile {
                    start: 0,
                    count,
                    destination,
                },
                done,
            )
        });
        cx.notify();
    }

    /// The preview arrived: save it if it is clean, else open the Import review.
    pub(super) fn add_settle(&mut self, file: Option<FileFacts>, cx: &mut Context<Self>) {
        let Some(preview) = self.reviews.active.preview.as_ref() else {
            return;
        };
        match ua::settle(preview, file) {
            Settle::Save(commit) => {
                let title = match preview.candidates.as_slice() {
                    [one] => Some(one.draft.title.clone()),
                    _ => None,
                };
                for decision in commit.decisions {
                    self.reviews
                        .active
                        .choose(decision.candidate_index, decision.action);
                }
                self.add.flow = Some(Flow::Saving { title });
                self.add.stage = Stage::Working("Saving…".into());
                self.commit_review(cx);
            }
            Settle::Review(reason) => {
                // DOIs of the same paste that could not be fetched stay listed: the dialog
                // reopens with them once the review is saved or cancelled.
                let text = match &self.add.partial {
                    Some((problem, _)) => format!(
                        "{} {problem}. They stay in Add Papers to retry after this review.",
                        reason.text()
                    ),
                    None => reason.text(),
                };
                self.add.review_note = Some(text.clone());
                self.add.open = false;
                self.add.stage = Stage::Ready;
                self.go_screen(Screen::Import, cx);
                self.status(text, false, cx);
            }
        }
    }

    /// The clean preview was saved.
    pub(super) fn add_saved(
        &mut self,
        outcome: &ImportOutcome,
        title: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let collection = self.add.destination.collection.and_then(|id| {
            self.organization
                .collections
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.name.clone())
        });
        let text = ua::saved_text(
            outcome.created.len(),
            title.as_deref(),
            collection.as_deref(),
        );
        let undo = (!outcome.created.is_empty()).then(|| Undo::Lifecycle {
            papers: outcome.created.clone(),
            restore: false,
        });
        self.toast(ToastKind::Success, text.clone(), undo, cx);
        if let [one] = outcome.created.as_slice() {
            self.load_paper(*one);
        }
        if self.add_retry_failed(cx) {
            self.status(text, false, cx);
        } else {
            self.add.open = false;
            self.add.stage = Stage::Ready;
            self.status(format!("{text}. Saved locally"), false, cx);
        }
    }

    /// Some DOIs of the paste had no metadata: (re)open the dialog with only them and why,
    /// after the rest was saved directly or through the Import review. False if none failed.
    pub(super) fn add_retry_failed(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((problem, failed)) = self.add.partial.take() else {
            return false;
        };
        self.add.open = true;
        self.add.block = (failed.len() > 1).then(|| failed.join("\n"));
        let single = if failed.len() == 1 {
            failed[0].clone()
        } else {
            String::new()
        };
        self.add.input.update(cx, |i, cx| i.set_text(single, cx));
        self.add.files.clear();
        self.add.stage = Stage::Problem(problem);
        cx.notify();
        true
    }

    /// An import request of the dialog failed.
    pub(super) fn add_failed(&mut self, error: &ServiceError) {
        self.add.stage = Stage::Problem(format!("Nothing was added: {error}."));
    }

    /// "Enter details manually…": the New paper form, filled with what the input named.
    fn add_manually(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prefill = match self.add_content(cx) {
            Content::Text(Input::Title(title)) => Some((0, title)),
            Content::Text(Input::Dois(items)) if items.len() == 1 => {
                Some((2, items[0].doi.clone()))
            }
            Content::Text(Input::Link(link)) => Some((11, link)),
            _ => None,
        };
        if !self.add_close(cx) {
            return;
        }
        let destination = self.add.destination.clone();
        self.new_paper(&New, window, cx);
        if self.editor.is_none() {
            self.add.manual_destination = Some(destination);
        }
        // Fill only an empty form (New may bring back an earlier unsaved new paper).
        if let Some((index, value)) = prefill
            && self.editor.is_none()
            && self.fields.iter().all(|f| f.read(cx).content.is_empty())
            && let Some(field) = self.fields.get(index)
        {
            field.update(cx, |f, cx| f.set_text(value, cx));
            self.form_edited(cx);
        }
        if let Some(field) = self.fields.first() {
            let focus = field.focus_handle(cx);
            window.defer(cx, move |window, cx| focus.focus(window, cx));
        }
    }

    /// "Choose files…" / "Choose folder…": the paths go into the dialog like a drop.
    fn add_pick(&mut self, folder: bool, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: !folder,
            prompt: Some(
                if folder {
                    "Choose a folder of PDFs"
                } else {
                    "Choose PDFs or a .bib / .ris file"
                }
                .into(),
            ),
        });
        self.add.picker_generation += 1;
        let generation = self.add.picker_generation;
        cx.spawn(async move |view, cx| {
            let result = picker.await;
            let _ = view.update(cx, |this, cx| {
                if generation != this.add.picker_generation || !this.add.open {
                    return;
                }
                match result {
                    Ok(Ok(Some(paths))) => this.add_set_paths(paths, cx),
                    Ok(Ok(None)) => {}
                    // The platform error can name private paths (a portal socket): not shown.
                    Ok(Err(_)) | Err(_) => {
                        this.add.stage = Stage::Problem(
                            "The file picker could not open. Drop the files here instead.".into(),
                        );
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// The Import BibTeX… / Import RIS… commands: the dialog, then the file picker.
    pub(super) fn add_open_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.add_open(window, cx);
        self.add_pick(false, cx);
    }

    fn add_destination_label(&self) -> String {
        self.add
            .destination
            .collection
            .and_then(|id| {
                ua::collection_choices(&self.organization.collections)
                    .into_iter()
                    .find(|(c, ..)| *c == id)
                    .map(|(_, path, _)| path)
            })
            .unwrap_or_else(|| "None (library only)".into())
    }

    /// The Collection list of the dialog.
    pub(super) fn add_collection_entries(&self) -> Vec<crate::menu::Entry<menu_ui::MenuAction>> {
        use crate::menu::Entry;
        let current = self.add.destination.collection;
        std::iter::once(
            Entry::item(
                "None (library only)",
                menu_ui::MenuAction::AddCollection(None),
            )
            .checked(current.is_none()),
        )
        .chain(
            ua::collection_choices(&self.organization.collections)
                .into_iter()
                .map(|(id, path, _)| {
                    Entry::item(path, menu_ui::MenuAction::AddCollection(Some(id)))
                        .checked(current == Some(id))
                }),
        )
        .collect()
    }

    /// The tag list of the dialog (a chosen tag is checked; choosing it again removes it).
    pub(super) fn add_tag_entries(&self) -> Vec<crate::menu::Entry<menu_ui::MenuAction>> {
        use crate::menu::Entry;
        if self.organization.tags.is_empty() {
            return vec![Entry::Note(
                "No tags yet: create one in Settings › Collections & tags".into(),
            )];
        }
        self.organization
            .tags
            .iter()
            .map(|t| {
                Entry::item(format!("#{}", t.name), menu_ui::MenuAction::AddTag(t.id))
                    .checked(self.add.destination.tags.contains(&t.id))
            })
            .collect()
    }

    /// The destination is fixed while an operation runs: the request already carries it.
    pub(super) fn add_destination_locked(&self) -> bool {
        matches!(self.add.stage, Stage::Working(_))
    }

    pub(super) fn add_toggle_tag(&mut self, tag: TagId, cx: &mut Context<Self>) {
        if self.add_destination_locked() {
            return;
        }
        let tags = &mut self.add.destination.tags;
        if let Some(i) = tags.iter().position(|t| *t == tag) {
            tags.remove(i);
        } else {
            tags.push(tag);
        }
        cx.notify();
    }

    /// The dialog over the window, while open.
    pub(super) fn add_dialog_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.add.open {
            return None;
        }
        let t = tok();
        let working = matches!(self.add.stage, Stage::Working(_));
        let content = self.add_content(cx);
        let (primary, detected, detected_error) = match &content {
            Content::Text(input) => (
                ua::primary(input),
                ua::describe(input),
                matches!(input, Input::TooLarge { .. } | Input::Unrecognized(_)),
            ),
            Content::Files(route) => (
                ua::file_primary(route),
                ua::describe_files(route),
                matches!(route, FileRoute::Rejected(_)),
            ),
        };
        let link = match &content {
            Content::Text(Input::Link(link)) => Some(link.clone()),
            _ => None,
        };
        let enabled = !working && !self.locked();
        let busy_import = matches!(
            self.add.flow,
            Some(Flow::Parse | Flow::Preview { .. } | Flow::Saving { .. })
        );

        // The drop area: the field, a pasted block or the dropped files, and the pickers.
        let mut area = div()
            .id("add-drop-area")
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded(px(RADIUS.lg))
            .border_1()
            .border_dashed()
            .border_color(rgb(t.border))
            .bg(rgb(t.surface_alt))
            .drag_over::<ExternalPaths>(|style, _, _, _| {
                style
                    .border_color(rgb(tok().accent))
                    .bg(rgb(tok().accent_soft))
            })
            .child(text_field(&self.add.input).build());
        if let Some(block) = &self.add.block {
            let (lines, more) = ua::block_preview(block, 6);
            area = area.child(
                div()
                    .flex()
                    .gap_2()
                    .items_start()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .p_2()
                            .rounded(px(RADIUS.md))
                            .bg(rgb(t.surface))
                            .border_1()
                            .border_color(rgb(t.border))
                            .font_family("monospace")
                            .text_size(px(dims().font_small))
                            .children(
                                lines
                                    .into_iter()
                                    .map(|l| div().whitespace_nowrap().overflow_hidden().child(l)),
                            )
                            .when(more > 0, |el| {
                                el.child(hint(format!("… {more} more lines")))
                            }),
                    )
                    .child(
                        Button::icon_only("add-clear-block", Icon::X, "Clear the pasted text")
                            .ghost()
                            .enabled(!working)
                            .build()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.add.block = None;
                                this.add.stage = Stage::Ready;
                                // The button goes away with the block: back to the field.
                                this.add.input.focus_handle(cx).focus(window, cx);
                                cx.notify();
                            })),
                    ),
            );
        }
        if !self.add.files.is_empty() {
            let names = self
                .add
                .files
                .iter()
                .take(4)
                .map(|f| {
                    f.path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join(", ");
            let more = self.add.files.len().saturating_sub(4);
            let folder = self.add.files.iter().any(|f| f.is_dir);
            area = area.child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(icon(
                        if folder { Icon::Folder } else { Icon::FileText },
                        t.muted,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(if more > 0 {
                                format!("{names} and {more} more")
                            } else {
                                names
                            }),
                    )
                    .when(folder, |el| {
                        el.child(
                            checkbox("add-recursive", self.recursive, "Include subfolders")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.recursive = !this.recursive;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        Button::icon_only("add-clear-files", Icon::X, "Clear the files")
                            .ghost()
                            .enabled(!working)
                            .build()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.add.files.clear();
                                this.add.stage = Stage::Ready;
                                this.add.input.focus_handle(cx).focus(window, cx);
                                cx.notify();
                            })),
                    ),
            );
        }
        area = area.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_size(px(dims().font_small))
                .text_color(rgb(t.muted))
                .child(icon(Icon::Download, t.muted))
                .child("Drop PDFs, a folder or a .bib / .ris file here, or")
                .child(
                    Button::new("add-pick-files", "Choose files…")
                        .ghost()
                        .enabled(!working)
                        .build()
                        .on_click(cx.listener(|this, _, _, cx| this.add_pick(false, cx))),
                )
                .child(
                    Button::new("add-pick-folder", "Choose folder…")
                        .ghost()
                        .enabled(!working)
                        .build()
                        .on_click(cx.listener(|this, _, _, cx| this.add_pick(true, cx))),
                ),
        );

        // What the input is, and what the last attempt said.
        let detected_line = div()
            .flex()
            .items_start()
            .gap_2()
            .text_size(px(dims().font_small))
            .text_color(rgb(if detected_error { t.danger } else { t.muted }))
            .child(icon(
                if detected_error {
                    Icon::TriangleAlert
                } else {
                    Icon::CircleDot
                },
                if detected_error { t.danger } else { t.muted },
            ))
            .child(div().flex_1().min_w_0().child(detected));
        let stage_line = match &self.add.stage {
            Stage::Ready => None,
            Stage::Working(text) => Some(loading_inline(text.clone()).into_any_element()),
            Stage::Problem(text) => Some(
                div()
                    .id("add-problem")
                    .flex()
                    .items_start()
                    .gap_2()
                    .p_2()
                    .rounded(px(RADIUS.md))
                    .bg(rgb(t.error_bg))
                    .text_color(rgb(t.error_text))
                    .text_size(px(dims().font_small))
                    .child(icon(Icon::TriangleAlert, t.error_text))
                    .child(div().flex_1().min_w_0().child(text.clone()))
                    .into_any_element(),
            ),
        };
        let review_waiting = self.reviews.needs_attention() && !working;

        // Destination: collection and tags.
        let menu_open = |kind| self.menu.as_ref().is_some_and(|m| m.kind == kind);
        let tags = self
            .organization
            .tags
            .iter()
            .filter(|tag| self.add.destination.tags.contains(&tag.id))
            .map(|tag| {
                let id = tag.id;
                filter_chip(format!("add-tag-{}", tag.id.0), format!("#{}", tag.name)).build(
                    cx.listener(move |this, event: &ClickEvent, window, cx| {
                        if this.add_destination_locked() {
                            return;
                        }
                        let at = event.position();
                        this.open_menu(menu_ui::MenuKind::AddTags, at, window, cx);
                    }),
                    cx.listener(move |this, _, _, cx| this.add_toggle_tag(id, cx)),
                )
            })
            .collect::<Vec<_>>();
        let destination = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                combobox(
                    "add-collection",
                    "Collection",
                    self.add_destination_label(),
                    menu_open(menu_ui::MenuKind::AddCollection),
                    !working,
                )
                .build()
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    let at = event.position();
                    this.open_menu(menu_ui::MenuKind::AddCollection, at, window, cx);
                })),
            )
            .child(hint("Tags"))
            .children(tags)
            .child(
                Button::new("add-tags", "Tag")
                    .icon(Icon::Plus)
                    .ghost()
                    .enabled(!working)
                    .selected(menu_open(menu_ui::MenuKind::AddTags))
                    .build()
                    .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                        let at = event.position();
                        this.open_menu(menu_ui::MenuKind::AddTags, at, window, cx);
                    })),
            );

        let mut dialog = Dialog::new("universal-add", "Add Papers")
            .width(px(600.))
            .body(area)
            .body(detected_line)
            .body(destination);
        if let Some(stage) = stage_line {
            dialog = dialog.body(stage);
        }
        if review_waiting {
            dialog = dialog.body(hint(format!(
                "An import review is waiting ({}). Adding here replaces its unconfirmed preview; batches already saved stay.",
                keys_for(crate::commands::workbench_ids::VIEW_IMPORT_REVIEW)
            )));
        }
        dialog = dialog.action(
            Button::new("add-manual", "Enter details manually…")
                .ghost()
                .enabled(!busy_import)
                .tip(Tip::command(crate::commands::ids::NEW))
                .build()
                .on_click(cx.listener(|this, _, window, cx| this.add_manually(window, cx))),
        );
        dialog = dialog.action(div().flex_1());
        if link.is_some() {
            dialog = dialog.action(
                Button::new("add-with-link", "Create with this link…")
                    .enabled(enabled)
                    .build()
                    .on_click(cx.listener(|this, _, window, cx| this.add_manually(window, cx))),
            );
        }
        dialog = dialog.action(
            Button::new(
                "add-cancel",
                if matches!(self.add.flow, Some(Flow::Fetch(_))) {
                    "Stop"
                } else {
                    "Cancel"
                },
            )
            .enabled(!busy_import)
            .build()
            .on_click(cx.listener(|this, _, _, cx| {
                if matches!(this.add.flow, Some(Flow::Fetch(_))) {
                    this.invalidate_doi();
                    this.add.flow = None;
                    this.add.stage = Stage::Problem("Lookup stopped. Nothing was saved.".into());
                    cx.notify();
                } else {
                    this.add_close(cx);
                }
            })),
        );
        let (label, kind_enabled) = match &primary {
            Some((_, label)) => (label.clone(), true),
            None => ("Add".to_string(), false),
        };
        dialog = dialog.action(
            Button::new("add-primary", label)
                .primary()
                .icon(match primary.map(|p| p.0) {
                    Some(Primary::Fetch) => Icon::Download,
                    _ => Icon::Plus,
                })
                .enabled(enabled && kind_enabled)
                .build()
                .on_click(cx.listener(|this, _, _, cx| this.add_primary(cx))),
        );
        let entity = cx.entity().downgrade();
        let panel = dialog
            .focus(&self.add.focus)
            .on_dismiss(move |_, cx| {
                let _ = entity.update(cx, |this, cx| {
                    this.add_close(cx);
                });
            })
            .panel()
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.add_set_paths(paths.paths().to_vec(), cx)
            }));
        Some(
            dialog_scrim("add-scrim")
                .on_mouse_down(MouseButton::Left, dismiss_on_scrim(cx))
                .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                    this.add_set_paths(paths.paths().to_vec(), cx)
                }))
                .child(panel)
                .into_any_element(),
        )
    }

    /// The banner above the Import review when the dialog sent a preview there.
    pub(super) fn add_review_banner(&self) -> Option<Div> {
        let note = self.add.review_note.as_ref()?;
        self.reviews.active.preview.as_ref()?;
        Some(
            div()
                .mx_3()
                .mt_2()
                .p_2()
                .flex()
                .items_start()
                .gap_2()
                .rounded(px(RADIUS.md))
                .bg(rgb(tok().warn_bg))
                .text_color(rgb(tok().warn_text))
                .child(icon(Icon::TriangleAlert, tok().warn_text))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(format!("From Add Papers: {note}")),
                ),
        )
    }
}

fn dismiss_on_scrim(
    cx: &mut Context<LibraryView>,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    cx.listener(|this, _: &MouseDownEvent, _, cx| {
        this.add_close(cx);
    })
}
