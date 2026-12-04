//! #94 (M6-11) the view state of a PDF tab and the PDF workspace rules that do not need GPUI:
//! the page, zoom and rotation a tab shows, its own page history (Back / Forward inside the
//! document, separate from the app-wide [`super::History`]), the outline's "current section"
//! and Focus mode. Design: `docs/ADR/application-shell.md` §22.
//!
//! Numbers only: a saved PDF tab never stores text, titles or paths, so it stays within the
//! "IDs only" rule of `ui-session.json` (ADR §6.5).
use super::TabId;
use serde::{Deserialize, Serialize};

/// Page-history entries kept on each side (older entries are dropped first).
pub const MAX_PAGE_HISTORY: usize = 50;
/// Largest page index read back from a saved tab (a clamp, not a document limit: the viewer
/// clamps again to the document once its page count is known).
pub const MAX_SAVED_PAGE: u32 = 100_000;
/// Zoom range of a saved tab, in percent (the viewer's `MIN_SCALE` / `MAX_SCALE`).
pub const MIN_ZOOM_PERCENT: u16 = 25;
pub const MAX_ZOOM_PERCENT: u16 = 400;

/// How a PDF tab is zoomed. Fit modes follow the pane; a percentage is fixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PdfZoom {
    #[default]
    FitWidth,
    FitPage,
    Percent(u16),
}

impl PdfZoom {
    /// A scale (1.0 = 100 %) as a saved zoom, rounded to whole percent and clamped.
    pub fn from_scale(scale: f32) -> Self {
        let percent = if scale.is_finite() {
            (scale * 100.0).round()
        } else {
            100.0
        };
        PdfZoom::Percent(
            (percent.clamp(f32::from(MIN_ZOOM_PERCENT), f32::from(MAX_ZOOM_PERCENT))) as u16,
        )
    }
    pub fn scale(self) -> Option<f32> {
        match self {
            PdfZoom::Percent(p) => Some(f32::from(p) / 100.0),
            _ => None,
        }
    }
    fn sanitized(self) -> Self {
        match self {
            PdfZoom::Percent(p) => PdfZoom::Percent(p.clamp(MIN_ZOOM_PERCENT, MAX_ZOOM_PERCENT)),
            other => other,
        }
    }
}

/// Back / Forward over the pages a PDF tab *jumped* to: the outline, the page field, first /
/// last page, search hits, find matches, annotations and `paper://` links. Turning pages one
/// by one and scrolling are not steps. Each tab has its own (two tabs on one PDF do not
/// share it), and it never enters the app-wide history (ADR §4, §6.4).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageHistory {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    back: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    forward: Vec<u32>,
}

impl PageHistory {
    pub fn is_empty(&self) -> bool {
        self.back.is_empty() && self.forward.is_empty()
    }
    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }
    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }
    /// The pages Back would visit, nearest first (for a tooltip or tests).
    pub fn back_pages(&self) -> impl Iterator<Item = u32> + '_ {
        self.back.iter().rev().copied()
    }
    pub fn forward_pages(&self) -> impl Iterator<Item = u32> + '_ {
        self.forward.iter().rev().copied()
    }
    /// A jump from page `from` to page `to`. Jumping to the page already shown is not a step;
    /// a new step drops the forward entries (as in the app-wide history). Returns whether a
    /// step was recorded.
    pub fn record(&mut self, from: u32, to: u32) -> bool {
        if from == to {
            return false;
        }
        if self.back.last() != Some(&from) {
            self.back.push(from);
            if self.back.len() > MAX_PAGE_HISTORY {
                self.back.remove(0);
            }
        }
        self.forward.clear();
        true
    }
    /// Back from `current`: the page to show, `current` moving to the forward side.
    pub fn back(&mut self, current: u32) -> Option<u32> {
        let page = self.back.pop()?;
        self.forward.push(current);
        if self.forward.len() > MAX_PAGE_HISTORY {
            self.forward.remove(0);
        }
        Some(page)
    }
    pub fn forward(&mut self, current: u32) -> Option<u32> {
        let page = self.forward.pop()?;
        self.back.push(current);
        if self.back.len() > MAX_PAGE_HISTORY {
            self.back.remove(0);
        }
        Some(page)
    }
    /// Back (or Forward) for a tab whose shown page may still be deferred (saved, not yet laid
    /// out): `deferred` is that page, `visible` the page the pane shows. The deferred page is
    /// consumed only when there is a page to go to (PR #121 review: a step with nothing on that
    /// side used to drop it, and the tab then opened at page 1).
    pub fn step_from(
        &mut self,
        forward: bool,
        deferred: &mut Option<u32>,
        visible: u32,
    ) -> Option<u32> {
        let available = if forward {
            self.can_go_forward()
        } else {
            self.can_go_back()
        };
        if !available {
            return None;
        }
        let current = deferred.take().unwrap_or(visible);
        if forward {
            self.forward(current)
        } else {
            self.back(current)
        }
    }
    fn sanitized(mut self) -> Self {
        for side in [&mut self.back, &mut self.forward] {
            if side.len() > MAX_PAGE_HISTORY {
                side.drain(..side.len() - MAX_PAGE_HISTORY);
            }
            for page in side.iter_mut() {
                *page = (*page).min(MAX_SAVED_PAGE);
            }
        }
        self
    }
}

/// #94 (PR #121 review) the page a Next / Previous Page turn goes to from the page the tab
/// shows (its deferred page while the pages are not laid out yet, else the page in view).
/// A turn is not a step of the page history.
pub fn turn_target(shown: u32, forward: bool) -> u32 {
    if forward {
        shown.saturating_add(1).min(MAX_SAVED_PAGE)
    } else {
        shown.saturating_sub(1)
    }
}

/// #94 (PR #121 review) every page move of a PDF tab (a turn, a jump, a history step) goes
/// through this. `count` is the document's page count, `None` before the first page
/// arrives. Known and with nothing deferred, the move happens now: the page to scroll to is
/// returned, clamped to the document. Otherwise it replaces the deferred page (clamped when
/// the count is known, else to the saved-page bound), which the viewer applies once the pages
/// are laid out, so a move made before the first render is not lost to the saved page.
pub fn move_page(deferred: &mut Option<u32>, count: Option<u32>, page: u32) -> Option<u32> {
    match count {
        Some(count) if deferred.is_none() => Some(page.min(count.saturating_sub(1))),
        Some(count) => {
            *deferred = Some(page.min(count.saturating_sub(1)));
            None
        }
        None => {
            *deferred = Some(page.min(MAX_SAVED_PAGE));
            None
        }
    }
}

/// What a PDF tab shows, kept while the tab is inactive (its pages are not rendered then)
/// and saved with the tab in `ui-session.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PdfView {
    /// Zero-based page at the top of the pane.
    #[serde(default)]
    pub page: u32,
    #[serde(default)]
    pub zoom: PdfZoom,
    /// Quarter turns clockwise chosen by the user (on top of the page's own rotation).
    #[serde(default)]
    pub turns: u8,
    #[serde(default, skip_serializing_if = "PageHistory::is_empty")]
    pub history: PageHistory,
}

impl PdfView {
    /// A view read back from a file: page, zoom, rotation and history within bounds.
    pub fn sanitized(self) -> Self {
        Self {
            page: self.page.min(MAX_SAVED_PAGE),
            zoom: self.zoom.sanitized(),
            turns: self.turns % 4,
            history: self.history.sanitized(),
        }
    }
    /// A jump while the tab is not drawn (PR #121 review: a pending jump of a tab that was
    /// left before its pages loaded): the page it shows next, a step of its page history.
    pub fn jump(&mut self, page: u32) {
        let to = page.min(MAX_SAVED_PAGE);
        self.history.record(self.page, to);
        self.page = to;
    }
    /// The default view (first page, fit width) is not worth writing.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// A page jump waiting for its PDF's pages (a hit, a link, an annotation, a find match,
/// first / last page right after opening). It belongs to the tab that asked (PR #121 review):
/// another tab on the same attachment — a duplicate — never takes it; if its own tab is left
/// before the pages load, the jump goes into that tab's saved view instead. #95 within a
/// Split View it belongs to one pane (`side`; a PDF tab's only pane is `Left`): both panes
/// may show the same attachment, and only the pane that asked takes the jump.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingJump {
    pub tab: TabId,
    pub side: super::split::Side,
    pub attachment: cm_protocol::domain::AttachmentId,
    pub page: u32,
}

impl PendingJump {
    /// Whether the viewer of pane `side` of `tab` showing `attachment` takes this jump.
    pub fn applies_to(
        &self,
        tab: TabId,
        side: super::split::Side,
        attachment: cm_protocol::domain::AttachmentId,
    ) -> bool {
        self.tab == tab && self.side == side && self.attachment == attachment
    }
}

/// What a PDF tab's action may act on (PR #121 review). The tab's own paper and the paper
/// loaded into the form (editor, annotation list and undo history) differ while that paper
/// loads or while another paper's unsaved edits hold the form. An action that only *names*
/// the PDF (a `paper://` link, citing it) takes the tab's paper and always runs; an action
/// that *writes* or reads the loaded paper's data (highlight, note, comment, colour, delete,
/// undo / redo of annotation changes) runs only once the loaded paper is the tab's, so it can
/// never touch another paper's annotations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfAction {
    Names,
    Writes,
}

/// The paper `action` may use in a PDF tab of `tab_paper`, with `loaded` the paper in the
/// form; `None`: not until that paper has loaded.
pub fn pdf_action_paper(
    action: PdfAction,
    tab_paper: cm_protocol::domain::PaperId,
    loaded: Option<cm_protocol::domain::PaperId>,
) -> Option<cm_protocol::domain::PaperId> {
    match action {
        PdfAction::Names => Some(tab_paper),
        PdfAction::Writes => (loaded == Some(tab_paper)).then_some(tab_paper),
    }
}

/// "Open PDF" waiting for its paper's attachment list (PR #121 review). It belongs to the
/// navigation that asked for it — the tab and the object it showed then — and is finished
/// only while that is still what the window shows (no route over it); a late reply never
/// takes the user away from where they went since.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingOpen {
    pub paper: cm_protocol::domain::PaperId,
    tab: TabId,
    object: super::ObjectRef,
}

impl PendingOpen {
    pub fn new(paper: cm_protocol::domain::PaperId, tab: TabId, object: super::ObjectRef) -> Self {
        Self { paper, tab, object }
    }
    /// Whether the window still shows the navigation that asked.
    pub fn still_wanted(&self, tab: TabId, object: &super::ObjectRef, route_shown: bool) -> bool {
        self.tab == tab && self.object == *object && !route_shown
    }
}

/// Focus mode (ADR §9): while on, a PDF tab hides every pane that is not the PDF (navigation,
/// outline, annotation sidebar). It belongs to the tab it was turned on in and ends when
/// another tab becomes active; it is never saved and never changes the saved pane state
/// (`SavedPanes`) or widths.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FocusMode {
    tab: Option<TabId>,
}

impl FocusMode {
    /// Whether the panes are hidden for `active` (the tab shown now).
    pub fn hides_panes(&self, active: TabId) -> bool {
        self.tab == Some(active)
    }
    /// Turn it on for `tab` (a PDF tab), or off when it is already on there. Returns whether
    /// it is on afterwards.
    pub fn toggle(&mut self, tab: TabId) -> bool {
        self.tab = if self.tab == Some(tab) {
            None
        } else {
            Some(tab)
        };
        self.tab.is_some()
    }
    pub fn exit(&mut self) -> bool {
        self.tab.take().is_some()
    }
    /// The active tab changed: focus mode ends unless it is still the same tab.
    pub fn follow(&mut self, active: TabId) {
        if self.tab.is_some_and(|t| t != active) {
            self.tab = None;
        }
    }
}

/// One outline (bookmark) entry as the viewer lists it: depth for indentation, and the page
/// it jumps to (`None`: an entry without a destination in this document, shown but inert).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineRow {
    pub title: String,
    pub depth: u8,
    pub page: Option<u32>,
}

/// The outline entry the reader is in: the last entry (in document order) whose page is at
/// or before `page`. Entries without a page are skipped. `None` before the first section.
pub fn current_section(rows: &[OutlineRow], page: u32) -> Option<usize> {
    let mut best: Option<(usize, u32)> = None;
    for (i, row) in rows.iter().enumerate() {
        let Some(p) = row.page else { continue };
        if p <= page && best.is_none_or(|(_, bp)| p >= bp) {
            best = Some((i, p));
        }
    }
    best.map(|(i, _)| i)
}

/// Whether a PDF tab may draw (and render pages) now. Only the active tab does: an inactive
/// PDF tab keeps its [`PdfView`] and nothing else, and restoring a session renders nothing
/// until a PDF tab is shown (ADR §6.5, #94).
pub fn renders(tab: TabId, active: TabId, route_shown: bool) -> bool {
    tab == active && !route_shown
}

/// #95 the panes that draw (and render pages) now: the active tab's panes (a PDF tab's one
/// pane, a Split View's two, the focused pane first) while no route covers it; nothing for
/// any other tab. Both panes of a split share one render cache and its budget.
pub fn rendering_panes(
    active: &super::Tab,
    route_shown: bool,
) -> Vec<(super::split::Side, super::PdfRef)> {
    if route_shown {
        return vec![];
    }
    active.panes()
}
