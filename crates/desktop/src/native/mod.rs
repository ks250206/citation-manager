/// Static binding for the primary modifier: `cmd-` on macOS, `ctrl-` on Linux.
/// (`KeyBinding::new` rejects GPUI's runtime-resolved `secondary-` prefix.)
#[cfg(target_os = "macos")]
macro_rules! primary {
    ($key:literal) => {
        concat!("cmd-", $key)
    };
}
#[cfg(not(target_os = "macos"))]
macro_rules! primary {
    ($key:literal) => {
        concat!("ctrl-", $key)
    };
}
mod actions_ui;
mod add_ui;
mod annotations_ui;
mod api_ui;
mod citation_ui;
mod details_ui;
/// #109 (M6-19) drag and drop: papers onto the tree and tags, tabs, files from the system.
mod dnd_ui;
mod drafts_ui;
mod frame_probe;
mod import_ui;
mod inspector_ui;
mod library_ui;
mod list_view_ui;
mod menu_ui;
mod palette_ui;
mod pdf_export_ui;
mod pdf_tab_ui;
mod pdf_ui;
mod pdf_viewer_ui;
mod search_ui;
mod settings_ui;
mod shell_ui;
/// #96 (M6-13) smart collections: tree rows, the smart tab, Save / Edit Query / Rename /
/// Delete, drop refusal and the reconcile after an organization reply.
mod smart_ui;
mod split_ui;
pub(crate) mod text_input;
mod unified_search_ui;
/// #110 (M6-20) the capture mode's scene driver (inert unless `CM_VISUAL_SCENE` is set).
mod visual_ui;
use self::text_input::TextInput;
#[allow(unused_imports)]
use crate::ui::components::{
    Button, Crumb, Edge, MenuEvent, MenuKey, Tip, ToastEvent, Variant, WithTip, breadcrumb, button,
    checkbox, combobox, context_menu, dialog_panel, dialog_scrim, dims, empty_state, filter_chip,
    hint, icon, icon_button, kbd, line, list_icon_item, list_item, loading_inline, loading_state,
    primary_button, section_header, segmented, shadow_of, tab, tab_list, text_field, toast_stack,
    tok, toolbar, toolbar_separator, tree, tree_item, with_key_hints,
};
use crate::ui::{
    icons::Icon,
    shortcuts::{Bound, action_keys, display},
    theme::{self, RADIUS},
    toast::ToastKind,
};
use crate::{
    attachments::{AttachmentHost, OperationCancels, PdfForm},
    import_dialogs::ReviewSessions,
    library::Library,
    request_policy::{Lane, begin_request, invalidate_lookup},
};
use cm_protocol::{
    attachments::*, domain::*, exchange::*, import::*, library::*, library_query::*,
    organization::*, settings::*,
};
use gpui::{prelude::*, *};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};
actions!(
    library,
    [
        New,
        Save,
        Refresh,
        Find,
        NextField,
        PreviousField,
        Quit,
        SelectNext,
        SelectPrevious,
        EditSelected,
        Back,
        ShowLibrary,
        ShowImportReview,
        ShowOrganize,
        OpenPalette,
        PaletteNext,
        PalettePrevious,
        PaletteClose,
        CopySelection,
        AnnotationUndo,
        AnnotationRedo,
        ExtendNext,
        ExtendPrevious,
        SelectAll,
        ShowActions,
        TrashSelected,
        CopyCitation,
        ShowSearch,
        ShowRecents,
        ShowFavorites,
        SearchAll,
        HistoryBack,
        HistoryForward,
        CloseTab,
        ReopenTab,
        NextTab,
        PreviousTab,
        ToggleNavigation,
        ToggleInspector,
        NextRegion,
        PreviousRegion,
        OpenPaperTab,
        SearchNextHit,
        SearchPreviousHit,
        SearchOpenHit,
        SearchExpandHit,
        SearchCollapseHit,
        ShowTable,
        ShowCompact,
        ShowCards,
        AddPapers,
        PdfPageBack,
        PdfPageForward,
        PdfFocusMode,
        SplitView,
        SplitSync,
        SplitOtherPane,
        CopyCitationAs,
        MoveTabLeft,
        MoveTabRight,
    ]
);
enum Event {
    Query(Result<LibraryPage, ServiceError>),
    Editor(Result<LibraryReply, ServiceError>),
    Loaded(Result<LibraryReply, ServiceError>),
    Organization(Result<Organization, ServiceError>),
    Membership(Result<Organization, ServiceError>),
    Import(Result<ImportReply, ServiceError>),
    Doi(Box<Result<MetadataResolution, ServiceError>>),
    Pdf(Result<PdfReply, ServiceError>),
    Attachments(Result<PdfReply, ServiceError>),
    LoadSettings(Result<SettingsLoaded, ServiceError>),
    SaveSettings(Result<(), ServiceError>),
    Export(Result<Exported, ServiceError>),
    /// #84 several single-paper requests sent one after another (context menu).
    Bulk(Result<crate::bulk::BulkReport, ServiceError>),
    Progress(PdfReport),
    /// Page render replies bypass the single-ticket lanes; the viewer tracks them by key.
    Render(
        crate::pdf_viewer::RenderKey,
        u64,
        Result<PdfReply, ServiceError>,
    ),
    Search(
        Box<search_ui::SearchOp>,
        Box<Result<cm_protocol::search::SearchReply, ServiceError>>,
    ),
    Find(
        Box<search_ui::SearchOp>,
        Box<Result<cm_protocol::search::FulltextReply, ServiceError>>,
    ),
    Annotation(
        Box<annotations_ui::AnnOp>,
        Result<cm_protocol::annotations::AnnotationReply, ServiceError>,
    ),
    /// #26 API settings replies bypass the lanes like annotations.
    Api(
        Box<api_ui::ApiOp>,
        Result<cm_protocol::api::ApiReply, ServiceError>,
    ),
    /// #20 export replies bypass the lanes too (a save never blocks other PDF work).
    PdfExport(
        crate::pdf_export::ExportTarget,
        Result<PdfReply, ServiceError>,
    ),
    /// #106 window session, restore checks and note tabs (bypass the lanes).
    Shell(Box<shell_ui::ShellReply>),
    /// #90 the papers a search's Type / Author / No PDF chips allow, for one generation.
    SearchPrefilter(u64, Result<LibraryPage, ServiceError>),
    /// #89 the drafts file and the reads / saves of draft actions (bypass the lanes; the
    /// message's ticket is the draft request's serial).
    Draft(Box<drafts_ui::DraftReply>),
    /// #97 the citation text for the copy with this serial (bypasses the lanes; bound to its
    /// copy by `citation::CopyState`).
    Cite(u64, Result<LibraryReply, ServiceError>),
}
struct Message {
    lane: Lane,
    ticket: u64,
    event: Event,
}
struct LostReply(Option<Box<dyn FnOnce() + Send>>);
impl LostReply {
    fn disarm(&mut self) {
        self.0.take();
    }
}
impl Drop for LostReply {
    fn drop(&mut self) {
        if let Some(send) = self.0.take() {
            send();
        }
    }
}
struct LibraryView {
    client: Arc<dyn LibraryClient>,
    library: Library,
    editor: Option<Paper>,
    draft: PaperDraft,
    fields: Vec<Entity<TextInput>>,
    search: Entity<TextInput>,
    name: Entity<TextInput>,
    doi: Entity<TextInput>,
    focus: FocusHandle,
    table_focus: FocusHandle,
    focus_layout: (Screen, String),
    rows: UniformListScrollHandle,
    sender: mpsc::Sender<Message>,
    receiver: mpsc::Receiver<Message>,
    pdf_progress: Arc<Mutex<Option<(u64, PdfReport)>>>,
    pending: HashMap<Lane, u64>,
    sequence: u64,
    dirty: bool,
    settings: Settings,
    organization: Organization,
    membership: Organization,
    host: AttachmentHost,
    message: String,
    error: bool,
    screen: Screen,
    reviews: ReviewSessions,
    review_destination: String,
    batch_size: usize,
    parsed: Option<ParsedFile>,
    diagnostics: Vec<String>,
    cancels: OperationCancels,
    pdf_form: PdfForm,
    pdf_fields: Vec<Entity<TextInput>>,
    pdf_report: PdfReport,
    pdf_intent: PdfIntent,
    pdf_selection: Option<Selection>,
    pdf_row: usize,
    recursive: bool,
    merge_target: usize,
    merge_fields: Vec<String>,
    export_format: Format,
    export_scope: usize,
    editing_collection: Option<CollectionId>,
    editing_tag: Option<TagId>,
    parent: Option<CollectionId>,
    picker_generation: u64,
    registry: crate::commands::CommandRegistry,
    keymap: crate::keymap::Keymap,
    keymap_custom: bool,
    keymap_diagnostics: Vec<String>,
    keymap_path: Option<String>,
    resolver: crate::keymap::KeyResolver,
    started: std::time::Instant,
    palette_open: bool,
    palette_index: usize,
    palette_query: Entity<TextInput>,
    palette_scroll: ScrollHandle,
    /// The viewer of the active tab's focused pane (a PDF tab's, or #95 a Split View's
    /// focused side).
    viewer: Option<pdf_viewer_ui::Viewer>,
    /// #95 the viewer of a Split View's other pane, with its own focus handle and page field
    /// (they trade places with `viewer`'s when the focus moves to that pane).
    split_peer: Option<pdf_viewer_ui::Viewer>,
    peer_focus: FocusHandle,
    peer_page_input: Entity<TextInput>,
    /// #95 the page images of every shown pane (one budget, `pdf_viewer::CACHE_BUDGET_BYTES`,
    /// shared by both panes of a split) and the serial of the last render asked for.
    page_cache: crate::pdf_viewer::RenderCache<crate::pdf_viewer::PageImage<Arc<RenderImage>>>,
    render_serial: u64,
    /// Page images that left the viewer cache; their GPU textures are released from the
    /// message pump (outside any window update, so the current window's atlas is reached).
    retired_images: Vec<Arc<RenderImage>>,
    ann: annotations_ui::AnnotationState,
    find_search: search_ui::SearchState,
    find: search_ui::FindState,
    pdf_export: pdf_export_ui::PdfExportState,
    /// Page to show once the viewer for that attachment is ready (from the Notes list).
    pending_jump: Option<crate::shell::pdf::PendingJump>,
    viewer_focus: FocusHandle,
    page_input: Entity<TextInput>,
    /// #26 API & Integrations screen.
    api: crate::api_settings::ApiSettingsState,
    api_inputs: api_ui::ApiInputs,
    /// #84 open popup menu (row context menu, Import, ⚙, columns) and its key focus.
    menu: Option<menu_ui::OpenMenu>,
    menu_focus: FocusHandle,
    /// The bulk action in progress (one at a time) and what it reports when it ends.
    bulk: crate::bulk::BulkSlot<Lane>,
    /// The paper `membership` was loaded for; None while it loads.
    membership_for: Option<PaperId>,
    /// #88 shortcut text for tooltips, menus and the palette (keymap + key mode).
    hints: std::cell::RefCell<std::rc::Rc<crate::ui::shortcuts::KeyHints>>,
    /// #88 notifications for finished operations, with the undo of reversible ones.
    toasts: crate::ui::toast::Toasts<Undo>,
    /// The single-paper Trash / Restore in flight on the editor lane: (paper, moved to Trash).
    lifecycle_toast: Option<(PaperId, bool)>,
    /// #109 the drag in progress and the drop target under the pointer.
    dnd: dnd_ui::DndState,
    /// #106 tabs, history, Recents, Favorites, panes and the saved window session.
    shell: shell_ui::ShellState,
    /// #107 the content region (list, tree, PDF) that last had focus: the Action Context's
    /// focus, and the element Esc in the toolbar returns to.
    action_focus: crate::commands::Focus,
    content_focus: Option<FocusHandle>,
    /// #107 where focus goes back when the Command Palette closes.
    palette_restore: Option<FocusHandle>,
    /// #107 where a menu opened by a toolbar action appears (below its button).
    action_anchor: Option<Point<Pixels>>,
    /// #107 the papers the open Tag / Export menu acts on, captured with the action.
    menu_papers: Vec<PaperId>,
    /// #89 the per-paper drafts, their private file and the draft dialogs.
    drafts: drafts_ui::DraftState,
    /// #93 what the paper list shows and loads (visible papers, restore, drags).
    lists: list_view_ui::ListUi,
    /// #92 the Universal Add dialog and the flow it started.
    add: add_ui::AddState,
    /// #92 where papers registered from the current PDF inspection go (chosen in Add Papers);
    /// None: the list being viewed when the preview is made.
    pdf_destination: Option<ImportDestination>,
    /// #108 the Inspector's sections, inline edit and jump.
    inspector: inspector_ui::InspectorState,
    /// #96 the smart collection dialogs, Edit Query and the last member query failure.
    smart: smart_ui::SmartState,
    /// #97 the citation copy in flight and the format "Copy Citation" uses (saved in the
    /// window session).
    cite: crate::citation::CopyState,
}
/// #88 What a toast's Undo runs: only requests the daemon already offers.
#[derive(Debug, Clone, PartialEq)]
enum Undo {
    /// Move these papers back out of Trash (`restore`) or into it again.
    Lifecycle { papers: Vec<PaperId>, restore: bool },
    /// The annotation undo stack of the open PDF (`Cmd+Z` in the viewer).
    Annotation,
    /// #89 keep a discarded draft again.
    Draft(Box<crate::drafts::Draft>),
    /// #89 keep the discarded new-paper form's values again.
    NewDraft(Vec<String>),
    /// #109 remove the memberships a filing run (a drop, Add to collection, Add #tag) added:
    /// exactly the papers it changed, never one that had it before.
    Filing {
        op: crate::dnd::FilingOp,
        name: String,
        papers: Vec<PaperId>,
    },
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Library,
    Import,
    Pdf,
    Settings,
    Report,
    Api,
}
impl LibraryView {
    fn new(client: Arc<dyn LibraryClient>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (sender, receiver) = mpsc::channel();
        let fields = crate::details::FIELDS
            .iter()
            .map(|label| cx.new(|cx| TextInput::new(label, cx)))
            .collect();
        let mut view = Self {
            client,
            library: Library::default(),
            editor: None,
            draft: PaperDraft::default(),
            fields,
            search: cx.new(|cx| {
                TextInput::new(
                    "Search papers, PDF text and notes… (tag: year: has:pdf)",
                    cx,
                )
            }),
            name: cx.new(|cx| TextInput::new("Collection or tag name", cx)),
            doi: cx.new(|cx| TextInput::new("DOI or doi.org URL", cx)),
            focus: cx.focus_handle(),
            table_focus: cx.focus_handle(),
            focus_layout: (Screen::Library, "Info".into()),
            rows: UniformListScrollHandle::new(),
            sender,
            receiver,
            pdf_progress: Arc::new(Mutex::new(None)),
            pending: HashMap::new(),
            sequence: 0,
            dirty: false,
            settings: Settings::default(),
            organization: Organization::default(),
            membership: Organization::default(),
            host: AttachmentHost::default(),
            message: "Loading library…".into(),
            error: false,
            screen: Screen::Library,
            reviews: ReviewSessions::default(),
            review_destination: String::new(),
            batch_size: 100,
            parsed: None,
            diagnostics: vec![],
            cancels: OperationCancels::default(),
            pdf_form: PdfForm::default(),
            pdf_fields: crate::details::FIELDS
                .iter()
                .map(|label| cx.new(|cx| TextInput::new(label, cx)))
                .collect(),
            pdf_report: PdfReport::default(),
            pdf_intent: PdfIntent::RegisterNew,
            pdf_selection: None,
            pdf_row: 0,
            recursive: false,
            merge_target: 0,
            merge_fields: vec![],
            export_format: Format::Bibtex,
            export_scope: 0,
            editing_collection: None,
            editing_tag: None,
            parent: None,
            picker_generation: 0,
            registry: crate::commands::CommandRegistry::m1(),
            keymap: crate::keymap::Keymap::defaults(&crate::commands::CommandRegistry::m1())
                .expect("built-in keymap is valid"),
            keymap_custom: false,
            keymap_diagnostics: vec![],
            keymap_path: None,
            resolver: crate::keymap::KeyResolver::new(
                crate::keymap::Keymap::defaults(&crate::commands::CommandRegistry::m1())
                    .expect("built-in keymap is valid"),
            ),
            started: std::time::Instant::now(),
            palette_open: false,
            palette_index: 0,
            palette_query: cx.new(|cx| TextInput::new("Type a command…", cx)),
            palette_scroll: ScrollHandle::new(),
            viewer: None,
            split_peer: None,
            peer_focus: cx.focus_handle().tab_stop(true),
            peer_page_input: cx.new(|cx| TextInput::new("Page", cx)),
            page_cache: Default::default(),
            render_serial: 0,
            retired_images: Vec::new(),
            ann: annotations_ui::AnnotationState::new(cx),
            find_search: search_ui::SearchState::new(cx),
            find: search_ui::FindState::new(cx),
            pdf_export: Default::default(),
            pending_jump: None,
            // #107 a tab stop, so Tab reaches the pages (and the PDF actions) from the keyboard.
            viewer_focus: cx.focus_handle().tab_stop(true),
            page_input: cx.new(|cx| TextInput::new("Page", cx)),
            api: Default::default(),
            api_inputs: api_ui::ApiInputs::new(cx),
            menu: None,
            menu_focus: cx.focus_handle(),
            bulk: Default::default(),
            membership_for: None,
            hints: std::cell::RefCell::new(std::rc::Rc::new(
                crate::ui::shortcuts::KeyHints::defaults(),
            )),
            toasts: Default::default(),
            lifecycle_toast: None,
            dnd: Default::default(),
            shell: shell_ui::ShellState::new(cx),
            action_focus: Default::default(),
            content_focus: None,
            palette_restore: None,
            action_anchor: None,
            menu_papers: Vec::new(),
            drafts: drafts_ui::DraftState::new(cx),
            lists: Default::default(),
            add: add_ui::AddState::new(cx),
            pdf_destination: None,
            inspector: inspector_ui::InspectorState::new(cx),
            smart: smart_ui::SmartState::new(cx),
            cite: Default::default(),
        };
        view.subscribe_smart_inputs(cx);
        view.subscribe_viewer_inputs(window, cx);
        // The resolver belongs to the table focus owner: a prefix never survives focus loss.
        cx.on_blur(&view.table_focus, window, |this, _, _| {
            this.resolver.reset()
        })
        .detach();
        // An edited port is part of the unsaved API settings draft (kept across refreshes).
        cx.subscribe(
            &view.api_inputs.port,
            |this, _, _: &text_input::Edited, cx| {
                this.api.dirty = true;
                cx.notify();
            },
        )
        .detach();
        // #88: a focused button or tab can disappear (its screen changed, a toast closed);
        // focus then moves to the nearest focusable ancestor, else the list or the
        // workbench, so the app's shortcuts keep working.
        cx.on_focus_lost(window, |this, window, cx| {
            let target = window
                .focus_lost_restore_target(cx)
                .unwrap_or_else(|| this.main_focus());
            target.focus(window, cx);
        })
        .detach();
        view.subscribe_annotation_inputs(window, cx);
        view.subscribe_search_inputs(window, cx);
        view.subscribe_add_inputs(cx);
        cx.subscribe(
            &view.palette_query,
            |this, _, _: &text_input::Edited, cx| {
                this.palette_index = 0;
                this.palette_scroll.scroll_to_item(0);
                cx.notify();
            },
        )
        .detach();
        cx.subscribe_in(
            &view.palette_query,
            window,
            |this, _, _: &text_input::Submitted, window, cx| this.palette_confirm(window, cx),
        )
        .detach();
        for (index, field) in view.fields.iter().enumerate() {
            // #89 every edit is kept as the open paper's draft.
            cx.subscribe(field, |this, _, _: &text_input::Edited, cx| {
                this.form_edited(cx)
            })
            .detach();
            // #108 ↩ ends an inline edit in the Inspector (the value stays, as a draft).
            cx.subscribe_in(
                field,
                window,
                |this, _, _: &text_input::Submitted, window, cx| {
                    if this.inspector.inline.is_some() {
                        this.inspector_commit(window, cx);
                    }
                },
            )
            .detach();
            // … and so does leaving it (a click elsewhere); Tab / Esc have moved on already.
            let handle = field.focus_handle(cx);
            cx.on_blur(&handle, window, move |this, _, cx| {
                if this
                    .inspector
                    .inline
                    .as_ref()
                    .is_some_and(|e| e.field.index() == index)
                {
                    this.inspector.inline = None;
                    cx.notify();
                }
            })
            .detach();
        }
        // #106 / #90 the header search box searches as you type (in the Search tab for its
        // scope); ↩ runs it at once, short terms included.
        cx.subscribe(&view.search, |this, _, _: &text_input::Submitted, cx| {
            this.header_search(cx)
        })
        .detach();
        cx.subscribe(&view.search, |this, _, _: &text_input::Edited, cx| {
            this.search_edited(cx)
        })
        .detach();
        cx.subscribe_in(
            &view.find_search.chip_input,
            window,
            |this, _, _: &text_input::Submitted, window, cx| this.commit_search_chip(window, cx),
        )
        .detach();
        cx.subscribe(&view.doi, |this, _, _: &text_input::Submitted, cx| {
            this.lookup_doi(cx)
        })
        .detach();
        cx.subscribe(&view.name, |this, _, _: &text_input::Submitted, cx| {
            this.submit_name(cx)
        })
        .detach();
        cx.subscribe(&view.doi, |this, _, _: &text_input::Edited, cx| {
            this.invalidate_doi();
            cx.notify();
        })
        .detach();
        view.reload(cx);
        view.organize(OrganizationRequest::List, cx);
        view.call(Lane::LoadSettings, Event::LoadSettings, |c, done| {
            c.load_settings(done)
        });
        // #106 restore the window from the private ui-session.json (reads only).
        view.shell_call(shell_ui::ShellOp::LoadSession);
        // #89 the unsaved drafts from the private ui-drafts.json (reads only).
        view.start_drafts(cx);
        view.start_session_flush(cx);
        visual_ui::start(window, cx);
        cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                if view
                    .update(cx, |view, cx| {
                        let progress = view
                            .pdf_progress
                            .lock()
                            .ok()
                            .and_then(|mut slot| slot.take());
                        if let Some((ticket, report)) = progress {
                            view.receive(
                                Message {
                                    lane: Lane::Pdf,
                                    ticket,
                                    event: Event::Progress(report),
                                },
                                cx,
                            );
                        }
                        while let Ok(message) = view.receiver.try_recv() {
                            view.receive(message, cx);
                        }
                        // #110 capture mode keeps a toast until the screenshot is taken.
                        if !crate::visual::active() && view.toasts.expire(view.now_ms()) {
                            cx.notify();
                        }
                        view.session_tick();
                        view.save_session_if_due();
                        view.search_tick(cx);
                        view.save_drafts_if_due();
                        view.list_tick(cx);
                        view.add_tick(cx);
                        view.smart_tick(cx);
                        view.release_page_memory(cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        // #87 "System" follows the OS appearance while the app runs.
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        view
    }
    fn call<T: Send + 'static>(
        &mut self,
        lane: Lane,
        wrap: fn(Result<T, ServiceError>) -> Event,
        submit: impl FnOnce(Arc<dyn LibraryClient>, Reply<T>) -> Result<(), ServiceError>,
    ) {
        let (ticket, cancel_lookup) = begin_request(&mut self.pending, &mut self.sequence, lane);
        if cancel_lookup {
            self.cancels.cancel_doi();
        }
        let lost_sender = self.sender.clone();
        let mut lost = LostReply(Some(Box::new(move || {
            let _ = lost_sender.send(Message {
                lane,
                ticket,
                event: wrap(Err(ServiceError::Unavailable)),
            });
        })));
        let sender = self.sender.clone();
        let done = Box::new(move |result| {
            lost.disarm();
            let _ = sender.send(Message {
                lane,
                ticket,
                event: wrap(result),
            });
        });
        let _ = submit(self.client.clone(), done);
    }
    fn dispatch_pdf(&mut self, request: PdfRequest) {
        let ticket = self.sequence + 1;
        // Coalesce full reports; a slow frame must not queue 1000 growing snapshots.
        let slot = self.pdf_progress.clone();
        let progress = Box::new(move |report| {
            if let Ok(mut latest) = slot.lock() {
                *latest = Some((ticket, report));
            }
        });
        self.call(Lane::Pdf, Event::Pdf, |client, done| {
            client.pdf(request, progress, done)
        });
    }
    fn busy(&self, lane: Lane) -> bool {
        self.pending.contains_key(&lane)
    }
    fn locked(&self) -> bool {
        self.busy(Lane::Editor)
            || self.busy(Lane::Import)
            || self.busy(Lane::Pdf)
            || self.drafts.busy()
    }
    fn status(&mut self, text: impl Into<String>, error: bool, cx: &mut Context<Self>) {
        self.message = text.into();
        self.error = error;
        cx.notify();
    }
    fn receive(&mut self, message: Message, cx: &mut Context<Self>) {
        let message = match message.event {
            Event::Render(key, serial, result) => {
                self.render_reply(key, serial, result, cx);
                return;
            }
            Event::Annotation(op, result) => {
                self.annotation_reply(*op, result, cx);
                return;
            }
            Event::Api(op, result) => {
                self.api_reply(*op, result, cx);
                return;
            }
            Event::Search(op, result) => {
                self.search_reply(*op, *result, cx);
                return;
            }
            Event::Find(op, result) => {
                self.find_reply(*op, *result, cx);
                return;
            }
            Event::PdfExport(target, result) => {
                self.pdf_export_reply(target, result, cx);
                return;
            }
            Event::Shell(reply) => {
                self.shell_reply(*reply, cx);
                return;
            }
            Event::SearchPrefilter(generation, result) => {
                self.prefilter_reply(generation, result, cx);
                return;
            }
            Event::Draft(reply) => {
                self.draft_reply(message.ticket, *reply, cx);
                return;
            }
            Event::Cite(serial, result) => {
                self.cite_reply(serial, result, cx);
                return;
            }
            event => Message { event, ..message },
        };
        if let Event::Progress(report) = message.event {
            if self.pending.get(&message.lane) == Some(&message.ticket) {
                self.pdf_report = report;
                cx.notify();
            }
            return;
        }
        if self.pending.get(&message.lane) != Some(&message.ticket) {
            // A stale preview must be released even though it cannot change the editor.
            let id = match message.event {
                Event::Import(Ok(ImportReply::Preview(p)))
                | Event::Pdf(Ok(PdfReply::Preview(p))) => Some(p.id),
                _ => None,
            };
            if let Some(id) = id {
                let _ = self
                    .client
                    .import(ImportRequestUi::Cancel(id), Box::new(|_| {}));
            }
            return;
        }
        self.pending.remove(&message.lane);
        match message.event {
            Event::Query(result) => match result {
                Ok(page) => {
                    self.library.complete(self.library.generation, page);
                    self.smart_query_loaded();
                    if !self.library.loading() {
                        crate::frame_timing::satisfy(crate::frame_timing::Span::ListFirstPage);
                    }
                    self.remember_names();
                    self.sync_list_editor(cx);
                    // #93 a refresh's next page, or the pages a saved position needs.
                    self.list_page_done();
                    // Another client may have changed the open paper: show the stored
                    // version unless the form holds unsaved edits (never clobber those).
                    if !self.dirty
                        && let Some(row) =
                            crate::library::newer_row(self.editor.as_ref(), &self.library.papers)
                    {
                        let row = row.clone();
                        self.refresh_editor(row, cx);
                    }
                    if self.message == "Loading library…" {
                        self.status("Library loaded", false, cx);
                    }
                }
                Err(e) => {
                    self.library.fail(self.library.generation);
                    self.lists.restore = None;
                    crate::frame_timing::satisfy(crate::frame_timing::Span::ListFirstPage);
                    // #96 a smart collection whose members cannot be listed shows why and no
                    // rows (never every paper, never an older definition's rows).
                    if let Some(reason) = self.smart_query_failed(&e) {
                        self.status(
                            format!("This smart collection cannot list its papers: {reason}"),
                            true,
                            cx,
                        );
                        self.lock_fields(cx);
                        cx.notify();
                        return;
                    }
                    self.status(
                        format!("Library query failed: {e}. Retry the page or Reload"),
                        true,
                        cx,
                    );
                }
            },
            Event::Editor(result) => match result {
                Ok(LibraryReply::Paper(p)) => {
                    // #88: Trash / Restore can be undone with the opposite request.
                    match self.lifecycle_toast.take() {
                        Some((id, trashed)) if id == p.id => self.toast(
                            ToastKind::Info,
                            if trashed {
                                "Moved to Trash"
                            } else {
                                "Restored from Trash"
                            },
                            Some(Undo::Lifecycle {
                                papers: vec![id],
                                restore: trashed,
                            }),
                            cx,
                        ),
                        _ => self.toast(ToastKind::Success, "Saved locally", None, cx),
                    }
                    // #89 what the form held is stored now: it is no longer a draft.
                    if self.drafts.store.remove(p.id).is_some() {
                        self.drafts_changed();
                    }
                    self.set_editor(Some(*p), None, cx);
                    self.status("Saved locally", false, cx);
                    self.reload(cx);
                    self.resume_blocked_paper(cx);
                }
                Ok(_) => {
                    self.lifecycle_toast = None;
                    self.status("Unexpected editor reply", true, cx)
                }
                Err(e) => {
                    self.lifecycle_toast = None;
                    self.status(format!("Save/load failed: {e}. Draft retained"), true, cx)
                }
            },
            // A load the user navigated away from (another tab, Back / Forward) must not
            // replace the paper or selection the active tab shows.
            Event::Loaded(result)
                if !self.shell.loads.accept(match &result {
                    Ok(LibraryReply::Paper(p)) => Some(p.id),
                    _ => None,
                }) => {}
            Event::Loaded(result) => match result {
                Ok(LibraryReply::Paper(p)) => {
                    // #89 the form's edits stay as their paper's draft; only edits that
                    // cannot be kept still hold the form.
                    if !self.park_draft(cx) {
                        // A Paper tab waiting for this paper shows it once the edits are
                        // saved or discarded.
                        if crate::shell::loads::form_paper(
                            &self.shell.workspace.active().focus_object(),
                        ) == Some(p.id)
                        {
                            self.shell.loads.block(p.id);
                        }
                        self.status(
                            format!("{}; unsaved metadata edits retained. Select the saved paper after saving or discarding these edits", self.message),
                            self.error,
                            cx,
                        );
                    } else {
                        // The editor now shows this paper (search hit, `paper://` link or
                        // import): selection-based actions such as export Selected must
                        // target it, not the row selected before.
                        self.library.select_only(p.id);
                        self.set_editor(Some(*p), None, cx);
                    }
                }
                Ok(_) => {
                    self.find_search.open = None;
                    self.status("Unexpected load reply", true, cx)
                }
                Err(e) => {
                    // A hit/link open that failed must not fire later on another selection.
                    self.find_search.open = None;
                    self.status(
                        format!("{}; paper load failed: {e}", self.message),
                        true,
                        cx,
                    )
                }
            },
            Event::Organization(result) => {
                // #96 a smart collection write closes its dialog only with its own reply.
                self.smart_reply(message.ticket, &result, cx);
                match result {
                    Ok(org) => {
                        let before = std::mem::replace(&mut self.organization, org);
                        self.shell_organization(cx);
                        // #96 one routine for every change of what a smart tab shows.
                        self.smart_reconcile(&before.smart_collections, cx);
                        self.reload(cx);
                        self.load_membership();
                    }
                    Err(e) => self.status(format!("Organization failed: {e}"), true, cx),
                }
            }
            Event::Membership(result) => match result {
                Ok(org) => {
                    self.membership = org;
                    // Stale replies were dropped above, so this is the open paper's.
                    self.membership_for = self.editor.as_ref().map(|p| p.id);
                    self.refresh_open_menu(cx);
                }
                Err(e) => self.status(format!("Membership read failed: {e}"), true, cx),
            },
            Event::LoadSettings(result) => match result {
                Ok(loaded) => {
                    self.apply_keymap(loaded.keymap.as_deref(), loaded.keymap_path.as_deref());
                    self.settings = loaded.settings;
                    // #108 the Notes tab is the Inspector's Notes section now.
                    if self.settings.details_tab == "Notes" {
                        self.settings.details_tab = "Info".into();
                        self.inspector
                            .sections
                            .open(crate::inspector::Section::Notes);
                        self.inspector.pending_scroll = Some(crate::inspector::Section::Notes);
                    }
                    // #94 the Inspector's PDF view is the PDF tab now.
                    if self.settings.details_tab == "PDF" {
                        self.settings.details_tab = "Info".into();
                    }
                    self.library.query.sort = self.settings.sort;
                    self.reload(cx);
                    if let Some(warning) = loaded.warning {
                        self.status(warning, true, cx);
                    } else if !self.keymap_diagnostics.is_empty() {
                        self.status(
                            format!(
                                "keymap.json ignored ({} problem(s)); using built-in keys. Details: Settings › Organize & export › Keyboard",
                                self.keymap_diagnostics.len()
                            ),
                            true,
                            cx,
                        );
                    } else if self.keymap_custom {
                        self.status("Custom keymap loaded", false, cx);
                    } else if self.message.starts_with("Reloading") {
                        self.status("Settings reloaded; using the built-in keymap", false, cx);
                    }
                }
                Err(e) => self.status(format!("Using default layout: {e}"), true, cx),
            },
            Event::SaveSettings(result) => match result {
                // Saves are frequent (layout, history); only failures need attention.
                Ok(()) => (),
                Err(e) => self.status(format!("Layout changed but not saved: {e}"), true, cx),
            },
            Event::Import(result) => self.import_reply(result, cx),
            Event::Doi(result) => self.doi_reply(*result, cx),
            Event::Pdf(result) => self.pdf_reply(result, cx),
            Event::Attachments(result) => match result {
                Ok(PdfReply::Attachments(a)) => {
                    if let Some(p) = &self.editor {
                        self.host.set(p.id, a);
                    }
                    // #94 the PDF tab's document is the chosen attachment; a pending Open PDF.
                    self.pdf_attachments_loaded(cx);
                    self.continue_open(cx);
                }
                Ok(_) => (),
                Err(e) => self.status(format!("Attachment read failed: {e}"), true, cx),
            },
            Event::Bulk(result) => self.bulk_reply(message.lane, message.ticket, result, cx),
            Event::Export(result) => match result {
                Ok(report) => {
                    self.diagnostics = vec![
                        format!(
                            "Exported {} records to {}",
                            report.records,
                            report.path.display()
                        ),
                        report.migration_notice,
                    ];
                    self.diagnostics.extend(report.diagnostics);
                    self.go_screen(Screen::Report, cx);
                    self.status("Export completed", false, cx);
                    self.toast(ToastKind::Success, "Export completed", None, cx);
                }
                Err(e) => self.status(format!("Export failed: {e}"), true, cx),
            },
            Event::Progress(_)
            | Event::Render(..)
            | Event::Annotation(..)
            | Event::Api(..)
            | Event::Search(..)
            | Event::Find(..)
            | Event::PdfExport(..)
            | Event::Shell(..)
            | Event::SearchPrefilter(..)
            | Event::Draft(..)
            | Event::Cite(..) => (),
        }
        self.lock_fields(cx);
        cx.notify();
    }
    /// Load `paper` into the details form (`Event::Loaded`). Only the latest load is
    /// accepted, and none after the active tab changes.
    fn load_paper(&mut self, paper: PaperId) {
        self.shell.loads.request(paper);
        self.call(Lane::Editor, Event::Loaded, |c, done| {
            c.submit(LibraryRequest::Get(paper), done)
        });
    }
    /// Query the list again (not the full-text results). #93: the same list is refreshed
    /// in place (its rows and place stay until the new ones are in); a new one starts at
    /// the top.
    fn reload_list(&mut self, cx: &mut Context<Self>) {
        let query = if self.library.same_list() {
            let keep = crate::list_layout::refill_target(
                self.library.papers.len(),
                self.lists.visible.end,
            );
            self.library.refresh(keep)
        } else {
            // A new list starts at the top; what was on screen belonged to the old list (it
            // must not trigger prefetching), and so does a position still being restored for
            // it. A tab switch installs the new list's own saved position right after this.
            self.lists.visible = 0..0;
            self.lists.restore = None;
            self.scroll_to_top_row(0);
            // #96 timed to the frame that shows its first page (`list_first_page`).
            crate::frame_timing::begin(crate::frame_timing::Span::ListFirstPage, None);
            self.library.reload()
        };
        self.call(Lane::Query, Event::Query, |c, done| c.query(query, done));
        cx.notify();
    }
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.reload_list(cx);
        // Full-text results are searched again too (an edit may change them), keeping the
        // place in the list.
        if self.find_search.fulltext && self.find_search.request.is_some() {
            self.find_search.restore_scroll = Some(-f32::from(self.find_search.scroll.offset().y));
            self.execute_search(cx);
        }
        cx.notify();
    }
    fn organize(&mut self, request: OrganizationRequest, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        // A single change would replace the running bulk run's ticket on this lane.
        if let Some(run) = self.active_bulk() {
            let text = format!("Wait until “{}” finishes", run.verb.trim_end_matches(':'));
            self.status(text, true, cx);
            return;
        }
        self.call(Lane::Organization, Event::Organization, |c, done| {
            c.organization(request, done)
        });
        cx.notify();
    }
    fn load_membership(&mut self) {
        // Membership queries are defined only for active papers. A successful
        // Trash action must not be replaced by an expected ForPaper NotFound.
        if let Some(p) = self.editor.as_ref().filter(|p| p.deleted_at.is_none()) {
            let id = p.id;
            self.call(Lane::Membership, Event::Membership, |c, done| {
                c.organization(OrganizationRequest::ForPaper(id), done)
            });
        }
    }
    fn lock_fields(&mut self, cx: &mut Context<Self>) {
        let enabled = !self.locked();
        for field in self.fields.iter().chain(&self.pdf_fields) {
            field.update(cx, |f, cx| {
                f.enabled = enabled;
                cx.notify();
            });
        }
    }
    fn invalidate_doi(&mut self) -> bool {
        let invalidated = invalidate_lookup(&mut self.pending);
        if invalidated {
            self.cancels.cancel_doi();
        }
        invalidated
    }
    fn can_replace_editor(&mut self, cx: &mut Context<Self>) -> bool {
        if self.dirty {
            self.status(
                "Unsaved metadata edits retained. Save or explicitly discard them before replacing this draft",
                false,
                cx,
            );
            false
        } else {
            true
        }
    }
    fn discard_edits(&mut self, cx: &mut Context<Self>) {
        if !self.dirty {
            self.status("No unsaved metadata edits to discard", false, cx);
            return;
        }
        if self.locked() {
            self.status(
                "Wait for the current operation before discarding edits",
                true,
                cx,
            );
            return;
        }
        let undo = self.forget_open_draft();
        self.set_editor(self.editor.clone(), Some(self.draft.clone()), cx);
        self.status(
            "Metadata edits discarded; original form restored",
            false,
            cx,
        );
        if let Some(undo) = undo {
            self.toast(ToastKind::Info, "Draft discarded", Some(undo), cx);
        }
        self.resume_blocked_paper(cx);
    }
    fn set_editor(
        &mut self,
        paper: Option<Paper>,
        draft: Option<PaperDraft>,
        cx: &mut Context<Self>,
    ) {
        let new_form = paper.is_none() && draft.is_none();
        if paper.is_some() {
            self.add.manual_destination = None;
        }
        self.invalidate_doi();
        self.pending.remove(&Lane::Membership);
        self.pending.remove(&Lane::Attachments);
        self.picker_generation += 1;
        self.draft = draft.unwrap_or_else(|| {
            paper
                .as_ref()
                .map(crate::details::paper_draft)
                .unwrap_or_default()
        });
        let values = crate::details::values(&self.draft);
        for (field, value) in self.fields.iter().zip(values) {
            field.update(cx, |f, cx| f.set_text(value, cx));
        }
        self.editor = paper;
        self.dirty = false;
        // #108 an inline edit belongs to the paper it started on; a New paper form is
        // explicit (⌘N, a DOI lookup), any stored paper ends it.
        self.inspector.inline = None;
        if self.editor.is_some() {
            self.inspector.new_form = false;
        }
        self.membership = Organization::default();
        self.membership_for = None;
        self.host = AttachmentHost::default();
        self.load_membership();
        self.reset_annotations();
        // #89 the shown paper's kept draft (or the new-paper form's) goes back in the form.
        self.apply_kept_draft(new_form, cx);
        if let Some(p) = &self.editor {
            let id = p.id;
            self.call(Lane::Attachments, Event::Attachments, |c, done| {
                c.pdf(PdfRequest::List(id), Box::new(|_| {}), done)
            });
        }
    }
    fn current_draft(&self, cx: &Context<Self>) -> Result<PaperDraft, ServiceError> {
        if self.fields.iter().any(|f| f.read(cx).is_composing()) {
            return Err(ServiceError::InvalidInput(
                "Finish text conversion before saving".into(),
            ));
        }
        crate::details::apply(
            &self.draft,
            &self
                .fields
                .iter()
                .map(|f| f.read(cx).content.to_string())
                .collect::<Vec<_>>(),
        )
    }
    fn bind_destination(&mut self) -> ImportDestination {
        self.bind(self.destination())
    }
    /// Show `destination` as the review's fixed destination and return it.
    fn bind(&mut self, destination: ImportDestination) -> ImportDestination {
        self.review_destination = format!(
            "Fixed destination: collection {}, tags {}",
            destination
                .collection
                .and_then(|id| self.organization.collections.iter().find(|c| c.id == id))
                .map(|c| c.name.as_str())
                .unwrap_or("none"),
            self.organization
                .tags
                .iter()
                .filter(|t| destination.tags.contains(&t.id))
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        destination
    }
    fn destination(&self) -> ImportDestination {
        ImportDestination {
            collection: self.library.query.filter.collection,
            tags: self.library.query.filter.tags.clone(),
        }
    }
    fn new_paper(&mut self, _: &New, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked() || !self.park_draft(cx) {
            return;
        }
        // #92 a plain New paper files into the list being viewed again.
        self.add.manual_destination = None;
        if !self.cancel_preview() {
            cx.notify();
            return;
        }
        // Navigate first: returning to a list restores its view and asks the Inspector to
        // show that list's focused paper (`sync_list_editor`). Turn that request off before
        // clearing the editor, or the existing paper would be loaded into the "New paper"
        // form (now or when the page arrives) and Save would overwrite it (#113 review).
        self.go_screen(Screen::Library, cx);
        self.shell.sync_editor = false;
        self.set_editor(None, None, cx);
        self.inspector.new_form = true;
        self.settings.details_tab = "Info".into();
        self.reveal_inspector(window, cx);
        self.status("New paper — preview before saving", false, cx);
    }
    fn save(&mut self, _: &Save, _: &mut Window, cx: &mut Context<Self>) {
        if self.screen != Screen::Library {
            self.status(
                "Use the explicit preview/commit controls for this operation",
                false,
                cx,
            );
            return;
        }
        if self.locked() {
            return;
        }
        let draft = match self.current_draft(cx) {
            Ok(d) => d,
            Err(e) => {
                self.status(e.to_string(), true, cx);
                return;
            }
        };
        // #89 an existing paper is saved after checking that it did not change elsewhere
        // (a conflict opens the field diff instead); its draft is what is saved.
        if let Some(id) = self.editor.as_ref().map(|p| p.id) {
            if self.open_draft_conflict() {
                return self.draft_check(id, drafts_ui::Intent::Resolve, cx);
            }
            if self.save_open_paper(id, cx) {
                return;
            }
        }
        if let Some(mut p) = self.editor.clone() {
            p.title = draft.title;
            p.external_ids = draft.external_ids;
            p.bibliography = draft.bibliography;
            self.call(Lane::Editor, Event::Editor, |c, done| {
                c.submit(LibraryRequest::Update(Box::new(p)), done)
            });
            self.lock_fields(cx);
        } else {
            self.start_manual_preview(draft, cx);
        }
    }
    fn refresh(&mut self, _: &Refresh, _: &mut Window, cx: &mut Context<Self>) {
        self.reload(cx);
    }
    /// ⌘F: the header search box, scoped to the active list (ADR §5). It is always
    /// visible, so no screen changes.
    fn find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<Self>) {
        self.resolver.reset();
        // ⌘F searches the place being browsed (a whole-library switch is undone).
        if self.shell.search_scope.all {
            self.shell.search_scope.reset();
            self.rescope_search(cx);
        }
        self.focus_layout = (self.screen, self.settings.details_tab.clone());
        self.search.focus_handle(cx).focus(window, cx);
        cx.notify();
    }
    fn next_field(&mut self, _: &NextField, window: &mut Window, cx: &mut Context<Self>) {
        self.move_field(false, window, cx);
    }
    fn previous_field(&mut self, _: &PreviousField, window: &mut Window, cx: &mut Context<Self>) {
        self.move_field(true, window, cx);
    }
    fn move_field(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        // #108 Tab in an inline edit keeps the value and edits the next one.
        if self.screen != Screen::Pdf
            && self.inspector.inline.as_ref().is_some_and(|e| {
                self.fields[e.field.index()]
                    .focus_handle(cx)
                    .is_focused(window)
            })
            && self.inspector_step(back, window, cx)
        {
            return;
        }
        let fields = if self.screen == Screen::Pdf {
            &self.pdf_fields
        } else {
            &self.fields
        };
        let Some(index) = fields
            .iter()
            .position(|f| f.focus_handle(cx).is_focused(window))
        else {
            // #107 outside the metadata fields, Tab / ⇧Tab move between the controls of
            // the context toolbar (as ←/→ do) and of the Inspector (its tabs, the PDF
            // viewer's controls and pages), so both are operable from the keyboard.
            // #94 likewise the PDF tab: its toolbar, outline rows, pages and sidebar.
            if self.shell.toolbar_focus.contains_focused(window, cx)
                || self.shell.inspector_focus.contains_focused(window, cx)
                || self.inspector.full_focus.contains_focused(window, cx)
                || self.active_pdf().is_some()
            {
                if back {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            }
            return;
        };
        let next = if back {
            (index + fields.len() - 1) % fields.len()
        } else {
            (index + 1) % fields.len()
        };
        fields[next].focus_handle(cx).focus(window, cx);
    }
    fn select(&mut self, id: PaperId, kind: crate::library::ClickKind, cx: &mut Context<Self>) {
        self.change_selection(cx, |library| library.click(id, kind));
    }
    /// Apply a selection change and show its focused paper in the details pane. With
    /// several rows selected the pane follows the row that was clicked or moved to last.
    fn change_selection(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Library) -> Option<PaperId>,
    ) {
        // Any selection change (mouse, palette, keymap) ends a pending key sequence, so the
        // first `g` of `gg` cannot complete against a paper chosen afterwards.
        self.resolver.reset();
        if self.locked() || !self.park_draft(cx) {
            return;
        }
        if !self.cancel_preview() {
            cx.notify();
            return;
        }
        let shown = change(&mut self.library);
        if let Some(id) = shown {
            if self.editor.as_ref().map(|p| p.id) != Some(id) {
                self.set_editor(
                    self.library.papers.iter().find(|p| p.id == id).cloned(),
                    None,
                    cx,
                );
            } else if let Some(row) =
                crate::library::newer_row(self.editor.as_ref(), &self.library.papers)
            {
                // Same paper, changed elsewhere: the editor is clean here (checked above),
                // so show the stored version; a later Save must not send the old one back.
                let row = row.clone();
                self.refresh_editor(row, cx);
            }
        }
        if let Some(index) = shown.and_then(|id| self.library.index_of(id)) {
            self.scroll_to_paper(index, ScrollStrategy::Nearest);
        }
        self.selection_changed();
        cx.notify();
    }
    /// Replace a clean editor's paper and form with a newer stored version of the same
    /// paper, keeping its attachments, viewer, notes and memberships.
    fn refresh_editor(&mut self, paper: Paper, cx: &mut Context<Self>) {
        if self.dirty || self.editor.as_ref().map(|p| p.id) != Some(paper.id) {
            return;
        }
        self.draft = crate::details::paper_draft(&paper);
        let values = crate::details::values(&self.draft);
        for (field, value) in self.fields.iter().zip(values) {
            field.update(cx, |f, cx| f.set_text(value, cx));
        }
        self.editor = Some(paper);
        cx.notify();
    }
    fn persist(&mut self, cx: &mut Context<Self>) {
        self.pending.remove(&Lane::LoadSettings);
        let settings = self.settings.clone();
        self.call(Lane::SaveSettings, Event::SaveSettings, |c, done| {
            c.save_settings(settings, done)
        });
        cx.notify();
    }
}
impl LibraryView {
    fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }
    /// #88 Show a toast for a finished operation (the status bar keeps its line too).
    pub(super) fn toast(
        &mut self,
        kind: ToastKind,
        text: impl Into<String>,
        undo: Option<Undo>,
        cx: &mut Context<Self>,
    ) {
        let now = self.now_ms();
        self.toasts.push(kind, text, undo, now);
        cx.notify();
    }
    fn toast_event(&mut self, event: &ToastEvent, cx: &mut Context<Self>) {
        match *event {
            ToastEvent::Dismiss(id) => {
                self.toasts.dismiss(id);
            }
            ToastEvent::Undo(id) => {
                if let Some(undo) = self.toasts.take_undo(id) {
                    self.run_undo(undo, cx);
                }
            }
        }
        cx.notify();
    }
    /// Reverse a reported operation with a request the daemon already offers.
    fn run_undo(&mut self, undo: Undo, cx: &mut Context<Self>) {
        match undo {
            Undo::Lifecycle { papers, restore } => {
                // #92 one paper that the Inspector shows (a paper Add Papers just saved and
                // opened): the Inspector's own Trash / Restore, so the form shows the result
                // instead of reloading a paper that just left the active list.
                let open = match papers.as_slice() {
                    [one] => self
                        .editor
                        .as_ref()
                        .is_some_and(|p| p.id == *one && p.deleted_at.is_some() == restore),
                    _ => false,
                };
                if open {
                    self.toggle_trash(cx);
                } else if self.can_replace_editor(cx) {
                    self.run_lifecycle(papers, !restore, cx);
                }
            }
            Undo::Annotation => self.ann_undo(cx),
            undo @ (Undo::Draft(_) | Undo::NewDraft(_)) => self.undo_discard(undo, cx),
            Undo::Filing { op, name, papers } => {
                let steps = papers
                    .iter()
                    .map(|&p| crate::bulk::organization_step(op.request(p, false)))
                    .collect();
                self.run_bulk(
                    Lane::Organization,
                    crate::dnd::undo_verb(op, &name),
                    steps,
                    cx,
                );
            }
        }
    }
    /// Move `papers` to Trash (`to_trash`) or restore them, one request each; the toast
    /// that reports it offers the opposite.
    pub(super) fn run_lifecycle(
        &mut self,
        papers: Vec<PaperId>,
        to_trash: bool,
        cx: &mut Context<Self>,
    ) {
        let verb = if to_trash {
            "Moved to Trash:".to_string()
        } else {
            "Restored".to_string()
        };
        let steps = papers
            .iter()
            .map(|&id| crate::bulk::lifecycle_step(id, to_trash))
            .collect();
        // The Undo goes with the run it belongs to (its lane and ticket): a refused request
        // (another bulk run, a busy lane) never touches the running one's (#88 review).
        self.run_bulk_undoable(
            Lane::Editor,
            verb,
            steps,
            Some(crate::bulk::RunUndo::Lifecycle { papers, to_trash }),
            cx,
        );
    }
}
/// Resolve the theme for this frame from the settings and the window appearance (#87).
fn activate_theme(settings: &Settings, window: &Window) {
    let dark = matches!(
        window.appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    );
    crate::ui::components::set_theme(theme::resolve(settings.theme, dark), settings.density);
}
/// Shortcut text of a palette command, read from the bindings table and the active keymap
/// (#88: no view writes shortcut text by hand).
fn keys_for(command: &str) -> String {
    with_key_hints(|h| h.menu_label(command)).unwrap_or_default()
}
/// Shortcut text of a binding that is not a palette command.
fn keys_of(action: Bound) -> String {
    action_keys(action).map(display).unwrap_or_default()
}
impl LibraryView {
    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selection(self.vertical_step(), cx);
    }
    fn select_previous(&mut self, _: &SelectPrevious, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selection(-self.vertical_step(), cx);
    }
    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.screen != Screen::Library {
            return;
        }
        if let Some(id) = self.library.adjacent(delta) {
            self.select(id, Default::default(), cx);
        }
    }
    /// Shift+Up/Down: grow or shrink the range from its anchor.
    fn extend_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.screen != Screen::Library {
            return;
        }
        self.change_selection(cx, |library| library.extend(delta));
    }
    /// Enter on the table jumps into the first metadata field for editing: the Edit command
    /// (#107: the same invocation as the toolbar's Edit, so one paper only).
    fn edit_selected(&mut self, _: &EditSelected, window: &mut Window, cx: &mut Context<Self>) {
        if self.screen != Screen::Library {
            return;
        }
        self.run_command(crate::commands::ids::OPEN, window, cx);
    }
    /// Esc (`focus.restore`, ADR §7): close a drawer and return focus to the main pane.
    /// It never switches tabs or screens any more; ⌘[ goes back. #107: from the context
    /// toolbar it returns to the list, tree or PDF the toolbar's actions were for.
    fn back(&mut self, _: &Back, window: &mut Window, cx: &mut Context<Self>) {
        self.resolver.reset();
        // #108 Esc in an inline edit puts the value back and stays in the Inspector.
        if self.inspector_cancel(window, cx) {
            return;
        }
        self.shell.inspector_drawer = false;
        self.shell.tree_drawer = false;
        if self.shell.toolbar_focus.contains_focused(window, cx)
            && let Some(previous) = self.content_focus.clone()
        {
            previous.focus(window, cx);
        } else {
            self.main_focus().focus(window, cx);
        }
        cx.notify();
    }
    /// Show a screen of the old single-window layout in the shell: Settings and API are
    /// sections of the Settings tab, Import review / Add PDFs / reports are routes over the
    /// active tab, and Library returns to the active (or last) list tab.
    fn go_screen(&mut self, screen: Screen, cx: &mut Context<Self>) {
        match screen {
            Screen::Library => self.show_library(cx),
            Screen::Settings | Screen::Api => self.show_settings(screen, cx),
            Screen::Import | Screen::Pdf | Screen::Report => self.set_route(Some(screen)),
        }
        cx.notify();
    }
    fn show(&mut self, screen: Screen, window: &mut Window, cx: &mut Context<Self>) {
        if screen == Screen::Import {
            if self.locked() {
                return;
            }
            if self.invalidate_doi() {
                self.status(
                    "DOI lookup cancelled; retained import review is unchanged",
                    false,
                    cx,
                );
            }
        }
        self.go_screen(screen, cx);
        if screen == Screen::Library {
            self.main_focus().focus(window, cx);
        }
    }
    // Fixed-height bar: dirty/error notices never shift the panes under the pointer.
    fn status_bar(&self, cx: &mut Context<Self>) -> Div {
        let busy = [
            Lane::Query,
            Lane::Editor,
            Lane::Import,
            Lane::Pdf,
            Lane::Doi,
            Lane::Export,
        ]
        .into_iter()
        .any(|lane| self.busy(lane));
        let (bg, fg) = if self.error {
            (tok().error_bg, tok().error_text)
        } else if self.dirty {
            (tok().warn_bg, tok().warn_text)
        } else {
            (tok().sidebar, tok().text)
        };
        div()
            .h(px(dims().bar_height))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .border_t_1()
            .border_color(rgb(tok().border))
            .bg(rgb(bg))
            .text_color(rgb(fg))
            .text_size(px(dims().font_small))
            .child(icon(
                if self.error {
                    Icon::TriangleAlert
                } else if busy {
                    Icon::Hourglass
                } else if self.dirty {
                    Icon::Pencil
                } else {
                    Icon::CircleDot
                },
                fg,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w(px(120.))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(self.message.clone()),
            )
            .when(self.dirty, |el| {
                el.child(div().font_weight(FontWeight::SEMIBOLD).child(
                    if self.screen == Screen::Library {
                        format!("Unsaved edits — {} to save", keys_for(crate::commands::ids::SAVE))
                    } else {
                        "Unsaved edits — return to Library to save".into()
                    },
                ))
                .child(
                    button("discard-metadata-edits", "Discard edits", !self.locked())
                        .py(px(1.))
                        .on_click(cx.listener(|this, _, _, cx| this.discard_edits(cx))),
                )
            })
            .when(!self.dirty, |el| {
                // Hints give way first in a narrow window (message and "Local only" stay).
                el.child(
                    div()
                        .flex_shrink(1.)
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_color(rgb(tok().muted))
                        .whitespace_nowrap()
                        .child({
                            use crate::commands::ids;
                            format!(
                                "{} commands · {} search · {} back · {} next region · {}{} select ({} extends) · {} actions · {} save",
                                keys_for(ids::PALETTE),
                                keys_for(ids::SEARCH),
                                keys_for(crate::commands::shell_ids::BACK),
                                keys_for(crate::commands::shell_ids::NEXT_REGION),
                                keys_for(ids::PREVIOUS),
                                keys_for(ids::NEXT),
                                keys_of(Bound::ExtendNext),
                                keys_for(ids::ACTIONS),
                                keys_for(ids::SAVE)
                            )
                        }),
                )
            })
            // #89 the papers with unsaved drafts (opens their list).
            .children(self.drafts_indicator(cx))
            // ADR §10: the app talks to nothing outside unless asked.
            .child(
                div()
                    .flex_none()
                    .px_2()
                    .rounded(px(RADIUS.sm))
                    .border_1()
                    .border_color(rgb(tok().border))
                    .text_color(rgb(tok().muted))
                    .whitespace_nowrap()
                    .child(if self.busy(Lane::Doi) {
                        "Network: DOI lookup"
                    } else {
                        "Local only"
                    }),
            )
    }
}
impl Render for LibraryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        activate_theme(&self.settings, window);
        crate::visual::note_activity();
        crate::ui::components::set_key_hints(self.key_hints());
        self.update_action_focus(window, cx);
        self.focus_opened_pdf(window, cx);
        self.inspector_guard_focus(window, cx);
        self.focus_draft_dialog(window, cx);
        self.focus_add_dialog(window, cx);
        let timing = crate::frame_timing::enabled();
        if timing {
            crate::frame_timing::frame_start();
            let offset = self.rows.0.borrow().base_handle.offset().y;
            crate::frame_timing::motion(crate::frame_timing::Span::ListScroll, offset.into());
        }
        // Switching screen/tab unmounts whatever field had focus; with no focused
        // descendant no "Library" binding (Esc, shortcuts) would fire. Hand focus
        // to the table on Library, else to the root. Find opts out by updating
        // `focus_layout` itself before focusing the search field.
        // A shown token secret never outlives the screen it was shown on.
        if self.screen != Screen::Api && self.api.revealed.is_some() {
            self.api_conceal(cx);
        }
        let layout = (self.screen, self.settings.details_tab.clone());
        if layout != self.focus_layout {
            self.focus_layout = layout;
            let target = self.main_focus();
            window.defer(cx, move |window, cx| target.focus(window, cx));
        }
        // The palette is a sibling of the "Library" key context, so while it has focus no
        // workbench shortcut (⌘N/⌘S/⌘1, Tab, Esc…) fires behind it.
        // #109 a drag of ours that ended without a drop (released where nothing takes it).
        self.drag_settle(cx.has_active_drag(), cx);
        let body = self.shell_body(window, cx);
        let workbench = div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .key_context("Library")
            // #109 files from the operating system: Add Papers' review (targets of their own,
            // like the Inspector's attach area, take them first).
            .on_drag_move(
                cx.listener(|this, e: &DragMoveEvent<ExternalPaths>, _, cx| {
                    this.files_hover(e, cx)
                }),
            )
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.drop_files(paths, window, cx)
            }))
            .on_action(cx.listener(Self::new_paper))
            .on_action(cx.listener(Self::save))
            .on_action(cx.listener(Self::refresh))
            .on_action(cx.listener(Self::find))
            .on_action(cx.listener(Self::next_field))
            .on_action(cx.listener(Self::previous_field))
            .on_action(cx.listener(Self::back))
            .on_action(cx.listener(|this, _: &OpenPalette, window, cx| {
                this.run_command(crate::commands::ids::PALETTE, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowLibrary, _, cx| {
                this.navigate(crate::shell::Scope::Library, cx)
            }))
            .on_action(
                cx.listener(|this, _: &ShowImportReview, w, cx| this.show(Screen::Import, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ShowOrganize, w, cx| this.show(Screen::Settings, w, cx)),
            )
            // #106 Application Shell keys (ADR §7).
            .on_action(cx.listener(|this, _: &ShowSearch, w, cx| this.go_search(w, cx)))
            .on_action(cx.listener(|this, _: &ShowRecents, w, cx| {
                let at = this.nav_menu_position(2, w);
                this.open_menu(menu_ui::MenuKind::Recents, at, w, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowFavorites, w, cx| {
                let at = this.nav_menu_position(3, w);
                this.open_menu(menu_ui::MenuKind::Favorites, at, w, cx)
            }))
            .on_action(cx.listener(|this, _: &SearchAll, w, cx| {
                let focused = this.search.focus_handle(cx).is_focused(w);
                // In the box, ⇧⌘F goes back to the current collection.
                if focused || !this.shell.search_scope.all {
                    this.toggle_search_all(w, cx);
                } else {
                    this.search.focus_handle(cx).focus(w, cx);
                }
                cx.notify();
            }))
            // #90 the search results (and ↓ from the search box).
            .on_action(cx.listener(|this, _: &SearchNextHit, w, cx| this.search_step(true, w, cx)))
            .on_action(
                cx.listener(|this, _: &SearchPreviousHit, w, cx| this.search_step(false, w, cx)),
            )
            .on_action(cx.listener(|this, _: &SearchOpenHit, _, cx| this.search_open_cursor(cx)))
            .on_action(cx.listener(|this, _: &SearchExpandHit, _, cx| this.search_expand(true, cx)))
            .on_action(
                cx.listener(|this, _: &SearchCollapseHit, _, cx| this.search_expand(false, cx)),
            )
            .on_action(cx.listener(|this, _: &HistoryBack, w, cx| this.history_step(false, w, cx)))
            .on_action(
                cx.listener(|this, _: &HistoryForward, w, cx| this.history_step(true, w, cx)),
            )
            .on_action(cx.listener(|this, _: &CloseTab, _, cx| this.close_active_tab(cx)))
            .on_action(cx.listener(|this, _: &ReopenTab, _, cx| this.reopen_tab(cx)))
            .on_action(cx.listener(|this, _: &NextTab, _, cx| {
                this.shell_go(cx, |w| w.cycle(false));
            }))
            .on_action(cx.listener(|this, _: &PreviousTab, _, cx| {
                this.shell_go(cx, |w| w.cycle(true));
            }))
            .on_action(cx.listener(|this, _: &ToggleNavigation, _, cx| this.toggle_navigation(cx)))
            .on_action(cx.listener(|this, _: &ToggleInspector, w, cx| this.toggle_inspector(w, cx)))
            .on_action(cx.listener(|this, _: &NextRegion, w, cx| this.cycle_region(false, w, cx)))
            .on_action(
                cx.listener(|this, _: &PreviousRegion, w, cx| this.cycle_region(true, w, cx)),
            )
            .on_action(cx.listener(|this, _: &OpenPaperTab, w, cx| {
                this.run_command(crate::commands::shell_ids::OPEN_PAPER_TAB, w, cx)
            }))
            // #92 Universal Add (⇧⌘N).
            .on_action(cx.listener(|this, _: &AddPapers, w, cx| {
                this.run_command(crate::commands::ids::ADD_MENU, w, cx)
            }))
            // #93 the list forms.
            .on_action(cx.listener(|this, _: &ShowTable, w, cx| {
                this.run_command(crate::commands::view_ids::TABLE, w, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowCompact, w, cx| {
                this.run_command(crate::commands::view_ids::COMPACT, w, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowCards, w, cx| {
                this.run_command(crate::commands::view_ids::CARDS, w, cx)
            }))
            // #94 the PDF tab (⌥← / ⌥→ are bound in the pages' context and bubble here).
            .on_action(cx.listener(|this, _: &PdfPageBack, w, cx| {
                this.run_command(crate::commands::pdf_ids::PAGE_BACK, w, cx)
            }))
            .on_action(cx.listener(|this, _: &PdfPageForward, w, cx| {
                this.run_command(crate::commands::pdf_ids::PAGE_FORWARD, w, cx)
            }))
            .on_action(cx.listener(|this, _: &PdfFocusMode, w, cx| {
                this.run_command(crate::commands::pdf_ids::FOCUS_MODE, w, cx)
            }))
            // #95 Split View.
            .on_action(cx.listener(|this, _: &SplitView, w, cx| {
                this.run_command(crate::commands::pdf_ids::SPLIT, w, cx)
            }))
            .on_action(cx.listener(|this, _: &SplitSync, w, cx| {
                this.run_command(crate::commands::pdf_ids::SPLIT_SYNC, w, cx)
            }))
            .on_action(cx.listener(|this, _: &SplitOtherPane, w, cx| {
                this.run_command(crate::commands::pdf_ids::SPLIT_OTHER_PANE, w, cx)
            }))
            // #97 the format menu of Copy Citation, window-wide.
            .on_action(cx.listener(|this, _: &CopyCitationAs, w, cx| {
                this.run_command(crate::commands::citation_ids::COPY_AS, w, cx)
            }))
            // #109 move the active tab.
            .on_action(cx.listener(|this, _: &MoveTabLeft, w, cx| {
                this.run_command(crate::commands::shell_ids::MOVE_TAB_LEFT, w, cx)
            }))
            .on_action(cx.listener(|this, _: &MoveTabRight, w, cx| {
                this.run_command(crate::commands::shell_ids::MOVE_TAB_RIGHT, w, cx)
            }))
            .child(self.header(window, cx))
            .child(body)
            .child(self.status_bar(cx));
        let menu = if self.menu.is_some() {
            Some(self.menu_overlay(cx))
        } else {
            None
        };
        let draft_dialog = self.draft_dialog_overlay(cx);
        self.add_sync_input(cx);
        let add_dialog = self.add_dialog_overlay(cx);
        let smart_dialog = self.smart_dialog_overlay(cx);
        let files_banner = self.files_banner();
        div()
            .size_full()
            .relative()
            .bg(rgb(tok().canvas))
            .text_color(rgb(tok().text))
            .font_family(".SystemUIFont")
            .text_size(px(dims().font_body))
            // #109 Esc cancels a drag of ours before anything else sees it. In the library
            // Esc is bound to Back, and a bound key reaches its action, not key listeners:
            // the action is caught on its way down as well as the bare key.
            .capture_action(cx.listener(|this, _: &Back, window, cx| {
                if this.drag_escape(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" && this.drag_escape(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(workbench)
            .children(files_banner)
            .when(!self.toasts.is_empty(), |el| {
                let on = cx.listener(|this, event: &ToastEvent, _, cx| this.toast_event(event, cx));
                el.child(toast_stack(
                    self.toasts.visible(),
                    crate::ui::components::toast::default_bottom(),
                    std::rc::Rc::new(on),
                ))
            })
            .when(self.palette_open, |el| el.child(self.palette_overlay(cx)))
            .children(draft_dialog)
            .children(add_dialog)
            .children(smart_dialog)
            .children(menu)
            .when(timing, |el| el.child(frame_probe::end_marker()))
    }
}
pub fn run(client: Arc<dyn LibraryClient>) {
    crate::frame_timing::init_from_env();
    // #110 capture mode: count requests (the scene driver waits for their replies) and open
    // the window at the scene's size. A normal run takes neither branch.
    let capture = crate::visual::init_from_env();
    let client: Arc<dyn LibraryClient> = match capture {
        Some(run) => Arc::new(crate::visual::Tracked::new(client, run.activity.clone())),
        None => client,
    };
    let window_size = capture.map_or(size(px(1320.), px(860.)), |run| {
        let w = run.scene.window;
        size(px(w.width as f32), px(w.height as f32))
    });
    gpui_platform::application()
        .with_assets(crate::ui::components::IconAssets)
        .run(move |cx: &mut App| {
            frame_probe::flush_on_quit(cx);
            cx.bind_keys(text_input::key_bindings());
            cx.bind_keys(key_bindings());
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let bounds = Bounds::centered(None, window_size, cx);
            open_main_window(client, bounds, cx);
        });
}
/// GPUI key bindings, registered from the one bindings table (`ui::shortcuts::FIXED`) that
/// also supplies the shortcut text of tooltips, menus and the palette.
pub(crate) fn key_bindings() -> Vec<KeyBinding> {
    use crate::ui::components::{
        Dismiss, FocusNext, FocusPrevious,
        context_menu::{
            MenuClose, MenuCloseSubmenu, MenuConfirm, MenuNext, MenuOpenSubmenu, MenuPrevious,
        },
    };
    crate::ui::shortcuts::FIXED
        .iter()
        .map(|f| {
            // `KeyBinding::new` wants `&'static str`; the ~45 binding strings are built once
            // at start-up and live as long as the app.
            let k: &'static str = Box::leak(crate::ui::shortcuts::to_gpui(f.keys).into_boxed_str());
            let c = f.context;
            match f.action {
                Bound::New => KeyBinding::new(k, New, c),
                Bound::Save => KeyBinding::new(k, Save, c),
                Bound::Refresh => KeyBinding::new(k, Refresh, c),
                Bound::Find => KeyBinding::new(k, Find, c),
                Bound::OpenPalette => KeyBinding::new(k, OpenPalette, c),
                Bound::PaletteNext => KeyBinding::new(k, PaletteNext, c),
                Bound::PalettePrevious => KeyBinding::new(k, PalettePrevious, c),
                Bound::PaletteClose => KeyBinding::new(k, PaletteClose, c),
                Bound::CopySelection => KeyBinding::new(k, CopySelection, c),
                Bound::AnnotationUndo => KeyBinding::new(k, AnnotationUndo, c),
                Bound::AnnotationRedo => KeyBinding::new(k, AnnotationRedo, c),
                Bound::NextField => KeyBinding::new(k, NextField, c),
                Bound::PreviousField => KeyBinding::new(k, PreviousField, c),
                Bound::Quit => KeyBinding::new(k, Quit, c),
                Bound::Back => KeyBinding::new(k, Back, c),
                Bound::ShowLibrary => KeyBinding::new(k, ShowLibrary, c),
                Bound::ShowImportReview => KeyBinding::new(k, ShowImportReview, c),
                Bound::ShowOrganize => KeyBinding::new(k, ShowOrganize, c),
                Bound::SelectNext => KeyBinding::new(k, SelectNext, c),
                Bound::SelectPrevious => KeyBinding::new(k, SelectPrevious, c),
                Bound::EditSelected => KeyBinding::new(k, EditSelected, c),
                Bound::ExtendNext => KeyBinding::new(k, ExtendNext, c),
                Bound::ExtendPrevious => KeyBinding::new(k, ExtendPrevious, c),
                Bound::SelectAll => KeyBinding::new(k, SelectAll, c),
                Bound::ShowActions => KeyBinding::new(k, ShowActions, c),
                Bound::TrashSelected => KeyBinding::new(k, TrashSelected, c),
                Bound::CopyCitation => KeyBinding::new(k, CopyCitation, c),
                Bound::MenuNext => KeyBinding::new(k, MenuNext, c),
                Bound::MenuPrevious => KeyBinding::new(k, MenuPrevious, c),
                Bound::MenuOpenSubmenu => KeyBinding::new(k, MenuOpenSubmenu, c),
                Bound::MenuCloseSubmenu => KeyBinding::new(k, MenuCloseSubmenu, c),
                Bound::MenuConfirm => KeyBinding::new(k, MenuConfirm, c),
                Bound::MenuClose => KeyBinding::new(k, MenuClose, c),
                Bound::FocusNext => KeyBinding::new(k, FocusNext, c),
                Bound::FocusPrevious => KeyBinding::new(k, FocusPrevious, c),
                Bound::Dismiss => KeyBinding::new(k, Dismiss, c),
                Bound::ShowSearch => KeyBinding::new(k, ShowSearch, c),
                Bound::ShowRecents => KeyBinding::new(k, ShowRecents, c),
                Bound::ShowFavorites => KeyBinding::new(k, ShowFavorites, c),
                Bound::SearchAll => KeyBinding::new(k, SearchAll, c),
                Bound::HistoryBack => KeyBinding::new(k, HistoryBack, c),
                Bound::HistoryForward => KeyBinding::new(k, HistoryForward, c),
                Bound::CloseTab => KeyBinding::new(k, CloseTab, c),
                Bound::ReopenTab => KeyBinding::new(k, ReopenTab, c),
                Bound::NextTab => KeyBinding::new(k, NextTab, c),
                Bound::PreviousTab => KeyBinding::new(k, PreviousTab, c),
                Bound::ToggleNavigation => KeyBinding::new(k, ToggleNavigation, c),
                Bound::ToggleInspector => KeyBinding::new(k, ToggleInspector, c),
                Bound::NextRegion => KeyBinding::new(k, NextRegion, c),
                Bound::PreviousRegion => KeyBinding::new(k, PreviousRegion, c),
                Bound::OpenPaperTab => KeyBinding::new(k, OpenPaperTab, c),
                Bound::SearchNextHit => KeyBinding::new(k, SearchNextHit, c),
                Bound::SearchPreviousHit => KeyBinding::new(k, SearchPreviousHit, c),
                Bound::SearchOpenHit => KeyBinding::new(k, SearchOpenHit, c),
                Bound::SearchExpandHit => KeyBinding::new(k, SearchExpandHit, c),
                Bound::SearchCollapseHit => KeyBinding::new(k, SearchCollapseHit, c),
                Bound::ShowTable => KeyBinding::new(k, ShowTable, c),
                Bound::ShowCompact => KeyBinding::new(k, ShowCompact, c),
                Bound::ShowCards => KeyBinding::new(k, ShowCards, c),
                Bound::AddPapers => KeyBinding::new(k, AddPapers, c),
                Bound::PdfPageBack => KeyBinding::new(k, PdfPageBack, c),
                Bound::PdfPageForward => KeyBinding::new(k, PdfPageForward, c),
                Bound::PdfFocusMode => KeyBinding::new(k, PdfFocusMode, c),
                Bound::SplitView => KeyBinding::new(k, SplitView, c),
                Bound::SplitSync => KeyBinding::new(k, SplitSync, c),
                Bound::SplitOtherPane => KeyBinding::new(k, SplitOtherPane, c),
                Bound::CopyCitationAs => KeyBinding::new(k, CopyCitationAs, c),
                Bound::MoveTabLeft => KeyBinding::new(k, MoveTabLeft, c),
                Bound::MoveTabRight => KeyBinding::new(k, MoveTabRight, c),
            }
        })
        .collect()
}
fn open_main_window(client: Arc<dyn LibraryClient>, bounds: Bounds<Pixels>, cx: &mut App) {
    let window = cx
        .open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                // #106 ADR §9: narrower windows collapse the panes instead.
                window_min_size: Some(size(
                    px(crate::shell::layout::WINDOW_MIN_WIDTH),
                    px(crate::shell::layout::WINDOW_MIN_HEIGHT),
                )),
                titlebar: Some(TitlebarOptions {
                    title: Some("Citation Manager — private local library".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| cx.new(|cx| LibraryView::new(client, window, cx)),
        )
        .expect("open native window");
    window
        .update(cx, |view, window, cx| {
            view.table_focus.focus(window, cx);
            cx.activate(true);
        })
        .expect("activate native window");
}
#[cfg(test)]
mod tests {
    // KeyBinding::new panics on an unparsable keystroke only at app start;
    // build every binding here so the default test lane catches it.
    #[test]
    fn every_key_binding_parses_on_this_platform() {
        let library = super::key_bindings();
        let text = super::text_input::key_bindings();
        assert!(library.len() > 10 && text.len() > 10);
        let primary = if cfg!(target_os = "macos") {
            "cmd-n"
        } else {
            "ctrl-n"
        };
        assert_eq!(primary!("n"), primary);
    }
}
