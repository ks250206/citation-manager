//! #95 (M6-12) Split View: two PDFs (two papers, or two places in one paper) side by side in
//! one tab (`ObjectRef::Split`). Everything here is GPUI-free: the per-pane view state that
//! is saved with the tab ([`SplitView`]), which pane has the keyboard and the form, scroll
//! sync between the panes ([`ScrollSync`]), which tab a new Split pairs the active PDF with
//! ([`partner`]), and which pane a PDF opened from elsewhere goes to ([`SplitView::side_showing`]).
//! Design: `docs/ADR/application-shell.md` §23.
//!
//! Numbers and IDs only: a saved Split keeps each side's page, zoom, rotation and page history
//! (the same [`PdfView`] a PDF tab keeps), the focused side and whether scrolling is synced.
use super::pdf::PdfView;
use super::{ObjectRef, PdfRef, Tab, TabId};
use cm_protocol::domain::PaperId;
use serde::{Deserialize, Serialize};

/// One pane of a Split View. A PDF tab has a single pane, which is `Left`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Side {
    #[default]
    Left,
    Right,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
    fn is_left(&self) -> bool {
        *self == Side::Left
    }
    /// Index for the two-element arrays below (`Left` 0, `Right` 1).
    pub fn index(self) -> usize {
        match self {
            Side::Left => 0,
            Side::Right => 1,
        }
    }
}

/// What a Split View tab shows of its two PDFs, kept while the tab is inactive and saved with
/// it in `ui-session.json` (`TabView::split`). Each side is a full [`PdfView`] (page, zoom,
/// rotation, page history), so a pane moves, zooms and goes back on its own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplitView {
    #[serde(default, skip_serializing_if = "PdfView::is_default")]
    pub left: PdfView,
    #[serde(default, skip_serializing_if = "PdfView::is_default")]
    pub right: PdfView,
    /// Scrolling one pane scrolls the other by the same number of pages (off by default).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sync: bool,
    /// The pane with the keyboard, the find bar, the annotation bar and the form (its paper
    /// is the one loaded, so annotation writes go to that pane's paper only).
    #[serde(default, skip_serializing_if = "Side::is_left")]
    pub focus: Side,
}

impl SplitView {
    pub fn side(&self, side: Side) -> &PdfView {
        match side {
            Side::Left => &self.left,
            Side::Right => &self.right,
        }
    }
    pub fn side_mut(&mut self, side: Side) -> &mut PdfView {
        match side {
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
        }
    }
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    /// A view read back from a file: each side within bounds.
    pub fn sanitized(self) -> Self {
        Self {
            left: self.left.sanitized(),
            right: self.right.sanitized(),
            ..self
        }
    }
    /// Which pane of the split `(left, right)` a PDF opened from elsewhere (a hit, a link, an
    /// annotation card, the sidebar) goes to: the focused pane when it shows `pdf`, else the
    /// other pane when that one does, else none (the PDF opens in its own tab). The match is
    /// by paper *and* attachment, so a pane never takes another paper's PDF.
    pub fn side_showing(&self, left: PdfRef, right: PdfRef, pdf: PdfRef) -> Option<Side> {
        let of = |side: Side| match side {
            Side::Left => left,
            Side::Right => right,
        };
        [self.focus, self.focus.other()]
            .into_iter()
            .find(|side| of(*side) == pdf)
    }
}

/// The PDF a pane of `object` shows (`None` for a side of anything that is not a split, except
/// a PDF tab's single `Left` pane).
pub fn pane_pdf(object: &ObjectRef, side: Side) -> Option<PdfRef> {
    match (object, side) {
        (ObjectRef::Pdf(pdf), Side::Left) => Some(*pdf),
        (ObjectRef::Split { left, .. }, Side::Left) => Some(*left),
        (ObjectRef::Split { right, .. }, Side::Right) => Some(*right),
        _ => None,
    }
}

impl Tab {
    /// The split view state of a Split tab (its default while nothing was saved yet).
    pub fn split_view(&self) -> Option<SplitView> {
        matches!(self.object, ObjectRef::Split { .. })
            .then(|| self.view.split.clone().unwrap_or_default())
    }
    /// The pane with the keyboard and the form: a Split tab's focused side, a PDF tab's only
    /// pane; `None` for other kinds.
    pub fn focused_pane(&self) -> Option<(Side, PdfRef)> {
        match &self.object {
            ObjectRef::Pdf(pdf) => Some((Side::Left, *pdf)),
            ObjectRef::Split { .. } => {
                let side = self.split_view().unwrap_or_default().focus;
                pane_pdf(&self.object, side).map(|pdf| (side, pdf))
            }
            _ => None,
        }
    }
    /// The panes this tab draws when shown, the focused one first.
    pub fn panes(&self) -> Vec<(Side, PdfRef)> {
        match self.focused_pane() {
            Some((side, pdf)) => {
                let other = pane_pdf(&self.object, side.other()).map(|p| (side.other(), p));
                std::iter::once((side, pdf)).chain(other).collect()
            }
            None => vec![],
        }
    }
    /// #95 (PR #122 review) what this tab shows, for deciding whether a workspace change
    /// re-enters the content: the tab, its object and its focused side. A change of the
    /// focused side alone (a PDF put into the other side of an unchanged split, Swap sides)
    /// is a change of what is shown: the form must follow the focused side's paper.
    pub fn shown_key(&self) -> ShownKey {
        ShownKey {
            tab: self.id,
            object: self.object.clone(),
            focus: self.focused_pane().map(|(side, _)| side),
        }
    }
    /// The object whose paper the form (details, annotations, undo) loads for this tab: the
    /// focused pane's PDF for a split (so writes reach that pane's paper only), else the tab's
    /// own object. Used wherever a single object decides "the paper of this tab".
    pub fn focus_object(&self) -> ObjectRef {
        match (&self.object, self.focused_pane()) {
            (ObjectRef::Split { .. }, Some((_, pdf))) => ObjectRef::Pdf(pdf),
            (object, _) => object.clone(),
        }
    }
}

/// #95 whether a pane of an open Split View tab shows `paper` (the panes that draw a paper's
/// annotations from its list last read while the form shows another paper).
pub fn split_shows(workspace: &super::Workspace, paper: PaperId) -> bool {
    workspace.tabs().iter().any(|t| {
        matches!(t.object, ObjectRef::Split { .. })
            && t.panes().iter().any(|(_, p)| p.paper == paper)
    })
}

/// See [`Tab::shown_key`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownKey {
    pub tab: TabId,
    pub object: ObjectRef,
    pub focus: Option<Side>,
}

/// #95 which open PDF tab "Split View" pairs the active PDF tab with: the most recently shown
/// *other* PDF tab that is still open (from the app-wide history, newest first), else nothing
/// (the split then shows the active PDF twice). Returns that tab and its PDF, so the new
/// split's right pane starts where that tab was.
pub fn partner(workspace: &super::Workspace, active: TabId) -> Option<(TabId, PdfRef)> {
    let current = workspace.tab(active)?;
    let ObjectRef::Pdf(mine) = current.object else {
        return None;
    };
    let open_other = |pdf: &PdfRef| {
        workspace
            .tabs()
            .iter()
            .find(|t| t.id != active && t.object == ObjectRef::Pdf(*pdf))
            .map(|t| (t.id, *pdf))
    };
    workspace
        .history()
        .entries()
        .iter()
        .rev()
        .filter_map(|o| match o {
            ObjectRef::Pdf(pdf) if *pdf != mine => Some(pdf),
            _ => None,
        })
        .find_map(open_other)
        .or_else(|| {
            // Open but never in the history (restored tabs): the nearest one to the right,
            // then to the left.
            let tabs = workspace.tabs();
            let at = tabs.iter().position(|t| t.id == active)?;
            tabs[at + 1..]
                .iter()
                .chain(tabs[..at].iter().rev())
                .find_map(|t| match t.object {
                    ObjectRef::Pdf(pdf) if pdf != mine => Some((t.id, pdf)),
                    _ => None,
                })
        })
}

/// Scroll sync between the two panes of a split. Positions are in pages (page index plus the
/// fraction of that page above the top of the pane), so the panes follow each other page for
/// page whatever their zoom or page sizes. Sync is relative: turning it on keeps the panes'
/// current offset (page 3 of one paper beside page 7 of the other stays four pages apart).
///
/// The host calls [`ScrollSync::follow`] once per frame with both panes' positions (`None`
/// while a pane is not laid out or still waits for its saved page); when exactly one pane
/// moved, it returns where the other pane goes. A pane moved by sync is not read as a move of
/// its own on the next frame ([`ScrollSync::follow`] re-reads it as settled), so a clamped
/// scroll at the end of a document never moves the leader back.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ScrollSync {
    last: [Option<f32>; 2],
    settling: [bool; 2],
}

/// Moves smaller than this (in pages) are not a scroll (layout rounding).
pub const SYNC_EPSILON: f32 = 0.002;

impl ScrollSync {
    /// Forget the recorded positions (another tab, the panes were rebuilt, sync turned on).
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    /// One frame: `now` are the panes' positions, `pages` their page counts (to clamp the
    /// target), `on` whether sync is on. Returns the pane to move and its new position.
    pub fn follow(
        &mut self,
        now: [Option<f32>; 2],
        pages: [u32; 2],
        on: bool,
    ) -> Option<(Side, f32)> {
        let last = self.last;
        let settling = self.settling;
        self.last = now;
        self.settling = [false, false];
        if !on {
            return None;
        }
        let moved = |i: usize| match (last[i], now[i]) {
            (Some(a), Some(b)) if !settling[i] => (b - a).abs() > SYNC_EPSILON,
            _ => false,
        };
        let leader = match (moved(0), moved(1)) {
            (true, false) => Side::Left,
            (false, true) => Side::Right,
            // Neither moved, or both did (a resize, both jumped): nothing to follow.
            _ => return None,
        };
        let (l, f) = (leader.index(), leader.other().index());
        // A follower that was not laid out on the last frame has just arrived at its own
        // (saved or deferred) page: it is not moved on its first frame.
        let (Some(from), Some(to), Some(_), Some(follower)) = (last[l], now[l], last[f], now[f])
        else {
            return None;
        };
        let target = sync_target(from, to, follower, pages[f]);
        if (target - follower).abs() <= SYNC_EPSILON {
            return None;
        }
        self.last[f] = Some(target);
        self.settling[f] = true;
        Some((leader.other(), target))
    }
}

/// Where the follower goes when the leader moved from `from` to `to` (pages): by the same
/// number of pages, within `[0, pages]`.
pub fn sync_target(from: f32, to: f32, follower: f32, pages: u32) -> f32 {
    let target = follower + (to - from);
    if target.is_finite() {
        target.clamp(0.0, pages as f32)
    } else {
        follower
    }
}
