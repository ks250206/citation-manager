//! #109 (M6-19) direct manipulation without GPUI: what a drag carries, what a drop on each
//! target would do (one pure resolution per kind of drag, shown while hovering and run on the
//! drop), the drag's life (start, hover, drop, cancel), and the text and Undo of a filing run.
//!
//! - **Papers** onto the collection tree or a tag *add* memberships ([`resolve_papers`]).
//!   Nothing is ever moved or removed by a drop; Trash, the Library, smart collections and a
//!   drag out of the Trash are refused with a reason. The menu's "Add to collection" and the
//!   Tags menu's "Add #tag" resolve through the same function and run the same plan.
//! - **Tabs** onto the strip reorder them ([`resolve_tab_drop`]; the keys and the tab menu use
//!   [`tab_step`]), or onto a side of the Split View shown put that PDF there.
//! - **Files** from the operating system go to the Add Papers review ([`resolve_files`]):
//!   nothing is copied, moved or sent anywhere until the review is confirmed there.
//!
//! Design: `docs/ADR/application-shell.md` §26.
use crate::bulk::BulkReport;
use crate::commands::DisabledReason;
use crate::shell::{ObjectRef, TabId, Workspace, split::Side};
use crate::universal_add::{DroppedPath, FileRoute, route_files};
use cm_protocol::{
    domain::{CollectionId, PaperId, SmartCollectionId, TagId},
    organization::{Organization, OrganizationRequest},
};
use std::collections::HashSet;

/// What a drop (or the menu row that does the same) would do, or why it does nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution<P> {
    Allowed(P),
    Refused(Refusal),
}

impl<P> Resolution<P> {
    pub fn allowed(&self) -> bool {
        matches!(self, Resolution::Allowed(_))
    }
}

/// Why a drop does nothing. One sentence each, the same while hovering and after the drop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The drag carries no paper (cannot happen from a row; kept total).
    NoPapers,
    /// Papers dragged out of the Trash: their memberships cannot be edited there.
    FromTrash,
    /// A smart collection lists what matches its query (#96).
    Smart,
    /// Dropping never deletes: Move to Trash is its own, explicit command.
    Trash,
    /// Every paper is in the Library already.
    Library,
    /// The collection or tag was deleted since the tree was drawn.
    Missing,
    /// Every dragged paper is known to have it already: nothing would change.
    AlreadyAll {
        count: usize,
        op: FilingOp,
        name: String,
    },
    /// Another bulk change is running (its verb).
    Busy(String),
    /// The tab is no longer open.
    TabGone,
    /// A tab would cross between the pinned and unpinned tabs.
    PinnedGroup { pinned: bool },
    /// The tab would end where it is.
    SameSpot,
    /// The first / last tab of its group cannot go further.
    Edge { left: bool },
    /// Only a PDF tab can be shown in a side of a Split View.
    NotPdf,
    /// The Split View tab itself.
    IsSplit,
    /// Files that Add Papers would refuse (its own reason).
    Files(String),
    /// Add Papers is saving or reading something; the drop would be lost.
    AddBusy,
}

impl Refusal {
    /// The reason beside a name in a menu row: the smart collection's said briefly (#96).
    pub fn menu_text(&self) -> String {
        match self {
            Refusal::Smart => crate::smart::menu_reason(DisabledReason::SmartMembership),
            other => other.text(),
        }
    }
    pub fn text(&self) -> String {
        match self {
            Refusal::NoPapers => DisabledReason::SelectionRequired.text(),
            Refusal::FromTrash => DisabledReason::InTrash.text(),
            Refusal::Smart => DisabledReason::SmartMembership.text(),
            Refusal::Trash => {
                "Dropping never deletes papers: use Move to Trash to delete them".into()
            }
            Refusal::Library => "Every paper is already in the Library".into(),
            Refusal::Missing => "That collection or tag no longer exists".into(),
            Refusal::AlreadyAll { count, op, name } => match (op, *count) {
                (FilingOp::Collection(_), 1) => format!("This paper is already in {name}"),
                (FilingOp::Collection(_), n) => format!("All {n} papers are already in {name}"),
                (FilingOp::Tag(_), 1) => format!("This paper already has #{name}"),
                (FilingOp::Tag(_), n) => format!("All {n} papers already have #{name}"),
            },
            Refusal::Busy(verb) => format!("Wait until “{}” finishes", verb.trim_end_matches(':')),
            Refusal::TabGone => "That tab is no longer open".into(),
            Refusal::PinnedGroup { pinned: true } => {
                "A pinned tab stays among the pinned tabs: unpin it first".into()
            }
            Refusal::PinnedGroup { pinned: false } => {
                "Pinned tabs stay at the start: pin this tab first".into()
            }
            Refusal::SameSpot => "The tab is already here".into(),
            Refusal::Edge { left: true } => "The tab is already the first of its group".into(),
            Refusal::Edge { left: false } => "The tab is already the last of its group".into(),
            Refusal::NotPdf => "Only a PDF tab can be shown in a side of Split View".into(),
            Refusal::IsSplit => "This is the Split View tab itself".into(),
            Refusal::Files(reason) => reason.clone(),
            Refusal::AddBusy => "Add Papers is busy: wait until it finishes".into(),
        }
    }
}

fn papers(n: usize) -> String {
    if n == 1 {
        "1 paper".into()
    } else {
        format!("{n} papers")
    }
}

// ---- papers ---------------------------------------------------------------------------------

/// What is known about the dragged papers when the drag starts, for counting and refusing,
/// never to skip a paper (each step reads the paper's memberships before adding, see
/// `bulk::add_member_step`). What the source list shows (its collection, its tags, the Trash)
/// holds only for that list's loaded rows: a paper from elsewhere (the Inspector's paper of a
/// PDF tab, a palette target) is judged by its own loaded state, or not at all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known {
    /// The source list's loaded rows: the list facts below are about these papers only.
    pub rows: HashSet<PaperId>,
    /// The source list is this collection's: every row is a direct member of it.
    pub collection: Option<CollectionId>,
    /// The source list is filtered by these tags with "match all" (or by one tag): every row
    /// has each of them.
    pub tags: Vec<TagId>,
    /// One paper whose memberships were loaded (the Inspector's paper): its collections and
    /// tags.
    pub paper: Option<(PaperId, Vec<CollectionId>, Vec<TagId>)>,
    /// Papers known to be in the Trash, each from its own state (a row of the Trash list, a
    /// row or the Inspector's paper with a deletion date).
    pub trashed: HashSet<PaperId>,
}

impl Known {
    fn holds(&self, paper: PaperId, op: FilingOp) -> bool {
        let row = self.rows.contains(&paper);
        let loaded = self.paper.as_ref().filter(|(p, ..)| *p == paper);
        match op {
            FilingOp::Collection(c) => {
                (row && self.collection == Some(c))
                    || loaded.is_some_and(|(_, cs, _)| cs.contains(&c))
            }
            FilingOp::Tag(t) => {
                (row && self.tags.contains(&t)) || loaded.is_some_and(|(_, _, ts)| ts.contains(&t))
            }
        }
    }
}

/// The papers a drag carries, taken when the drag starts: a selection changed afterwards does
/// not change what is dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaperPayload {
    /// In list order, without repeats.
    pub papers: Vec<PaperId>,
    /// One of them is known to be in the Trash.
    pub trash: bool,
    pub known: Known,
}

impl PaperPayload {
    /// A drag that starts on `row`: the whole selection (in list order) when `row` is part of
    /// it, else `row` alone — like other file lists.
    pub fn snapshot(row: PaperId, selected_in_order: &[PaperId], known: Known) -> Self {
        let papers = if selected_in_order.contains(&row) {
            dedup(selected_in_order)
        } else {
            vec![row]
        };
        Self::of(&papers, known)
    }
    /// The papers a menu row acts on (captured when the menu was built).
    pub fn of(papers: &[PaperId], known: Known) -> Self {
        let papers = dedup(papers);
        Self {
            trash: papers.iter().any(|p| known.trashed.contains(p)),
            papers,
            known,
        }
    }
}

fn dedup(papers: &[PaperId]) -> Vec<PaperId> {
    let mut seen = HashSet::new();
    papers.iter().copied().filter(|p| seen.insert(*p)).collect()
}

/// A membership a filing run adds (or its Undo removes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FilingOp {
    Collection(CollectionId),
    Tag(TagId),
}

impl FilingOp {
    /// The existing single-paper request that sets this membership.
    pub fn request(self, paper: PaperId, present: bool) -> OrganizationRequest {
        match self {
            FilingOp::Collection(c) => OrganizationRequest::CollectionMember(paper, c, present),
            FilingOp::Tag(t) => OrganizationRequest::TagMember(paper, t, present),
        }
    }
    /// Whether a paper's memberships (the reply to `OrganizationRequest::ForPaper`) hold it.
    pub fn held_by(self, memberships: &Organization) -> bool {
        match self {
            FilingOp::Collection(c) => memberships.collections.iter().any(|x| x.id == c),
            FilingOp::Tag(t) => memberships.tags.iter().any(|x| x.id == t),
        }
    }
    fn name(self, org: &Organization) -> Option<String> {
        match self {
            FilingOp::Collection(c) => org
                .collections
                .iter()
                .find(|x| x.id == c)
                .map(|x| x.name.clone()),
            FilingOp::Tag(t) => org.tags.iter().find(|x| x.id == t).map(|x| x.name.clone()),
        }
    }
}

/// A row of the navigation that papers can be dragged onto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaperTarget {
    Library,
    Collection(CollectionId),
    Smart(SmartCollectionId),
    Tag(TagId),
    Trash,
}

/// What an allowed paper drop runs: one add per paper, in payload order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilingPlan {
    pub op: FilingOp,
    /// The collection or tag name when the plan was made (for the status line and Undo).
    pub name: String,
    pub papers: Vec<PaperId>,
    /// Of `papers`, how many are known to have it already (each step re-reads; see `Known`).
    pub already: usize,
}

impl FilingPlan {
    /// The hover text: "Add 3 papers to Reading list", "Tag 2 papers #battery · 1 already has it".
    pub fn label(&self) -> String {
        let todo = self.papers.len() - self.already;
        let head = match self.op {
            FilingOp::Collection(_) => format!("Add {} to {}", papers(todo), self.name),
            FilingOp::Tag(_) => format!("Tag {} #{}", papers(todo), self.name),
        };
        match (self.already, self.op) {
            (0, _) => head,
            (n, FilingOp::Collection(_)) => format!("{head} · {n} already in it"),
            (1, FilingOp::Tag(_)) => format!("{head} · 1 already has it"),
            (n, FilingOp::Tag(_)) => format!("{head} · {n} already have it"),
        }
    }
}

/// The one decision for papers dropped on `target` — and for the menu rows that do the same:
/// add memberships (never move, never remove), or refuse with the reason. `busy` is the verb of
/// a bulk change still running.
pub fn resolve_papers(
    payload: &PaperPayload,
    target: PaperTarget,
    org: &Organization,
    busy: Option<&str>,
) -> Resolution<FilingPlan> {
    let op = match target {
        PaperTarget::Smart(_) => return Resolution::Refused(Refusal::Smart),
        PaperTarget::Trash => return Resolution::Refused(Refusal::Trash),
        PaperTarget::Library => return Resolution::Refused(Refusal::Library),
        PaperTarget::Collection(c) => FilingOp::Collection(c),
        PaperTarget::Tag(t) => FilingOp::Tag(t),
    };
    let Some(name) = op.name(org) else {
        return Resolution::Refused(Refusal::Missing);
    };
    if payload.papers.is_empty() {
        return Resolution::Refused(Refusal::NoPapers);
    }
    if payload.trash {
        return Resolution::Refused(Refusal::FromTrash);
    }
    if let Some(verb) = busy {
        return Resolution::Refused(Refusal::Busy(verb.into()));
    }
    let already = payload
        .papers
        .iter()
        .filter(|p| payload.known.holds(**p, op))
        .count();
    if already == payload.papers.len() {
        return Resolution::Refused(Refusal::AlreadyAll {
            count: already,
            op,
            name,
        });
    }
    Resolution::Allowed(FilingPlan {
        op,
        name,
        papers: payload.papers.clone(),
        already,
    })
}

/// The status line and toast of a finished filing run: what was added, what already had it,
/// and — when it stopped — at which paper, why, and how many were not tried.
pub fn filing_summary(plan: &FilingPlan, report: &BulkReport) -> String {
    let added = report.changed_count();
    let had = report.done - added;
    let what = match plan.op {
        FilingOp::Collection(_) => format!("to {}", plan.name),
        FilingOp::Tag(_) => format!("#{}", plan.name),
    };
    let verb = match plan.op {
        FilingOp::Collection(_) => "Added",
        FilingOp::Tag(_) => "Tagged",
    };
    let had_text = match (had, plan.op) {
        (0, _) => String::new(),
        (n, FilingOp::Collection(_)) => format!(" ({n} already in it)"),
        (1, FilingOp::Tag(_)) => " (1 already had it)".into(),
        (n, FilingOp::Tag(_)) => format!(" ({n} already had it)"),
    };
    match &report.error {
        None if added == 0 => format!(
            "Nothing changed: {} already {} {}",
            papers(report.done),
            match plan.op {
                FilingOp::Collection(_) => "in",
                FilingOp::Tag(_) => "had",
            },
            match plan.op {
                FilingOp::Collection(_) => plan.name.clone(),
                FilingOp::Tag(_) => format!("#{}", plan.name),
            }
        ),
        None => format!("{verb} {} {what}{had_text}", papers(added)),
        Some(e) => {
            let untried = report.total - report.done - 1;
            let rest = if untried == 0 {
                String::new()
            } else {
                format!("; {} not tried", papers(untried))
            };
            format!(
                "{verb} {} of {} {what}{had_text}; stopped at paper {}: {e}{rest}",
                added,
                papers(report.total),
                report.done + 1
            )
        }
    }
}

/// The papers a filing run actually changed (not those that already had it, nor any after a
/// failure): exactly what its Undo removes. None when nothing changed.
pub fn filing_undo(plan: &FilingPlan, report: &BulkReport) -> Option<Vec<PaperId>> {
    let changed: Vec<PaperId> = plan
        .papers
        .iter()
        .zip(&report.changed)
        .filter(|(_, changed)| **changed)
        .map(|(p, _)| *p)
        .collect();
    (!changed.is_empty()).then_some(changed)
}

/// The verb of the bulk run that undoes a filing run ("Removed from Reading list:").
pub fn undo_verb(op: FilingOp, name: &str) -> String {
    match op {
        FilingOp::Collection(_) => format!("Removed from {name}:"),
        FilingOp::Tag(_) => format!("Removed #{name} from"),
    }
}

// ---- tabs -----------------------------------------------------------------------------------

/// Where a dragged tab is dropped: before or after a tab of the strip (the half of the tab the
/// pointer is on), or a side of the Split View shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TabTarget {
    Before(TabId),
    After(TabId),
    Side(Side),
}

/// What an allowed tab drop does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabPlan {
    /// `Workspace::move_tab(tab, to)`: `to` is the index once the tab is taken out.
    Move { tab: TabId, to: usize },
    /// `LibraryView::place_in_split(tab, side)` on the Split View tab `split`.
    Place {
        tab: TabId,
        split: TabId,
        side: Side,
    },
}

impl TabPlan {
    pub fn label(&self) -> String {
        match self {
            TabPlan::Move { .. } => "Move the tab here".into(),
            TabPlan::Place {
                side: Side::Left, ..
            } => "Show in the left side of Split View".into(),
            TabPlan::Place {
                side: Side::Right, ..
            } => "Show in the right side of Split View".into(),
        }
    }
}

/// The one decision for a tab dropped on `target`. `shown_split` is the Split View tab shown
/// now (its panes are the only side targets drawn). Reordering stays within the pinned or the
/// unpinned tabs; a side takes a PDF tab only (the same PDF as the other side is allowed: two
/// places of one paper).
pub fn resolve_tab_drop(
    workspace: &Workspace,
    dragged: TabId,
    target: TabTarget,
    shown_split: Option<TabId>,
) -> Resolution<TabPlan> {
    let tabs = workspace.tabs();
    let Some(from) = tabs.iter().position(|t| t.id == dragged) else {
        return Resolution::Refused(Refusal::TabGone);
    };
    let (anchor, after) = match target {
        TabTarget::Side(side) => {
            let Some(split) = shown_split.filter(|s| workspace.tab(*s).is_some()) else {
                return Resolution::Refused(Refusal::TabGone);
            };
            if split == dragged {
                return Resolution::Refused(Refusal::IsSplit);
            }
            if !matches!(tabs[from].object, ObjectRef::Pdf(_)) {
                return Resolution::Refused(Refusal::NotPdf);
            }
            return Resolution::Allowed(TabPlan::Place {
                tab: dragged,
                split,
                side,
            });
        }
        TabTarget::Before(t) => (t, false),
        TabTarget::After(t) => (t, true),
    };
    let Some(at) = tabs.iter().position(|t| t.id == anchor) else {
        return Resolution::Refused(Refusal::TabGone);
    };
    let pinned = tabs[from].pinned;
    if tabs[at].pinned != pinned {
        return Resolution::Refused(Refusal::PinnedGroup { pinned });
    }
    let mut to = at + usize::from(after);
    if from < to {
        to -= 1;
    }
    if to == from {
        return Resolution::Refused(Refusal::SameSpot);
    }
    Resolution::Allowed(TabPlan::Move { tab: dragged, to })
}

/// "Move Tab Left / Right" (keys, palette and the tab menu): one place within its group.
pub fn tab_step(workspace: &Workspace, tab: TabId, right: bool) -> Resolution<TabPlan> {
    let tabs = workspace.tabs();
    let Some(from) = tabs.iter().position(|t| t.id == tab) else {
        return Resolution::Refused(Refusal::TabGone);
    };
    let neighbour = if right {
        tabs.get(from + 1)
    } else {
        from.checked_sub(1).and_then(|i| tabs.get(i))
    };
    match neighbour {
        Some(n) if n.pinned == tabs[from].pinned => Resolution::Allowed(TabPlan::Move {
            tab,
            to: if right { from + 1 } else { from - 1 },
        }),
        _ => Resolution::Refused(Refusal::Edge { left: !right }),
    }
}

// ---- files from the operating system --------------------------------------------------------

/// Files dropped on the window go to Add Papers (#92), which reads them locally and shows the
/// review; nothing is copied, moved or sent until it is confirmed there. Refused here when Add
/// Papers would refuse them anyway (its reason), or while it is busy.
pub fn resolve_files(paths: &[DroppedPath], add_busy: bool) -> Resolution<FileRoute> {
    if add_busy {
        return Resolution::Refused(Refusal::AddBusy);
    }
    match route_files(paths) {
        FileRoute::Rejected(reason) => Resolution::Refused(Refusal::Files(reason)),
        route => Resolution::Allowed(route),
    }
}

/// The hover text of an allowed file drop.
pub fn files_label(route: &FileRoute) -> String {
    let what = match route {
        FileRoute::Pdfs(p) if p.len() == 1 => "1 PDF".to_string(),
        FileRoute::Pdfs(p) => format!("{} PDFs", p.len()),
        FileRoute::Folder(_) => "a folder".into(),
        FileRoute::Bibliography { .. } => "a bibliography file".into(),
        FileRoute::Rejected(_) => "files".into(),
    };
    format!("Review {what} in Add Papers (nothing is saved until you confirm)")
}

// ---- the drag's life ------------------------------------------------------------------------

/// What is being dragged (for the status line and the drag image).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DragKind {
    /// Boxed: what is known about the papers (the list's rows) is large.
    Papers(Box<PaperPayload>),
    Tab(TabId),
    Files(usize),
}

/// How a drag ended, as the status line reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragEnd {
    /// Dropped on an allowed target: its operation ran (and reports for itself).
    Dropped,
    /// Dropped on a target that refused it: nothing changed.
    Refused,
    /// Esc, or released where nothing takes it: nothing changed.
    Cancelled,
}

/// The drag in progress, from its start to its drop or cancel. One at a time (the pointer).
#[derive(Debug, Default)]
pub struct DragTracker {
    serial: u64,
    active: Option<(u64, DragKind)>,
}

impl DragTracker {
    /// A drag started: what it carries is fixed from now on. Returns its serial.
    pub fn start(&mut self, kind: DragKind) -> u64 {
        self.serial += 1;
        self.active = Some((self.serial, kind));
        self.serial
    }
    pub fn active(&self) -> Option<&DragKind> {
        self.active.as_ref().map(|(_, k)| k)
    }
    pub fn serial(&self) -> Option<u64> {
        self.active.as_ref().map(|(s, _)| *s)
    }
    /// A target took the drop: the drag is over, whatever the target decides. The kind is
    /// what was carried since the start (None: no drag of ours was active).
    pub fn drop(&mut self) -> Option<DragKind> {
        self.active.take().map(|(_, k)| k)
    }
    /// Esc during the drag.
    pub fn cancel(&mut self) -> Option<DragKind> {
        self.active.take().map(|(_, k)| k)
    }
    /// After each frame's events: a drag of ours that the pointer no longer carries ended
    /// without a drop (released outside any target, or the window lost it): cancelled.
    pub fn settle(&mut self, pointer_dragging: bool) -> Option<DragKind> {
        if pointer_dragging {
            return None;
        }
        self.cancel()
    }
}

/// The status line when a drag starts.
pub fn start_text(kind: &DragKind) -> String {
    match kind {
        DragKind::Papers(p) => format!(
            "Dragging {}: drop on a collection or a tag to add it (Esc cancels)",
            papers(p.papers.len())
        ),
        DragKind::Tab(_) => {
            "Dragging a tab: drop it between tabs, or on a side of a Split View (Esc cancels)"
                .into()
        }
        DragKind::Files(n) => format!(
            "Dragging {n} file{}: drop to review them in Add Papers",
            if *n == 1 { "" } else { "s" }
        ),
    }
}

/// The status line when a drag ends without running anything.
pub fn end_text(end: DragEnd, refusal: Option<&Refusal>) -> String {
    match (end, refusal) {
        (DragEnd::Refused, Some(r)) => {
            format!("{}. Nothing changed", r.text().trim_end_matches('.'))
        }
        (DragEnd::Dropped, _) => String::new(),
        _ => "Drag cancelled. Nothing changed".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::{OpenMode, PdfRef, Scope};
    use cm_protocol::domain::{AttachmentId, Collection, Tag, TagKey};
    use cm_protocol::library::ServiceError;
    use uuid::Uuid;

    fn p(n: u128) -> PaperId {
        PaperId(Uuid::from_u128(n))
    }
    fn c(n: u128) -> CollectionId {
        CollectionId(Uuid::from_u128(100 + n))
    }
    fn t(n: u128) -> TagId {
        TagId(Uuid::from_u128(200 + n))
    }
    fn org() -> Organization {
        let collection = |n: u128, name: &str| Collection {
            id: c(n),
            name: name.into(),
            parent: None,
            sort_order: 0,
        };
        let tag = |n: u128, name: &str| Tag {
            id: t(n),
            name: name.into(),
            key: TagKey::new(name).unwrap(),
            color: None,
        };
        Organization {
            collections: vec![collection(1, "Reading list"), collection(2, "Thesis")],
            tags: vec![tag(1, "battery"), tag(2, "ml")],
            ..Default::default()
        }
    }
    fn rows(ids: &[u128]) -> HashSet<PaperId> {
        ids.iter().map(|n| p(*n)).collect()
    }
    fn payload(ids: &[u128], known: Known) -> PaperPayload {
        PaperPayload::of(&ids.iter().map(|n| p(*n)).collect::<Vec<_>>(), known)
    }
    fn plan(r: Resolution<FilingPlan>) -> FilingPlan {
        match r {
            Resolution::Allowed(plan) => plan,
            Resolution::Refused(r) => panic!("refused: {}", r.text()),
        }
    }
    fn refused<P: std::fmt::Debug>(r: Resolution<P>) -> Refusal {
        match r {
            Resolution::Refused(r) => r,
            Resolution::Allowed(p) => panic!("allowed: {p:?}"),
        }
    }

    #[test]
    fn a_drag_carries_the_selection_it_started_on_in_list_order() {
        let selection = [p(3), p(1), p(3), p(7)];
        let drag = PaperPayload::snapshot(p(1), &selection, Known::default());
        assert_eq!(
            drag.papers,
            vec![p(3), p(1), p(7)],
            "list order, no repeats"
        );
        // A row outside the selection drags alone, the selection untouched.
        let one = PaperPayload::snapshot(p(9), &selection, Known::default());
        assert_eq!(one.papers, vec![p(9)]);
        // The snapshot is a value: changing the selection afterwards changes nothing.
        let mut later = selection.to_vec();
        later.clear();
        assert_eq!(drag.papers.len(), 3);
    }

    #[test]
    fn papers_dropped_on_a_collection_or_tag_are_added_with_a_count() {
        let o = org();
        let into = plan(resolve_papers(
            &payload(&[1, 2, 3], Known::default()),
            PaperTarget::Collection(c(1)),
            &o,
            None,
        ));
        assert_eq!(into.op, FilingOp::Collection(c(1)));
        assert_eq!(into.papers, vec![p(1), p(2), p(3)]);
        assert_eq!(into.label(), "Add 3 papers to Reading list");
        let tag = plan(resolve_papers(
            &payload(&[4], Known::default()),
            PaperTarget::Tag(t(1)),
            &o,
            None,
        ));
        assert_eq!(tag.label(), "Tag 1 paper #battery");
        assert!(matches!(
            tag.op.request(p(4), true),
            OrganizationRequest::TagMember(x, y, true) if x == p(4) && y == t(1)
        ));
    }

    #[test]
    fn known_members_are_counted_and_a_drop_that_changes_nothing_is_refused() {
        let o = org();
        // Dragged out of Reading list's own list: every row is in it.
        let from_reading = Known {
            rows: rows(&[1, 2]),
            collection: Some(c(1)),
            ..Default::default()
        };
        let same = refused(resolve_papers(
            &payload(&[1, 2], from_reading.clone()),
            PaperTarget::Collection(c(1)),
            &o,
            None,
        ));
        assert_eq!(same.text(), "All 2 papers are already in Reading list");
        // Onto another collection: nothing known.
        let other = plan(resolve_papers(
            &payload(&[1, 2], from_reading),
            PaperTarget::Collection(c(2)),
            &o,
            None,
        ));
        assert_eq!(other.already, 0);
        // The Inspector's paper is known to be in Thesis and to have #ml: counted, still sent
        // (each step re-reads before adding).
        let loaded = Known {
            paper: Some((p(2), vec![c(2)], vec![t(2)])),
            ..Default::default()
        };
        let mixed = plan(resolve_papers(
            &payload(&[1, 2, 3], loaded.clone()),
            PaperTarget::Collection(c(2)),
            &o,
            None,
        ));
        assert_eq!((mixed.papers.len(), mixed.already), (3, 1));
        assert_eq!(mixed.label(), "Add 2 papers to Thesis · 1 already in it");
        let tagged = plan(resolve_papers(
            &payload(&[1, 2, 3], loaded.clone()),
            PaperTarget::Tag(t(2)),
            &o,
            None,
        ));
        assert_eq!(tagged.label(), "Tag 2 papers #ml · 1 already has it");
        let one = refused(resolve_papers(
            &payload(&[2], loaded),
            PaperTarget::Tag(t(2)),
            &o,
            None,
        ));
        assert_eq!(one.text(), "This paper already has #ml");
        // A list filtered by tags ("match all"): every row has them.
        let all_tagged = Known {
            rows: rows(&[5, 6]),
            tags: vec![t(1), t(2)],
            ..Default::default()
        };
        assert!(matches!(
            refused(resolve_papers(
                &payload(&[5, 6], all_tagged),
                PaperTarget::Tag(t(1)),
                &o,
                None
            )),
            Refusal::AlreadyAll { count: 2, .. }
        ));
    }

    #[test]
    fn invalid_targets_and_sources_are_refused_with_a_reason() {
        let o = org();
        let two = payload(&[1, 2], Known::default());
        let smart = SmartCollectionId(Uuid::from_u128(300));
        assert_eq!(
            refused(resolve_papers(&two, PaperTarget::Smart(smart), &o, None)),
            Refusal::Smart
        );
        assert_eq!(
            Refusal::Smart.text(),
            DisabledReason::SmartMembership.text(),
            "the #96 reason, word for word"
        );
        assert_eq!(
            refused(resolve_papers(&two, PaperTarget::Trash, &o, None)),
            Refusal::Trash
        );
        assert_eq!(
            refused(resolve_papers(&two, PaperTarget::Library, &o, None)),
            Refusal::Library
        );
        // Deleted since the tree was drawn.
        assert_eq!(
            refused(resolve_papers(
                &two,
                PaperTarget::Collection(c(9)),
                &o,
                None
            )),
            Refusal::Missing
        );
        assert_eq!(
            refused(resolve_papers(&two, PaperTarget::Tag(t(9)), &o, None)),
            Refusal::Missing
        );
        // Out of the Trash, nothing, or while another change runs.
        let trash = PaperPayload::of(
            &[p(1)],
            Known {
                trashed: rows(&[1]),
                ..Default::default()
            },
        );
        assert_eq!(
            refused(resolve_papers(
                &trash,
                PaperTarget::Collection(c(1)),
                &o,
                None
            )),
            Refusal::FromTrash
        );
        assert_eq!(
            refused(resolve_papers(
                &payload(&[], Known::default()),
                PaperTarget::Tag(t(1)),
                &o,
                None
            )),
            Refusal::NoPapers
        );
        let busy = refused(resolve_papers(
            &two,
            PaperTarget::Collection(c(1)),
            &o,
            Some("Moved to Trash:"),
        ));
        assert_eq!(busy.text(), "Wait until “Moved to Trash” finishes");
        // A smart collection is refused before anything else (even out of the Trash).
        assert_eq!(
            refused(resolve_papers(&trash, PaperTarget::Smart(smart), &o, None)),
            Refusal::Smart
        );
    }

    #[test]
    fn list_facts_hold_only_for_the_list_rows_and_the_trash_comes_from_each_paper() {
        // PR #126 review: a list filtered by #battery is hidden behind a PDF tab whose paper
        // (p9, the Inspector's) is not in it and lacks #battery; the list's Trash is hidden the
        // same way. The paper is judged by its own loaded state, the rows by the list.
        let o = org();
        let tagged_list = Known {
            rows: rows(&[1, 2]),
            tags: vec![t(1)],
            collection: Some(c(1)),
            paper: Some((p(9), vec![c(2)], vec![t(2)])),
            ..Default::default()
        };
        // The Inspector's Tag menu on p9: "Add #battery" is allowed and adds it.
        let inspector = plan(resolve_papers(
            &payload(&[9], tagged_list.clone()),
            PaperTarget::Tag(t(1)),
            &o,
            None,
        ));
        assert_eq!(
            (inspector.papers.clone(), inspector.already),
            (vec![p(9)], 0)
        );
        assert_eq!(inspector.label(), "Tag 1 paper #battery");
        // Nor is it taken to be in the list's collection; its own memberships still count.
        assert_eq!(
            plan(resolve_papers(
                &payload(&[9], tagged_list.clone()),
                PaperTarget::Collection(c(1)),
                &o,
                None
            ))
            .already,
            0
        );
        assert!(matches!(
            refused(resolve_papers(
                &payload(&[9], tagged_list.clone()),
                PaperTarget::Tag(t(2)),
                &o,
                None
            )),
            Refusal::AlreadyAll { count: 1, .. }
        ));
        // The list's own rows keep the inherited fact: refused, every row has it already.
        assert_eq!(
            refused(resolve_papers(
                &payload(&[1, 2], tagged_list.clone()),
                PaperTarget::Tag(t(1)),
                &o,
                None
            ))
            .text(),
            "All 2 papers already have #battery"
        );
        // A row with the outside paper: only the row is counted.
        let mixed = plan(resolve_papers(
            &payload(&[1, 9], tagged_list),
            PaperTarget::Tag(t(1)),
            &o,
            None,
        ));
        assert_eq!(mixed.label(), "Tag 1 paper #battery · 1 already has it");
        // Hidden Trash list: its rows are trashed, the PDF tab's paper is not.
        let trash_list = Known {
            rows: rows(&[1, 2]),
            trashed: rows(&[1, 2]),
            ..Default::default()
        };
        let outside = PaperPayload::of(&[p(9)], trash_list.clone());
        assert!(!outside.trash);
        assert_eq!(
            plan(resolve_papers(&outside, PaperTarget::Tag(t(1)), &o, None)).papers,
            vec![p(9)]
        );
        let binned = PaperPayload::snapshot(p(2), &[p(1), p(2)], trash_list.clone());
        assert!(binned.trash);
        assert_eq!(
            refused(resolve_papers(&binned, PaperTarget::Tag(t(1)), &o, None)),
            Refusal::FromTrash
        );
        // One trashed paper among them refuses the drop.
        assert_eq!(
            refused(resolve_papers(
                &PaperPayload::of(&[p(9), p(1)], trash_list),
                PaperTarget::Collection(c(1)),
                &o,
                None
            )),
            Refusal::FromTrash
        );
    }

    fn report(total: usize, changed: &[bool], error: Option<ServiceError>) -> BulkReport {
        BulkReport {
            total,
            done: changed.len(),
            error,
            changed: changed.to_vec(),
        }
    }

    #[test]
    fn a_run_reports_added_already_and_a_partial_failure_and_undoes_only_what_it_added() {
        let plan = FilingPlan {
            op: FilingOp::Collection(c(1)),
            name: "Reading list".into(),
            papers: vec![p(1), p(2), p(3), p(4), p(5)],
            already: 0,
        };
        let all = report(5, &[true, false, true, true, true], None);
        assert_eq!(
            filing_summary(&plan, &all),
            "Added 4 papers to Reading list (1 already in it)"
        );
        assert_eq!(
            filing_undo(&plan, &all),
            Some(vec![p(1), p(3), p(4), p(5)]),
            "the paper that already was in it stays"
        );
        // Stopped at the 4th paper: the 5th was not tried.
        let partial = report(5, &[true, false, true], Some(ServiceError::NotFound));
        let text = filing_summary(&plan, &partial);
        assert!(
            text.starts_with(
                "Added 2 of 5 papers to Reading list (1 already in it); stopped at paper 4:"
            ),
            "{text}"
        );
        assert!(text.ends_with("; 1 paper not tried"), "{text}");
        assert_eq!(filing_undo(&plan, &partial), Some(vec![p(1), p(3)]));
        // Nothing new: no Undo.
        let none = report(5, &[false; 5], None);
        assert_eq!(
            filing_summary(&plan, &none),
            "Nothing changed: 5 papers already in Reading list"
        );
        assert_eq!(filing_undo(&plan, &none), None);
        // Failing on the first paper: nothing to undo.
        let first = report(2, &[], Some(ServiceError::Unavailable));
        assert!(filing_summary(&plan, &first).contains("Added 0 of 2 papers"));
        assert_eq!(filing_undo(&plan, &first), None);
        let tag = FilingPlan {
            op: FilingOp::Tag(t(1)),
            name: "battery".into(),
            papers: vec![p(1), p(2)],
            already: 0,
        };
        assert_eq!(
            filing_summary(&tag, &report(2, &[true, false], None)),
            "Tagged 1 paper #battery (1 already had it)"
        );
        assert_eq!(undo_verb(tag.op, "battery"), "Removed #battery from");
        assert_eq!(
            undo_verb(plan.op, "Reading list"),
            "Removed from Reading list:"
        );
    }

    fn pdf(n: u128) -> ObjectRef {
        ObjectRef::Pdf(PdfRef {
            paper: p(n),
            attachment: AttachmentId(Uuid::from_u128(500 + n)),
        })
    }
    /// Library, Collection 1, PDF 1, PDF 2 (ids in order).
    fn strip() -> (Workspace, Vec<TabId>) {
        let mut w = Workspace::default();
        w.open(ObjectRef::List(Scope::Collection(c(1))), OpenMode::NewTab)
            .unwrap();
        w.open(pdf(1), OpenMode::NewTab).unwrap();
        w.open(pdf(2), OpenMode::NewTab).unwrap();
        let ids = w.tabs().iter().map(|t| t.id).collect();
        (w, ids)
    }
    fn apply(w: &mut Workspace, r: Resolution<TabPlan>) {
        match r {
            Resolution::Allowed(TabPlan::Move { tab, to }) => w.move_tab(tab, to).unwrap(),
            other => panic!("{other:?}"),
        }
    }
    fn order(w: &Workspace) -> Vec<TabId> {
        w.tabs().iter().map(|t| t.id).collect()
    }

    #[test]
    fn tabs_drop_before_or_after_another_tab() {
        let (mut w, ids) = strip();
        // The last tab before the first one.
        let r = resolve_tab_drop(&w, ids[3], TabTarget::Before(ids[0]), None);
        assert_eq!(r, Resolution::Allowed(TabPlan::Move { tab: ids[3], to: 0 }));
        apply(&mut w, r);
        assert_eq!(order(&w), vec![ids[3], ids[0], ids[1], ids[2]]);
        // The first one after the last one (index counted once it is taken out).
        let r = resolve_tab_drop(&w, ids[3], TabTarget::After(ids[2]), None);
        apply(&mut w, r);
        assert_eq!(order(&w), ids);
        // Onto its own place, or the edge next to it: nothing would change.
        for target in [
            TabTarget::Before(ids[1]),
            TabTarget::After(ids[1]),
            TabTarget::After(ids[0]),
            TabTarget::Before(ids[2]),
        ] {
            assert_eq!(
                resolve_tab_drop(&w, ids[1], target, None),
                Resolution::Refused(Refusal::SameSpot),
                "{target:?}"
            );
        }
        // A closed tab.
        let gone = TabId(999);
        assert_eq!(
            resolve_tab_drop(&w, gone, TabTarget::Before(ids[0]), None),
            Resolution::Refused(Refusal::TabGone)
        );
        assert_eq!(
            resolve_tab_drop(&w, ids[0], TabTarget::Before(gone), None),
            Resolution::Refused(Refusal::TabGone)
        );
    }

    #[test]
    fn pinned_and_unpinned_tabs_stay_in_their_groups() {
        let (mut w, ids) = strip();
        w.set_pinned(ids[2], true).unwrap();
        // Pinned now first: [2], then 0, 1, 3.
        assert_eq!(
            resolve_tab_drop(&w, ids[3], TabTarget::Before(ids[2]), None),
            Resolution::Refused(Refusal::PinnedGroup { pinned: false })
        );
        assert_eq!(
            resolve_tab_drop(&w, ids[2], TabTarget::After(ids[3]), None),
            Resolution::Refused(Refusal::PinnedGroup { pinned: true })
        );
        // The keys: one step within the group, refused at its edges.
        assert_eq!(
            tab_step(&w, ids[0], false),
            Resolution::Refused(Refusal::Edge { left: true }),
            "the first unpinned tab cannot pass the pinned one"
        );
        assert_eq!(
            tab_step(&w, ids[2], true),
            Resolution::Refused(Refusal::Edge { left: false })
        );
        assert_eq!(
            tab_step(&w, ids[3], true),
            Resolution::Refused(Refusal::Edge { left: false })
        );
        let r = tab_step(&w, ids[3], false);
        apply(&mut w, r);
        assert_eq!(order(&w), vec![ids[2], ids[0], ids[3], ids[1]]);
    }

    #[test]
    fn a_pdf_tab_drops_on_a_side_of_the_split_shown() {
        let (mut w, ids) = strip();
        let (ObjectRef::Pdf(a), ObjectRef::Pdf(b)) = (pdf(1), pdf(2)) else {
            unreachable!()
        };
        let split = w.open_split(a, b, Default::default()).unwrap();
        let place = resolve_tab_drop(&w, ids[2], TabTarget::Side(Side::Right), Some(split));
        assert_eq!(
            place,
            Resolution::Allowed(TabPlan::Place {
                tab: ids[2],
                split,
                side: Side::Right
            }),
            "the same PDF as the other side: two places of one paper"
        );
        assert_eq!(
            resolve_tab_drop(&w, ids[1], TabTarget::Side(Side::Left), Some(split)),
            Resolution::Refused(Refusal::NotPdf)
        );
        assert_eq!(
            resolve_tab_drop(&w, split, TabTarget::Side(Side::Left), Some(split)),
            Resolution::Refused(Refusal::IsSplit)
        );
        assert_eq!(
            resolve_tab_drop(&w, ids[2], TabTarget::Side(Side::Left), None),
            Resolution::Refused(Refusal::TabGone)
        );
    }

    #[test]
    fn files_go_to_the_add_review_or_are_refused_like_it_would() {
        let file = |name: &str| DroppedPath {
            path: name.into(),
            is_dir: false,
        };
        let pdfs = [file("/srv/a.pdf"), file("/srv/b.PDF")];
        let Resolution::Allowed(route) = resolve_files(&pdfs, false) else {
            panic!()
        };
        assert_eq!(
            files_label(&route),
            "Review 2 PDFs in Add Papers (nothing is saved until you confirm)"
        );
        let Resolution::Allowed(route) = resolve_files(&[file("/srv/x.ris")], false) else {
            panic!()
        };
        assert!(files_label(&route).contains("a bibliography file"));
        assert!(matches!(
            resolve_files(&[file("/srv/notes.docx")], false),
            Resolution::Refused(Refusal::Files(r)) if r.contains("only PDFs")
        ));
        assert_eq!(
            resolve_files(&pdfs, true),
            Resolution::Refused(Refusal::AddBusy)
        );
    }

    #[test]
    fn a_drag_starts_ends_once_and_a_cancel_changes_nothing() {
        let mut d = DragTracker::default();
        assert_eq!(d.settle(false), None, "no drag of ours");
        let kind = DragKind::Papers(Box::new(payload(&[1, 2], Known::default())));
        let first = d.start(kind.clone());
        assert_eq!(
            start_text(&kind),
            "Dragging 2 papers: drop on a collection or a tag to add it (Esc cancels)"
        );
        assert_eq!(d.settle(true), None, "still dragging");
        assert_eq!(d.drop(), Some(kind.clone()));
        assert_eq!(
            d.settle(false),
            None,
            "a dropped drag is not also cancelled"
        );
        assert_eq!(d.drop(), None, "dropped once");
        // Released outside any target.
        let second = d.start(DragKind::Tab(TabId(1)));
        assert!(second > first);
        assert_eq!(d.settle(false), Some(DragKind::Tab(TabId(1))));
        assert_eq!(d.active(), None);
        // Esc.
        d.start(DragKind::Files(2));
        assert_eq!(d.cancel(), Some(DragKind::Files(2)));
        assert_eq!(d.settle(false), None);
        assert_eq!(
            end_text(DragEnd::Cancelled, None),
            "Drag cancelled. Nothing changed"
        );
        assert_eq!(
            end_text(DragEnd::Refused, Some(&Refusal::Trash)),
            "Dropping never deletes papers: use Move to Trash to delete them. Nothing changed"
        );
        // A reason that ends a sentence of its own is not given a second full stop.
        assert_eq!(
            end_text(
                DragEnd::Refused,
                Some(&Refusal::Files("x.txt: not here.".into()))
            ),
            "x.txt: not here. Nothing changed"
        );
    }
}
