//! #106 (M6-16) the Application Shell around every screen (ADR `application-shell.md`):
//! ① global header (back / forward, the search slot, Commands, ＋ Add), ② global navigation
//! and ③ the collection tree (or the icon rail), ④ object tabs, ⑤ breadcrumb and ⑥ context
//! toolbar, ⑦ the tab content host, ⑧ the Inspector (docked or a drawer) and ⑨ the status
//! bar. The tab, history and restore rules are `crate::shell`; this file draws them and
//! keeps the shared list state (filter, selection) per object, so switching tabs and going
//! back / forward never loses a list's selection.
use super::*;
use crate::commands::{ids, shell_ids as sh, workbench_ids as wb};
use crate::shell::{
    Kind, MAX_TABS, ObjectRef, OpenMode, RestoreNotice, Scope, TabError, TabId, Workspace,
    layout::{self, Inspector, Navigation, Region},
    loads::PaperLoads,
    session::{
        Favorites, Recents, RestoredSession, SavedListView, SavedPanes, SavedScroll,
        SavedSelection, SessionNotice, UiSession,
    },
};
use cm_protocol::annotations::{AnnotationId, AnnotationReply, AnnotationRequest};

use std::collections::HashSet;

/// How long the session waits after the last change before it is saved.
const SAVE_DELAY_MS: u64 = 600;
/// #94 (PR #121 review) how often the session is compared with what was saved.
const FINGERPRINT_EVERY_MS: u64 = 250;
/// Extension kinds this build registers (none before M7).
const EXTENSIONS: &[&str] = &[];

/// The list state of one List or Search object (a tab's view state until M6-11 stores it in
/// the tab). Kept per object, so Back to a list shows it as it was.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct ListView {
    filter: LibraryFilter,
    /// #90 Search tabs only: the query, the keyboard cursor, the open page groups and the
    /// scroll offset (the view state M6-11 stores with the tab).
    search: crate::search::unified::SearchViewState,
    /// The query was run with ↩, so showing the tab again runs its short terms too.
    confirmed: bool,
    /// The tab shows the results pane (its query has text), not the paper table.
    fulltext: bool,
    /// The full-text search these texts last ran (first page); the shared results are
    /// rerun on activation when they belong to another view.
    request: Option<cm_protocol::search::SearchRequest>,
    selected: Vec<PaperId>,
    /// #93 the first visible paper of the list (restored after a reload of the list).
    scroll_row: usize,
    /// #94 the tab's own sort (`None`: the sort last chosen anywhere, `Settings::sort`).
    sort: Option<LibrarySort>,
}

impl ListView {
    fn for_object(object: &ObjectRef) -> Self {
        let mut filter = LibraryFilter::default();
        object.search_scope().apply(&mut filter);
        Self {
            filter,
            ..Default::default()
        }
    }
}

/// Requests of the shell that bypass the single-ticket lanes (session file, restore checks,
/// note tabs).
pub(super) enum ShellOp {
    LoadSession,
    SaveSession,
    Paper(PaperId),
    Attachments(PaperId),
    Annotations(PaperId),
}

pub(super) enum ShellReply {
    Session(Result<Option<String>, ServiceError>),
    Saved(Result<(), ServiceError>),
    Paper(PaperId, Result<LibraryReply, ServiceError>),
    Pdf(PaperId, Result<PdfReply, ServiceError>),
    Annotations(PaperId, Result<AnnotationReply, ServiceError>),
}

/// Restore in progress: the session text, the organization and the existence checks it
/// waits for. Nothing is saved until it is done, so a session that could not be checked
/// yet is never overwritten by the default window.
#[derive(Default)]
pub(super) struct Restoring {
    text: Option<Result<Option<String>, ServiceError>>,
    organization: bool,
    outstanding: usize,
    papers: HashSet<PaperId>,
    attachments: HashMap<PaperId, Vec<AttachmentId>>,
    annotations: HashMap<PaperId, Vec<AnnotationId>>,
    /// The user opened something before restore finished: their tabs win.
    touched: bool,
}

pub(super) struct ShellState {
    pub(super) workspace: Workspace,
    views: HashMap<ObjectRef, ListView>,
    /// Import review, PDF registration or an operation report shown over the active tab's
    /// content (not tabs: they are steps of an explicit operation, not objects).
    pub(super) route: Option<Screen>,
    /// Which section the Settings tab shows (`Screen::Settings` or `Screen::Api`).
    pub(super) settings_section: Screen,
    pub(super) recents: Recents,
    pub(super) favorites: Favorites,
    collapsed: HashSet<CollectionId>,
    pub(super) panes: SavedPanes,
    /// The drawers of a narrow window (ADR §9).
    pub(super) inspector_drawer: bool,
    pub(super) tree_drawer: bool,
    /// #90 the header's scope chip: the place being browsed, or the whole library (⇧⌘F).
    pub(super) search_scope: crate::search::unified::ScopeChip,
    /// Paper titles seen in this session, for tabs, breadcrumbs, Recents and Favorites.
    names: HashMap<PaperId, String>,
    /// The annotation list last read for papers: Note tabs, and Split View panes on a paper
    /// the form does not show (#95; the form's list goes in when it leaves its paper).
    pub(super) notes: crate::annotations::PaperNotes,
    pub(super) restoring: Option<Restoring>,
    save_due: Option<u64>,
    /// #94 (PR #121 review) the last session save was answered (the quit hook waits for it).
    session_flushed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// #94 (PR #121 review) what was last written or scheduled, and when to compare next.
    fingerprint: crate::shell::session::SessionFingerprint,
    next_fingerprint_ms: u64,
    /// After a tab switch: show the list's focused paper in the Inspector once it loads.
    pub(super) sync_editor: bool,
    /// Which paper load may still replace the details form, and the Paper tab waiting for
    /// unsaved edits to be resolved.
    pub(super) loads: PaperLoads,
    pub(super) nav_focus: FocusHandle,
    /// #107 the collection tree inside the navigation (its rows are the collection context).
    pub(super) tree_focus: FocusHandle,
    pub(super) tabs_focus: FocusHandle,
    pub(super) toolbar_focus: FocusHandle,
    pub(super) inspector_focus: FocusHandle,
    /// #94 Focus mode, the outline and sidebar choices, outlines read this session.
    pub(super) pdf: super::pdf_tab_ui::PdfWorkspace,
}

impl ShellState {
    pub(super) fn new(cx: &mut Context<LibraryView>) -> Self {
        Self {
            workspace: Workspace::default(),
            views: HashMap::new(),
            route: None,
            settings_section: Screen::Settings,
            recents: Recents::default(),
            favorites: Favorites::default(),
            collapsed: HashSet::new(),
            panes: SavedPanes::default(),
            inspector_drawer: false,
            tree_drawer: false,
            search_scope: Default::default(),
            names: HashMap::new(),
            notes: Default::default(),
            restoring: Some(Restoring::default()),
            save_due: None,
            session_flushed: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
            fingerprint: Default::default(),
            next_fingerprint_ms: 0,
            sync_editor: false,
            loads: PaperLoads::default(),
            nav_focus: cx.focus_handle(),
            tree_focus: cx.focus_handle(),
            tabs_focus: cx.focus_handle(),
            toolbar_focus: cx.focus_handle(),
            inspector_focus: cx.focus_handle(),
            pdf: Default::default(),
        }
    }
    pub(super) fn active(&self) -> &ObjectRef {
        &self.workspace.active().object
    }
    /// #96 the kept list state of `object` belongs to an older definition (a smart
    /// collection's edited query): its scroll position and selection start over.
    pub(super) fn reset_list_view(&mut self, object: &ObjectRef) {
        if let Some(view) = self.views.get_mut(object) {
            view.scroll_row = 0;
            view.selected.clear();
        }
    }
    /// #96 `object` is gone (a deleted smart collection): forget its kept list state.
    pub(super) fn drop_list_view(&mut self, object: &ObjectRef) {
        self.views.remove(object);
    }
    /// The active tab shows a paper list (Library, Trash, a collection or search results).
    pub(super) fn browsing(&self) -> bool {
        self.route.is_none() && self.active().navigable()
    }
}

fn kind_icon(object: &ObjectRef) -> Icon {
    match object {
        ObjectRef::List(Scope::Library) => Icon::Library,
        ObjectRef::List(Scope::Trash) => Icon::Trash,
        ObjectRef::List(Scope::Collection(_)) => Icon::Folder,
        // #96 a saved search, never confused with a folder of hand-picked papers.
        ObjectRef::List(Scope::Smart(_)) => Icon::FolderSearch,
        ObjectRef::Search(_) => Icon::Search,
        ObjectRef::Paper(_) | ObjectRef::Pdf(_) => Icon::FileText,
        ObjectRef::Note { .. } => Icon::StickyNote,
        ObjectRef::Split { .. } => Icon::Columns,
        ObjectRef::Settings => Icon::Settings,
        ObjectRef::Extension(_) => Icon::Square,
    }
}

impl LibraryView {
    // ---- names -------------------------------------------------------------------------

    pub(super) fn paper_name(&self, id: PaperId) -> String {
        let title = self
            .editor
            .as_ref()
            .filter(|p| p.id == id)
            .map(|p| p.title.clone())
            .or_else(|| {
                self.library
                    .papers
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| p.title.clone())
            })
            .or_else(|| self.shell.names.get(&id).cloned())
            .unwrap_or_default();
        if title.trim().is_empty() {
            "Untitled paper".into()
        } else {
            title
        }
    }
    fn collection_name(&self, id: CollectionId) -> String {
        self.organization
            .collections
            .iter()
            .find(|c| c.id == id)
            .map_or_else(|| "Collection".into(), |c| c.name.clone())
    }
    pub(super) fn smart_name(&self, id: SmartCollectionId) -> String {
        self.organization
            .smart_collections
            .iter()
            .find(|s| s.id == id)
            .map_or_else(|| "Smart collection".into(), |s| s.name.clone())
    }
    pub(super) fn scope_name(&self, scope: Scope) -> String {
        match scope {
            Scope::Library => "All papers".into(),
            Scope::Trash => "Trash".into(),
            Scope::Collection(c) => self.collection_name(c),
            Scope::Smart(s) => self.smart_name(s),
        }
    }
    pub(super) fn object_title(&self, object: &ObjectRef) -> String {
        match object {
            ObjectRef::List(Scope::Library) => "Library".into(),
            ObjectRef::List(scope) => self.scope_name(*scope),
            ObjectRef::Search(Scope::Library) => "Search".into(),
            ObjectRef::Search(scope) => format!("Search: {}", self.scope_name(*scope)),
            ObjectRef::Paper(p) => self.paper_name(*p),
            // #94 the file first: two PDFs of one paper (main text, SI) stay apart.
            ObjectRef::Pdf(pdf) => match self.shell.pdf.names.get(&pdf.attachment) {
                Some(file) => format!("{file} — {}", self.paper_name(pdf.paper)),
                None => format!("{} (PDF)", self.paper_name(pdf.paper)),
            },
            ObjectRef::Note { paper, .. } => format!("Note · {}", self.paper_name(*paper)),
            // #95 both files, left first ("a.pdf | b.pdf"; one name twice for two places).
            ObjectRef::Split { left, right } => {
                format!("{} | {}", self.pdf_label(*left), self.pdf_label(*right))
            }
            ObjectRef::Settings => "Settings".into(),
            ObjectRef::Extension(e) => e.kind.clone(),
        }
    }
    /// Recents / Favorites entry text: what it is and its name.
    fn object_entry(&self, object: &ObjectRef) -> String {
        match object {
            ObjectRef::List(Scope::Collection(c)) => {
                format!("Collection · {}", self.collection_name(*c))
            }
            ObjectRef::List(Scope::Smart(s)) => {
                format!("Smart collection · {}", self.smart_name(*s))
            }
            ObjectRef::Paper(p) => format!("Paper · {}", self.paper_name(*p)),
            other => self.object_title(other),
        }
    }
    pub(super) fn remember_names(&mut self) {
        for p in &self.library.papers {
            self.shell.names.insert(p.id, p.title.clone());
        }
        if let Some(p) = &self.editor {
            self.shell.names.insert(p.id, p.title.clone());
        }
    }

    // ---- navigation ----------------------------------------------------------------------

    /// Change the workspace and bring the content in line with its active tab: the list
    /// state of the object that was shown is kept, the new one's is applied.
    pub(super) fn shell_go<R>(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Workspace) -> R,
    ) -> R {
        // #95 (PR #122 review) the focused side is part of what is shown: a change of it alone
        // (a PDF put into the other side of an unchanged split, Swap sides) re-enters too, so
        // the form follows the focused side's paper (`reconcile_focused_paper`).
        let before = self.shell.workspace.active().shown_key();
        // The list shown keeps its state. Under a route the state was kept when the route
        // came up (`set_route`): the hidden list would read as scrolled to the top now.
        if self.shell.browsing() {
            let view = self.capture_view();
            self.shell.views.insert(before.object.clone(), view);
        }
        // #94 the PDF tab being left keeps its page, zoom and page history.
        self.capture_pdf_view();
        let result = change(&mut self.shell.workspace);
        let after = self.shell.workspace.active().shown_key();
        self.shell.route = None;
        if after != before {
            self.enter_active(cx);
        }
        // PR #121 review: an Open PDF still waiting for attachments belonged to what was shown.
        if after != before {
            self.shell.pdf.pending_open = None;
        }
        // #94 (M6-3 harness) another tab became active: timed to its first frame.
        if after.tab != before.tab {
            crate::frame_timing::begin(crate::frame_timing::Span::TabSwitch, None);
        }
        // #94 Focus mode belongs to its tab; a PDF tab that is not shown renders nothing
        // (its viewer goes now, its page images are released from the message pump).
        let active = self.shell.workspace.active().id;
        self.shell.pdf.focus.follow(active);
        self.sync_viewer();
        self.sync_screen();
        self.session_changed();
        cx.notify();
        result
    }
    /// Open `object` (ADR §6.2) and report a full strip instead of closing a tab.
    pub(super) fn shell_open(&mut self, object: ObjectRef, mode: OpenMode, cx: &mut Context<Self>) {
        if let Err(TabError::Full) = self.shell_go(cx, |w| w.open(object, mode)) {
            self.status(
                format!("{MAX_TABS} tabs are open. Close a tab (⌘W) first"),
                true,
                cx,
            );
        }
    }
    /// Tree, breadcrumb and global-navigation clicks: show `scope` in the active list tab.
    pub(super) fn navigate(&mut self, scope: Scope, cx: &mut Context<Self>) {
        self.shell.tree_drawer = false;
        self.shell_open(ObjectRef::List(scope), OpenMode::Navigate, cx);
    }
    /// The content follows the active tab: apply the list state, load the paper, fetch the
    /// note, and remember what was opened.
    fn enter_active(&mut self, cx: &mut Context<Self>) {
        let object = self.shell.active().clone();
        // Loads (and hit / link opens) started for what was shown before must not replace
        // the new tab's paper, even when this tab starts no load of its own.
        self.shell.loads.navigated();
        self.find_search.open = None;
        match &object {
            ObjectRef::List(_) | ObjectRef::Search(_) => self.apply_view(&object, cx),
            ObjectRef::Paper(id) => self.show_paper(*id, cx),
            // #94 a PDF tab shows its paper too (Inspector data, annotations, drafts kept);
            // #95 a Split View its focused side's paper (the other side draws from the list
            // last read for its paper). One routine for every focus change.
            ObjectRef::Pdf(_) | ObjectRef::Split { .. } => self.reconcile_focused_paper(cx),
            ObjectRef::Note { paper, .. } if !self.shell.notes.contains_key(paper) => {
                self.shell_call(ShellOp::Annotations(*paper));
            }
            _ => {}
        }
        // The header search shows the active search's query and nothing elsewhere; replies
        // still on their way for the tab that was shown are dropped (#90).
        self.shell.search_scope.follow(&object);
        if !matches!(object, ObjectRef::Search(_)) {
            self.find_search.inc.cancel();
            self.find_search.spec = Default::default();
            self.find_search.confirmed = false;
            self.find_search.chip_edit = None;
            self.find_search.waiting = search_ui::Waiting::None;
            self.find_search.fulltext = false;
            self.search
                .update(cx, |f, cx| f.set_text(String::new(), cx));
        }
        self.shell.recents.record(&object);
    }
    fn capture_view(&self) -> ListView {
        let search = matches!(self.shell.active(), ObjectRef::Search(_));
        let s = &self.find_search;
        ListView {
            filter: self.library.query.filter.clone(),
            search: if search {
                let mut expanded: Vec<PaperId> = s.expanded.iter().copied().collect();
                expanded.sort_by_key(|p| p.0);
                crate::search::unified::SearchViewState {
                    spec: s.spec.clone(),
                    cursor: s.cursor.clone(),
                    expanded,
                    scroll: -f32::from(s.scroll.offset().y),
                }
            } else {
                Default::default()
            },
            confirmed: search && s.confirmed,
            fulltext: search && self.find_search.fulltext,
            request: self
                .find_search
                .request
                .as_ref()
                .filter(|_| search && self.find_search.fulltext)
                .map(crate::search::first_page),
            selected: self.library.selected.clone(),
            scroll_row: self.saved_list_top(),
            sort: Some(self.library.query.sort),
        }
    }
    fn apply_view(&mut self, object: &ObjectRef, cx: &mut Context<Self>) {
        let mut view = self
            .shell
            .views
            .get(object)
            .cloned()
            .unwrap_or_else(|| ListView::for_object(object));
        // The object decides the scope, whatever the remembered filter says.
        object.search_scope().apply(&mut view.filter);
        let search = matches!(object, ObjectRef::Search(_));
        self.find_search.fulltext = search && view.fulltext;
        self.library.restore_selection(view.selected);
        // #94 each list tab keeps its own sort; a new one starts from the last chosen.
        let sort = view.sort.unwrap_or(self.settings.sort);
        let changed = self.library.query.filter != view.filter || self.library.query.sort != sort;
        self.library.query.filter = view.filter;
        self.library.query.sort = sort;
        if changed || self.library.papers.is_empty() {
            self.reload_list(cx);
            // #93 back to where this list was scrolled (its pages load first).
            self.restore_list_scroll(view.scroll_row);
        } else if view.scroll_row != self.list_top() {
            // The rows are already loaded (e.g. the session restored after the first page).
            self.restore_list_scroll(view.scroll_row);
            self.list_page_done();
        }
        if search {
            // #90 the tab's own query, cursor, open groups and scroll offset.
            let state = view.search;
            if self.search.read(cx).content.as_ref() != state.spec.text {
                let text = state.spec.text.clone();
                self.search.update(cx, |f, cx| f.set_text(text, cx));
            }
            self.find_search.expanded = state.expanded_set();
            self.find_search.cursor = state.cursor;
            self.find_search.spec = state.spec;
            self.find_search.confirmed = view.confirmed;
            self.find_search.chip_edit = None;
            // The full-text results are shared by every view: show this view's search, not
            // the last one run (same filter or not), and never one still on its way for
            // another tab.
            let keep = view.request.is_some()
                && crate::search::on_activate(
                    self.find_search.fulltext,
                    view.request.as_ref(),
                    self.find_search.request.as_ref(),
                ) == crate::search::Activation::Keep
                && !self.find_search.loading
                && self.find_search.waiting == search_ui::Waiting::None
                && self.find_search.fulltext;
            if keep {
                // "Load more" continues this search: it must answer the new generation.
                self.find_search.seq = self.find_search.inc.retain();
                self.find_search
                    .scroll
                    .set_offset(point(px(0.), px(-state.scroll)));
            } else {
                self.find_search.restore_scroll = Some(state.scroll);
                self.execute_search(cx);
            }
        }
        self.shell.sync_editor = true;
        self.sync_list_editor(cx);
    }
    /// After a tab switch or Back, the Inspector shows that list's focused paper (unless
    /// the form holds unsaved edits: those are never replaced).
    pub(super) fn sync_list_editor(&mut self, cx: &mut Context<Self>) {
        if !self.shell.sync_editor || !self.shell.browsing() {
            return;
        }
        let Some(id) = self.library.focused() else {
            return;
        };
        self.shell.sync_editor = false;
        // #93 a saved scroll position being restored wins over centring the selection.
        if let Some(index) = self.library.index_of(id)
            && !self.restoring_viewport()
        {
            self.scroll_to_paper(index, ScrollStrategy::Center);
        }
        // #89 unsaved edits of the paper shown before stay as its draft.
        if self.editor.as_ref().map(|p| p.id) == Some(id) || !self.park_draft(cx) {
            return;
        }
        if let Some(row) = self.library.papers.iter().find(|p| p.id == id).cloned() {
            self.set_editor(Some(row), None, cx);
        }
    }
    /// A Paper tab shows its paper in the details form (loaded if it is not on the page).
    pub(super) fn show_paper(&mut self, id: PaperId, cx: &mut Context<Self>) {
        if self.editor.as_ref().map(|p| p.id) == Some(id) {
            return;
        }
        if !self.park_draft(cx) {
            // #89 edits that cannot be kept as a draft are never replaced; show this paper
            // once they are saved or discarded.
            self.shell.loads.block(id);
            return;
        }
        if let Some(row) = self.library.papers.iter().find(|p| p.id == id).cloned() {
            self.set_editor(Some(row), None, cx);
        } else {
            self.load_paper(id);
        }
    }
    /// The details form's draft became clean (saved or discarded): a Paper tab that was
    /// blocked by those edits shows its paper now.
    pub(super) fn resume_blocked_paper(&mut self, cx: &mut Context<Self>) {
        let editor = self.editor.as_ref().map(|p| p.id);
        // #95 a split resumes its focused side's paper.
        let active = self.shell.workspace.active().focus_object();
        if let Some(id) = self.shell.loads.resume(&active, editor) {
            self.show_paper(id, cx);
            return;
        }
        // #108 a list whose selection moved on while those edits held their paper in the
        // Inspector (`inspector::shown`) shows its selected paper now.
        if self.shell.browsing()
            && !self.dirty
            && !self.inspector.new_form
            && let [id] = self.library.selected_in_order().as_slice()
            && editor.is_some_and(|e| e != *id)
            && let Some(row) = self.library.papers.iter().find(|p| p.id == *id).cloned()
        {
            self.set_editor(Some(row), None, cx);
        }
    }
    /// `self.screen` follows the route, else the active tab (Settings sections, else the
    /// library content).
    pub(super) fn sync_screen(&mut self) {
        self.screen = match self.shell.route {
            Some(route) => route,
            None if *self.shell.active() == ObjectRef::Settings => self.shell.settings_section,
            None => Screen::Library,
        };
    }
    /// Where focus goes in the main pane (Esc, closed popups, F6).
    pub(super) fn main_focus(&self) -> FocusHandle {
        if self.shell.browsing() && !self.settings.reading {
            self.list_focus()
        } else if self.active_pdf().is_some() {
            // #94 the PDF tab's pages.
            self.viewer_focus.clone()
        } else {
            self.focus.clone()
        }
    }
    /// Show the library content: leave a route, and if the active tab is not a list,
    /// return to the most recent open list or search tab (else open the Library).
    pub(super) fn show_library(&mut self, cx: &mut Context<Self>) {
        if self.shell.route.is_some() && self.shell.active().navigable() {
            self.shell.route = None;
            self.sync_screen();
            return;
        }
        if self.shell.active().navigable() {
            return;
        }
        let open: Vec<ObjectRef> = self
            .shell
            .workspace
            .tabs()
            .iter()
            .map(|t| t.object.clone())
            .collect();
        let target = self
            .shell
            .workspace
            .history()
            .entries()
            .iter()
            .rev()
            .find(|o| o.navigable() && open.contains(o))
            .cloned()
            .unwrap_or(ObjectRef::List(Scope::Library));
        self.shell_open(target, OpenMode::Reuse, cx);
    }
    pub(super) fn show_settings(&mut self, section: Screen, cx: &mut Context<Self>) {
        self.shell.settings_section = section;
        self.shell_open(ObjectRef::Settings, OpenMode::Reuse, cx);
        self.sync_screen();
    }
    pub(super) fn set_route(&mut self, route: Option<Screen>) {
        self.capture_pdf_view();
        // PR #121 review: a route (Import review, Add PDFs, a report) hides the list or search
        // shown: keep its live state now, so the session and a later tab switch still have its
        // query, chips, cursor, sort, selection and scroll while the route is shown.
        if route.is_some() && self.shell.browsing() {
            let view = self.capture_view();
            self.shell.views.insert(self.shell.active().clone(), view);
        }
        if route.is_some() {
            self.shell.pdf.pending_open = None;
        }
        self.shell.route = route;
        self.sync_screen();
        // #94 a route over a PDF tab hides it: its pages are released like an inactive tab's.
        self.sync_viewer();
    }
    pub(super) fn history_step(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let moved = self.shell_go(cx, |w| if forward { w.forward() } else { w.back() });
        if moved.is_none() {
            self.status(
                if forward {
                    "Nothing to go forward to"
                } else {
                    "Nothing to go back to"
                },
                false,
                cx,
            );
        }
        self.main_focus().focus(window, cx);
    }
    pub(super) fn close_active_tab(&mut self, cx: &mut Context<Self>) {
        let id = self.shell.workspace.active().id;
        self.close_tab(id, cx);
    }
    fn close_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        let _ = self.shell_go(cx, |w| w.close(id));
        if self.dirty {
            self.status(
                "Tab closed; the unsaved edits are still in the details form",
                false,
                cx,
            );
        }
    }
    pub(super) fn reopen_tab(&mut self, cx: &mut Context<Self>) {
        if self.shell_go(cx, |w| w.reopen_closed()).is_none() {
            self.status("No closed tab to reopen", false, cx);
        }
    }
    fn set_pinned(&mut self, id: TabId, pinned: bool, cx: &mut Context<Self>) {
        let _ = self.shell.workspace.set_pinned(id, pinned);
        self.session_changed();
        cx.notify();
    }
    fn duplicate_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        let Some(object) = self.shell.workspace.tab(id).map(|t| t.object.clone()) else {
            return;
        };
        if !object.duplicable() {
            self.status("Only searches and PDFs can be open twice", false, cx);
            return;
        }
        // #94 the copy starts where the original is (same page and zoom), to compare pages;
        // #95 a split's copy starts where both of its sides are.
        if self.viewer.as_ref().is_some_and(|v| v.tab_id() == id) {
            self.capture_pdf_view();
        }
        if let Err(TabError::Full) = self.shell_go(cx, |w| w.duplicate(id)) {
            self.status(
                format!("{MAX_TABS} tabs are open. Close a tab (⌘W) first"),
                true,
                cx,
            );
        }
    }
    /// ⌘↩ / “Open in Tab” / the toolbar's Open (#107): the paper the invocation captured
    /// (the open one) in a Paper tab.
    pub(super) fn open_paper_tab_for(&mut self, id: PaperId, cx: &mut Context<Self>) {
        self.remember_names();
        self.shell_open(ObjectRef::Paper(id), OpenMode::Reuse, cx);
    }
    pub(super) fn open_note_tab(
        &mut self,
        paper: PaperId,
        annotation: AnnotationId,
        cx: &mut Context<Self>,
    ) {
        // The open paper's list is already loaded: the tab can draw at once.
        if self.ann.history.paper() == Some(paper) {
            self.shell.notes.insert(paper, self.ann.list.clone());
        }
        self.remember_names();
        self.shell_open(ObjectRef::Note { paper, annotation }, OpenMode::Reuse, cx);
    }
    /// #90 show `target` (a Search tab) with the box's query: the tab is opened or reused and
    /// its query replaced by this one (its cursor, groups and scroll start over); showing it
    /// runs the search.
    pub(super) fn open_search_tab(&mut self, target: ObjectRef, cx: &mut Context<Self>) {
        let mut view = self
            .shell
            .views
            .get(&target)
            .cloned()
            .unwrap_or_else(|| ListView::for_object(&target));
        view.search = crate::search::unified::SearchViewState {
            spec: self.find_search.spec.clone(),
            ..Default::default()
        };
        view.confirmed = self.find_search.confirmed;
        // The library list behind it follows the chips (shown when the text is cleared).
        view.filter = crate::search::unified::list_filter(&view.search.spec, target.search_scope());
        view.fulltext = !view.search.spec.is_blank();
        // Never the results of the query the tab showed before: showing it searches again.
        view.request = None;
        self.shell.views.insert(target.clone(), view);
        self.shell_open(target, OpenMode::Reuse, cx);
    }
    /// The scope the header search would use now.
    pub(super) fn header_scope(&self) -> Scope {
        self.shell.search_scope.scope()
    }
    /// The scope chip (or ⇧⌘F in the box): the whole library or back to the place being
    /// browsed. A query in the box (or an open Search tab) is searched again there at once,
    /// in that scope's Search tab: results never carry over from the other scope.
    pub(super) fn toggle_search_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shell.search_scope.toggle();
        self.search.focus_handle(cx).focus(window, cx);
        self.rescope_search(cx);
        cx.notify();
    }
    pub(super) fn rescope_search(&mut self, cx: &mut Context<Self>) {
        self.find_search.spec.text = self.search.read(cx).content.to_string();
        if !self.find_search.spec.is_empty() || matches!(self.shell.active(), ObjectRef::Search(_))
        {
            self.find_search.inc.now();
            self.run_search(cx);
        }
    }
    /// ⌘2 / Search in the navigation: show the open search for the current scope, or focus
    /// the search box.
    pub(super) fn go_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The search of the current scope if one is open, else the most recent open search
        // (ADR §3.1); with none, only the box takes focus.
        let scope = self.header_scope();
        let open: Vec<ObjectRef> = self
            .shell
            .workspace
            .tabs()
            .iter()
            .map(|t| t.object.clone())
            .collect();
        let target = Some(ObjectRef::Search(scope))
            .filter(|o| open.contains(o))
            .or_else(|| {
                self.shell
                    .workspace
                    .history()
                    .entries()
                    .iter()
                    .rev()
                    .find(|o| matches!(o, ObjectRef::Search(_)) && open.contains(o))
                    .cloned()
            });
        if let Some(target) = target {
            self.shell_open(target, OpenMode::Reuse, cx);
        }
        self.resolver.reset();
        self.focus_layout = (self.screen, self.settings.details_tab.clone());
        self.search.focus_handle(cx).focus(window, cx);
    }

    // ---- Recents and Favorites -----------------------------------------------------------

    /// The object a star acts on: the active paper tab, else the list's focused paper, else
    /// the open collection.
    pub(super) fn favorite_target(&self) -> Option<ObjectRef> {
        match self.shell.active() {
            ObjectRef::Paper(p) => Some(ObjectRef::Paper(*p)),
            object if self.shell.browsing() => {
                self.library
                    .focused()
                    .map(ObjectRef::Paper)
                    .or(match object.search_scope() {
                        Scope::Collection(c) => Some(ObjectRef::List(Scope::Collection(c))),
                        Scope::Smart(id) => Some(ObjectRef::List(Scope::Smart(id))),
                        _ => None,
                    })
            }
            _ => None,
        }
    }
    pub(super) fn toggle_favorite(&mut self, object: Option<ObjectRef>, cx: &mut Context<Self>) {
        let Some(object) = object.or_else(|| self.favorite_target()) else {
            self.status("Select a paper or open a collection to star it", true, cx);
            return;
        };
        self.remember_names();
        let name = self.object_entry(&object);
        match self.shell.favorites.toggle(&object) {
            Ok(true) => self.status(format!("Added to Favorites: {name}"), false, cx),
            Ok(false) => self.status(format!("Removed from Favorites: {name}"), false, cx),
            Err(crate::shell::session::FavoriteError::Full) => {
                self.status("Favorites are full (100). Remove one first", true, cx)
            }
            Err(crate::shell::session::FavoriteError::NotAllowed) => {
                self.status("Only papers and collections can be favorites", true, cx)
            }
        }
        self.session_changed();
        cx.notify();
    }
    pub(super) fn open_object(&mut self, object: ObjectRef, cx: &mut Context<Self>) {
        let mode = if object.navigable() {
            OpenMode::Navigate
        } else {
            OpenMode::Reuse
        };
        self.shell_open(object, mode, cx);
    }
    pub(super) fn clear_recents(&mut self, cx: &mut Context<Self>) {
        self.shell.recents.clear();
        self.session_changed();
        self.status("Recents cleared", false, cx);
    }
    pub(super) fn clear_favorites(&mut self, cx: &mut Context<Self>) {
        self.shell.favorites.clear();
        self.session_changed();
        self.status(
            "Favorites cleared (the papers and collections are unchanged)",
            false,
            cx,
        );
    }
    /// Where the Recents / Favorites lists open from the keyboard: beside the navigation.
    pub(super) fn nav_menu_position(&self, row: usize, window: &Window) -> Point<Pixels> {
        let left = match self.current_layout(window).navigation {
            Navigation::Docked(w) => w,
            Navigation::Rail => layout::RAIL,
        };
        point(
            px(left + 4.),
            px(dims().toolbar_height + 8. + row as f32 * (dims().row_height + 2.)),
        )
    }
    pub(super) fn recents_entries(&self) -> Vec<crate::menu::Entry<menu_ui::MenuAction>> {
        use crate::menu::Entry;
        let mut entries: Vec<_> = self
            .shell
            .recents
            .entries()
            .iter()
            .map(|o| Entry::item(self.object_entry(o), menu_ui::MenuAction::Open(o.clone())))
            .collect();
        if entries.is_empty() {
            entries.push(Entry::Note("Nothing opened yet".into()));
        }
        entries.push(Entry::Separator);
        entries.push(
            self.command_entry("Clear Recents", sh::CLEAR_RECENTS)
                .enabled(!self.shell.recents.is_empty()),
        );
        entries
    }
    pub(super) fn favorites_entries(&self) -> Vec<crate::menu::Entry<menu_ui::MenuAction>> {
        use crate::menu::Entry;
        let favorites = self.shell.favorites.entries();
        let mut entries: Vec<_> = favorites
            .iter()
            .map(|o| Entry::item(self.object_entry(o), menu_ui::MenuAction::Open(o.clone())))
            .collect();
        if entries.is_empty() {
            entries.push(Entry::Note(
                "Star a paper or collection (★ in the toolbar or its menu)".into(),
            ));
        }
        entries.push(Entry::Separator);
        entries.push(Entry::submenu(
            "Remove from Favorites",
            favorites
                .iter()
                .map(|o| {
                    Entry::item(
                        self.object_entry(o),
                        menu_ui::MenuAction::Favorite(o.clone()),
                    )
                })
                .collect(),
        ));
        entries.push(
            self.command_entry("Clear Favorites", sh::CLEAR_FAVORITES)
                .enabled(!favorites.is_empty()),
        );
        entries
    }
    pub(super) fn collection_entries(
        &self,
        id: CollectionId,
    ) -> Vec<crate::menu::Entry<menu_ui::MenuAction>> {
        use crate::menu::Entry;
        let object = ObjectRef::List(Scope::Collection(id));
        let starred = self.shell.favorites.contains(&object);
        // #107 the collection actions act on this row's collection, whichever list is open.
        let mut action = self.action_context();
        action.focus = crate::commands::Focus::Collections;
        action.collection = Some(id);
        vec![
            Entry::item("Open", menu_ui::MenuAction::Open(object.clone())),
            Entry::item(
                "Open in New Tab",
                menu_ui::MenuAction::OpenInTab(object.clone()),
            ),
            Entry::item(
                "Search in Collection",
                menu_ui::MenuAction::OpenInTab(ObjectRef::Search(Scope::Collection(id))),
            ),
            Entry::Separator,
            Entry::item(
                if starred {
                    "Remove from Favorites"
                } else {
                    "Add to Favorites"
                },
                menu_ui::MenuAction::Favorite(object),
            ),
            Entry::Separator,
            self.command_entry_in(&action, "Rename…", wb::RENAME_COLLECTION),
            self.command_entry_in(&action, "New Subcollection…", wb::NEW_SUBCOLLECTION),
        ]
    }
    pub(super) fn tab_entries(&self, id: TabId) -> Vec<crate::menu::Entry<menu_ui::MenuAction>> {
        use crate::menu::Entry;
        let Some(tab) = self.shell.workspace.tab(id) else {
            return vec![];
        };
        vec![
            Entry::item(
                if tab.pinned { "Unpin Tab" } else { "Pin Tab" },
                menu_ui::MenuAction::Pin(id, !tab.pinned),
            ),
            Entry::item("Duplicate Tab", menu_ui::MenuAction::Duplicate(id))
                .enabled(tab.object.duplicable()),
        ]
        .into_iter()
        // #95 put this PDF beside the current one, or into a side of the split shown.
        .chain(split_ui::split_menu_entries(
            self.shell.active(),
            self.shell.workspace.active().id,
            tab,
        ))
        // #109 the keyboard and menu path of dragging a tab along the strip.
        .chain({
            let step = |right: bool| {
                let refused = match crate::dnd::tab_step(&self.shell.workspace, id, right) {
                    crate::dnd::Resolution::Refused(r) => Some(r.text()),
                    crate::dnd::Resolution::Allowed(_) => None,
                };
                let command = if right {
                    sh::MOVE_TAB_RIGHT
                } else {
                    sh::MOVE_TAB_LEFT
                };
                Entry::item(
                    if right {
                        "Move Tab Right"
                    } else {
                        "Move Tab Left"
                    },
                    menu_ui::MenuAction::MoveTab(id, right),
                )
                .enabled(refused.is_none())
                .reason(refused)
                .shortcut(self.key_hints().menu_label(command))
            };
            [Entry::Separator, step(false), step(true)]
        })
        .chain([
            Entry::Separator,
            Entry::item("Close Tab", menu_ui::MenuAction::Close(id))
                .shortcut(self.key_hints().menu_label(sh::CLOSE_TAB)),
            self.command_entry("Reopen Closed Tab", sh::REOPEN_TAB),
        ])
        .collect()
    }
    pub(super) fn run_shell_menu_action(
        &mut self,
        action: menu_ui::MenuAction,
        cx: &mut Context<Self>,
    ) {
        match action {
            menu_ui::MenuAction::Open(o) => self.open_object(o, cx),
            menu_ui::MenuAction::OpenInTab(o) => self.shell_open(o, OpenMode::NewTab, cx),
            menu_ui::MenuAction::Favorite(o) => self.toggle_favorite(Some(o), cx),
            menu_ui::MenuAction::Pin(id, on) => self.set_pinned(id, on, cx),
            menu_ui::MenuAction::Duplicate(id) => self.duplicate_tab(id, cx),
            menu_ui::MenuAction::Close(id) => self.close_tab(id, cx),
            menu_ui::MenuAction::SplitWith(id) => self.split_with_tab(id, cx),
            menu_ui::MenuAction::PlaceInSplit(id, side) => self.place_in_split(id, side, cx),
            menu_ui::MenuAction::MoveTab(id, right) => self.move_tab_step(id, right, cx),
            _ => {}
        }
    }

    // ---- panes and focus -----------------------------------------------------------------

    pub(super) fn current_layout(&self, window: &Window) -> layout::Layout {
        let width: f32 = window.viewport_size().width.into();
        let prefs = self.shell.panes.prefs(
            self.settings.navigation_width as f32,
            self.settings.details_width as f32,
        );
        layout::layout(width, &prefs)
    }
    /// ⌘B: the navigation docks or becomes the rail (saved; a narrow window keeps the rail
    /// whatever is saved).
    pub(super) fn toggle_navigation(&mut self, cx: &mut Context<Self>) {
        self.shell.panes.navigation_open = !self.shell.panes.navigation_open;
        self.shell.tree_drawer = false;
        self.session_changed();
        cx.notify();
    }
    /// Make the Inspector's details form visible before focusing it (Edit, New paper):
    /// open the docked pane if it was hidden, or the drawer in a narrow window, and leave
    /// reading mode. Without this, Edit would focus a field that is not rendered (#107
    /// review).
    pub(super) fn reveal_inspector(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.reading {
            self.settings.reading = false;
            self.persist(cx);
        }
        match self.current_layout(window).inspector {
            Inspector::Overlay(_) => self.shell.inspector_drawer = true,
            Inspector::Hidden => {
                self.shell.panes.inspector_open = true;
                self.session_changed();
            }
            Inspector::Docked(_) => {}
        }
        cx.notify();
    }
    /// ⌥⌘B: hide or show the docked Inspector; in a narrow window open or close its drawer.
    pub(super) fn toggle_inspector(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.current_layout(window).inspector {
            Inspector::Overlay(_) => {
                self.shell.inspector_drawer = !self.shell.inspector_drawer;
                if self.shell.inspector_drawer {
                    self.shell.inspector_focus.focus(window, cx);
                }
            }
            Inspector::Docked(_) => {
                self.shell.panes.inspector_open = false;
                self.session_changed();
            }
            Inspector::Hidden => {
                self.shell.panes.inspector_open = true;
                self.session_changed();
            }
        }
        cx.notify();
    }
    fn region_visible(&self, region: Region, window: &Window) -> bool {
        let layout = self.current_layout(window);
        match region {
            // #94 a PDF tab's sidebar is its Inspector region (hidden in Focus mode).
            Region::Inspector if self.focus_mode() => false,
            Region::Inspector => match layout.inspector {
                Inspector::Docked(_) => {
                    (self.shell.browsing() && !self.settings.reading) || self.active_pdf().is_some()
                }
                Inspector::Overlay(_) => self.shell.inspector_drawer,
                Inspector::Hidden => false,
            },
            Region::Navigation => {
                !(self.settings.reading && self.shell.browsing()) && !self.focus_mode()
            }
            Region::StatusBar => false,
            _ => true,
        }
    }
    fn current_region(&self, window: &Window, cx: &App) -> Region {
        if self.search.focus_handle(cx).contains_focused(window, cx) {
            Region::Header
        } else if self.shell.nav_focus.contains_focused(window, cx) {
            Region::Navigation
        } else if self.shell.tabs_focus.contains_focused(window, cx) {
            Region::Tabs
        } else if self.shell.toolbar_focus.contains_focused(window, cx) {
            Region::Toolbar
        } else if self.shell.inspector_focus.contains_focused(window, cx) {
            Region::Inspector
        } else {
            Region::Main
        }
    }
    /// F6 / ⇧F6 (ADR §7): the next visible region; Tab stays inside one.
    pub(super) fn cycle_region(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let from = self.current_region(window, cx);
        let Some(to) = from.cycle(back, |r| self.region_visible(r, window)) else {
            return;
        };
        self.resolver.reset();
        let target = match to {
            Region::Header => self.search.focus_handle(cx),
            Region::Navigation => self.shell.nav_focus.clone(),
            Region::Tabs => self.shell.tabs_focus.clone(),
            Region::Toolbar => self.shell.toolbar_focus.clone(),
            Region::Inspector => self.shell.inspector_focus.clone(),
            Region::Main | Region::StatusBar => self.main_focus(),
        };
        // Keep the switch from moving focus to the list behind our back.
        self.focus_layout = (self.screen, self.settings.details_tab.clone());
        target.focus(window, cx);
        cx.notify();
    }

    // ---- session -------------------------------------------------------------------------

    pub(super) fn shell_call(&mut self, op: ShellOp) {
        let sender = self.sender.clone();
        let send = move |reply: ShellReply| {
            let _ = sender.send(Message {
                lane: Lane::SaveSettings,
                ticket: 0,
                event: Event::Shell(Box::new(reply)),
            });
        };
        let client = self.client.clone();
        let sent = match op {
            ShellOp::LoadSession => {
                client.load_session(Box::new(move |r| send(ShellReply::Session(r))))
            }
            ShellOp::SaveSession => {
                let text = self.session_snapshot().to_text();
                self.shell.fingerprint.record(&text);
                let flushed = self.shell.session_flushed.clone();
                flushed.store(false, std::sync::atomic::Ordering::Release);
                client.save_session(
                    text,
                    Box::new(move |r| {
                        // Set on the reply thread: the quit hook cannot wait for the pump.
                        flushed.store(true, std::sync::atomic::Ordering::Release);
                        send(ShellReply::Saved(r))
                    }),
                )
            }
            ShellOp::Paper(id) => client.submit(
                LibraryRequest::Get(id),
                Box::new(move |r| send(ShellReply::Paper(id, r))),
            ),
            ShellOp::Attachments(id) => client.pdf(
                PdfRequest::List(id),
                Box::new(|_| {}),
                Box::new(move |r| send(ShellReply::Pdf(id, r))),
            ),
            ShellOp::Annotations(id) => client.annotations(
                AnnotationRequest::ForPaper(id),
                Box::new(move |r| send(ShellReply::Annotations(id, r))),
            ),
        };
        if let Err(e) = sent {
            // The completion was dropped unanswered: count it as answered.
            if let Some(r) = &mut self.shell.restoring {
                r.outstanding = r.outstanding.saturating_sub(1);
            }
            self.message = format!("Window session: {e}");
        }
    }
    pub(super) fn shell_reply(&mut self, reply: ShellReply, cx: &mut Context<Self>) {
        match reply {
            ShellReply::Session(result) => {
                if let Some(r) = &mut self.shell.restoring {
                    r.text = Some(result);
                }
                self.start_checks();
            }
            ShellReply::Saved(result) => {
                if let Err(e) = result {
                    self.status(format!("Window session not saved: {e}"), true, cx);
                }
            }
            ShellReply::Paper(id, result) => {
                if let Ok(LibraryReply::Paper(p)) = &result {
                    self.shell.names.insert(p.id, p.title.clone());
                    if let Some(r) = &mut self.shell.restoring {
                        r.papers.insert(id);
                    }
                }
                self.answered();
            }
            ShellReply::Pdf(id, result) => {
                if let Ok(PdfReply::Attachments(list)) = &result {
                    // #94 PDF tabs are named after their file (two PDFs of one paper).
                    for (a, _) in list {
                        self.shell.pdf.names.insert(a.id, a.original_name.clone());
                    }
                    // #95 what a Split View pane on this paper checks its attachment against.
                    self.shell
                        .pdf
                        .attached
                        .insert(id, list.iter().map(|(a, _)| a.id).collect());
                }
                if let Ok(PdfReply::Attachments(list)) = result
                    && let Some(r) = &mut self.shell.restoring
                {
                    r.attachments
                        .insert(id, list.iter().map(|(a, _)| a.id).collect());
                }
                self.answered();
            }
            ShellReply::Annotations(id, result) => {
                if let Ok(AnnotationReply::List(list)) = result {
                    if let Some(r) = &mut self.shell.restoring {
                        r.annotations
                            .insert(id, list.iter().map(|a| a.id).collect());
                    }
                    self.shell.notes.insert(id, list);
                }
                self.answered();
            }
        }
        self.try_finish_restore(cx);
        cx.notify();
    }
    fn answered(&mut self) {
        if let Some(r) = &mut self.shell.restoring {
            r.outstanding = r.outstanding.saturating_sub(1);
        }
    }
    /// The session text arrived: ask the library which of its papers still exist.
    fn start_checks(&mut self) {
        let Some(r) = &mut self.shell.restoring else {
            return;
        };
        let session = match &r.text {
            Some(Ok(Some(text))) => UiSession::parse(text).ok(),
            _ => None,
        };
        let Some(session) = session else {
            return;
        };
        let referenced = session.referenced();
        r.outstanding =
            referenced.papers.len() + referenced.attachments.len() + referenced.annotations.len();
        for id in referenced.papers {
            self.shell_call(ShellOp::Paper(id));
        }
        for id in referenced.attachments {
            self.shell_call(ShellOp::Attachments(id));
        }
        for id in referenced.annotations {
            self.shell_call(ShellOp::Annotations(id));
        }
    }
    /// The organization (collections) loaded or changed.
    pub(super) fn shell_organization(&mut self, cx: &mut Context<Self>) {
        if let Some(r) = &mut self.shell.restoring {
            r.organization = true;
            self.try_finish_restore(cx);
            return;
        }
        // A collection deleted while the window is open leaves the tabs and history.
        let known: HashSet<CollectionId> =
            self.organization.collections.iter().map(|c| c.id).collect();
        let smart = &self.organization.smart_collections;
        let exists = |o: &ObjectRef| match o.search_scope() {
            Scope::Collection(c) if o.navigable() => known.contains(&c),
            // #96 a deleted smart collection's tab closes (never widened to the library).
            _ => crate::smart::object_exists(o, smart).unwrap_or(true),
        };
        let any_gone = self
            .shell
            .workspace
            .tabs()
            .iter()
            .any(|t| !exists(&t.object))
            || self
                .shell
                .workspace
                .history()
                .entries()
                .iter()
                .any(|o| !exists(o));
        self.shell.favorites.retain(exists);
        self.shell.recents.retain(exists);
        self.shell.collapsed.retain(|c| known.contains(c));
        if any_gone {
            let before = self.shell.active().clone();
            let notices = self.shell.workspace.forget(exists);
            if *self.shell.active() != before {
                self.enter_active(cx);
            }
            self.sync_screen();
            self.session_changed();
            if crate::smart::closed_tabs_need_notice(&notices) {
                self.toast(
                    ToastKind::Info,
                    "A deleted collection's tab was closed (no paper was deleted)",
                    None,
                    cx,
                );
            }
        }
    }
    fn try_finish_restore(&mut self, cx: &mut Context<Self>) {
        let ready = self
            .shell
            .restoring
            .as_ref()
            .is_some_and(|r| r.text.is_some() && r.organization && r.outstanding == 0);
        if !ready {
            return;
        }
        let r = self.shell.restoring.take().expect("checked above");
        let text = match r.text {
            Some(Ok(text)) => text,
            Some(Err(e)) => {
                // An older daemon or an unreadable directory: start fresh, never overwrite.
                self.status(format!("Window session not restored: {e}"), true, cx);
                return;
            }
            None => None,
        };
        let collections: HashSet<CollectionId> =
            self.organization.collections.iter().map(|c| c.id).collect();
        let exists = |o: &ObjectRef| match o {
            ObjectRef::List(Scope::Collection(c)) | ObjectRef::Search(Scope::Collection(c)) => {
                collections.contains(c)
            }
            // #96 by ID: a smart collection deleted while the app was closed is dropped.
            ObjectRef::List(Scope::Smart(_)) | ObjectRef::Search(Scope::Smart(_)) => {
                crate::smart::object_exists(o, &self.organization.smart_collections)
                    .unwrap_or(false)
            }
            ObjectRef::List(_) | ObjectRef::Search(_) | ObjectRef::Settings => true,
            ObjectRef::Paper(p) => r.papers.contains(p),
            ObjectRef::Pdf(pdf) => r
                .attachments
                .get(&pdf.paper)
                .is_some_and(|a| a.contains(&pdf.attachment)),
            ObjectRef::Note { paper, annotation } => r
                .annotations
                .get(paper)
                .is_some_and(|a| a.contains(annotation)),
            ObjectRef::Split { .. } | ObjectRef::Extension(_) => false,
        };
        let restored = crate::shell::session::restore_text(text.as_deref(), exists, EXTENSIONS);
        self.apply_restored(restored, r.touched, cx);
    }
    fn apply_restored(&mut self, restored: RestoredSession, touched: bool, cx: &mut Context<Self>) {
        for o in restored.favorites.entries() {
            let _ = self.shell.favorites.add(o);
        }
        let mut recents = restored.recents;
        for o in self.shell.recents.entries().iter().rev() {
            recents.record(o);
        }
        self.shell.recents = recents;
        self.shell.collapsed.extend(restored.collapsed);
        self.shell.panes = restored.panes;
        // #108 the Inspector's sections, unless the user already changed them.
        if self.inspector.sections.is_default() {
            self.inspector.sections = restored.inspector;
        }
        // #97 the citation format chosen last, unless one was chosen meanwhile.
        if self.cite.format.is_default() {
            self.cite.format = restored.citation;
        }
        // Searches run before the restore finished stay newest.
        let mut history = restored.search_history;
        for spec in self.find_search.history.entries().iter().rev() {
            history.record(spec);
        }
        self.find_search.history = history;
        let notices = restored.notices;
        if !touched {
            for SavedSelection { object, papers } in restored.selections {
                let mut view = ListView::for_object(&object);
                view.selected = papers;
                self.shell.views.insert(object, view);
            }
            for SavedScroll { object, row } in restored.scroll {
                self.shell
                    .views
                    .entry(object.clone())
                    .or_insert_with(|| ListView::for_object(&object))
                    .scroll_row = row;
            }
            // #94 sorts and searches come back as they were; a search runs again only when
            // its tab is shown (results are never saved).
            for saved in restored.views {
                let view = self
                    .shell
                    .views
                    .entry(saved.object.clone())
                    .or_insert_with(|| ListView::for_object(&saved.object));
                view.sort = saved.sort;
                if let Some(search) = saved.search {
                    view.filter = crate::search::unified::list_filter(
                        &search.spec,
                        saved.object.search_scope(),
                    );
                    view.fulltext = !search.spec.is_blank();
                    view.confirmed = saved.confirmed;
                    view.request = None;
                    view.search = search;
                }
            }
            self.shell.workspace = restored.workspace;
            self.enter_active(cx);
            self.sync_screen();
        }
        if !notices.is_empty() {
            let text = self.notice_text(&notices);
            self.toast(ToastKind::Info, text.clone(), None, cx);
            self.status(text, false, cx);
        }
        // Restoring writes nothing: the session is saved only after the next change.
        self.shell.save_due = None;
        let text = self.session_snapshot().to_text();
        self.shell.fingerprint.record(&text);
    }
    fn notice_text(&self, notices: &[SessionNotice]) -> String {
        let mut dropped = 0;
        let mut replaced = 0;
        // #95 a Split View that lost a side shows the remaining side's PDF.
        let mut unsplit = 0;
        let mut pruned = 0;
        let mut reset = None;
        for n in notices {
            match n {
                SessionNotice::Unreadable(e) => reset = Some(e.to_string()),
                SessionNotice::Tab(RestoreNotice::UnsupportedVersion(v)) => {
                    reset = Some(format!("the saved tabs have unsupported version {v}"))
                }
                SessionNotice::Tab(RestoreNotice::Dropped(_)) => dropped += 1,
                SessionNotice::Tab(RestoreNotice::Replaced(ObjectRef::Split { .. }, _)) => {
                    unsplit += 1
                }
                SessionNotice::Tab(RestoreNotice::Replaced(..)) => replaced += 1,
                SessionNotice::Pruned { recents, favorites } => pruned += recents + favorites,
            }
        }
        if let Some(reason) = reset {
            return format!("Started at the Library: {reason}");
        }
        let mut parts = vec![];
        if dropped > 0 {
            parts.push(format!(
                "{dropped} tab(s) closed because their paper or collection no longer exists"
            ));
        }
        if replaced > 0 {
            parts.push(format!("{replaced} tab(s) now show their paper instead"));
        }
        if unsplit > 0 {
            parts.push(format!(
                "{unsplit} Split View(s) lost a PDF that is no longer attached and show the other PDF"
            ));
        }
        if pruned > 0 {
            parts.push(format!("{pruned} deleted item(s) left Recents / Favorites"));
        }
        format!("Window restored: {}", parts.join("; "))
    }
    /// The session to save now (the shown list's state included).
    fn session_snapshot(&self) -> UiSession {
        let mut selections = vec![];
        for tab in self.shell.workspace.tabs() {
            if !tab.object.navigable()
                || selections
                    .iter()
                    .any(|s: &SavedSelection| s.object == tab.object)
            {
                continue;
            }
            let live = crate::shell::session::list_state_source(
                tab.object == *self.shell.active(),
                self.shell.browsing(),
            ) == crate::shell::session::ListStateSource::Live;
            let papers = if live {
                self.library.selected.clone()
            } else {
                self.shell
                    .views
                    .get(&tab.object)
                    .map(|v| v.selected.clone())
                    .unwrap_or_default()
            };
            if !papers.is_empty() {
                let mut papers = papers;
                let keep = crate::shell::session::MAX_SAVED_SELECTION;
                if papers.len() > keep {
                    papers.drain(..papers.len() - keep);
                }
                selections.push(SavedSelection {
                    object: tab.object.clone(),
                    papers,
                });
            }
        }
        // #93 where each open list is scrolled (lists at the top are left out).
        let mut scroll: Vec<SavedScroll> = vec![];
        for tab in self.shell.workspace.tabs() {
            if !tab.object.navigable() || scroll.iter().any(|s| s.object == tab.object) {
                continue;
            }
            let live = crate::shell::session::list_state_source(
                tab.object == *self.shell.active(),
                self.shell.browsing(),
            ) == crate::shell::session::ListStateSource::Live;
            let row = if live {
                self.saved_list_top()
            } else {
                self.shell
                    .views
                    .get(&tab.object)
                    .map_or(0, |v| v.scroll_row)
            };
            if row > 0 {
                scroll.push(SavedScroll {
                    object: tab.object.clone(),
                    row,
                });
            }
        }
        let mut collapsed: Vec<CollectionId> = self.shell.collapsed.iter().copied().collect();
        collapsed.sort_by_key(|c| c.0);
        // #94 each open list's sort and each open search's query and position; the list shown
        // now is read from the window, the others from their kept views.
        let shown = (self.shell.browsing()).then(|| self.capture_view());
        let mut views: Vec<SavedListView> = vec![];
        for tab in self.shell.workspace.tabs() {
            if !tab.object.navigable() || views.iter().any(|v| v.object == tab.object) {
                continue;
            }
            // The list shown now is read live; any other one (or the active one under a route,
            // kept when the route came up) from its kept view: never dropped while hidden.
            let source = crate::shell::session::list_state_source(
                tab.object == *self.shell.active(),
                self.shell.browsing(),
            );
            let view = match (source, &shown) {
                (crate::shell::session::ListStateSource::Live, Some(live)) => Some(live),
                _ => self.shell.views.get(&tab.object),
            };
            let Some(view) = view else { continue };
            let search = matches!(tab.object, ObjectRef::Search(_));
            let saved = SavedListView {
                object: tab.object.clone(),
                // PR #121 review: the list's own sort even when it equals the current
                // default, so a later change of the default does not change this list.
                sort: view.sort,
                search: (search
                    && (!view.search.spec.is_empty()
                        || view.search.cursor.is_some()
                        || view.search.scroll > 0.0))
                    .then(|| view.search.clone()),
                confirmed: search && view.confirmed,
            };
            if saved.sort.is_some() || saved.search.is_some() {
                views.push(saved);
            }
        }
        let mut workspace = self.shell.workspace.snapshot();
        // #94 the PDF tab shown now: its page as the viewer has it (the tab's stored view is
        // only updated when the tab is left); #95 both panes of a split shown now.
        for v in [&self.viewer, &self.split_peer]
            .into_iter()
            .flatten()
            .filter(|v| self.viewer_current(v))
        {
            let Some(index) = self
                .shell
                .workspace
                .tabs()
                .iter()
                .position(|t| t.id == v.tab_id())
            else {
                continue;
            };
            let tab = &self.shell.workspace.tabs()[index];
            let shows = crate::shell::split::pane_pdf(&tab.object, v.side())
                .is_some_and(|p| p.attachment == v.attachment_id());
            let Some(saved) = workspace.tabs.get_mut(index).filter(|_| shows) else {
                continue;
            };
            match tab.object {
                ObjectRef::Pdf(_) => saved.view.pdf = Some(v.view()),
                _ => {
                    *saved
                        .view
                        .split
                        .get_or_insert_with(Default::default)
                        .side_mut(v.side()) = v.view();
                }
            }
        }
        UiSession {
            version: crate::shell::session::SESSION_VERSION,
            workspace,
            recents: self.shell.recents.clone(),
            favorites: self.shell.favorites.clone(),
            collapsed,
            selections,
            panes: self.shell.panes,
            search_history: self.find_search.history.clone(),
            scroll,
            inspector: self.inspector.sections.clone(),
            views,
            citation: self.cite.format,
        }
    }
    /// Something the session stores changed: save it shortly (never while restoring).
    pub(super) fn session_changed(&mut self) {
        if let Some(r) = &mut self.shell.restoring {
            r.touched = true;
            return;
        }
        self.shell.save_due = Some(self.now_ms() + SAVE_DELAY_MS);
    }
    /// #94 (PR #121 review) a session save still waiting for its delay (a PDF page or zoom
    /// changed just before) is written when the app quits; the quit waits briefly for it, as
    /// for drafts. Nothing is written while the restore is still running.
    pub(super) fn start_session_flush(&mut self, cx: &mut Context<Self>) {
        cx.on_app_quit(|this, cx| {
            let executor = cx.background_executor().clone();
            let flushed = this.shell.session_flushed.clone();
            // A save waiting for its delay, or a change the 250 ms check has not seen yet.
            if this.shell.restoring.is_none() {
                let text = this.session_snapshot().to_text();
                let unseen = this.shell.fingerprint.changed(&text);
                if this.shell.save_due.take().is_some() || unseen {
                    this.shell_call(ShellOp::SaveSession);
                }
            }
            async move {
                let mut waited = 0;
                while !flushed.load(std::sync::atomic::Ordering::Acquire) && waited < 180 {
                    executor.timer(Duration::from_millis(10)).await;
                    waited += 10;
                }
            }
        })
        .detach();
    }
    /// #94 (PR #121 review), from the message pump every 250 ms: if what the session file
    /// would hold now differs from what was last written or scheduled (a search typed, a chip,
    /// the result cursor, a PDF page or zoom, a list's scroll — any persisted value), schedule
    /// the debounced save. Handlers no longer each have to remember to report their change.
    pub(super) fn session_tick(&mut self) {
        if self.shell.restoring.is_some() {
            return;
        }
        let now = self.now_ms();
        if now < self.shell.next_fingerprint_ms {
            return;
        }
        self.shell.next_fingerprint_ms = now + FINGERPRINT_EVERY_MS;
        let text = self.session_snapshot().to_text();
        if self.shell.fingerprint.changed(&text) {
            self.session_changed();
        } else if self.shell.save_due.is_none() {
            // The first check after a restore that wrote nothing (no file, unreadable file).
            self.shell.fingerprint.record(&text);
        }
    }
    /// Called from the message pump.
    pub(super) fn save_session_if_due(&mut self) {
        if self.shell.save_due.is_some_and(|due| self.now_ms() >= due) {
            self.shell.save_due = None;
            self.shell_call(ShellOp::SaveSession);
        }
    }
    /// Selection changes are part of the saved session too.
    pub(super) fn selection_changed(&mut self) {
        if self.shell.browsing() {
            self.session_changed();
        }
    }

    // ---- drawing -------------------------------------------------------------------------

    /// ① The global header: history, the search slot (M6-7 plugs its component in here),
    /// Commands and ＋ Add.
    pub(super) fn header(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let width: f32 = window.viewport_size().width.into();
        let compact = width < 900.;
        let history = self.shell.workspace.history();
        toolbar("header", "Global header", Edge::Top)
            .px_2()
            .bg(rgb(tok().sidebar))
            .child(
                Button::icon_only("history-back", Icon::ArrowLeft, "Back")
                    .ghost()
                    .enabled(history.can_go_back())
                    .tip(Tip::command(sh::BACK))
                    .build()
                    .on_click(cx.listener(|this, _, w, cx| this.history_step(false, w, cx))),
            )
            .child(
                Button::icon_only("history-forward", Icon::ArrowRight, "Forward")
                    .ghost()
                    .enabled(history.can_go_forward())
                    .tip(Tip::command(sh::FORWARD))
                    .build()
                    .on_click(cx.listener(|this, _, w, cx| this.history_step(true, w, cx))),
            )
            .child(div().flex_1().min_w(px(8.)))
            // The search slot (ADR §5): one box, its scope chip, ⌘F / ⇧⌘F (#90).
            .child(self.search_slot(cx))
            .child(div().flex_1().min_w(px(8.)))
            .child(
                Button::new("commands", if compact { "" } else { "Commands" })
                    .icon(Icon::Search)
                    .aria_label("Command Palette")
                    .tip(Tip::command(ids::PALETTE))
                    .build()
                    .on_click(cx.listener(|this, _, w, cx| this.open_palette(w, cx))),
            )
            // #92 ＋ Add opens Add Papers (Universal Add), ADR §2 ①.
            .child(
                Button::new("add-menu", if compact { "" } else { "Add" })
                    .icon(Icon::Plus)
                    .aria_label("Add Papers")
                    .primary()
                    .selected(self.add.open)
                    .tip(Tip::command(ids::ADD_MENU))
                    .build()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.run_command(ids::ADD_MENU, window, cx)
                    })),
            )
            .child(
                Button::icon_only("reload", Icon::Refresh, "Reload library")
                    .ghost()
                    .enabled(!self.busy(Lane::Query))
                    .tip(Tip::command(wb::RELOAD))
                    .build()
                    .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
            )
    }

    fn global_nav_items(&self, cx: &mut Context<Self>) -> Div {
        let active = self.shell.active().clone();
        let menu_open = |kind| self.menu.as_ref().is_some_and(|m| m.kind == kind);
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                list_icon_item(
                    "nav-library",
                    Icon::Library,
                    "Library",
                    active == ObjectRef::List(Scope::Library),
                )
                .tip(Tip::command(wb::VIEW_LIBRARY))
                // #109 every paper is in the Library already: refused with the reason.
                .map(|el| {
                    let target = crate::dnd::PaperTarget::Library;
                    let state = self.drop_state(dnd_ui::HoverTarget::Paper(target));
                    self.paper_drop_target(dnd_ui::drop_highlight(el, state), target, cx)
                })
                .on_click(cx.listener(|this, _, _, cx| this.navigate(Scope::Library, cx))),
            )
            .child(
                list_icon_item(
                    "nav-search",
                    Icon::Search,
                    "Search",
                    matches!(active, ObjectRef::Search(_)),
                )
                .tip(Tip::command(sh::VIEW_SEARCH))
                .on_click(cx.listener(|this, _, w, cx| this.go_search(w, cx))),
            )
            .child(
                list_icon_item(
                    "nav-recents",
                    Icon::Clock,
                    "Recents",
                    menu_open(menu_ui::MenuKind::Recents),
                )
                .tip(Tip::command(sh::VIEW_RECENTS))
                .on_click(cx.listener(|this, event: &ClickEvent, w, cx| {
                    let at = point(event.position().x + px(24.), event.position().y);
                    this.open_menu(menu_ui::MenuKind::Recents, at, w, cx)
                })),
            )
            .child(
                list_icon_item(
                    "nav-favorites",
                    Icon::Star,
                    "Favorites",
                    menu_open(menu_ui::MenuKind::Favorites),
                )
                .tip(Tip::command(sh::VIEW_FAVORITES))
                .on_click(cx.listener(|this, event: &ClickEvent, w, cx| {
                    let at = point(event.position().x + px(24.), event.position().y);
                    this.open_menu(menu_ui::MenuKind::Favorites, at, w, cx)
                })),
            )
    }

    /// ③ Collections (expandable), Trash and tags: where in the library a list shows.
    fn collection_tree(&self, cx: &mut Context<Self>) -> Div {
        let filter = &self.library.query.filter;
        let current = match self.shell.active() {
            o if o.navigable() && self.shell.route.is_none() => Some(o.search_scope()),
            _ => None,
        };
        let mut ordered = Vec::new();
        fn walk(
            org: &Organization,
            collapsed: &HashSet<CollectionId>,
            parent: Option<CollectionId>,
            depth: usize,
            out: &mut Vec<(Collection, usize, Option<bool>)>,
        ) {
            if depth > 128 {
                return;
            }
            for item in org.collections.iter().filter(|c| c.parent == parent) {
                let has_children = org.collections.iter().any(|c| c.parent == Some(item.id));
                let open = !collapsed.contains(&item.id);
                out.push((item.clone(), depth, has_children.then_some(open)));
                if open {
                    walk(org, collapsed, Some(item.id), depth + 1, out);
                }
            }
        }
        walk(
            &self.organization,
            &self.shell.collapsed,
            None,
            0,
            &mut ordered,
        );
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(section_header("COLLECTIONS"))
            .when(self.organization.collections.is_empty(), |el| {
                el.child(div().px_2().child(hint(
                    "None yet — create one in Settings › Organize & export",
                )))
            })
            .child(
                tree("collection-tree", "Collections")
                    .track_focus(&self.shell.tree_focus)
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(
                        ordered
                            .into_iter()
                            .enumerate()
                            .map(|(i, (c, depth, open))| {
                                let id = c.id;
                                let starred = self
                                    .shell
                                    .favorites
                                    .contains(&ObjectRef::List(Scope::Collection(id)));
                                tree_item(
                                    ("collection", i),
                                    if starred { Icon::Star } else { Icon::Folder },
                                    c.name.clone(),
                                    current == Some(Scope::Collection(id)),
                                    depth,
                                    open,
                                )
                                .on_toggle(cx.listener(move |this, _, _, cx| {
                                    if !this.shell.collapsed.remove(&id) {
                                        this.shell.collapsed.insert(id);
                                    }
                                    this.session_changed();
                                    cx.notify();
                                }))
                                .build()
                                .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                                    if event.modifiers().secondary(cx) {
                                        this.shell_open(
                                            ObjectRef::List(Scope::Collection(id)),
                                            OpenMode::NewTab,
                                            cx,
                                        );
                                    } else {
                                        this.navigate(Scope::Collection(id), cx);
                                    }
                                }))
                                .on_mouse_down(
                                    MouseButton::Middle,
                                    cx.listener(move |this, _, _, cx| {
                                        this.shell_open(
                                            ObjectRef::List(Scope::Collection(id)),
                                            OpenMode::NewTab,
                                            cx,
                                        )
                                    }),
                                )
                                // #96 / #109 papers dropped on a collection are added to
                                // it (never moved); the row shows what the drop would do.
                                .map(|el| {
                                    let target = crate::dnd::PaperTarget::Collection(id);
                                    let state =
                                        self.drop_state(dnd_ui::HoverTarget::Paper(target));
                                    self.paper_drop_target(
                                        dnd_ui::drop_highlight(el, state),
                                        target,
                                        cx,
                                    )
                                })
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                        this.open_menu(
                                            menu_ui::MenuKind::Collection(id),
                                            event.position,
                                            window,
                                            cx,
                                        )
                                    }),
                                )
                            }),
                    ),
            )
            // #96 saved searches, below the collections they are not.
            .child(self.smart_tree(current, cx))
            .child(
                list_icon_item(
                    "nav-trash",
                    Icon::Trash,
                    "Trash",
                    current == Some(Scope::Trash),
                )
                // #109 dropping never deletes: refused with the reason.
                .map(|el| {
                    let target = crate::dnd::PaperTarget::Trash;
                    let state = self.drop_state(dnd_ui::HoverTarget::Paper(target));
                    self.paper_drop_target(dnd_ui::drop_highlight(el, state), target, cx)
                })
                .on_click(cx.listener(|this, _, _, cx| this.navigate(Scope::Trash, cx))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(div().flex_1().child(section_header("TAGS")))
                    .when(!self.organization.tags.is_empty(), |el| {
                        el.child(
                            list_item(
                                "tag-mode",
                                if filter.tag_match == TagMatch::All {
                                    "match all"
                                } else {
                                    "match any"
                                },
                                false,
                            )
                            .mt_2()
                            .text_size(px(dims().font_caption))
                            .text_color(rgb(tok().accent_text))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.library.query.filter.tag_match =
                                    if this.library.query.filter.tag_match == TagMatch::All {
                                        TagMatch::Any
                                    } else {
                                        TagMatch::All
                                    };
                                this.reload(cx);
                            })),
                        )
                    }),
            )
            .when(self.organization.tags.is_empty(), |el| {
                el.child(div().px_2().child(hint("None yet")))
            })
            .children(self.organization.tags.iter().enumerate().map(|(i, t)| {
                let id = t.id;
                let on = if matches!(self.shell.active(), ObjectRef::Search(_)) {
                    self.find_search
                        .spec
                        .chips
                        .iter()
                        .any(|c| matches!(c, crate::search::unified::Chip::Tag { id: t, .. } if *t == id))
                } else {
                    filter.tags.contains(&id)
                };
                list_icon_item(
                    ("tag", i),
                    crate::ui::icons::checkbox(on),
                    format!("#{}", t.name),
                    on,
                )
                // #109 papers dropped on a tag get it (the Tags menu's "Add #tag").
                .map(|el| {
                    let target = crate::dnd::PaperTarget::Tag(id);
                    let state = self.drop_state(dnd_ui::HoverTarget::Paper(target));
                    self.paper_drop_target(dnd_ui::drop_highlight(el, state), target, cx)
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    // #90 in a Search tab a tag is one of its filter chips.
                    if this.shell.route.is_none()
                        && matches!(this.shell.active(), ObjectRef::Search(_))
                    {
                        let name = this
                            .organization
                            .tags
                            .iter()
                            .find(|t| t.id == id)
                            .map(|t| t.name.clone())
                            .unwrap_or_default();
                        this.add_search_chip(
                            crate::search::unified::Chip::Tag { id, name },
                            cx,
                        );
                        return;
                    }
                    // Tags filter the list shown: from another tab, show the last list first.
                    this.show_library(cx);
                    if let Some(n) = this.library.query.filter.tags.iter().position(|t| *t == id) {
                        this.library.query.filter.tags.remove(n);
                    } else {
                        this.library.query.filter.tags.push(id);
                    }
                    this.reload(cx);
                }))
            }))
    }

    /// ②③ docked: global navigation, a divider and the collection tree, Settings at the
    /// bottom (ADR §3.1).
    pub(super) fn navigation_pane(&self, width: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("navigation")
            .track_focus(&self.shell.nav_focus)
            .key_context(crate::ui::shortcuts::contexts::TREE)
            .on_action(|_: &crate::ui::components::FocusNext, window, cx| window.focus_next(cx))
            .on_action(|_: &crate::ui::components::FocusPrevious, window, cx| window.focus_prev(cx))
            .focus_visible(|s| s.shadow(crate::ui::components::ring(tok().accent)))
            .role(Role::Navigation)
            .aria_label("Navigation")
            .h_full()
            .w(px(width))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(rgb(tok().sidebar))
            // #93 its right edge is the splitter's line.
            .child(div().p_2().child(self.global_nav_items(cx)))
            .child(div().mx_2().h(px(1.)).bg(rgb(tok().divider)))
            .child(
                div()
                    .id("navigation-tree")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .child(self.collection_tree(cx)),
            )
            .child(div().mx_2().h(px(1.)).bg(rgb(tok().divider)))
            .child(
                div().p_2().child(
                    list_icon_item(
                        "nav-settings",
                        Icon::Settings,
                        "Settings",
                        *self.shell.active() == ObjectRef::Settings,
                    )
                    .tip(Tip::command(wb::VIEW_ORGANIZE))
                    .on_click(
                        cx.listener(|this, _, _, cx| this.show_settings(Screen::Settings, cx)),
                    ),
                ),
            )
    }

    /// ② collapsed (narrow window or ⌘B): the global navigation as icons; the collection
    /// tree opens as a drawer from the Collections icon.
    pub(super) fn navigation_rail(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let active = self.shell.active().clone();
        let item = |id: &'static str, which: Icon, name: &'static str, command, selected: bool| {
            Button::icon_only(id, which, name)
                .ghost()
                .selected(selected)
                .tip(Tip::command(command))
                .build()
        };
        div()
            .id("navigation-rail")
            .track_focus(&self.shell.nav_focus)
            .key_context(crate::ui::shortcuts::contexts::TREE)
            .on_action(|_: &crate::ui::components::FocusNext, window, cx| window.focus_next(cx))
            .on_action(|_: &crate::ui::components::FocusPrevious, window, cx| {
                window.focus_prev(cx)
            })
            .focus_visible(|s| s.shadow(crate::ui::components::ring(tok().accent)))
            .role(Role::Navigation)
            .aria_label("Navigation")
            .h_full()
            .w(px(layout::RAIL))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .py_2()
            .bg(rgb(tok().sidebar))
            .border_r_1()
            .border_color(rgb(tok().border))
            .child(
                item(
                    "rail-library",
                    Icon::Library,
                    "Library",
                    wb::VIEW_LIBRARY,
                    active == ObjectRef::List(Scope::Library),
                )
                .on_click(cx.listener(|this, _, _, cx| this.navigate(Scope::Library, cx))),
            )
            .child(
                item(
                    "rail-search",
                    Icon::Search,
                    "Search",
                    sh::VIEW_SEARCH,
                    matches!(active, ObjectRef::Search(_)),
                )
                .on_click(cx.listener(|this, _, w, cx| this.go_search(w, cx))),
            )
            .child(
                item("rail-recents", Icon::Clock, "Recents", sh::VIEW_RECENTS, false).on_click(
                    cx.listener(|this, event: &ClickEvent, w, cx| {
                        let at = point(event.position().x + px(24.), event.position().y);
                        this.open_menu(menu_ui::MenuKind::Recents, at, w, cx)
                    }),
                ),
            )
            .child(
                item(
                    "rail-favorites",
                    Icon::Star,
                    "Favorites",
                    sh::VIEW_FAVORITES,
                    false,
                )
                .on_click(cx.listener(|this, event: &ClickEvent, w, cx| {
                    let at = point(event.position().x + px(24.), event.position().y);
                    this.open_menu(menu_ui::MenuKind::Favorites, at, w, cx)
                })),
            )
            .child(div().w(px(24.)).h(px(1.)).bg(rgb(tok().divider)))
            .child(
                Button::icon_only("rail-collections", Icon::Folders, "Collections")
                    .ghost()
                    .selected(self.shell.tree_drawer)
                    .tip(Tip::text("Collections").describe("Open the collection tree"))
                    .build()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.shell.tree_drawer = !this.shell.tree_drawer;
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .child(
                Button::icon_only("rail-expand", Icon::PanelLeft, "Show navigation")
                    .ghost()
                    .tip(Tip::command(sh::TOGGLE_NAVIGATION))
                    .build()
                    .on_click(cx.listener(|this, _, _, cx| {
                        if !this.shell.panes.navigation_open {
                            this.toggle_navigation(cx);
                        } else {
                            this.status(
                                "The window is too narrow for the navigation; widen it or use the icons",
                                false,
                                cx,
                            );
                        }
                    })),
            )
            .child(
                item(
                    "rail-settings",
                    Icon::Settings,
                    "Settings",
                    wb::VIEW_ORGANIZE,
                    active == ObjectRef::Settings,
                )
                .on_click(cx.listener(|this, _, _, cx| this.show_settings(Screen::Settings, cx))),
            )
    }

    /// ④ The tab strip: object tabs (pinned first), close buttons, a menu per tab.
    /// #109 where a keyboard-opened tab menu appears: under tab `index` (an estimate from the
    /// tabs' minimum width; the menu stays inside the window).
    fn tab_menu_position(&self, index: usize, window: &Window) -> Point<Pixels> {
        let width: f32 = window.viewport_size().width.into();
        let x = (8. + index as f32 * 112.).min(width - 260.).max(8.);
        point(px(x), px(dims().toolbar_height + dims().tab_height))
    }
    pub(super) fn tab_strip(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let active = self.shell.workspace.active().id;
        div()
            .id("tab-strip-host")
            .track_focus(&self.shell.tabs_focus)
            // #109 Shift+F10 / Menu with the strip focused (F6): the active tab's menu (move,
            // split sides, pin, close) from the keyboard. The strip, not a tab, holds focus,
            // so the tab list's key context is set here.
            .key_context(crate::ui::shortcuts::contexts::TAB_LIST)
            .on_action(cx.listener(|this, _: &ShowActions, window, cx| {
                let active = this.shell.workspace.active().id;
                let index = this
                    .shell
                    .workspace
                    .tabs()
                    .iter()
                    .position(|t| t.id == active)
                    .unwrap_or(0);
                let at = this.tab_menu_position(index, window);
                this.open_menu(menu_ui::MenuKind::Tab(active), at, window, cx)
            }))
            .focus_visible(|s| s.shadow(crate::ui::components::ring(tok().accent)))
            .h(px(dims().tab_height))
            .flex_shrink_0()
            .flex()
            .items_end()
            .bg(rgb(tok().sidebar))
            .border_b_1()
            .border_color(rgb(tok().border))
            .child(
                tab_list("tab-strip", "Open tabs")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px_1()
                    .gap(px(2.))
                    .overflow_x_scroll()
                    .children(
                        self.shell
                            .workspace
                            .tabs()
                            .iter()
                            .enumerate()
                            .map(|(i, t)| {
                                let id = t.id;
                                let selected = id == active;
                                let title = self.object_title(&t.object);
                                let tip = Tip::text(title.clone());
                                // #109 where a dragged tab would go: a bar on this tab's
                                // left or right edge (accent), or a refusing tint.
                                let hover =
                                    self.dnd.hover.as_ref().and_then(|h| match h.target {
                                        dnd_ui::HoverTarget::Tab(
                                            crate::dnd::TabTarget::Before(x),
                                        ) if x == id => Some((false, h.allowed)),
                                        dnd_ui::HoverTarget::Tab(crate::dnd::TabTarget::After(
                                            x,
                                        )) if x == id => Some((true, h.allowed)),
                                        _ => None,
                                    });
                                let host = cx.entity().downgrade();
                                div()
                                    .id(("object-tab", i))
                                    .flex()
                                    .items_center()
                                    .flex_shrink_0()
                                    .max_w(px(220.))
                                    .min_w(px(if t.pinned { 40. } else { 110. }))
                                    .h(px(dims().tab_height - 4.))
                                    .rounded_t(px(RADIUS.md))
                                    .when(selected, |el| {
                                        el.bg(rgb(tok().surface))
                                            .border_1()
                                            .border_b_0()
                                            .border_color(rgb(tok().border))
                                    })
                                    .when_some(hover, |el, (after, allowed)| {
                                        if !allowed {
                                            return el.bg(rgb(tok().danger_soft));
                                        }
                                        let el = el.border_color(rgb(tok().accent));
                                        if after {
                                            el.border_r_2()
                                        } else {
                                            el.border_l_2()
                                        }
                                    })
                                    .on_drag_move(cx.listener(
                                        move |this, e: &DragMoveEvent<dnd_ui::TabDrag>, _, cx| {
                                            this.tab_hover(id, e, cx)
                                        },
                                    ))
                                    .on_drop(cx.listener(
                                        move |this, _: &dnd_ui::TabDrag, _, cx| {
                                            this.drop_tab(crate::dnd::TabTarget::Before(id), cx)
                                        },
                                    ))
                                    .child(
                                        tab(
                                            ("tab", i),
                                            if t.pinned { String::new() } else { title },
                                            selected,
                                        )
                                        .icon(if t.pinned {
                                            Icon::Pin
                                        } else {
                                            kind_icon(&t.object)
                                        })
                                        .build()
                                        .flex_1()
                                        .min_w_0()
                                        .text_ellipsis()
                                        .bg(rgb(if selected {
                                            tok().surface
                                        } else {
                                            tok().sidebar
                                        }))
                                        .tip(tip)
                                        // #109 drag along the strip, or onto a side of the
                                        // Split View shown.
                                        .on_drag(dnd_ui::TabDrag(id), move |drag, grab, _, cx| {
                                            let title = host
                                                .update(cx, |this, cx| {
                                                    this.tab_drag_started(drag.0, cx)
                                                })
                                                .unwrap_or_default();
                                            LibraryView::ghost(host.clone(), title, grab, cx)
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.shell_go(cx, |w| w.activate(id).ok());
                                        }))
                                        .on_mouse_down(
                                            MouseButton::Middle,
                                            cx.listener(move |this, _, _, cx| {
                                                this.close_tab(id, cx)
                                            }),
                                        )
                                        .on_mouse_down(
                                            MouseButton::Right,
                                            cx.listener(
                                                move |this, event: &MouseDownEvent, w, cx| {
                                                    this.open_menu(
                                                        menu_ui::MenuKind::Tab(id),
                                                        event.position,
                                                        w,
                                                        cx,
                                                    )
                                                },
                                            ),
                                        ),
                                    )
                                    .when(!t.pinned, |el| {
                                        el.child(
                                            Button::icon_only(
                                                ("close-tab", i),
                                                Icon::X,
                                                "Close tab",
                                            )
                                            .ghost()
                                            .tip(Tip::command(sh::CLOSE_TAB))
                                            .build()
                                            // Drawn on the tab, not as a box on the strip.
                                            .bg(rgb(if selected {
                                                tok().surface
                                            } else {
                                                tok().sidebar
                                            }))
                                            .border_color(rgb(if selected {
                                                tok().surface
                                            } else {
                                                tok().sidebar
                                            }))
                                            .mr_1()
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.close_tab(id, cx)
                                                }),
                                            ),
                                        )
                                    })
                            }),
                    ),
            )
    }

    /// ⑤ Where the active object is; every ancestor navigates to its level (ADR §2).
    fn location(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let object = self.shell.active().clone();
        let nav = |this: &mut Self, scope: Scope, cx: &mut Context<Self>| this.navigate(scope, cx);
        let library = Crumb::new("Library").icon(Icon::Library).on_click(
            cx.listener(move |this, _: &ClickEvent, _, cx| nav(this, Scope::Library, cx)),
        );
        let mut crumbs = vec![];
        let scope_crumbs =
            |crumbs: &mut Vec<Crumb>, scope: Scope, last_link: bool, cx: &mut Context<Self>| {
                match scope {
                    Scope::Library => {}
                    Scope::Trash => crumbs.push(if last_link {
                        Crumb::new("Trash").on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.navigate(Scope::Trash, cx)
                        }))
                    } else {
                        Crumb::new("Trash")
                    }),
                    Scope::Collection(current) => {
                        let mut path = Vec::new();
                        let mut at = Some(current);
                        while let Some(id) = at {
                            let Some(c) = self.organization.collections.iter().find(|c| c.id == id)
                            else {
                                break;
                            };
                            if path.len() > 128 {
                                break;
                            }
                            path.push((c.id, c.name.clone()));
                            at = c.parent;
                        }
                        for (id, name) in path.into_iter().rev() {
                            let crumb = Crumb::new(name);
                            crumbs.push(if id == current && !last_link {
                                crumb
                            } else {
                                crumb.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.navigate(Scope::Collection(id), cx)
                                }))
                            });
                        }
                    }
                    Scope::Smart(id) => {
                        let crumb = Crumb::new(self.smart_name(id)).icon(Icon::FolderSearch);
                        crumbs.push(if last_link {
                            crumb.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.navigate(Scope::Smart(id), cx)
                            }))
                        } else {
                            crumb
                        });
                    }
                }
            };
        match &object {
            ObjectRef::List(Scope::Library) => {
                crumbs.push(Crumb::new("Library").icon(Icon::Library))
            }
            ObjectRef::List(scope) => {
                crumbs.push(library);
                scope_crumbs(&mut crumbs, *scope, false, cx);
            }
            ObjectRef::Search(scope) => {
                crumbs.push(library);
                scope_crumbs(&mut crumbs, *scope, true, cx);
                crumbs.push(Crumb::new("Search").icon(Icon::Search));
            }
            ObjectRef::Paper(_) | ObjectRef::Pdf(_) | ObjectRef::Note { .. } => {
                crumbs.push(library);
                if let Some(p) = object.paper() {
                    let name = self.paper_name(p);
                    crumbs.push(if matches!(object, ObjectRef::Paper(_)) {
                        Crumb::new(name)
                    } else {
                        Crumb::new(name).on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                this.shell_open(ObjectRef::Paper(p), OpenMode::Reuse, cx)
                            },
                        ))
                    });
                }
                match object {
                    ObjectRef::Note { .. } => {
                        crumbs.push(Crumb::new("Note").icon(Icon::StickyNote))
                    }
                    ObjectRef::Pdf(pdf) => crumbs.push(
                        Crumb::new(
                            self.shell
                                .pdf
                                .names
                                .get(&pdf.attachment)
                                .cloned()
                                .unwrap_or_else(|| "PDF".into()),
                        )
                        .icon(Icon::FileText),
                    ),
                    _ => {}
                }
            }
            ObjectRef::Settings => {
                crumbs.push(Crumb::new("Settings").icon(Icon::Settings));
                crumbs.push(Crumb::new(if self.shell.settings_section == Screen::Api {
                    "API & integrations"
                } else {
                    "Organize & export"
                }));
            }
            other => crumbs.push(Crumb::new(self.object_title(other))),
        }
        if let Some(route) = self.shell.route {
            // The route is shown over the tab: its tab is the parent (click to return).
            if let Some(last) = crumbs.last_mut()
                && last.on_click.is_none()
            {
                last.on_click = Some(std::rc::Rc::new(cx.listener(
                    |this, _: &ClickEvent, _, cx| {
                        this.set_route(None);
                        cx.notify();
                    },
                )));
            }
            crumbs.push(Crumb::new(match route {
                Screen::Import => "Import review",
                Screen::Pdf => "Add PDFs",
                _ => "Report",
            }));
        }
        breadcrumb("location", crumbs)
            .flex_shrink(1.)
            .min_w(px(60.))
    }

    /// ⑥ The context toolbar: the breadcrumb, what is shown (screen, scope, selection) and
    /// the actions for it, from the Command Registry and the Action Context (#107).
    pub(super) fn context_toolbar(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let object = self.shell.active().clone();
        let browsing = self.shell.browsing();
        let selected = self.library.selected.len();
        let screen = match (&self.shell.route, &object) {
            (Some(Screen::Import), _) => "Import review",
            (Some(Screen::Pdf), _) => "Add PDFs",
            (Some(_), _) => "Report",
            (None, o) => match o.kind() {
                Kind::List => "List",
                Kind::Search => "Search",
                Kind::Paper => "Paper",
                Kind::Pdf => "PDF",
                Kind::Note => "Note",
                Kind::Split => "Split view",
                Kind::Settings => "Settings",
                Kind::Extension => "Extension",
            },
        };
        let summary = if browsing {
            format!(
                "{screen} · in {} · {}",
                self.scope_name(object.search_scope()),
                match selected {
                    0 => "nothing selected".to_string(),
                    n => format!("{n} selected"),
                }
            )
        } else {
            screen.to_string()
        };
        // #107 when the actions are for the PDF or a collection, say that instead (the
        // list's own summary would describe a selection the actions do not use).
        let summary = self.context_summary().unwrap_or(summary);
        let target = self.favorite_target();
        let starred = target
            .as_ref()
            .is_some_and(|t| self.shell.favorites.contains(t));
        // #93 icon-only actions whenever the main pane is narrow (a drawer Inspector, or
        // panes dragged wide), so the toolbar never clips.
        let narrow = matches!(self.current_layout(window).inspector, Inspector::Overlay(_))
            || crate::list_layout::compact_toolbar(
                self.current_layout(window).main,
                crate::commands::contextual_actions(self.action_context().group()).len(),
            );
        let inspector_on = match self.current_layout(window).inspector {
            Inspector::Docked(_) => true,
            Inspector::Overlay(_) => self.shell.inspector_drawer,
            Inspector::Hidden => false,
        };
        let filter = &self.library.query.filter;
        toolbar("context-toolbar", "Context toolbar", Edge::Top)
            .track_focus(&self.shell.toolbar_focus)
            // #107 a toolbar moves with ←/→ (and Tab) between its controls.
            .key_context(crate::ui::shortcuts::contexts::TAB_LIST)
            .on_action(|_: &crate::ui::components::FocusNext, window, cx| window.focus_next(cx))
            .on_action(|_: &crate::ui::components::FocusPrevious, window, cx| window.focus_prev(cx))
            .focus_visible(|s| s.shadow(crate::ui::components::ring(tok().accent)))
            .child(self.location(cx))
            .child(toolbar_separator())
            .child(
                div()
                    .id("context-summary")
                    .flex_1()
                    .min_w(px(40.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(dims().font_small))
                    .text_color(rgb(tok().muted))
                    .aria_label(summary.clone())
                    .child(summary),
            )
            .when(self.shell.route.is_some(), |el| {
                el.child(
                    Button::new("close-route", "Close")
                        .icon(Icon::X)
                        .tip(Tip::text("Return to the tab"))
                        .build()
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.set_route(None);
                            this.main_focus().focus(w, cx);
                            cx.notify();
                        })),
                )
            })
            // #107 the actions for the selection and focus, from the Command Registry.
            .when(self.shell.route.is_none(), |el| {
                el.child(self.context_actions(narrow, cx))
            })
            .when(target.is_some() && self.shell.route.is_none(), |el| {
                let name = target
                    .as_ref()
                    .map(|t| self.object_entry(t))
                    .unwrap_or_default();
                el.child(
                    Button::icon_only(
                        "toggle-favorite",
                        Icon::Star,
                        if starred {
                            "Remove from Favorites"
                        } else {
                            "Add to Favorites"
                        },
                    )
                    .toggle(starred)
                    .tip(
                        Tip::text(if starred {
                            "Remove from Favorites"
                        } else {
                            "Add to Favorites"
                        })
                        .describe(name),
                    )
                    .build()
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_favorite(None, cx))),
                )
            })
            .when(browsing, |el| {
                // #90 a Search tab says "PDF" with its filter chips instead.
                el.when(!matches!(self.shell.active(), ObjectRef::Search(_)), |el| {
                    el.child(
                        combobox(
                            "has-pdf",
                            "PDF",
                            library_ui::has_pdf_label(filter.has_pdf),
                            self.menu
                                .as_ref()
                                .is_some_and(|m| m.kind == menu_ui::MenuKind::HasPdf),
                            true,
                        )
                        .build()
                        .flex_none()
                        .on_click(cx.listener(
                            |this, event: &ClickEvent, window, cx| {
                                let position =
                                    point(event.position().x - px(8.), event.position().y + px(8.));
                                this.open_menu(menu_ui::MenuKind::HasPdf, position, window, cx);
                            },
                        )),
                    )
                })
                .child(
                    Button::new("view-menu", if narrow { "" } else { "View" })
                        .icon(Icon::Settings)
                        .trailing(Icon::ChevronDown)
                        .aria_label("View options")
                        .selected(
                            self.menu
                                .as_ref()
                                .is_some_and(|m| m.kind == menu_ui::MenuKind::Settings),
                        )
                        .tip(Tip::text("View options").describe(
                            "List view, table columns, panes, Vim keys, reading layout and the Command Palette",
                        ))
                        .build()
                        .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                            let position =
                                point(event.position().x - px(160.), event.position().y + px(14.));
                            this.open_menu(menu_ui::MenuKind::Settings, position, window, cx);
                        })),
                )
                .child(
                    Button::icon_only("toggle-inspector", Icon::PanelRight, "Inspector")
                        .ghost()
                        .toggle(inspector_on)
                        .tip(Tip::command(sh::TOGGLE_INSPECTOR))
                        .build()
                        .on_click(cx.listener(|this, _, w, cx| this.toggle_inspector(w, cx))),
                )
            })
    }

    /// ⑦ The content of the active tab (or the route over it).
    pub(super) fn tab_content(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(route) = self.shell.route {
            return match route {
                Screen::Import => self.import_screen(cx).into_any_element(),
                Screen::Pdf => self.pdf_screen(cx).into_any_element(),
                _ => div()
                    .id("operation-report")
                    .flex_1()
                    .overflow_y_scroll()
                    .p_4()
                    .children(self.diagnostics.iter().cloned().map(line))
                    .into_any_element(),
            };
        }
        let object = self.shell.active().clone();
        match object {
            ObjectRef::List(_) | ObjectRef::Search(_) => {
                self.library_screen(window, cx).into_any_element()
            }
            ObjectRef::Paper(id) => {
                if self.editor.as_ref().map(|p| p.id) == Some(id) {
                    self.details_screen(true, window, cx).into_any_element()
                } else if self.dirty {
                    div()
                        .flex_1()
                        .child(
                            empty_state(
                                "paper-blocked",
                                Icon::Pencil,
                                "Another paper's edits could not be kept as a draft.",
                            )
                            .hint("Save or discard them (status bar) to show this paper here.")
                            .build(),
                        )
                        .into_any_element()
                } else {
                    div()
                        .flex_1()
                        .child(loading_state("paper-loading", "Loading paper…"))
                        .into_any_element()
                }
            }
            ObjectRef::Note { paper, annotation } => {
                self.note_tab(paper, annotation, cx).into_any_element()
            }
            // Both sections draw their own switcher at the top.
            ObjectRef::Settings => {
                if self.shell.settings_section == Screen::Api {
                    self.api_screen(cx).into_any_element()
                } else {
                    self.settings_screen(cx).into_any_element()
                }
            }
            // #94 the PDF workspace (viewer, outline; the sidebar is drawn in ⑧).
            ObjectRef::Pdf(pdf) => self.pdf_tab(pdf, window, cx),
            // #95 two PDF panes side by side.
            ObjectRef::Split { left, right } => self.split_tab(left, right, window, cx),
            other => div()
                .flex_1()
                .child(
                    empty_state(
                        "unavailable-tab",
                        Icon::TriangleAlert,
                        format!(
                            "{} is not available in this build.",
                            self.object_title(&other)
                        ),
                    )
                    .build(),
                )
                .into_any_element(),
        }
    }

    /// A Note tab: the note or highlight read in its paper's context (ADR §14.6).
    fn note_tab(
        &self,
        paper: PaperId,
        annotation: AnnotationId,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let note = self
            .shell
            .notes
            .get(&paper)
            .and_then(|list| list.iter().find(|a| a.id == annotation))
            .cloned();
        let body = match &note {
            None if self.shell.notes.contains_key(&paper) => empty_state(
                "note-missing",
                Icon::StickyNote,
                "This note no longer exists.",
            )
            .build()
            .into_any_element(),
            None => loading_state("note-loading", "Loading note…").into_any_element(),
            Some(a) => {
                let page = annotations_ui::page_of(a).map_or_else(
                    || "Unresolved position".into(),
                    |p| format!("Page {}", p + 1),
                );
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(icon(Icon::StickyNote, tok().muted))
                            .child(crate::ui::components::title(format!(
                                "{} · {}",
                                if a.kind == cm_protocol::annotations::AnnotationKind::Note {
                                    "Note"
                                } else {
                                    "Highlight"
                                },
                                self.paper_name(paper)
                            )))
                            .child(hint(page)),
                    )
                    .when(!a.quote.is_empty(), |el| {
                        el.child(
                            div()
                                .p_3()
                                .rounded(px(RADIUS.md))
                                .border_l_2()
                                .border_color(rgb(crate::annotations::rgb(a.color.as_deref())))
                                .bg(rgb(tok().surface_alt))
                                .child(format!("“{}”", a.quote)),
                        )
                    })
                    .when_some(a.comment.clone(), |el, c| {
                        el.child(
                            div()
                                .p_3()
                                .rounded(px(RADIUS.md))
                                .border_1()
                                .border_color(rgb(tok().note_border))
                                .bg(rgb(tok().note_bg))
                                .child(c),
                        )
                    })
                    .child(hint(format!("Last changed {}", a.updated_at)))
                    .into_any_element()
            }
        };
        div()
            .id("note-tab")
            .flex_1()
            .overflow_y_scroll()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(body)
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("note-open-paper", "Show in paper")
                            .icon(Icon::FileText)
                            .tip(Tip::text("Open the paper's page with this note selected"))
                            .build()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.shell_open(ObjectRef::Paper(paper), OpenMode::Reuse, cx);
                                // #108 the Notes section of the paper's Inspector.
                                this.inspector_show(crate::inspector::Section::Notes, window, cx);
                                this.ann_request_selection(annotation);
                            })),
                    )
                    // #94 straight to the note's page in its PDF tab (a page-history step).
                    .when_some(
                        note.as_ref()
                            .map(|a| (a.attachment_id, annotations_ui::page_of(a))),
                        |el, (attachment, page)| {
                            el.child(
                                Button::new("note-open-pdf", "Show in PDF")
                                    .icon(Icon::FileText)
                                    .tip(Tip::text("Open the PDF at this note's page"))
                                    .build()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_pdf(
                                            crate::shell::PdfRef { paper, attachment },
                                            page,
                                            OpenMode::Reuse,
                                            cx,
                                        );
                                        this.ann_request_selection(annotation);
                                    })),
                            )
                        },
                    )
                    .child(button("note-reload", "Reload", true).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.shell.notes.remove(&paper);
                            this.shell_call(ShellOp::Annotations(paper));
                            cx.notify();
                        },
                    ))),
            )
    }

    /// The Inspector as a drawer over the main pane (narrow window).
    pub(super) fn inspector_drawer(
        &mut self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let details = self.details_screen(false, window, cx);
        div()
            .id("inspector-drawer-scrim")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .bg(rgba(tok().scrim_rgba))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, w, cx| {
                    this.shell.inspector_drawer = false;
                    this.main_focus().focus(w, cx);
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("inspector-drawer")
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .absolute()
                    .top_0()
                    .right_0()
                    .h_full()
                    .w(px(width))
                    .flex()
                    .shadow(shadow_of(crate::ui::theme::Elevation::Floating))
                    .child(details.w(px(width))),
            )
    }

    /// The collection tree as a drawer beside the rail.
    pub(super) fn tree_drawer(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("tree-drawer-scrim")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .bg(rgba(tok().scrim_rgba))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.shell.tree_drawer = false;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("tree-drawer")
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .absolute()
                    .top_0()
                    .left_0()
                    .h_full()
                    .w(px(layout::NAVIGATION_DEFAULT))
                    .overflow_y_scroll()
                    .p_2()
                    .bg(rgb(tok().sidebar))
                    .border_r_1()
                    .border_color(rgb(tok().border))
                    .shadow(shadow_of(crate::ui::theme::Elevation::Floating))
                    .child(self.collection_tree(cx)),
            )
    }

    /// The whole shell below the header and above the status bar.
    pub(super) fn shell_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let layout = self.current_layout(window);
        let reading = self.settings.reading && self.shell.browsing();
        // #94 Focus mode: the PDF only (navigation, outline and sidebar hidden, not closed).
        let focus = self.focus_mode();
        let navigation = if reading || focus {
            None
        } else {
            Some(match layout.navigation {
                // #93 a docked navigation is resized (and collapsed) at its splitter.
                Navigation::Docked(w) => div()
                    .h_full()
                    .flex()
                    .child(self.navigation_pane(w, cx))
                    .child(self.pane_splitter(crate::list_layout::Pane::Navigation, cx))
                    .into_any_element(),
                Navigation::Rail => self.navigation_rail(cx).into_any_element(),
            })
        };
        let inspector = if self.shell.browsing() && !reading {
            match layout.inspector {
                // #93 the splitter on its inner edge resizes (and hides) it.
                Inspector::Docked(_) => Some(
                    div()
                        .h_full()
                        .flex()
                        .child(self.pane_splitter(crate::list_layout::Pane::Inspector, cx))
                        .child(
                            div()
                                .id("inspector")
                                .track_focus(&self.shell.inspector_focus)
                                .role(Role::Complementary)
                                .aria_label("Inspector")
                                .h_full()
                                .flex()
                                .relative()
                                .child(self.details_screen(false, window, cx))
                                // F6 focus: a 2 px accent frame over the pane (no layout shift).
                                .when(self.shell.inspector_focus.is_focused(window), |el| {
                                    el.child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .left_0()
                                            .size_full()
                                            .border_2()
                                            .border_color(rgb(tok().accent)),
                                    )
                                }),
                        )
                        .into_any_element(),
                ),
                _ => None,
            }
        } else {
            None
        };
        // #94 a PDF tab's annotation sidebar takes the Inspector's place and its open state.
        let pdf = self.active_pdf().map(|(_, pdf)| pdf);
        let inspector = match (pdf, layout.inspector) {
            (Some(pdf), Inspector::Docked(w)) if !focus => Some(
                div()
                    .h_full()
                    .flex()
                    .child(self.pane_splitter(crate::list_layout::Pane::Inspector, cx))
                    .child(self.pdf_sidebar(pdf, w, cx))
                    .into_any_element(),
            ),
            _ => inspector,
        };
        let pdf_drawer = match (pdf, layout.inspector) {
            (Some(pdf), Inspector::Overlay(w)) if self.shell.inspector_drawer && !focus => Some(
                div()
                    .id("pdf-sidebar-scrim")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .occlude()
                    .bg(rgba(tok().scrim_rgba))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, w, cx| {
                            this.shell.inspector_drawer = false;
                            this.main_focus().focus(w, cx);
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .absolute()
                            .top_0()
                            .right_0()
                            .h_full()
                            .flex()
                            .shadow(shadow_of(crate::ui::theme::Elevation::Floating))
                            .child(self.pdf_sidebar(pdf, w, cx)),
                    )
                    .into_any_element(),
            ),
            _ => None,
        };
        let drawer = match layout.inspector {
            Inspector::Overlay(w) if self.shell.inspector_drawer && self.shell.browsing() => Some(
                div()
                    .track_focus(&self.shell.inspector_focus)
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .child(self.inspector_drawer(w, window, cx))
                    .into_any_element(),
            ),
            _ => pdf_drawer,
        };
        let tree_drawer =
            (self.shell.tree_drawer && !focus && matches!(layout.navigation, Navigation::Rail))
                .then(|| self.tree_drawer(cx));
        let content = self.tab_content(window, cx);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            // #93 splitter drags (navigation / Inspector width, collapse).
            .on_drag_move(cx.listener(Self::pane_dragged))
            .children(navigation)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(self.tab_strip(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .relative()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .min_h_0()
                                    .flex()
                                    .flex_col()
                                    .child(self.context_toolbar(window, cx))
                                    .child(
                                        div()
                                            .id("main-pane")
                                            .role(Role::Main)
                                            .flex_1()
                                            .min_h_0()
                                            .flex()
                                            .flex_col()
                                            .child(content),
                                    ),
                            )
                            .children(inspector)
                            .children(drawer)
                            .children(tree_drawer),
                    ),
            )
    }
}
