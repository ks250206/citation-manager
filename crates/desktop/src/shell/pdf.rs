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
    /// The default view (first page, fit width) is not worth writing.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// The last PDF view the session save was scheduled for (PR #121 review): scrolling, page
/// turns, zoom, rotation and page-history steps change the view while the tab stays shown,
/// and each *different* view (not each scrolled pixel) schedules one debounced save, so a quit
/// without a tab switch still restores the page and zoom the reader left.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SavedViewTracker {
    last: PdfView,
}

impl SavedViewTracker {
    /// Start from the view the tab was restored or opened with (already saved).
    pub fn new(view: PdfView) -> Self {
        Self { last: view }
    }
    /// Whether `now` differs from the last view a save was scheduled for; it becomes that
    /// view when it does.
    pub fn changed(&mut self, now: &PdfView) -> bool {
        if self.last == *now {
            return false;
        }
        self.last = now.clone();
        true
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
