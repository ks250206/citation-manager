//! #105 (M6-15) Application Shell contract: object identifiers, tab keys with the duplicate,
//! history and restore rules, and the narrow-window layout (`layout`). Framework-free and
//! side-effect free: nothing here opens files, talks to the daemon or draws. M6-16 (#106)
//! renders it; M6-11 (#94) adds the per-tab view state (page, zoom, scroll, selection).
//! Design: `docs/ADR/application-shell.md`.
//!
//! A tab is identified by *what* it shows ([`ObjectRef`]), never by how it looks: page, zoom,
//! scroll, sort, search text and selection are view state kept beside the tab, not part of
//! its identity. Opening an object that already has a tab focuses that tab, unless the user
//! explicitly asks for a duplicate of a kind that allows one ([`ObjectRef::duplicable`]).
use cm_protocol::{
    annotations::AnnotationId,
    domain::{AttachmentId, CollectionId, PaperId, SmartCollectionId},
};
use serde::{Deserialize, Serialize};

pub mod layout;
/// #106 paper loads tied to the navigation that asked for them.
pub mod loads;
/// #94 a PDF tab's page, zoom and page history; Focus mode; the outline's current section.
pub mod pdf;
/// #106 the saved window session (`ui-session.json`): Recents, Favorites, tree, panes.
pub mod session;
/// #95 Split View: two PDF panes in one tab, their saved views, focus and scroll sync.
pub mod split;

/// Open tabs per window. Opening one more is refused rather than closing a tab silently.
pub const MAX_TABS: usize = 32;
/// Recently closed tabs that "Reopen closed tab" can bring back.
pub const MAX_CLOSED: usize = 16;
/// App-wide back/forward entries (separate from the PDF page history of M6-11).
pub const MAX_HISTORY: usize = 100;
/// Version of [`SessionSnapshot`]; another version restores the default workspace.
pub const SNAPSHOT_VERSION: u8 = 1;
/// Bounds of an extension (M7) identifier, checked before it can become a tab.
pub const MAX_EXTENSION_KIND: usize = 64;
pub const MAX_EXTENSION_KEY: usize = 128;

/// What a list or a search covers. Search uses the same type, so "search in this collection"
/// and "search the whole library" are one component with a different scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Scope {
    /// All active papers.
    Library,
    /// Papers moved to the Trash.
    Trash,
    /// Direct members of one collection.
    Collection(CollectionId),
    /// #96 the active papers a smart collection (saved search) matches now. Keyed by ID:
    /// renaming it or editing its query keeps the tab, the favorite and the saved view.
    Smart(SmartCollectionId),
}

impl Scope {
    /// The scope a library filter lists (its Trash / collection fields).
    pub fn of(filter: &cm_protocol::library_query::LibraryFilter) -> Scope {
        use cm_protocol::library_query::PaperVisibility;
        match (
            filter.visibility,
            filter.smart_collection,
            filter.collection,
        ) {
            (PaperVisibility::Deleted, _, _) => Scope::Trash,
            (_, Some(s), _) => Scope::Smart(s),
            (_, None, Some(c)) => Scope::Collection(c),
            (_, None, None) => Scope::Library,
        }
    }
    /// Point `filter` at this scope, keeping its other conditions.
    pub fn apply(self, filter: &mut cm_protocol::library_query::LibraryFilter) {
        use cm_protocol::library_query::PaperVisibility;
        let (visibility, collection, smart) = match self {
            Scope::Library => (PaperVisibility::Active, None, None),
            Scope::Trash => (PaperVisibility::Deleted, None, None),
            Scope::Collection(c) => (PaperVisibility::Active, Some(c), None),
            Scope::Smart(s) => (PaperVisibility::Active, None, Some(s)),
        };
        filter.visibility = visibility;
        filter.collection = collection;
        filter.smart_collection = smart;
    }
    /// The scope a search started from this one covers. A smart collection is itself a
    /// search: searching "in" it searches the library (its query can then be refined and
    /// saved again), so a Search tab is never keyed by a smart collection.
    pub fn searchable(self) -> Scope {
        match self {
            Scope::Smart(_) => Scope::Library,
            other => other,
        }
    }
}

/// One PDF attachment of one paper (a side of a Split View, or a PDF tab).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PdfRef {
    pub paper: PaperId,
    pub attachment: AttachmentId,
}

/// A feature added after M6 (M7: Literature Matrix, Figure Board, Citation Graph, AI). Only the
/// identity is defined here: `kind` is a dotted lowercase ID such as `m7.literature_matrix`,
/// `key` the feature's own stable ID for the object (ASCII, no titles or paths). A kind the
/// running app does not register is dropped on restore, never shown as an empty tab.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionRef {
    pub kind: String,
    pub key: String,
}

impl ExtensionRef {
    /// `None` unless both parts are within bounds and use the allowed characters.
    pub fn new(kind: &str, key: &str) -> Option<Self> {
        let valid = (3..=MAX_EXTENSION_KIND).contains(&kind.len())
            && kind.contains('.')
            && !kind.starts_with('.')
            && !kind.ends_with('.')
            && kind
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._".contains(&b))
            && (1..=MAX_EXTENSION_KEY).contains(&key.len())
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b));
        valid.then(|| Self {
            kind: kind.into(),
            key: key.into(),
        })
    }
}

/// The object a tab, a history entry or a breadcrumb points at. IDs only: no titles, text
/// or file paths, so a saved session never leaks content and never goes stale by renaming.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ObjectRef {
    /// Library, Trash or a collection, as a paper list.
    List(Scope),
    /// A paper's page (Inspector content at full width, with its PDF list and notes).
    Paper(PaperId),
    Pdf(PdfRef),
    /// Search results within a scope. The query, filters and scroll are view state.
    Search(Scope),
    /// A note annotation, shown in its paper's context.
    Note {
        paper: PaperId,
        annotation: AnnotationId,
    },
    /// Two PDFs side by side (M6-12). Both sides may be the same attachment.
    Split {
        left: PdfRef,
        right: PdfRef,
    },
    /// The app settings (one per window).
    Settings,
    Extension(ExtensionRef),
}

/// Tab kinds, for icons, breadcrumbs and the extension contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    List,
    Paper,
    Pdf,
    Search,
    Note,
    Split,
    Settings,
    Extension,
}

impl ObjectRef {
    pub fn kind(&self) -> Kind {
        match self {
            ObjectRef::List(_) => Kind::List,
            ObjectRef::Paper(_) => Kind::Paper,
            ObjectRef::Pdf(_) => Kind::Pdf,
            ObjectRef::Search(_) => Kind::Search,
            ObjectRef::Note { .. } => Kind::Note,
            ObjectRef::Split { .. } => Kind::Split,
            ObjectRef::Settings => Kind::Settings,
            ObjectRef::Extension(_) => Kind::Extension,
        }
    }
    /// Whether an explicit "Duplicate tab" may open a second tab on the same object: two
    /// views of one PDF (different pages), one search, or one split. Papers and notes edit
    /// one shared draft (M6-6), and lists and settings have no second view worth keeping, so
    /// those always reuse their tab.
    pub fn duplicable(&self) -> bool {
        matches!(
            self.kind(),
            Kind::Pdf | Kind::Search | Kind::Split | Kind::Extension
        )
    }
    /// Lists and search results are "browsing" tabs: clicking another collection in the
    /// tree navigates the active browsing tab instead of opening a new one.
    pub fn navigable(&self) -> bool {
        matches!(self.kind(), Kind::List | Kind::Search)
    }
    /// The paper this object belongs to, for the breadcrumb and the Inspector.
    pub fn paper(&self) -> Option<PaperId> {
        match self {
            ObjectRef::Paper(p) | ObjectRef::Note { paper: p, .. } => Some(*p),
            ObjectRef::Pdf(pdf) | ObjectRef::Split { left: pdf, .. } => Some(pdf.paper),
            _ => None,
        }
    }
    /// The default search scope while this object is active: the list's own scope, else the
    /// whole library. The user can always widen it explicitly.
    pub fn search_scope(&self) -> Scope {
        match self {
            ObjectRef::List(scope) | ObjectRef::Search(scope) => *scope,
            _ => Scope::Library,
        }
    }
    /// What may replace this object when it no longer exists on restore. Only the same
    /// paper or attachment, never another one: a missing PDF becomes its paper, a split with
    /// one missing side becomes the other side's PDF. Missing collections and papers have no
    /// substitute (a collection search is not widened to the whole library behind the user).
    pub fn restore_fallbacks(&self) -> Vec<ObjectRef> {
        match self {
            ObjectRef::Pdf(pdf) => vec![ObjectRef::Paper(pdf.paper)],
            ObjectRef::Note { paper, .. } => vec![ObjectRef::Paper(*paper)],
            ObjectRef::Split { left, right } => vec![ObjectRef::Pdf(*left), ObjectRef::Pdf(*right)],
            _ => vec![],
        }
    }
}

/// Stable within a window session. Not persisted: a restored session gets new IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub id: TabId,
    pub object: ObjectRef,
    pub pinned: bool,
    /// #94 what the tab shows of its object (never part of its identity).
    pub view: TabView,
    /// #95 (PR #122 review) bumped whenever an operation *reassigns* the saved views of this
    /// tab's panes (swap sides, close split, a PDF put into a side, a replacement after a
    /// deletion, Navigate): a live viewer built for an older epoch no longer belongs to its
    /// (tab, side) slot even when it shows the same attachment, so the host rebuilds it from
    /// the new view and never writes its stale view back. Saving a viewer's own view into the
    /// tab (`set_view`, `update_split`) does not bump it. Not saved.
    epoch: u64,
}

impl Tab {
    /// See the `epoch` field: the generation of this tab's pane views.
    pub fn pane_epoch(&self) -> u64 {
        self.epoch
    }
}

/// #94 (M6-11) the view state a tab keeps of its object, per tab: two tabs on one PDF keep
/// their own page. It goes with the tab when the tab is closed and reopened, duplicated or
/// restored after a restart, and is dropped when the tab shows another object (Navigate, a
/// replacement on restore). Lists and searches keep theirs per object in the host (they
/// cannot have two tabs with different views of one list; ADR §22).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TabView {
    /// PDF tabs: page, zoom, rotation and page history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf: Option<pdf::PdfView>,
    /// #95 Split View tabs: each pane's page, zoom, rotation and page history, the focused
    /// pane and scroll sync (omitted while default, so a session without splits still reads
    /// in builds before #95).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<split::SplitView>,
}

impl TabView {
    pub fn is_empty(&self) -> bool {
        self.pdf.as_ref().is_none_or(pdf::PdfView::is_default)
            && self.split.as_ref().is_none_or(split::SplitView::is_default)
    }
    /// The parts of a saved view that belong to `object`'s kind, within bounds.
    fn for_object(&self, object: &ObjectRef) -> TabView {
        TabView {
            pdf: match object.kind() {
                Kind::Pdf => self.pdf.clone().map(pdf::PdfView::sanitized),
                _ => None,
            },
            split: match object.kind() {
                Kind::Split => self.split.clone().map(split::SplitView::sanitized),
                _ => None,
            },
        }
    }
    /// #95 the view a tab keeps when `from` (gone) is replaced by `to` (ADR §6.5): a split that
    /// lost one side becomes a PDF tab of the other side *with that side's view* (same paper,
    /// same attachment). Any other replacement starts from the default view.
    pub fn for_replacement(&self, from: &ObjectRef, to: &ObjectRef) -> TabView {
        match (from, to) {
            (ObjectRef::Split { left, right }, ObjectRef::Pdf(pdf)) => {
                let split = self.split.clone().unwrap_or_default();
                let side = if pdf == left {
                    Some(split.left)
                } else if pdf == right {
                    Some(split.right)
                } else {
                    None
                };
                TabView {
                    pdf: side.map(pdf::PdfView::sanitized),
                    split: None,
                }
            }
            _ => TabView::default(),
        }
    }
}

/// A closed tab as "Reopen closed tab" brings it back.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Closed {
    index: usize,
    object: ObjectRef,
    pinned: bool,
    view: TabView,
}

/// How a request to show an object treats the existing tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenMode {
    /// Focus the tab already showing the object, else open one after the active tab.
    /// Opening a paper, PDF, note or link uses this.
    Reuse,
    /// Show the object in the active tab when both are browsing tabs (list/search) and the
    /// active tab is not pinned; otherwise like `Reuse`. Tree and breadcrumb clicks use this.
    Navigate,
    /// "Open in new tab" / "Duplicate tab": a new tab even if one exists, for kinds that are
    /// [`ObjectRef::duplicable`]; otherwise like `Reuse`.
    NewTab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabError {
    /// [`MAX_TABS`] are open; the user closes one first.
    Full,
    UnknownTab,
    /// #95 a Split View operation on a tab that is not a split.
    NotSplit,
}

/// Back/forward over the objects the user showed, across tabs. Execution of a step is the
/// host's job (`Workspace::back` / `forward` do both).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct History {
    entries: Vec<ObjectRef>,
    /// Position of the current entry; meaningless while `entries` is empty.
    index: usize,
}

impl History {
    pub fn current(&self) -> Option<&ObjectRef> {
        self.entries.get(self.index)
    }
    pub fn entries(&self) -> &[ObjectRef] {
        &self.entries
    }
    pub fn can_go_back(&self) -> bool {
        !self.entries.is_empty() && self.index > 0
    }
    pub fn can_go_forward(&self) -> bool {
        self.index + 1 < self.entries.len()
    }
    /// Record that `object` is now shown. Showing the current entry again is not a step;
    /// a new step drops the forward entries, and the oldest entry goes past [`MAX_HISTORY`].
    pub fn visit(&mut self, object: ObjectRef) {
        if self.current() == Some(&object) {
            return;
        }
        if !self.entries.is_empty() {
            self.entries.truncate(self.index + 1);
        }
        self.entries.push(object);
        if self.entries.len() > MAX_HISTORY {
            self.entries.remove(0);
        }
        self.index = self.entries.len() - 1;
    }
    fn step(&mut self, forward: bool) -> Option<ObjectRef> {
        if forward && self.can_go_forward() {
            self.index += 1;
        } else if !forward && self.can_go_back() {
            self.index -= 1;
        } else {
            return None;
        }
        self.current().cloned()
    }
    /// Drop entries for which `keep` is false (a deleted paper or collection), merging the
    /// neighbours that become equal. The current position stays on the nearest older entry.
    pub fn retain(&mut self, keep: impl Fn(&ObjectRef) -> bool) {
        let mut entries = Vec::with_capacity(self.entries.len());
        let mut index = 0;
        for (i, entry) in self.entries.drain(..).enumerate() {
            if keep(&entry) && entries.last() != Some(&entry) {
                entries.push(entry);
            }
            if i == self.index {
                index = entries.len().saturating_sub(1);
            }
        }
        self.entries = entries;
        self.index = index;
    }
}

/// A window's tabs and its navigation history. The workspace is never empty: closing the
/// last tab opens the Library list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    tabs: Vec<Tab>,
    active: TabId,
    closed: Vec<Closed>,
    history: History,
    next_id: u64,
}

impl Default for Workspace {
    fn default() -> Self {
        let mut workspace = Self {
            tabs: vec![],
            active: TabId(0),
            closed: vec![],
            history: History::default(),
            next_id: 0,
        };
        let id = workspace.insert(0, ObjectRef::List(Scope::Library), false);
        workspace.activate_tab(id);
        workspace
    }
}

impl Workspace {
    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }
    pub fn active(&self) -> &Tab {
        self.tab(self.active).expect("the active tab exists")
    }
    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }
    pub fn history(&self) -> &History {
        &self.history
    }
    fn position(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }
    fn pinned_count(&self) -> usize {
        self.tabs.iter().filter(|t| t.pinned).count()
    }
    fn insert(&mut self, at: usize, object: ObjectRef, pinned: bool) -> TabId {
        self.next_id += 1;
        let id = TabId(self.next_id);
        self.tabs.insert(
            at,
            Tab {
                id,
                object,
                pinned,
                view: TabView::default(),
                epoch: 0,
            },
        );
        id
    }
    /// #94 replace a tab's view state (the host saves what the tab shows before it leaves).
    pub fn set_view(&mut self, id: TabId, view: TabView) -> Result<(), TabError> {
        let index = self.position(id).ok_or(TabError::UnknownTab)?;
        self.tabs[index].view = view.for_object(&self.tabs[index].object);
        Ok(())
    }
    /// #94 "Duplicate tab": a second tab on the same object right after `id`, starting from a
    /// copy of its view (e.g. the same page, to compare with another one). Kinds that cannot
    /// be duplicated ([`ObjectRef::duplicable`]) only activate `id`.
    pub fn duplicate(&mut self, id: TabId) -> Result<TabId, TabError> {
        let index = self.position(id).ok_or(TabError::UnknownTab)?;
        let source = self.tabs[index].clone();
        if !source.object.duplicable() {
            self.activate_tab(id);
            return Ok(id);
        }
        if self.tabs.len() >= MAX_TABS {
            return Err(TabError::Full);
        }
        let new = self.insert((index + 1).max(self.pinned_count()), source.object, false);
        let at = self.position(new).expect("just inserted");
        self.tabs[at].view = source.view;
        self.activate_tab(new);
        Ok(new)
    }
    /// #95 open the Split View of `left` and `right` (ADR §23): its tab if one is open
    /// (activated with the view it has), else a new tab after the active one that starts from
    /// `view` (each pane where the PDF tab it came from was).
    pub fn open_split(
        &mut self,
        left: PdfRef,
        right: PdfRef,
        view: split::SplitView,
    ) -> Result<TabId, TabError> {
        let object = ObjectRef::Split { left, right };
        let existed = self.find(&object).is_some();
        let id = self.open(object, OpenMode::Reuse)?;
        if !existed {
            self.set_view(
                id,
                TabView {
                    split: Some(view),
                    ..TabView::default()
                },
            )?;
        }
        Ok(id)
    }
    /// #95 the hook M6-19 (#109) uses to drop a PDF tab onto one side of a split: `side` of
    /// Split tab `id` shows `pdf` from `view` (where the dropped tab was) and gets the focus;
    /// the other side keeps its PDF and view. The tab stays where it is; its history entry
    /// follows the new pair. `NotSplit` for any other kind of tab.
    pub fn set_split_side(
        &mut self,
        id: TabId,
        side: split::Side,
        pdf: PdfRef,
        view: pdf::PdfView,
    ) -> Result<(), TabError> {
        let index = self.position(id).ok_or(TabError::UnknownTab)?;
        let tab = &mut self.tabs[index];
        let ObjectRef::Split { left, right } = tab.object else {
            return Err(TabError::NotSplit);
        };
        tab.object = match side {
            split::Side::Left => ObjectRef::Split { left: pdf, right },
            split::Side::Right => ObjectRef::Split { left, right: pdf },
        };
        let mut split = tab.view.split.clone().unwrap_or_default();
        *split.side_mut(side) = view.sanitized();
        split.focus = side;
        tab.view = TabView {
            split: Some(split),
            ..TabView::default()
        };
        tab.epoch += 1;
        if id == self.active {
            self.activate_tab(id);
        }
        Ok(())
    }
    /// #95 "Swap sides": the left PDF goes right and the right one left, each with its view;
    /// the focus stays with the PDF that had it (so the form keeps its paper).
    pub fn swap_split(&mut self, id: TabId) -> Result<(), TabError> {
        let index = self.position(id).ok_or(TabError::UnknownTab)?;
        let tab = &mut self.tabs[index];
        let ObjectRef::Split { left, right } = tab.object else {
            return Err(TabError::NotSplit);
        };
        tab.object = ObjectRef::Split {
            left: right,
            right: left,
        };
        let split = tab.view.split.clone().unwrap_or_default();
        tab.view.split = Some(split::SplitView {
            left: split.right,
            right: split.left,
            sync: split.sync,
            focus: split.focus.other(),
        });
        tab.epoch += 1;
        if id == self.active {
            self.activate_tab(id);
        }
        Ok(())
    }
    /// #95 "Close split": the tab becomes a PDF tab of its focused side, with that side's page,
    /// zoom, rotation and page history (the other side is let go; Back reopens the split).
    pub fn unsplit(&mut self, id: TabId) -> Result<(), TabError> {
        let index = self.position(id).ok_or(TabError::UnknownTab)?;
        let tab = &mut self.tabs[index];
        let Some((side, pdf)) = tab
            .focused_pane()
            .filter(|_| tab.object.kind() == Kind::Split)
        else {
            return Err(TabError::NotSplit);
        };
        let view = tab
            .view
            .split
            .clone()
            .unwrap_or_default()
            .side(side)
            .clone();
        tab.object = ObjectRef::Pdf(pdf);
        tab.view = TabView {
            pdf: Some(view.sanitized()),
            split: None,
        };
        tab.epoch += 1;
        if id == self.active {
            self.activate_tab(id);
        }
        Ok(())
    }
    /// #95 change a Split tab's own state (focused pane, sync) in place; `NotSplit` for any
    /// other kind of tab.
    pub fn update_split(
        &mut self,
        id: TabId,
        change: impl FnOnce(&mut split::SplitView),
    ) -> Result<(), TabError> {
        let index = self.position(id).ok_or(TabError::UnknownTab)?;
        let tab = &mut self.tabs[index];
        if tab.object.kind() != Kind::Split {
            return Err(TabError::NotSplit);
        }
        let mut split = tab.view.split.clone().unwrap_or_default();
        change(&mut split);
        tab.view.split = Some(split);
        Ok(())
    }
    fn activate_tab(&mut self, id: TabId) {
        self.active = id;
        let object = self.active().object.clone();
        self.history.visit(object);
    }
    /// The first tab showing `object` (the active one wins).
    pub fn find(&self, object: &ObjectRef) -> Option<TabId> {
        if self.active().object == *object {
            return Some(self.active);
        }
        self.tabs.iter().find(|t| t.object == *object).map(|t| t.id)
    }
    /// Show `object` according to `mode` and make it the active tab and history entry.
    pub fn open(&mut self, object: ObjectRef, mode: OpenMode) -> Result<TabId, TabError> {
        let duplicate = mode == OpenMode::NewTab && object.duplicable();
        if !duplicate && let Some(id) = self.find(&object) {
            self.activate_tab(id);
            return Ok(id);
        }
        let active = self.active();
        if mode == OpenMode::Navigate
            && !active.pinned
            && active.object.navigable()
            && object.navigable()
        {
            let id = self.active;
            let index = self.position(id).expect("the active tab exists");
            self.tabs[index].object = object;
            self.tabs[index].view = TabView::default();
            self.tabs[index].epoch += 1;
            self.activate_tab(id);
            return Ok(id);
        }
        if self.tabs.len() >= MAX_TABS {
            return Err(TabError::Full);
        }
        let after_active = self
            .position(self.active)
            .map_or(self.tabs.len(), |i| i + 1);
        let id = self.insert(after_active.max(self.pinned_count()), object, false);
        self.activate_tab(id);
        Ok(id)
    }
    pub fn activate(&mut self, id: TabId) -> Result<(), TabError> {
        self.position(id).ok_or(TabError::UnknownTab)?;
        self.activate_tab(id);
        Ok(())
    }
    /// Close a tab. The right neighbour becomes active (else the left); the last tab is
    /// replaced by the Library list. History entries are kept: Back can reopen the object.
    pub fn close(&mut self, id: TabId) -> Result<(), TabError> {
        let index = self.position(id).ok_or(TabError::UnknownTab)?;
        let tab = self.tabs.remove(index);
        self.closed.push(Closed {
            index,
            object: tab.object,
            pinned: tab.pinned,
            view: tab.view,
        });
        if self.closed.len() > MAX_CLOSED {
            self.closed.remove(0);
        }
        if self.tabs.is_empty() {
            let id = self.insert(0, ObjectRef::List(Scope::Library), false);
            self.activate_tab(id);
        } else if id == self.active {
            let next = self.tabs[index.min(self.tabs.len() - 1)].id;
            self.activate_tab(next);
        }
        Ok(())
    }
    /// Bring back the most recently closed tab at its old position (clamped). An object
    /// that is open again in the meantime is focused instead of duplicated, whatever its
    /// kind: only an explicit "Duplicate tab" makes a second tab (ADR §6.3).
    pub fn reopen_closed(&mut self) -> Option<TabId> {
        let closed = self.closed.pop()?;
        if let Some(id) = self.find(&closed.object) {
            self.activate_tab(id);
            return Some(id);
        }
        if self.tabs.len() >= MAX_TABS {
            self.closed.push(closed);
            return None;
        }
        let Closed {
            index,
            object,
            pinned,
            view,
        } = closed;
        let pinned_count = self.pinned_count();
        let at = if pinned {
            index.min(pinned_count)
        } else {
            index.clamp(pinned_count, self.tabs.len())
        };
        let id = self.insert(at, object, pinned);
        if let Some(i) = self.position(id) {
            self.tabs[i].view = view;
        }
        self.activate_tab(id);
        Some(id)
    }
    /// Pinned tabs stay at the start of the strip, are not navigated away by tree clicks and
    /// are restored first. Pinning moves a tab to the end of the pinned group; unpinning to
    /// the start of the unpinned group.
    pub fn set_pinned(&mut self, id: TabId, pinned: bool) -> Result<(), TabError> {
        let index = self.position(id).ok_or(TabError::UnknownTab)?;
        let mut tab = self.tabs.remove(index);
        tab.pinned = pinned;
        let at = self.pinned_count();
        self.tabs.insert(at, tab);
        Ok(())
    }
    /// Move a tab within its group (pinned or unpinned); `to` is clamped to that group.
    pub fn move_tab(&mut self, id: TabId, to: usize) -> Result<(), TabError> {
        let index = self.position(id).ok_or(TabError::UnknownTab)?;
        let tab = self.tabs.remove(index);
        let pinned = self.pinned_count();
        let to = if tab.pinned {
            to.min(pinned)
        } else {
            to.clamp(pinned, self.tabs.len())
        };
        self.tabs.insert(to, tab);
        Ok(())
    }
    /// ⌃Tab / ⌃⇧Tab: activate the next (or previous) tab, wrapping around the strip.
    pub fn cycle(&mut self, back: bool) -> TabId {
        let n = self.tabs.len();
        let index = self.position(self.active).unwrap_or(0);
        let next = if back {
            (index + n - 1) % n
        } else {
            (index + 1) % n
        };
        let id = self.tabs[next].id;
        self.activate_tab(id);
        id
    }
    /// A paper or collection was deleted while the window is open (ADR §6.4): its tabs are
    /// replaced by the same paper's or attachment's object ([`ObjectRef::restore_fallbacks`])
    /// or closed, and it leaves the history and the reopen list. The workspace never ends
    /// up empty. Returns what changed, as restore reports it.
    pub fn forget(&mut self, exists: impl Fn(&ObjectRef) -> bool) -> Vec<RestoreNotice> {
        // #95 a split exists when both of its PDFs do (as on restore).
        let exists = |object: &ObjectRef| match object {
            ObjectRef::Split { left, right } => {
                exists(&ObjectRef::Pdf(*left)) && exists(&ObjectRef::Pdf(*right))
            }
            _ => exists(object),
        };
        let mut notices = vec![];
        let active = self.active;
        let mut index = 0;
        while index < self.tabs.len() {
            let object = self.tabs[index].object.clone();
            if exists(&object) {
                index += 1;
                continue;
            }
            let substitute = object.restore_fallbacks().into_iter().find(|o| exists(o));
            match substitute {
                // Never a second tab for an object that cannot be duplicated.
                Some(o) if o.duplicable() || !self.tabs.iter().any(|t| t.object == o) => {
                    notices.push(RestoreNotice::Replaced(object.clone(), o.clone()));
                    // #95 a split that lost a side keeps the other side's page and zoom.
                    self.tabs[index].view = self.tabs[index].view.for_replacement(&object, &o);
                    self.tabs[index].epoch += 1;
                    self.tabs[index].object = o;
                    index += 1;
                }
                other => {
                    notices.push(match other {
                        Some(o) => RestoreNotice::Replaced(object, o),
                        None => RestoreNotice::Dropped(object),
                    });
                    self.tabs.remove(index);
                }
            }
        }
        self.closed.retain(|c| exists(&c.object));
        self.history.retain(exists);
        if self.tabs.is_empty() {
            self.insert(0, ObjectRef::List(Scope::Library), false);
        }
        let shown = self.tab(active).map_or(self.tabs[0].id, |t| t.id);
        self.activate_tab(shown);
        notices
    }
    /// Back: show the previous history entry, focusing its tab or reopening it. Returns the
    /// tab shown. Stepping does not record a new entry.
    pub fn back(&mut self) -> Option<TabId> {
        self.step(false)
    }
    pub fn forward(&mut self) -> Option<TabId> {
        self.step(true)
    }
    fn step(&mut self, forward: bool) -> Option<TabId> {
        let before = self.history.clone();
        let object = self.history.step(forward)?;
        let id = match self.find(&object) {
            Some(id) => id,
            None if self.tabs.len() < MAX_TABS => {
                let at = self
                    .position(self.active)
                    .map_or(self.tabs.len(), |i| i + 1);
                self.insert(at.max(self.pinned_count()), object, false)
            }
            None => {
                self.history = before;
                return None;
            }
        };
        self.active = id;
        Some(id)
    }

    /// What the window saves (private UI state, never library data).
    pub fn snapshot(&self) -> SessionSnapshot {
        SessionSnapshot {
            version: SNAPSHOT_VERSION,
            tabs: self
                .tabs
                .iter()
                .map(|t| SavedTab {
                    object: t.object.clone(),
                    pinned: t.pinned,
                    view: t.view.clone(),
                })
                .collect(),
            active: self.position(self.active).unwrap_or(0),
            history: self.history.entries.clone(),
            history_index: self.history.index,
        }
    }

    /// Rebuild a workspace from a saved session. `exists` answers from local state the host
    /// already has (a read of the library through the daemon); restore itself never fetches
    /// from the network, never writes and never renders. `extensions` lists the extension
    /// kinds this build registers. `exists` is asked about single objects only (a split is
    /// checked as its two PDFs). Every tab that cannot come back as it was is reported.
    pub fn restore(
        snapshot: &SessionSnapshot,
        exists: impl Fn(&ObjectRef) -> bool,
        extensions: &[&str],
    ) -> Restored {
        let mut notices = vec![];
        if snapshot.version != SNAPSHOT_VERSION {
            notices.push(RestoreNotice::UnsupportedVersion(snapshot.version));
            return Restored {
                workspace: Workspace::default(),
                notices,
            };
        }
        // A split exists when both of its PDFs do; the host only answers for single objects.
        let available = |object: &ObjectRef| match object {
            ObjectRef::Extension(e) => {
                ExtensionRef::new(&e.kind, &e.key).is_some()
                    && extensions.contains(&e.kind.as_str())
                    && exists(object)
            }
            ObjectRef::Split { left, right } => {
                exists(&ObjectRef::Pdf(*left)) && exists(&ObjectRef::Pdf(*right))
            }
            _ => exists(object),
        };
        let mut workspace = Workspace {
            tabs: vec![],
            active: TabId(0),
            closed: vec![],
            history: History::default(),
            next_id: 0,
        };
        let mut active = None;
        // Pinned tabs first, keeping the saved order inside each group.
        let mut order: Vec<usize> = (0..snapshot.tabs.len()).collect();
        order.sort_by_key(|&i| !snapshot.tabs[i].pinned);
        for i in order {
            let saved = &snapshot.tabs[i];
            let same = available(&saved.object);
            let object = if same {
                Some(saved.object.clone())
            } else {
                let substitute = saved
                    .object
                    .restore_fallbacks()
                    .into_iter()
                    .find(|o| available(o));
                notices.push(match &substitute {
                    Some(o) => RestoreNotice::Replaced(saved.object.clone(), o.clone()),
                    None => RestoreNotice::Dropped(saved.object.clone()),
                });
                substitute
            };
            let Some(object) = object else { continue };
            let existing = (!object.duplicable())
                .then(|| workspace.tabs.iter().position(|t| t.object == object))
                .flatten();
            let index = match existing {
                Some(index) => {
                    workspace.tabs[index].pinned |= saved.pinned;
                    index
                }
                None if workspace.tabs.len() >= MAX_TABS => {
                    notices.push(RestoreNotice::Dropped(object));
                    continue;
                }
                None => {
                    let at = workspace.tabs.len();
                    workspace.insert(at, object, saved.pinned);
                    // #94 the saved view comes back with its own object only (a PDF that
                    // became its paper starts fresh), within bounds; #95 a split that lost a
                    // side becomes the other side's PDF tab with that side's view.
                    let view = if same {
                        saved.view.for_object(&workspace.tabs[at].object)
                    } else {
                        saved
                            .view
                            .for_replacement(&saved.object, &workspace.tabs[at].object)
                    };
                    workspace.tabs[at].view = view;
                    at
                }
            };
            if i == snapshot.active {
                active = Some(workspace.tabs[index].id);
            }
        }
        // A merged pinned flag may have moved a tab out of its group: re-sort stably.
        workspace.tabs.sort_by_key(|t| !t.pinned);
        if workspace.tabs.is_empty() {
            workspace.insert(0, ObjectRef::List(Scope::Library), false);
        }
        workspace.active = active.unwrap_or(workspace.tabs[0].id);
        let index = snapshot
            .history_index
            .min(snapshot.history.len().saturating_sub(1));
        workspace.history = History {
            entries: snapshot.history.iter().take(MAX_HISTORY).cloned().collect(),
            index: index.min(MAX_HISTORY - 1),
        };
        workspace.history.retain(|o| available(o));
        let shown = workspace.active().object.clone();
        workspace.history.visit(shown);
        Restored { workspace, notices }
    }
}

/// The saved form of a window session (private UI state; see the ADR for where it lives).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionSnapshot {
    pub version: u8,
    pub tabs: Vec<SavedTab>,
    /// Index into `tabs`.
    pub active: usize,
    pub history: Vec<ObjectRef>,
    pub history_index: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedTab {
    pub object: ObjectRef,
    pub pinned: bool,
    /// #94 the tab's view state (omitted while it is the default, so a session without PDF
    /// state still reads in builds before #94).
    #[serde(default, skip_serializing_if = "TabView::is_empty")]
    pub view: TabView,
}

/// Why a restored session differs from the saved one; the shell shows these once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreNotice {
    /// The object no longer exists (or its extension is not available) and has no substitute.
    Dropped(ObjectRef),
    /// The object no longer exists; the same paper's or attachment's object is shown instead.
    Replaced(ObjectRef, ObjectRef),
    UnsupportedVersion(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    pub workspace: Workspace,
    pub notices: Vec<RestoreNotice>,
}
