//! #106 (M6-16) The saved window session, `ui-session.json` beside `ui-settings.json`: the
//! tabs and back/forward history ([`SessionSnapshot`]), Recents, Favorites, the collapsed
//! collections of the tree, the selection of each open list and the pane state.
//!
//! #93 adds each open list's scroll position (an index), #108 the Inspector's collapsed
//! sections (their names), #94 each open list's sort and each open Search tab's query, cursor,
//! open groups and scroll ([`SavedListView`]); a PDF tab's page and zoom go with the tab
//! itself (`SavedTab::view`).
//!
//! Private UI state, never library data: IDs only (no titles or paths), written by the
//! worker under the settings' private-file rules, left out of library backups. The one
//! exception is #90's search history (queries the user ran and their chip names), which the
//! ADR puts here as local-only and clearable; it is omitted from the file while empty.
//! Restoring reads the file and asks the host which objects still exist; it never fetches
//! from the network, never writes and never renders (ADR §6.5, §10). Anything it cannot
//! use falls back to the Library and is reported once.
use super::{
    ObjectRef, RestoreNotice, SNAPSHOT_VERSION, Scope, SessionSnapshot, Workspace, layout,
};
use crate::search::unified::SearchHistory;
use cm_protocol::{
    citation::CitationFormat,
    domain::{CollectionId, PaperId},
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Version of [`UiSession`]; another version restores the default window.
pub const SESSION_VERSION: u8 = 1;
/// Same bound as the worker's (`cm_protocol::settings::MAX_SESSION_BYTES`).
pub const MAX_SESSION_BYTES: usize = cm_protocol::settings::MAX_SESSION_BYTES;
/// Recently opened objects kept, newest first.
pub const MAX_RECENTS: usize = 20;
/// Favorites kept (an explicit add beyond this is refused, never a silent drop).
pub const MAX_FAVORITES: usize = 100;
/// Selected papers remembered per open list.
pub const MAX_SAVED_SELECTION: usize = 100;
/// Collapsed collections remembered.
pub const MAX_COLLAPSED: usize = 4096;

/// Objects the user actually opened (ADR §3.1): papers, PDFs, notes, splits, collections and
/// extension objects. The Library, the Trash, search results and Settings are places, not
/// things, and are left out. Newest first, no duplicates.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Recents(Vec<ObjectRef>);

impl Recents {
    /// Whether opening `object` is recorded.
    pub fn records(object: &ObjectRef) -> bool {
        match object {
            ObjectRef::List(scope) => matches!(scope, Scope::Collection(_) | Scope::Smart(_)),
            ObjectRef::Search(_) | ObjectRef::Settings => false,
            _ => true,
        }
    }
    pub fn entries(&self) -> &[ObjectRef] {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Note that `object` was opened; returns whether the list changed.
    pub fn record(&mut self, object: &ObjectRef) -> bool {
        if !Self::records(object) || self.0.first() == Some(object) {
            return false;
        }
        self.0.retain(|o| o != object);
        self.0.insert(0, object.clone());
        self.0.truncate(MAX_RECENTS);
        true
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
    pub fn retain(&mut self, keep: impl Fn(&ObjectRef) -> bool) {
        self.0.retain(|o| keep(o));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FavoriteError {
    /// Only papers and collections can be favorites.
    NotAllowed,
    /// [`MAX_FAVORITES`] already; remove one first.
    Full,
}

/// Papers and collections the user starred explicitly, in the order they were added. Never
/// added or removed behind the user's back (a deleted object is pruned on restore).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Favorites(Vec<ObjectRef>);

impl Favorites {
    pub fn allowed(object: &ObjectRef) -> bool {
        matches!(
            object,
            ObjectRef::Paper(_)
                | ObjectRef::List(Scope::Collection(_))
                // #96 a smart collection is starred by ID, like a collection.
                | ObjectRef::List(Scope::Smart(_))
        )
    }
    pub fn entries(&self) -> &[ObjectRef] {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn contains(&self, object: &ObjectRef) -> bool {
        self.0.contains(object)
    }
    /// Add `object`; `Ok(false)` if it already is a favorite.
    pub fn add(&mut self, object: &ObjectRef) -> Result<bool, FavoriteError> {
        if !Self::allowed(object) {
            return Err(FavoriteError::NotAllowed);
        }
        if self.contains(object) {
            return Ok(false);
        }
        if self.0.len() >= MAX_FAVORITES {
            return Err(FavoriteError::Full);
        }
        self.0.push(object.clone());
        Ok(true)
    }
    /// Remove `object`; returns whether it was a favorite.
    pub fn remove(&mut self, object: &ObjectRef) -> bool {
        let before = self.0.len();
        self.0.retain(|o| o != object);
        self.0.len() != before
    }
    /// Add when absent, remove when present: `Ok(true)` when it is a favorite afterwards.
    pub fn toggle(&mut self, object: &ObjectRef) -> Result<bool, FavoriteError> {
        if self.remove(object) {
            Ok(false)
        } else {
            self.add(object).map(|_| true)
        }
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
    pub fn retain(&mut self, keep: impl Fn(&ObjectRef) -> bool) {
        self.0.retain(|o| keep(o));
    }
}

/// The selection of one open list or search tab (paper IDs, most recently selected last).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedSelection {
    pub object: ObjectRef,
    pub papers: Vec<PaperId>,
}

/// #93 how far one open list or search tab was scrolled: the index of its first visible
/// paper (an index, not an ID, so nothing about the paper is stored). Lists at the top are
/// not written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedScroll {
    pub object: ObjectRef,
    pub row: usize,
}

/// #94 (M6-11) the view of one open List or Search tab that is not its selection or scroll
/// (those are [`SavedSelection`] / [`SavedScroll`]): the sort the tab shows, and for a Search
/// tab its query, chips, cursor, open groups and scroll offset. Like the search history,
/// a Search tab's query is text the user typed: local only, written only while the tab is
/// open, and gone when the tab is closed (ADR §22).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedListView {
    pub object: ObjectRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<cm_protocol::library_query::LibrarySort>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<crate::search::unified::SearchViewState>,
    /// The query was run with ↩ (short terms are searched again when the tab is shown).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub confirmed: bool,
}

/// Whether the user opened or closed the panes (their widths stay in `ui-settings.json`).
/// Automatic collapse in a narrow window never changes these (ADR §9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedPanes {
    pub navigation_open: bool,
    pub inspector_open: bool,
}

impl Default for SavedPanes {
    fn default() -> Self {
        Self {
            navigation_open: true,
            inspector_open: true,
        }
    }
}

impl SavedPanes {
    /// The layout preferences with the saved widths (`Settings::navigation_width` and
    /// `details_width`).
    pub fn prefs(self, navigation_width: f32, inspector_width: f32) -> layout::PanePrefs {
        layout::PanePrefs {
            navigation_open: self.navigation_open,
            navigation_width,
            inspector_open: self.inspector_open,
            inspector_width,
        }
    }
}

/// The whole saved window session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiSession {
    pub version: u8,
    pub workspace: SessionSnapshot,
    #[serde(default)]
    pub recents: Recents,
    #[serde(default)]
    pub favorites: Favorites,
    /// Collections whose children the tree hides (the tree starts expanded).
    #[serde(default)]
    pub collapsed: Vec<CollectionId>,
    #[serde(default)]
    pub selections: Vec<SavedSelection>,
    #[serde(default)]
    pub panes: SavedPanes,
    /// #90 searches run on this computer, newest first (cleared by "Clear Search History").
    #[serde(default, skip_serializing_if = "SearchHistory::is_empty")]
    pub search_history: SearchHistory,
    /// #93 the scroll position of open lists that are not at the top (omitted while none).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scroll: Vec<SavedScroll>,
    /// #108 the Inspector's collapsed sections (omitted while they are the default).
    #[serde(
        default,
        skip_serializing_if = "crate::inspector::Sections::is_default"
    )]
    pub inspector: crate::inspector::Sections,
    /// #94 sort and search state of open lists and searches (omitted while none).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<SavedListView>,
    /// #97 the format "Copy Citation" (⌘⇧C, `y`) uses: the one chosen last (omitted while it
    /// is the default, ACS).
    #[serde(default, skip_serializing_if = "CitationFormat::is_default")]
    pub citation: CitationFormat,
}

impl Default for UiSession {
    fn default() -> Self {
        Self {
            version: SESSION_VERSION,
            workspace: Workspace::default().snapshot(),
            recents: Recents::default(),
            favorites: Favorites::default(),
            collapsed: vec![],
            selections: vec![],
            panes: SavedPanes::default(),
            search_history: SearchHistory::default(),
            scroll: vec![],
            inspector: Default::default(),
            views: vec![],
            citation: CitationFormat::default(),
        }
    }
}

/// #94 (PR #121 review) where a session snapshot reads an open list or search tab's state
/// (its selection, scroll, sort and search): the window's live list only for the active tab
/// while it is shown (`browsing`: no route such as Import review, Add PDFs or a report covers
/// it); every other open list, and the active one under a route, from the view the host kept
/// for it. A list that is only hidden for a moment is never written as empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListStateSource {
    Live,
    Kept,
}

pub fn list_state_source(is_active: bool, browsing: bool) -> ListStateSource {
    if is_active && browsing {
        ListStateSource::Live
    } else {
        ListStateSource::Kept
    }
}

/// #94 (PR #121 review) what the session file would contain now, as a hash of its text, to
/// find every change that is not saved yet. Each persisted value (tabs and their PDF views,
/// history, Recents, Favorites, tree, selections, scroll, panes, search history, Inspector
/// sections, list sorts and search state) is in [`UiSession::to_text`], so comparing the text
/// the host would write with the last one written or scheduled catches a change to any of them
/// without every handler having to report it. Scrolling or typing changes it many times; the
/// host's debounce turns that into one write.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionFingerprint {
    last: Option<u64>,
}

impl SessionFingerprint {
    fn hash(text: &str) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut h);
        h.finish()
    }
    /// The text that is (or is about to be) on disk: a restored file, or one being written.
    pub fn record(&mut self, text: &str) {
        self.last = Some(Self::hash(text));
    }
    /// Whether `text` differs from the last recorded or changed text; it is recorded when it
    /// does (the caller schedules one save for it). Nothing recorded yet counts as unchanged:
    /// the window is still starting or restoring.
    pub fn changed(&mut self, text: &str) -> bool {
        let hash = Self::hash(text);
        match self.last {
            Some(last) if last == hash => false,
            Some(_) => {
                self.last = Some(hash);
                true
            }
            None => false,
        }
    }
}

/// Why a saved session could not be read at all (the window starts at the Library).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    TooLarge,
    /// Not JSON of this shape (corrupt, hand-edited or written by an incompatible build).
    Invalid,
    UnsupportedVersion(u8),
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionError::TooLarge => f.write_str("the saved window session is too large"),
            SessionError::Invalid => f.write_str("the saved window session is unreadable"),
            SessionError::UnsupportedVersion(v) => {
                write!(f, "the saved window session has unsupported version {v}")
            }
        }
    }
}

impl UiSession {
    /// Parse a saved session. Oversized lists are cut to their bounds rather than rejected
    /// (the content is still only IDs); anything else that does not match is an error.
    pub fn parse(text: &str) -> Result<UiSession, SessionError> {
        if text.len() > MAX_SESSION_BYTES {
            return Err(SessionError::TooLarge);
        }
        // Read the version first so a future format reports itself as such.
        #[derive(Deserialize)]
        struct Version {
            version: u8,
        }
        let version = serde_json::from_str::<Version>(text)
            .map_err(|_| SessionError::Invalid)?
            .version;
        if version != SESSION_VERSION {
            return Err(SessionError::UnsupportedVersion(version));
        }
        let mut session: UiSession =
            serde_json::from_str(text).map_err(|_| SessionError::Invalid)?;
        session.recents.0.truncate(MAX_RECENTS);
        session.favorites.0.retain(Favorites::allowed);
        session.favorites.0.truncate(MAX_FAVORITES);
        session.collapsed.truncate(MAX_COLLAPSED);
        session.selections.truncate(super::MAX_TABS);
        for s in &mut session.selections {
            s.papers.truncate(MAX_SAVED_SELECTION);
        }
        session.search_history = std::mem::take(&mut session.search_history).sanitized();
        session.scroll.truncate(super::MAX_TABS);
        for s in &mut session.scroll {
            s.row = s.row.min(crate::list_layout::MAX_RESTORE_ROWS);
        }
        // #94 a query that is out of bounds (hand-edited) is dropped, not the whole file.
        session.views.truncate(super::MAX_TABS);
        for v in &mut session.views {
            v.search = v.search.take().and_then(|s| s.sanitized());
            if !matches!(v.object, ObjectRef::Search(_)) {
                v.search = None;
                v.confirmed = false;
            }
        }
        Ok(session)
    }
    /// The text the worker stores.
    pub fn to_text(&self) -> String {
        serde_json::to_string(self).expect("a session of IDs always serializes")
    }
    /// Papers the host must look up (a library read through the daemon) before restoring,
    /// and which of them need their PDF attachments or annotations listed too.
    pub fn referenced(&self) -> Referenced {
        let mut out = Referenced::default();
        let objects = self
            .workspace
            .tabs
            .iter()
            .map(|t| &t.object)
            .chain(&self.workspace.history)
            .chain(self.recents.entries())
            .chain(self.favorites.entries());
        for object in objects {
            out.add(object);
        }
        out
    }
}

/// What a restore has to check, by paper.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Referenced {
    /// In first-mention order, without duplicates.
    pub papers: Vec<PaperId>,
    /// Papers whose PDF attachments decide whether a PDF or split object still exists.
    pub attachments: Vec<PaperId>,
    /// Papers whose annotations decide whether a note still exists.
    pub annotations: Vec<PaperId>,
}

fn push_new(list: &mut Vec<PaperId>, id: PaperId) {
    if !list.contains(&id) {
        list.push(id);
    }
}

impl Referenced {
    fn add(&mut self, object: &ObjectRef) {
        match object {
            ObjectRef::Paper(p) => push_new(&mut self.papers, *p),
            ObjectRef::Pdf(pdf) => {
                push_new(&mut self.papers, pdf.paper);
                push_new(&mut self.attachments, pdf.paper);
            }
            ObjectRef::Split { left, right } => {
                for side in [left, right] {
                    push_new(&mut self.papers, side.paper);
                    push_new(&mut self.attachments, side.paper);
                }
            }
            ObjectRef::Note { paper, .. } => {
                push_new(&mut self.papers, *paper);
                push_new(&mut self.annotations, *paper);
            }
            ObjectRef::List(_)
            | ObjectRef::Search(_)
            | ObjectRef::Settings
            | ObjectRef::Extension(_) => {}
        }
    }
}

/// Why the restored window differs from the saved one; the shell reports these once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionNotice {
    /// The file could not be used at all; the window starts at the Library.
    Unreadable(SessionError),
    Tab(RestoreNotice),
    /// Recents, Favorites or remembered selections that pointed at deleted objects.
    Pruned {
        recents: usize,
        favorites: usize,
    },
}

/// A restored window: the workspace plus the private settings that go with it.
#[derive(Debug, Clone, PartialEq)]
pub struct RestoredSession {
    pub workspace: Workspace,
    pub recents: Recents,
    pub favorites: Favorites,
    pub collapsed: HashSet<CollectionId>,
    pub selections: Vec<SavedSelection>,
    pub panes: SavedPanes,
    /// #90 kept as saved (it refers to no object that could have gone).
    pub search_history: SearchHistory,
    /// #93 scroll positions of the lists that are open again.
    pub scroll: Vec<SavedScroll>,
    /// #108 the Inspector's collapsed sections (kept as saved).
    pub inspector: crate::inspector::Sections,
    /// #94 sort and search state of the lists and searches that are open again.
    pub views: Vec<SavedListView>,
    /// #97 the citation format chosen last (kept as saved).
    pub citation: CitationFormat,
    pub notices: Vec<SessionNotice>,
}

impl RestoredSession {
    /// The window with nothing restored (no file yet, or one that cannot be used).
    pub fn fresh(error: Option<SessionError>) -> Self {
        Self {
            workspace: Workspace::default(),
            recents: Recents::default(),
            favorites: Favorites::default(),
            collapsed: HashSet::new(),
            selections: vec![],
            panes: SavedPanes::default(),
            search_history: SearchHistory::default(),
            scroll: vec![],
            inspector: Default::default(),
            views: vec![],
            citation: CitationFormat::default(),
            notices: error.map(SessionNotice::Unreadable).into_iter().collect(),
        }
    }
}

/// Restore `session` (ADR §6.5). `exists` answers for single objects from what the host
/// already read; `extensions` lists the extension kinds this build registers. Objects that
/// no longer exist leave the tabs (replaced within the same paper, else closed), the
/// history, Recents, Favorites, the tree and the remembered selections.
pub fn restore(
    session: &UiSession,
    exists: impl Fn(&ObjectRef) -> bool,
    extensions: &[&str],
) -> RestoredSession {
    let restored = Workspace::restore(&session.workspace, &exists, extensions);
    let mut notices: Vec<SessionNotice> = restored
        .notices
        .into_iter()
        .map(SessionNotice::Tab)
        .collect();
    let usable = |o: &ObjectRef| match o {
        ObjectRef::Extension(e) => extensions.contains(&e.kind.as_str()) && exists(o),
        ObjectRef::Split { left, right } => {
            exists(&ObjectRef::Pdf(*left)) && exists(&ObjectRef::Pdf(*right))
        }
        _ => exists(o),
    };
    let mut recents = session.recents.clone();
    let mut favorites = session.favorites.clone();
    let (r, f) = (recents.0.len(), favorites.0.len());
    recents.retain(usable);
    favorites.retain(usable);
    let pruned = (r - recents.0.len(), f - favorites.0.len());
    if pruned != (0, 0) {
        notices.push(SessionNotice::Pruned {
            recents: pruned.0,
            favorites: pruned.1,
        });
    }
    let collapsed = session
        .collapsed
        .iter()
        .copied()
        .filter(|c| exists(&ObjectRef::List(Scope::Collection(*c))))
        .collect();
    // Selections belong to lists that are open again; papers that are gone simply stay
    // unselected (the list shows what exists).
    let open: Vec<&ObjectRef> = restored
        .workspace
        .tabs()
        .iter()
        .map(|t| &t.object)
        .collect();
    let mut selections: Vec<SavedSelection> = vec![];
    for s in &session.selections {
        if s.object.navigable()
            && open.contains(&&s.object)
            && !selections.iter().any(|k| k.object == s.object)
        {
            selections.push(s.clone());
        }
    }
    let mut scroll: Vec<SavedScroll> = vec![];
    for s in &session.scroll {
        if s.object.navigable()
            && open.contains(&&s.object)
            && !scroll.iter().any(|k| k.object == s.object)
        {
            scroll.push(s.clone());
        }
    }
    let mut views: Vec<SavedListView> = vec![];
    for v in &session.views {
        if v.object.navigable()
            && open.contains(&&v.object)
            && !views.iter().any(|k| k.object == v.object)
        {
            views.push(v.clone());
        }
    }
    RestoredSession {
        workspace: restored.workspace,
        recents,
        favorites,
        collapsed,
        selections,
        panes: session.panes,
        search_history: session.search_history.clone(),
        scroll,
        inspector: session.inspector.clone(),
        citation: session.citation,
        views,
        notices,
    }
}

/// Read and restore a saved session text in one step (`None`: nothing saved yet).
pub fn restore_text(
    text: Option<&str>,
    exists: impl Fn(&ObjectRef) -> bool,
    extensions: &[&str],
) -> RestoredSession {
    match text.map(UiSession::parse) {
        None => RestoredSession::fresh(None),
        Some(Err(e)) => RestoredSession::fresh(Some(e)),
        Some(Ok(session)) if session.workspace.version != SNAPSHOT_VERSION => {
            // Keep the private lists the user built; only the tabs reset.
            let mut fresh = restore(
                &UiSession {
                    workspace: Workspace::default().snapshot(),
                    ..session.clone()
                },
                exists,
                extensions,
            );
            fresh.notices.insert(
                0,
                SessionNotice::Tab(RestoreNotice::UnsupportedVersion(session.workspace.version)),
            );
            fresh
        }
        Some(Ok(session)) => restore(&session, exists, extensions),
    }
}
