//! #93 (M6-10) how paper lists look and how the panes around them are sized: the three list
//! forms (table, two-line compact rows, cards), the column layout (order, widths, narrow
//! windows), dragging and collapsing the navigation and the Inspector, and when continuous
//! scrolling loads the next keyset page. GPUI-free, so the rules are unit-tested
//! (`crates/desktop/tests/list_views.rs`); `native/list_view_ui.rs` draws them.
//!
//! What is saved where (ADR application-shell §20): the list form, the column order and
//! widths and the pane widths in `ui-settings.json` (`Settings`); whether a pane is open and
//! each open list's scroll position in `ui-session.json` (`UiSession`). Automatic collapse
//! in a narrow window never rewrites either (ADR §9).
use crate::columns::ColumnKind;
use crate::shell::layout::{self, Inspector, Navigation, PanePrefs};
use crate::ui::theme::Metrics;
use cm_protocol::settings::{Column, default_columns};
use std::ops::Range;

pub use cm_protocol::settings::ListLayout;

// ---- list forms ---------------------------------------------------------------------------

/// Narrowest card; the grid fits as many as the width allows (at least one).
pub const CARD_MIN_WIDTH: f32 = 220.;

/// Height of one list item (a row, or a row of cards) from the #87 metrics, so the density
/// setting applies to every form. Table rows stay #87's 32 / 24 (ADR §14.1).
pub fn item_height(form: ListLayout, m: &Metrics) -> f32 {
    match form {
        ListLayout::Table => m.row_height,
        // Title line plus an author · year · journal line: 48 / 40.
        ListLayout::Compact => m.row_height * 2. - m.item_py * 4.,
        // Two title lines, authors, year · journal and badges: 128 / 96 (+ the grid gap).
        ListLayout::Cards => m.row_height * 4. + m.gap,
    }
}

/// Cards that fit side by side in `width` with `gap` between them.
pub fn card_columns(width: f32, gap: f32) -> usize {
    (((width + gap) / (CARD_MIN_WIDTH + gap)).floor() as usize).max(1)
}

/// Papers per list item: one in the table and compact rows, a row of cards otherwise. The
/// list itself (GPUI `uniform_list`) is virtual over items; selection, paging and the saved
/// scroll position are in papers, so switching forms keeps the place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grid {
    pub form: ListLayout,
    pub per_item: usize,
}

impl Grid {
    /// The grid for a list area `width` px wide.
    pub fn new(form: ListLayout, width: f32, gap: f32) -> Self {
        let per_item = match form {
            ListLayout::Cards => card_columns(width, gap),
            ListLayout::Table | ListLayout::Compact => 1,
        };
        Self { form, per_item }
    }
    /// List items for `papers` loaded papers.
    pub fn items(&self, papers: usize) -> usize {
        papers.div_ceil(self.per_item)
    }
    /// The item that shows paper `index`.
    pub fn item_of(&self, index: usize) -> usize {
        index / self.per_item
    }
    /// Papers shown by the items in `items` (clamped to `papers` loaded).
    pub fn papers_in(&self, items: Range<usize>, papers: usize) -> Range<usize> {
        let start = (items.start * self.per_item).min(papers);
        let end = (items.end * self.per_item).min(papers);
        start..end.max(start)
    }
    /// Keyboard step for ↑/↓: one row in the table and compact rows, one row of cards in
    /// the grid (←/→ move by one card there).
    pub fn vertical_step(&self) -> isize {
        self.per_item as isize
    }
}

/// The form after `form` (cycling through the three).
pub fn next_form(form: ListLayout) -> ListLayout {
    match form {
        ListLayout::Table => ListLayout::Compact,
        ListLayout::Compact => ListLayout::Cards,
        ListLayout::Cards => ListLayout::Table,
    }
}

// ---- columns ------------------------------------------------------------------------------

/// Width bounds of a column (the range `Settings::valid` accepts).
pub const COLUMN_MIN: u16 = 50;
pub const COLUMN_MAX: u16 = 800;

/// Narrowest width a drag may give `kind`: its text minimum (#84) or [`COLUMN_MIN`].
pub fn min_width(kind: ColumnKind) -> u16 {
    kind.min_width().unwrap_or(COLUMN_MIN).max(COLUMN_MIN)
}

/// Set `kind`'s width, clamped to its bounds; returns whether it changed.
pub fn set_width(columns: &mut [Column], kind: ColumnKind, width: f32) -> bool {
    let width = clamp_width(kind, width);
    match columns.iter_mut().find(|c| c.name == kind.name()) {
        Some(c) if c.width != width => {
            c.width = width;
            true
        }
        _ => false,
    }
}

fn clamp_width(kind: ColumnKind, width: f32) -> u16 {
    let width = if width.is_finite() { width.round() } else { 0. };
    (width.clamp(0., f32::from(COLUMN_MAX)) as u16).clamp(min_width(kind), COLUMN_MAX)
}

/// The widths the table draws for the `shown` columns in `available` px: the configured
/// widths, with Title taking any spare room; when they do not fit, the text columns give way
/// in proportion to their width down to their minimum (#84). Explicit widths (not flex) so
/// a column edge is exactly where [`ColumnResize`] expects it.
pub fn column_widths(shown: &[(ColumnKind, u16)], available: f32) -> Vec<f32> {
    let mut widths: Vec<f32> = shown.iter().map(|&(_, w)| f32::from(w)).collect();
    let floor = |i: usize| -> f32 {
        let (kind, w) = shown[i];
        f32::from(kind.min_width().unwrap_or(w).min(w))
    };
    let total: f32 = widths.iter().sum();
    if total <= available {
        if let Some(title) = shown.iter().position(|(k, _)| k.flexible()) {
            widths[title] += available - total;
        }
        return widths;
    }
    // Shrink in rounds: a column that reaches its floor stops and the rest share what is left.
    let mut deficit = total - available;
    for _ in 0..shown.len() {
        let room: Vec<usize> = (0..shown.len())
            .filter(|&i| widths[i] > floor(i) + 0.01)
            .collect();
        let weight: f32 = room.iter().map(|&i| widths[i]).sum();
        if deficit <= 0.01 || weight <= 0. {
            break;
        }
        let mut taken = 0.;
        for &i in &room {
            let cut = (deficit * widths[i] / weight).min(widths[i] - floor(i));
            widths[i] -= cut;
            taken += cut;
        }
        deficit -= taken;
    }
    widths
}

/// A column-edge drag in progress. Grabbing an edge freezes the drawn widths; the dragged
/// column then follows the pointer exactly and one column to its right (Title when it is
/// there, see [`ColumnResize::compensating`]) gives or takes the difference, so the other
/// columns stay where they are.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnResize {
    pub kind: ColumnKind,
    /// Pointer x when the edge was grabbed.
    pub start_x: f32,
    /// What the table drew then ([`column_widths`] of the shown columns).
    pub start: Vec<(ColumnKind, f32)>,
}

impl ColumnResize {
    /// The dragged column's width for the pointer at `x`, within its bounds.
    pub fn width_at(&self, x: f32) -> u16 {
        let start = self
            .start
            .iter()
            .find(|(k, _)| *k == self.kind)
            .map_or(0., |(_, w)| *w);
        clamp_width(self.kind, start + (x - self.start_x))
    }
    /// The column that gives or takes the dragged column's change: one to its right, so
    /// the grabbed edge follows the pointer (a column to its left would move the dragged
    /// column instead) — Title when it is to the right, else the next column. The last
    /// column has none to its right: Title takes the difference then.
    pub fn compensating(&self) -> Option<ColumnKind> {
        let at = self.start.iter().position(|(k, _)| *k == self.kind)?;
        let right = &self.start[at + 1..];
        right
            .iter()
            .find(|(k, _)| k.flexible())
            .or_else(|| right.first())
            .or_else(|| {
                self.start
                    .iter()
                    .find(|(k, _)| k.flexible() && *k != self.kind)
            })
            .map(|(k, _)| *k)
    }
    /// Store the layout for the pointer at `x` in `columns`: the shown columns at their drawn
    /// widths, the dragged one at [`Self::width_at`], the [`Self::compensating`] column
    /// narrower or wider by as much (never below its minimum). Returns whether anything
    /// changed.
    pub fn apply(&self, columns: &mut [Column], x: f32) -> bool {
        let width = self.width_at(x);
        let grown = self
            .start
            .iter()
            .find(|(k, _)| *k == self.kind)
            .map_or(0., |(_, w)| f32::from(width) - *w);
        let compensate = self.compensating();
        let mut changed = false;
        for &(kind, drawn) in &self.start {
            let target = if kind == self.kind {
                width
            } else if Some(kind) == compensate {
                clamp_width(kind, drawn - grown)
            } else {
                clamp_width(kind, drawn)
            };
            if let Some(c) = columns.iter_mut().find(|c| c.name == kind.name())
                && c.width != target
            {
                c.width = target;
                changed = true;
            }
        }
        changed
    }
}

/// Header drag and drop: put `from` where `to` is (the columns between shift by one).
/// Hidden columns keep their place relative to the others. Returns whether anything moved.
pub fn move_column(columns: &mut Vec<Column>, from: ColumnKind, to: ColumnKind) -> bool {
    let (Some(i), Some(j)) = (
        columns.iter().position(|c| c.name == from.name()),
        columns.iter().position(|c| c.name == to.name()),
    ) else {
        return false;
    };
    if i == j {
        return false;
    }
    let column = columns.remove(i);
    columns.insert(j, column);
    true
}

/// Move `kind` one place left (`-1`) or right (`1`) among the *visible* columns (keyboard
/// and menu alternative to dragging). Returns whether anything moved.
pub fn shift_column(columns: &mut Vec<Column>, kind: ColumnKind, delta: isize) -> bool {
    let visible: Vec<ColumnKind> = crate::columns::visible(columns)
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    let Some(at) = visible.iter().position(|k| *k == kind) else {
        return false;
    };
    match at.checked_add_signed(delta).and_then(|j| visible.get(j)) {
        Some(&neighbour) => move_column(columns, kind, neighbour),
        None => false,
    }
}

/// "Reset columns": the default order and widths. Which columns are shown is kept (that is
/// the column toggles' choice, not the layout's).
pub fn reset_columns(columns: &mut Vec<Column>) {
    let shown: Vec<(String, bool)> = columns
        .iter()
        .map(|c| (c.name.clone(), c.visible))
        .collect();
    *columns = default_columns();
    for c in columns.iter_mut() {
        if let Some((_, visible)) = shown.iter().find(|(name, _)| *name == c.name) {
            c.visible = *visible;
        }
    }
}

/// Columns given up first when a narrow list cannot fit the visible ones at their minimum
/// widths (ADR §9: from Journal; Title is never hidden, #84).
pub const NARROW_HIDE_ORDER: [ColumnKind; 7] = [
    ColumnKind::Journal,
    ColumnKind::Added,
    ColumnKind::Doi,
    ColumnKind::Type,
    ColumnKind::Author,
    ColumnKind::Pdf,
    ColumnKind::Year,
];

/// The visible columns that fit in `available` px without horizontal clipping: each shrinks
/// to its minimum first (the native table does that with flex), and when even the minimums
/// do not fit, columns leave in [`NARROW_HIDE_ORDER`]. The configured layout is unchanged;
/// widening the window brings them back.
pub fn fit(visible: &[(ColumnKind, u16)], available: f32) -> Vec<(ColumnKind, u16)> {
    let floor =
        |kind: ColumnKind, width: u16| f32::from(kind.min_width().unwrap_or(width).min(width));
    let mut shown: Vec<(ColumnKind, u16)> = visible.to_vec();
    for drop in NARROW_HIDE_ORDER {
        let needed: f32 = shown.iter().map(|&(k, w)| floor(k, w)).sum();
        if needed <= available {
            break;
        }
        shown.retain(|(k, _)| *k != drop);
    }
    shown
}

// ---- panes --------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pane {
    Navigation,
    Inspector,
}

/// What a splitter drag does to its pane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PaneDrag {
    /// Docked at this width (logical px).
    Width(f32),
    /// Dragged well past its minimum: the navigation becomes the rail, the Inspector hides.
    /// Dragging back out opens it again at its minimum or more.
    Collapse,
}

/// How far below the minimum a drag has to go before the pane collapses (half its minimum).
pub fn collapse_below(pane: Pane) -> f32 {
    match pane {
        Pane::Navigation => layout::NAVIGATION_MIN / 2.,
        Pane::Inspector => layout::INSPECTOR_MIN / 2.,
    }
}

fn bounds(pane: Pane) -> (f32, f32) {
    match pane {
        Pane::Navigation => (layout::NAVIGATION_MIN, layout::NAVIGATION_MAX),
        Pane::Inspector => (layout::INSPECTOR_MIN, layout::INSPECTOR_MAX),
    }
}

/// The widest `pane` can be in a `window`-wide window without squeezing the main pane below
/// its minimum (which would collapse the other pane, ADR §9). Never below the pane's minimum.
pub fn max_width(pane: Pane, window: f32, prefs: &PanePrefs) -> f32 {
    let now = layout::layout(window, prefs);
    let other = match pane {
        Pane::Navigation => match now.inspector {
            Inspector::Docked(w) => w,
            _ => 0.,
        },
        Pane::Inspector => match now.navigation {
            Navigation::Docked(w) => w,
            Navigation::Rail => layout::RAIL,
        },
    };
    let (min, max) = bounds(pane);
    max.min(window.max(layout::WINDOW_MIN_WIDTH) - other - layout::MAIN_MIN)
        .max(min)
}

/// A splitter dragged to `pointer` (window x) in a window `window` px wide: the navigation's
/// edge is its right side, the Inspector's its left side.
pub fn drag(pane: Pane, pointer: f32, window: f32, prefs: &PanePrefs) -> PaneDrag {
    let proposed = match pane {
        Pane::Navigation => pointer,
        Pane::Inspector => window - pointer,
    };
    if !proposed.is_finite() || proposed < collapse_below(pane) {
        return PaneDrag::Collapse;
    }
    let (min, _) = bounds(pane);
    PaneDrag::Width(proposed.clamp(min, max_width(pane, window, prefs)).round())
}

/// Keyboard resize (a focused splitter's ←/→, or the palette): `delta` px wider, within the
/// same bounds as a drag.
pub fn step(pane: Pane, current: f32, delta: f32, window: f32, prefs: &PanePrefs) -> f32 {
    let (min, _) = bounds(pane);
    (current + delta)
        .clamp(min, max_width(pane, window, prefs))
        .round()
}

/// The settings value for a width (`Settings::navigation_width` / `details_width`, u16).
pub fn setting(width: f32) -> u16 {
    width.round().clamp(0., f32::from(u16::MAX)) as u16
}

/// Below this main-pane width the context toolbar shows its actions as icons (with their
/// names as tooltips and accessible labels) so nothing is clipped (ADR §9).
pub const TOOLBAR_LABELS_MIN: f32 = 720.;
/// #108 what each labelled action beyond the usual three (Open / Cite / Edit) needs: a
/// paper with a draft shows five (Save draft… and Discard draft are the widest labels).
pub const TOOLBAR_EXTRA_ACTION: f32 = 120.;

/// Whether the context toolbar draws its `actions` as icons in a main pane of `main` px.
pub fn compact_toolbar(main: f32, actions: usize) -> bool {
    main < TOOLBAR_LABELS_MIN + TOOLBAR_EXTRA_ACTION * actions.saturating_sub(3) as f32
}

// ---- continuous scrolling -----------------------------------------------------------------

/// Papers per keyset page of a list (`LibraryQuery::limit`).
pub const PAGE_SIZE: u32 = 100;
/// The next page is requested once the last visible paper is this close to the end of what
/// is loaded (or two screens, whichever is more).
pub const PREFETCH_MIN: usize = 60;
/// A restored scroll position loads at most this many papers before giving up and showing
/// the nearest loaded row (bounded start-up work, ADR §6.5).
pub const MAX_RESTORE_ROWS: usize = 5_000;

/// Whether to ask for the next keyset page now: there is one, none is in flight, and the
/// visible papers (`visible`, indices into the loaded ones) are near the end.
pub fn should_prefetch(
    loaded: usize,
    visible: Range<usize>,
    has_more: bool,
    in_flight: bool,
) -> bool {
    if !has_more || in_flight || loaded == 0 {
        return false;
    }
    let margin = PREFETCH_MIN.max(visible.len() * 2);
    visible.end.saturating_add(margin) >= loaded
}

/// How many papers a refresh of the same list (after an edit, Reload, a change elsewhere)
/// loads again before it replaces the rows shown: enough to keep the visible ones and the
/// prefetch margin, at least one page. The rows stay on screen until then, so the place in
/// the list is kept.
pub fn refill_target(loaded: usize, visible_end: usize) -> usize {
    loaded
        .min(visible_end.saturating_add(PREFETCH_MIN))
        .max(PAGE_SIZE as usize)
}

/// #94 (PR #121 review) the first visible paper to save for the list shown: while a saved
/// position is still being brought back (`restoring`: its pages are loading, or the scroll is
/// pending) that position, not the top the half-loaded list shows; otherwise `visible`.
/// A session written during the restore therefore keeps the position it restored.
pub fn saved_top(restoring: Option<usize>, visible: usize) -> usize {
    restoring.unwrap_or(visible)
}

/// Bring a list back to a saved first visible paper (tab switch, Back, restart): keep
/// loading pages until that paper is loaded, then scroll to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScrollRestore {
    pub row: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreStep {
    /// Load the next page first.
    LoadMore,
    /// Scroll so this paper is the first visible one, and stop.
    ScrollTo(usize),
}

impl ScrollRestore {
    pub fn new(row: usize) -> Self {
        Self {
            row: row.min(MAX_RESTORE_ROWS),
        }
    }
    /// What to do with `loaded` papers and `has_more` pages after them. The list may be
    /// shorter now (papers deleted elsewhere): then the last row is shown.
    pub fn step(&self, loaded: usize, has_more: bool) -> RestoreStep {
        if self.row < loaded {
            RestoreStep::ScrollTo(self.row)
        } else if has_more {
            RestoreStep::LoadMore
        } else {
            RestoreStep::ScrollTo(loaded.saturating_sub(1))
        }
    }
}
