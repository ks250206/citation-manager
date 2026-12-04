//! #93 (M6-10) the paper list in three forms (table, two-line compact rows, cards) with
//! continuous keyset scrolling, draggable column order and widths, and the splitters that
//! resize and collapse the navigation and the Inspector. The rules are
//! `crate::list_layout` (GPUI-free, unit-tested); this file draws them and keeps the
//! per-window state they need.
use super::*;
use crate::columns::{self, ColumnKind};
use crate::commands::view_ids as view;
use crate::list_layout::{self as lv, Grid, ListLayout, Pane, PaneDrag};
use crate::shell::layout::{self, Inspector};
use crate::ui::components::SplitterDrag;

/// Splitter names (their accessible labels and drag payloads).
const NAVIGATION_SPLITTER: &str = "Navigation width";
const INSPECTOR_SPLITTER: &str = "Inspector width";
/// Width the list loses to its frame: the 12 px margin on each side and the 1 px border.
const LIST_INSET: f32 = 26.;
/// Settings changed by a drag are written this long after the last move.
const SAVE_DELAY_MS: u64 = 400;
/// Keyboard step of the pane commands (the focused splitter's ←/→ uses `splitter::STEP`).
const PANE_STEP: f32 = 20.;

/// Per-window list state that is not a setting.
pub(super) struct ListUi {
    /// Loaded papers on screen at the last layout (indices into `Library::papers`).
    pub(super) visible: std::ops::Range<usize>,
    /// Papers per list item at the last layout (cards per row).
    pub(super) grid: Grid,
    /// Scroll to this paper at the next layout, once the grid of the current form and width
    /// is known: (paper index, strategy, strict). Form switches and restores put the paper
    /// at the top; selection changes only bring it into view.
    pending_scroll: Option<(usize, ScrollStrategy, bool)>,
    /// A saved scroll position still loading its pages.
    pub(super) restore: Option<lv::ScrollRestore>,
    /// The column edge being dragged.
    resize: Option<lv::ColumnResize>,
    /// When the settings changed by a drag are written.
    save_due: Option<u64>,
    /// The width of the pane whose splitter was grabbed, when it was grabbed: collapsing
    /// by drag keeps it, so the pane reopens as wide as it was.
    pane_start: Option<(Pane, u16)>,
    /// First visible paper last reported to the saved session.
    reported_top: usize,
    /// First visible paper when a next-page request failed: only a scroll away from it
    /// asks again (no resend on every frame while the service keeps failing).
    failed_top: Option<usize>,
}

impl Default for ListUi {
    fn default() -> Self {
        Self {
            visible: 0..0,
            grid: Grid::new(ListLayout::Table, 0., 0.),
            pending_scroll: None,
            restore: None,
            resize: None,
            save_due: None,
            pane_start: None,
            reported_top: 0,
            failed_top: None,
        }
    }
}

/// Drag payload of a column header (reorder).
#[derive(Debug, Clone, Copy)]
pub(super) struct ColumnDrag(ColumnKind);
/// Drag payload of a column's right edge (resize); the start is in `ListUi::resize`.
#[derive(Debug, Clone, Copy)]
pub(super) struct ColumnResizeDrag;

/// What follows the pointer while a column header is dragged.
struct DragGhost(SharedString);

impl Render for DragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded(px(RADIUS.md))
            .border_1()
            .border_color(rgb(tok().accent))
            .bg(rgb(tok().surface))
            .text_color(rgb(tok().accent_text))
            .text_size(px(dims().font_small))
            .font_weight(FontWeight::SEMIBOLD)
            .shadow(shadow_of(crate::ui::theme::Elevation::Floating))
            .child(self.0.clone())
    }
}

/// Whether the dispatch should hand `id` to [`LibraryView::list_command`] (every ID here is
/// in `palette_ui::CONNECTED`; `tests::every_list_command_is_connected`).
pub(super) fn handles(id: &str) -> bool {
    matches!(
        id,
        view::TABLE
            | view::COMPACT
            | view::CARDS
            | view::RESET_COLUMNS
            | view::WIDEN_NAVIGATION
            | view::NARROW_NAVIGATION
            | view::WIDEN_INSPECTOR
            | view::NARROW_INSPECTOR
            | view::RESET_PANES
    )
}

impl LibraryView {
    // ---- commands ------------------------------------------------------------------------

    pub(super) fn list_command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match id {
            view::TABLE => self.set_list_form(ListLayout::Table, cx),
            view::COMPACT => self.set_list_form(ListLayout::Compact, cx),
            view::CARDS => self.set_list_form(ListLayout::Cards, cx),
            view::RESET_COLUMNS => {
                lv::reset_columns(&mut self.settings.columns);
                self.persist(cx);
                self.status("Columns back in their default order and widths", false, cx);
            }
            view::WIDEN_NAVIGATION => self.step_pane(Pane::Navigation, PANE_STEP, window, cx),
            view::NARROW_NAVIGATION => self.step_pane(Pane::Navigation, -PANE_STEP, window, cx),
            view::WIDEN_INSPECTOR => self.step_pane(Pane::Inspector, PANE_STEP, window, cx),
            view::NARROW_INSPECTOR => self.step_pane(Pane::Inspector, -PANE_STEP, window, cx),
            view::RESET_PANES => {
                self.settings.navigation_width = lv::setting(layout::NAVIGATION_DEFAULT);
                self.settings.details_width = Settings::default().details_width;
                self.shell.panes.navigation_open = true;
                self.shell.panes.inspector_open = true;
                self.session_changed();
                self.persist(cx);
                self.status("Panes back at their default widths", false, cx);
            }
            _ => {}
        }
        cx.notify();
    }
    /// Show the lists as `form` (saved). Selection, search, sort and the first visible
    /// paper stay: only the drawing changes.
    pub(super) fn set_list_form(&mut self, form: ListLayout, cx: &mut Context<Self>) {
        if self.settings.list_layout != form {
            self.scroll_to_top_row(self.lists.visible.start);
            self.settings.list_layout = form;
            self.persist(cx);
        }
        self.status(format!("List view: {}", form.label()), false, cx);
    }
    fn step_pane(&mut self, pane: Pane, delta: f32, window: &mut Window, cx: &mut Context<Self>) {
        let width: f32 = window.viewport_size().width.into();
        let prefs = self.pane_prefs();
        let (current, open) = match pane {
            Pane::Navigation => (prefs.navigation_width, prefs.navigation_open),
            Pane::Inspector => (prefs.inspector_width, prefs.inspector_open),
        };
        let next = lv::step(pane, current, delta, width, &prefs);
        self.set_pane(pane, Some(next));
        if !open {
            self.status("The pane was closed; it is open again", false, cx);
        }
        self.persist(cx);
        cx.notify();
    }
    fn pane_prefs(&self) -> layout::PanePrefs {
        self.shell.panes.prefs(
            self.settings.navigation_width as f32,
            self.settings.details_width as f32,
        )
    }
    /// Dock `pane` at `width`, or collapse it (`None`: the navigation becomes the rail, the
    /// Inspector hides). Open / closed is session state, the width a setting.
    fn set_pane(&mut self, pane: Pane, width: Option<f32>) {
        let open = width.is_some();
        let changed_open = match pane {
            Pane::Navigation => {
                std::mem::replace(&mut self.shell.panes.navigation_open, open) != open
            }
            Pane::Inspector => {
                std::mem::replace(&mut self.shell.panes.inspector_open, open) != open
            }
        };
        if changed_open {
            self.session_changed();
        }
        if let Some(width) = width {
            match pane {
                Pane::Navigation => self.settings.navigation_width = lv::setting(width),
                Pane::Inspector => self.settings.details_width = lv::setting(width),
            }
        }
    }

    // ---- the list ------------------------------------------------------------------------

    /// Width inside the list's frame: the main pane less its margins, border and the
    /// splitters of docked panes.
    fn list_width(&self, window: &Window) -> f32 {
        let l = self.current_layout(window);
        let splitters = [
            matches!(l.navigation, layout::Navigation::Docked(_)),
            matches!(l.inspector, Inspector::Docked(_)),
        ]
        .into_iter()
        .filter(|docked| *docked)
        .count() as f32
            * crate::ui::components::splitter::HANDLE;
        (l.main - splitters - LIST_INSET).max(0.)
    }
    /// Bring paper `index` into view (in any form) at the next layout.
    pub(super) fn scroll_to_paper(&mut self, index: usize, strategy: ScrollStrategy) {
        self.lists.pending_scroll = Some((index, strategy, false));
    }
    /// Make paper `row` the first visible one at the next layout.
    /// A saved scroll position is being restored: its pages are loading, or the scroll to
    /// its first visible paper is queued for the next layout.
    pub(super) fn restoring_viewport(&self) -> bool {
        self.lists.restore.is_some() || matches!(self.lists.pending_scroll, Some((_, _, true)))
    }
    pub(super) fn scroll_to_top_row(&mut self, row: usize) {
        self.lists.pending_scroll = Some((row, ScrollStrategy::Top, true));
    }
    /// ↑/↓ move by one row of cards in the grid, one row otherwise.
    pub(super) fn vertical_step(&self) -> isize {
        if self.settings.list_layout == ListLayout::Cards {
            self.lists.grid.vertical_step()
        } else {
            1
        }
    }
    /// A list of papers in the current form, with its footer. Takes over the paper table of
    /// #84; the key context, actions and menus are the same in every form.
    pub(super) fn paper_list(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let form = self.settings.list_layout;
        let width = self.list_width(window);
        let m = dims();
        let grid = Grid::new(form, width, m.gap);
        // Cards per row changed (a resize, a pane toggled): each list item now holds other
        // papers, so keep the first visible paper at the top instead of the old item offset.
        if grid.per_item != self.lists.grid.per_item
            && self.lists.grid.form == form
            && self.lists.pending_scroll.is_none()
            && self.lists.visible.start > 0
        {
            self.lists.pending_scroll = Some((self.lists.visible.start, ScrollStrategy::Top, true));
        }
        self.lists.grid = grid;
        match self.lists.pending_scroll.take() {
            Some((index, strategy, true)) => self
                .rows
                .scroll_to_item_strict(grid.item_of(index), strategy),
            Some((index, strategy, false)) => {
                self.rows.scroll_to_item(grid.item_of(index), strategy)
            }
            None => {}
        }
        let fitted = lv::fit(&columns::visible(&self.settings.columns), width);
        let hidden_by_width = columns::visible(&self.settings.columns).len() - fitted.len();
        let shown: Vec<(ColumnKind, f32)> = fitted
            .iter()
            .map(|(k, _)| *k)
            .zip(lv::column_widths(&fitted, width))
            .collect();
        let items = grid.items(self.library.papers.len());
        let focused_table = self.table_focus.clone();
        let header = (form == ListLayout::Table).then(|| self.column_header(&shown, cx));
        div()
            .id("paper-table")
            .track_focus(&self.table_focus)
            .key_context("PaperTable")
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::edit_selected))
            .on_action(cx.listener(|this, _: &ExtendNext, _, cx| {
                this.extend_selection(this.vertical_step(), cx)
            }))
            .on_action(cx.listener(|this, _: &ExtendPrevious, _, cx| {
                this.extend_selection(-this.vertical_step(), cx)
            }))
            .on_action(cx.listener(|this, _: &SelectAll, window, cx| {
                this.run_command(crate::commands::ids::SELECT_ALL, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowActions, window, cx| {
                this.run_command(crate::commands::ids::ACTIONS, window, cx)
            }))
            .on_action(cx.listener(|this, _: &TrashSelected, window, cx| {
                this.run_command(crate::commands::workbench_ids::TRASH, window, cx)
            }))
            .on_action(cx.listener(|this, _: &CopyCitation, window, cx| {
                this.run_command(crate::commands::ids::COPY, window, cx)
            }))
            // Cards: ←/→ move by one card (↑/↓ by a row of cards, above).
            .when(form == ListLayout::Cards, |el| {
                el.on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    let m = &event.keystroke.modifiers;
                    if m.modified() || this.palette_open {
                        return;
                    }
                    let delta = match event.keystroke.key.as_str() {
                        "left" => -1,
                        "right" => 1,
                        _ => return,
                    };
                    cx.stop_propagation();
                    this.move_by(delta, cx);
                }))
            })
            .on_key_down(cx.listener(Self::table_key))
            .on_drag_move(cx.listener(Self::column_dragged))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .mx_3()
            .mb_2()
            .rounded(px(RADIUS.md))
            .border_1()
            .border_color(rgb(tok().border))
            .bg(rgb(tok().surface))
            .overflow_hidden()
            .children(header)
            .when(self.library.papers.is_empty(), |el| {
                let trash = self.library.query.filter.visibility
                    == cm_protocol::library_query::PaperVisibility::Deleted;
                el.child(if self.busy(Lane::Query) {
                    loading_state("table-loading", "Loading library…")
                } else if trash {
                    empty_state("table-empty", Icon::Trash, "Trash is empty.").build()
                } else if let Some(blocked) = self.smart_empty() {
                    // #96 a smart collection is never filled by hand: no "Add papers" hint.
                    match blocked {
                        true => empty_state(
                            "table-empty",
                            Icon::TriangleAlert,
                            "Nothing is listed while its query cannot be evaluated.",
                        )
                        .build(),
                        false => empty_state(
                            "table-empty",
                            Icon::FolderSearch,
                            "No paper matches this smart collection's query yet.",
                        )
                        .hint("Papers appear here as soon as they match it.")
                        .build(),
                    }
                } else if self.library.query.filter.collection.is_some() && !self.list_filtered() {
                    // #110 an empty collection says so (there is no filter to clear).
                    empty_state("table-empty", Icon::Folder, "This collection is empty.")
                        .hint(format!(
                            "Papers added here with Add ({}) are filed in it; papers already in the library join it with Collections… in the Inspector.",
                            keys_for(crate::commands::ids::ADD_MENU)
                        ))
                        .build()
                } else {
                    empty_state("table-empty", Icon::Library, "No matching papers.")
                        .hint(format!(
                            "Add papers with Add ({}: a DOI, link, title, BibTeX/RIS or PDFs; new paper by hand: {}), or clear filters.",
                            keys_for(crate::commands::ids::ADD_MENU),
                            keys_for(crate::commands::ids::NEW)
                        ))
                        .build()
                })
            })
            .child(
                uniform_list(
                    "paper-rows",
                    items,
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        // What is on screen drives prefetching and the saved position.
                        this.lists.visible = grid.papers_in(range.clone(), this.library.papers.len());
                        match form {
                            ListLayout::Table => range
                                .map(|i| this.table_row(i, &shown, &focused_table, cx).into_any_element())
                                .collect(),
                            ListLayout::Compact => range
                                .map(|i| this.compact_row(i, &focused_table, cx).into_any_element())
                                .collect(),
                            ListLayout::Cards => range
                                .map(|r| this.card_row(r, grid, &focused_table, cx).into_any_element())
                                .collect(),
                        }
                    }),
                )
                .track_scroll(&self.rows)
                .flex_1()
                .min_h_0(),
            )
            .child(self.list_footer(hidden_by_width, cx))
    }
    fn list_footer(&self, hidden_by_width: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let sort = self.library.query.sort;
        let loading = self.busy(Lane::Query) || self.library.loading();
        toolbar("table-footer", "List summary and columns", Edge::Bottom)
            .child(
                // #98's summary (papers, selection), #84's sort label and, when the window
                // is too narrow for every chosen column, how many are left out.
                hint(format!(
                    "{} · {}{}",
                    self.library.page_summary(loading),
                    columns::sort_label(sort),
                    match hidden_by_width {
                        0 => String::new(),
                        n => format!(" · {n} column(s) hidden to fit"),
                    }
                ))
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap(),
            )
            // The form switch sits with the list it changes (the context toolbar has no room
            // left in a default window; the View menu and ⌥⌘1–3 do the same).
            .child(self.list_form_switch(cx))
            // Always there, so the footer does not shift between forms (the columns are the
            // table's).
            .child(
                Button::new("columns-menu", "Columns…")
                    .tip(Tip::command(crate::commands::ids::COLUMNS))
                    .build()
                    .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                        let position =
                            point(event.position().x - px(120.), event.position().y - px(250.));
                        this.open_menu(menu_ui::MenuKind::Columns, position, window, cx)
                    })),
            )
    }
    /// The table header: click sorts, drag a header to move the column, drag its right edge
    /// to resize it, right-click for the column toggles.
    fn column_header(&self, shown: &[(ColumnKind, f32)], cx: &mut Context<Self>) -> Stateful<Div> {
        let sort = self.library.query.sort;
        let drawn: Vec<(ColumnKind, f32)> = shown.to_vec();
        div()
            .id("columns")
            .flex_shrink_0()
            .bg(rgb(tok().surface_alt))
            .border_b_1()
            .border_color(rgb(tok().border))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.open_menu(menu_ui::MenuKind::Columns, event.position, window, cx)
                }),
            )
            .child(div().flex().w_full().children(shown.iter().enumerate().map(
                |(i, &(kind, width))| {
                    let field = kind.sort_field();
                    let active = field.is_some_and(|f| f == sort.field);
                    cell(kind, width)
                        .id(("column", i))
                        .relative()
                        .py_1()
                        .text_size(px(dims().font_small))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(if active {
                            tok().accent_text
                        } else {
                            tok().muted
                        }))
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(kind.name())
                        .when_some(columns::sort_direction(kind, sort), |el, direction| {
                            el.child(icon(
                                if direction == SortDirection::Asc {
                                    Icon::ChevronUp
                                } else {
                                    Icon::ChevronDown
                                },
                                tok().accent_text,
                            ))
                        })
                        .when_some(field, |el, field| {
                            el.cursor_pointer()
                                .hover(|s| s.bg(rgb(tok().sidebar)))
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.sort_by(field, cx)),
                                )
                        })
                        // Reorder: drag the header onto another one.
                        .on_drag(ColumnDrag(kind), |drag, _, _, cx| {
                            cx.new(|_| DragGhost(drag.0.name().into()))
                        })
                        .drag_over::<ColumnDrag>(|s, _, _, _| s.bg(rgb(tok().accent_soft)))
                        .on_drop(cx.listener(move |this, drag: &ColumnDrag, _, cx| {
                            this.drop_column(drag.0, kind, cx)
                        }))
                        // Resize: the right edge (Title takes the remaining width instead).
                        .when(!kind.flexible(), |el| {
                            el.child(
                                div()
                                    .id(("column-edge", i))
                                    .absolute()
                                    .top_0()
                                    .right_0()
                                    .h_full()
                                    .w(px(crate::ui::components::splitter::HANDLE))
                                    .cursor(CursorStyle::ResizeLeftRight)
                                    .hover(|s| s.bg(rgb(tok().accent_soft)))
                                    .on_mouse_down(MouseButton::Left, {
                                        let drawn = drawn.clone();
                                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                            this.lists.resize = Some(lv::ColumnResize {
                                                kind,
                                                start_x: event.position.x.into(),
                                                start: drawn.clone(),
                                            });
                                            cx.stop_propagation();
                                        })
                                    })
                                    .on_click(|_, _, cx| cx.stop_propagation())
                                    .on_drag(ColumnResizeDrag, |_, _, _, cx| cx.new(|_| EmptyView)),
                            )
                        })
                },
            )))
    }
    fn drop_column(&mut self, from: ColumnKind, to: ColumnKind, cx: &mut Context<Self>) {
        if lv::move_column(&mut self.settings.columns, from, to) {
            self.persist(cx);
            self.status(format!("Moved the {} column", from.name()), false, cx);
        }
    }
    /// Mouse moves during a column drag: resize the grabbed column (saved after a pause).
    fn column_dragged(
        &mut self,
        event: &DragMoveEvent<ColumnResizeDrag>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(resize) = &self.lists.resize else {
            return;
        };
        if resize.apply(&mut self.settings.columns, event.event.position.x.into()) {
            self.lists.save_due = Some(self.now_ms() + SAVE_DELAY_MS);
            cx.notify();
        }
    }
    /// Plain, Cmd/Ctrl and Shift clicks select; right-click opens the row menu.
    fn item_events(
        &self,
        el: Stateful<Div>,
        id: PaperId,
        focus: &FocusHandle,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let focus = focus.clone();
        let menu_focus = focus.clone();
        let host = cx.entity().downgrade();
        el.cursor_pointer()
            // #96 / #109 drag papers onto a collection or a tag in the navigation (adds them;
            // a smart collection, Trash and the Library refuse). What the drag carries — this
            // row's selection, in list order — is taken now, when the drag starts.
            .on_drag(super::dnd_ui::PaperDrag(id), move |drag, grab, _, cx| {
                let title = host
                    .update(cx, |this, cx| this.paper_drag_started(drag.0, cx))
                    .unwrap_or_default();
                LibraryView::ghost(host.clone(), title, grab, cx)
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                focus.focus(window, cx);
                let modifiers = event.modifiers();
                // #94 (ADR §3.2) a double click opens the paper's PDF in its tab, or its
                // Paper tab saying that no PDF is attached. The first click selected it.
                if event.click_count() == 2 && !modifiers.shift && !modifiers.secondary(cx) {
                    this.open_paper_pdf(id, None, cx);
                    return;
                }
                this.select(
                    id,
                    crate::library::ClickKind {
                        toggle: modifiers.secondary(cx),
                        range: modifiers.shift,
                    },
                    cx,
                )
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    menu_focus.focus(window, cx);
                    // Right-clicking outside the selection acts on that paper alone, like
                    // other file lists; inside it, the clicked paper becomes the focused one.
                    this.change_selection(cx, |library| library.focus_within(id));
                    if this.library.selected.contains(&id) {
                        this.open_menu(menu_ui::MenuKind::Row, event.position, window, cx);
                    }
                }),
            )
    }
    fn row_colors(&self, index: usize, selected: bool) -> (u32, u32) {
        let bg = if selected {
            tok().accent_soft
        } else if index % 2 == 1 {
            tok().row_alt
        } else {
            tok().surface
        };
        (
            bg,
            if selected {
                tok().accent_text
            } else {
                tok().muted
            },
        )
    }
    fn table_row(
        &self,
        index: usize,
        shown: &[(ColumnKind, f32)],
        focus: &FocusHandle,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = &self.library.papers[index];
        let id = p.id;
        // #89 "Draft" / "Conflict" before the title; a click opens the paper's draft actions.
        let mut draft_badge = self.row_badge_element(p, index, cx);
        let selected = self.library.selected.contains(&id);
        let has_pdf = self.library.has_pdf(id);
        let (bg, secondary) = self.row_colors(index, selected);
        let row = div()
            .id(index)
            .w_full()
            .h(px(dims().row_height))
            .flex()
            .items_center()
            .bg(rgb(bg))
            .when(selected, |el| el.text_color(rgb(tok().accent_text)))
            .when(!selected, |el| el.hover(|s| s.bg(rgb(tok().hover))))
            .overflow_hidden()
            .children(shown.iter().map(|&(kind, width)| {
                cell(kind, width)
                    .when(kind != ColumnKind::Title, |el| {
                        el.text_color(rgb(secondary))
                    })
                    .map(|el| match kind {
                        ColumnKind::Pdf if has_pdf => el.child(pdf_badge()),
                        ColumnKind::Title => {
                            el.flex().items_center().children(draft_badge.take()).child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(kind.cell(p, has_pdf)),
                            )
                        }
                        _ => el.child(kind.cell(p, has_pdf)),
                    })
            }));
        self.item_events(row, id, focus, cx)
    }
    /// Two lines: the title (with the draft badge), then authors · year · journal and the
    /// PDF badge.
    fn compact_row(
        &self,
        index: usize,
        focus: &FocusHandle,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = &self.library.papers[index];
        let id = p.id;
        let badge = self.row_badge_element(p, index, cx);
        let selected = self.library.selected.contains(&id);
        let has_pdf = self.library.has_pdf(id);
        let (bg, secondary) = self.row_colors(index, selected);
        let m = dims();
        let row = div()
            .id(index)
            .w_full()
            .h(px(lv::item_height(ListLayout::Compact, &m)))
            .px_3()
            .flex()
            .flex_col()
            .justify_center()
            .bg(rgb(bg))
            .when(selected, |el| el.text_color(rgb(tok().accent_text)))
            .when(!selected, |el| el.hover(|s| s.bg(rgb(tok().hover))))
            .overflow_hidden()
            .child(
                div().flex().items_center().min_w_0().children(badge).child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .font_weight(FontWeight::MEDIUM)
                        .child(ColumnKind::Title.cell(p, has_pdf)),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .text_size(px(m.font_small))
                    .text_color(rgb(secondary))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(byline(p)),
                    )
                    .when(has_pdf, |el| el.child(pdf_badge())),
            );
        self.item_events(row, id, focus, cx)
    }
    /// One row of cards (`grid.per_item` wide; the last row keeps the card width).
    fn card_row(
        &self,
        item: usize,
        grid: Grid,
        focus: &FocusHandle,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let m = dims();
        let papers = grid.papers_in(item..item + 1, self.library.papers.len());
        let empty = grid.per_item - papers.len();
        div()
            .id(("card-row", item))
            .w_full()
            .h(px(lv::item_height(ListLayout::Cards, &m)))
            .px(px(m.gap))
            .pt(px(m.gap))
            .flex()
            .gap(px(m.gap))
            .children(papers.map(|index| self.card(index, focus, cx)))
            .children((0..empty).map(|_| div().flex_1().min_w_0()))
    }
    fn card(&self, index: usize, focus: &FocusHandle, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = &self.library.papers[index];
        let id = p.id;
        let badge = self.row_badge_element(p, index, cx);
        let selected = self.library.selected.contains(&id);
        let has_pdf = self.library.has_pdf(id);
        let b = &p.bibliography;
        let m = dims();
        let card = div()
            .id(("card", index))
            .flex_1()
            .min_w_0()
            .h_full()
            .p(px(m.gap + 2.))
            .flex()
            .flex_col()
            .gap_1()
            .rounded(px(RADIUS.md))
            .border_1()
            .border_color(rgb(if selected { tok().accent } else { tok().border }))
            .bg(rgb(if selected {
                tok().accent_soft
            } else {
                tok().surface
            }))
            .when(!selected, |el| el.hover(|s| s.bg(rgb(tok().hover))))
            .overflow_hidden()
            .child(
                div()
                    .min_w_0()
                    .line_clamp(2)
                    // #110 a title longer than two lines ends in "…", not cut mid-glyph.
                    .text_ellipsis()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(if selected {
                        tok().accent_text
                    } else {
                        tok().text
                    }))
                    .child(ColumnKind::Title.cell(p, has_pdf)),
            )
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(m.font_small))
                    .text_color(rgb(tok().muted))
                    .child(authors_line(b)),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .min_w_0()
                    .text_size(px(m.font_small))
                    .text_color(rgb(tok().muted))
                    .children(badge)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(year_journal(p)),
                    )
                    .when(has_pdf, |el| el.child(pdf_badge())),
            );
        self.item_events(card, id, focus, cx)
    }
    /// ←/→ in the card grid.
    fn move_by(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.screen != Screen::Library {
            return;
        }
        if let Some(id) = self.library.adjacent(delta) {
            self.select(id, Default::default(), cx);
        }
    }
    /// The list form switch in the list's footer (the View menu and ⌥⌘1–3 offer the same).
    pub(super) fn list_form_switch(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let current = self.settings.list_layout;
        crate::ui::components::segmented("list-form", "List view").children(
            ListLayout::ALL.into_iter().map(|form| {
                let command = match form {
                    ListLayout::Table => view::TABLE,
                    ListLayout::Compact => view::COMPACT,
                    ListLayout::Cards => view::CARDS,
                };
                crate::ui::components::tab(
                    ("list-form", form as usize),
                    form.label(),
                    form == current,
                )
                .build()
                .tip(Tip::command(command))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.run_command(command, window, cx)),
                )
            }),
        )
    }

    // ---- continuous scrolling --------------------------------------------------------------

    /// After a list page arrived: continue a refresh, keep loading toward a saved position,
    /// or scroll to it.
    pub(super) fn list_page_done(&mut self) {
        if let Some(query) = self.library.follow_up() {
            self.call(Lane::Query, Event::Query, |c, done| c.query(query, done));
            return;
        }
        let Some(restore) = self.lists.restore else {
            return;
        };
        match restore.step(self.library.papers.len(), self.library.next.is_some()) {
            lv::RestoreStep::LoadMore => match self.library.load_more() {
                Some(query) => self.call(Lane::Query, Event::Query, |c, done| c.query(query, done)),
                // The page in flight answers first; this runs again then.
                None if self.library.loading() => {}
                None => self.lists.restore = None,
            },
            lv::RestoreStep::ScrollTo(row) => {
                self.lists.restore = None;
                self.scroll_to_top_row(row);
            }
        }
    }
    /// Bring a list back to `row` (first visible paper) once its pages are loaded.
    pub(super) fn restore_list_scroll(&mut self, row: usize) {
        if row == 0 {
            self.lists.restore = None;
            self.scroll_to_top_row(0);
        } else {
            self.lists.restore = Some(lv::ScrollRestore::new(row));
        }
    }
    /// #94 (PR #121 review) the first visible paper to keep for the list shown: the saved
    /// position while it is still being restored, else `list_top`.
    pub(super) fn saved_list_top(&self) -> usize {
        let restoring = match (&self.lists.restore, self.lists.pending_scroll) {
            (Some(r), _) => Some(r.row),
            (None, Some((row, _, true))) => Some(row),
            _ => None,
        };
        crate::list_layout::saved_top(restoring.filter(|_| self.shell.browsing()), self.list_top())
    }
    /// The first visible paper of the list shown (0 when no list is shown).
    pub(super) fn list_top(&self) -> usize {
        if self.shell.browsing() && !self.find_search.fulltext {
            self.lists.visible.start
        } else {
            0
        }
    }
    /// From the message pump: prefetch the next keyset page as the list nears its end, save
    /// settings changed by a drag, and note a new scroll position for the session.
    pub(super) fn list_tick(&mut self, cx: &mut Context<Self>) {
        if self.lists.save_due.is_some_and(|due| self.now_ms() >= due) {
            self.lists.save_due = None;
            self.persist(cx);
        }
        if !self.shell.browsing() || self.settings.reading || self.find_search.fulltext {
            return;
        }
        let in_flight = self.busy(Lane::Query) || self.library.loading();
        if self.library.more_failed() {
            let top = self.lists.visible.start;
            match self.lists.failed_top {
                None => self.lists.failed_top = Some(top),
                Some(at) if at != top => {
                    self.lists.failed_top = None;
                    self.library.retry_more();
                }
                Some(_) => {}
            }
        } else {
            self.lists.failed_top = None;
        }
        if self.lists.restore.is_none()
            && !self.library.more_failed()
            && lv::should_prefetch(
                self.library.papers.len(),
                self.lists.visible.clone(),
                self.library.next.is_some(),
                in_flight,
            )
            && let Some(query) = self.library.load_more()
        {
            self.call(Lane::Query, Event::Query, |c, done| c.query(query, done));
            cx.notify();
        }
        let top = self.lists.visible.start;
        if top != self.lists.reported_top && self.lists.restore.is_none() {
            self.lists.reported_top = top;
            if self.shell.restoring.is_none() {
                self.session_changed();
            }
        }
    }

    // ---- panes -----------------------------------------------------------------------------

    /// The handle on a docked pane's inner edge: drag it (or focus it and press ←/→) to
    /// resize, drag it far in or double-click it to collapse the pane.
    pub(super) fn pane_splitter(&self, pane: Pane, cx: &mut Context<Self>) -> Stateful<Div> {
        let name = match pane {
            Pane::Navigation => NAVIGATION_SPLITTER,
            Pane::Inspector => INSPECTOR_SPLITTER,
        };
        let step: crate::ui::components::splitter::StepHandler =
            std::rc::Rc::new(cx.listener(move |this, delta: &f32, window, cx| {
                // ← narrows the navigation but widens the Inspector (its edge is on the left).
                let delta = match pane {
                    Pane::Navigation => *delta,
                    Pane::Inspector => -*delta,
                };
                this.step_pane(pane, delta, window, cx);
            }));
        crate::ui::components::splitter(name, Some(step), crate::ui::components::Look::Live)
            .tip(Tip::text(name).describe(format!(
                "Drag (or focus and press ←/→) to resize; drag far in or double-click to {} ({})",
                match pane {
                    Pane::Navigation => "collapse",
                    Pane::Inspector => "hide",
                },
                keys_for(match pane {
                    Pane::Navigation => crate::commands::shell_ids::TOGGLE_NAVIGATION,
                    Pane::Inspector => crate::commands::shell_ids::TOGGLE_INSPECTOR,
                })
            )))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, _| {
                    let width = match pane {
                        Pane::Navigation => this.settings.navigation_width,
                        Pane::Inspector => this.settings.details_width,
                    };
                    this.lists.pane_start = Some((pane, width));
                }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.click_count() == 2 {
                    match pane {
                        Pane::Navigation => this.toggle_navigation(cx),
                        Pane::Inspector => this.toggle_inspector(window, cx),
                    }
                }
            }))
    }
    /// Mouse moves during a splitter drag (on the shell body).
    pub(super) fn pane_dragged(
        &mut self,
        event: &DragMoveEvent<SplitterDrag>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane = match event.drag(cx).0.as_ref() {
            NAVIGATION_SPLITTER => Pane::Navigation,
            INSPECTOR_SPLITTER => Pane::Inspector,
            _ => return,
        };
        let width: f32 = window.viewport_size().width.into();
        let prefs = self.pane_prefs();
        // A narrow window docks the Inspector as a drawer: nothing to drag then.
        if pane == Pane::Inspector
            && !matches!(
                layout::layout(width, &prefs).inspector,
                Inspector::Docked(_) | Inspector::Hidden
            )
        {
            return;
        }
        match lv::drag(pane, event.event.position.x.into(), width, &prefs) {
            PaneDrag::Width(w) => self.set_pane(pane, Some(w)),
            PaneDrag::Collapse => {
                self.set_pane(pane, None);
                // Reopening (⌘B / ⌥⌘B) brings back the width it had before this drag.
                if let Some((grabbed, width)) = self.lists.pane_start
                    && grabbed == pane
                {
                    match pane {
                        Pane::Navigation => self.settings.navigation_width = width,
                        Pane::Inspector => self.settings.details_width = width,
                    }
                }
            }
        }
        self.lists.save_due = Some(self.now_ms() + SAVE_DELAY_MS);
        cx.notify();
    }
}

/// A table cell at the width `list_layout::column_widths` gave it (Title takes the spare
/// room, text columns give way down to their minimum, and `list_layout::fit` leaves out
/// whole columns before anything would be clipped).
fn cell(kind: ColumnKind, width: f32) -> Div {
    div()
        .w(px(width))
        .flex_none()
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .map(|el| match kind {
            // Narrow badge column: centred, little padding.
            ColumnKind::Pdf => el.px_1().flex().justify_center(),
            _ => el.px_3(),
        })
}

/// A small "PDF" badge reads better than a glyph.
fn pdf_badge() -> Div {
    div()
        .flex_none()
        .px_1()
        .rounded(px(RADIUS.sm))
        .bg(rgb(tok().danger_soft))
        .text_color(rgb(tok().danger))
        .text_size(px(dims().font_caption))
        .font_weight(FontWeight::SEMIBOLD)
        .child("PDF")
}

/// "Tanaka et al. · 2024 · Nature Energy" (empty parts left out).
fn byline(p: &Paper) -> String {
    [
        ColumnKind::Author.cell(p, false),
        p.bibliography
            .year
            .map(|y| y.to_string())
            .unwrap_or_default(),
        ColumnKind::Journal.cell(p, false),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

/// Up to three author names for a card, "…" for more.
fn authors_line(b: &cm_protocol::domain::Bibliography) -> String {
    let names: Vec<String> = b
        .authors
        .iter()
        .filter(|a| a.role.is_empty() || a.role == "author")
        .filter_map(|a| {
            [&a.family_name, &a.literal_name, &a.given_name]
                .into_iter()
                .flatten()
                .map(|s| s.trim())
                .find(|s| !s.is_empty())
                .map(str::to_owned)
        })
        .collect();
    match names.len() {
        0 => "No authors".into(),
        1..=3 => names.join(", "),
        _ => format!("{}, …", names[..3].join(", ")),
    }
}

fn year_journal(p: &Paper) -> String {
    [
        p.bibliography
            .year
            .map(|y| y.to_string())
            .unwrap_or_default(),
        ColumnKind::Journal.cell(p, false),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_list_command_is_connected() {
        for c in crate::commands::view_commands() {
            assert!(super::handles(c.id), "{}", c.id);
            assert!(
                super::super::palette_ui::CONNECTED.contains(&c.id),
                "{}",
                c.id
            );
        }
    }
}
