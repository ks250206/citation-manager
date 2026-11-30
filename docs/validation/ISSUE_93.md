# #93 M6-10: list views (Table / Compact / Cards), columns, continuous scrolling and panes — validation

Design: [application-shell ADR §20](../ADR/application-shell.md#20-m6-1093一覧の表示形式とペイン) (with §4,
§8, §9 and §14) and the #93 section of [desktop-commands-keymap](../ADR/desktop-commands-keymap.md).
Screenshots: [ISSUE_93/](ISSUE_93/).

## What changed

- **Three list forms** (`Settings::list_layout`, saved in `ui-settings.json`): Table (the #84 table),
  Compact (two lines per paper: title with the draft badge, then authors · year · journal and the PDF
  badge) and Cards (a grid: title over two lines, up to three authors, year · journal, draft and PDF
  badges). Switched from the list's footer, ⌥⌘1 / ⌥⌘2 / ⌥⌘3 (Ctrl+Alt+1–3 on Linux), the View menu's
  "List view" submenu or the palette. A switch only changes the drawing: selection, search, sort and
  the first visible paper stay. In Cards, ↑/↓ move by a row of cards and ←/→ by one card.
- **Columns** (Table): drag a header onto another to move it; drag a header's right edge to resize it
  (the edge follows the pointer, Title gives or takes the difference). Order and widths are saved in
  `ui-settings.json` (`columns`); `Settings::valid` now accepts any order of the eight known columns.
  The Columns menu gained Move left / Move right (keyboard alternative) and Reset order and widths.
  In a narrow list, columns shrink to their minimum, then whole columns leave from Journal
  (`list_layout::fit`; Title never), and the footer says how many are hidden.
- **Continuous scrolling**: Previous / Next are gone. Keyset pages of 100 papers are appended as the
  list scrolls; the next one is requested when the last visible paper is within max(60, 2 screens)
  of the end (`list_layout::should_prefetch`, one request at a time). A refresh of the same list (save,
  Reload, a change elsewhere) keeps the rows on screen until enough are loaded again
  (`Library::refresh`), so the place in the list is kept.
- **Panes**: splitters on the inner edges of the navigation and the docked Inspector (the M6-5
  component). Drag to resize within §8's ranges and without squeezing the main pane below 480; drag
  far past the minimum (or double-click) to collapse — the navigation to its rail, the Inspector
  hidden — and drag back out to open again. Keyboard: ⌘B / ⌥⌘B (existing), ←/→ on a focused splitter,
  palette Widen / Narrow Navigation, Widen / Narrow Inspector, Reset Pane Widths.
- **Persistence**: widths, list form, columns and density in `ui-settings.json`; pane open / closed
  (existing) and the new per-list `scroll` (index of the first visible paper, omitted at the top) in
  `ui-session.json`. Tab switches, Back / Forward and restarts load pages up to that row (≤ 5,000) and
  scroll there.
- **Narrow windows**: the context toolbar shows icon-only actions below a 720 px main pane (before:
  only when the Inspector was a drawer), so dragging the panes wide never clips it.
- **Commands** (registry, palette, menus): `list.view_table`, `list.view_compact`, `list.view_cards`,
  `library.reset_columns`, `layout.widen_navigation`, `layout.narrow_navigation`,
  `layout.widen_inspector`, `layout.narrow_inspector`, `layout.reset_panes`.
- No daemon, IPC, storage or migration change.

### Behaviour that changed on purpose

| Before | Now | Why |
|---|---|---|
| The list showed one keyset page of 50 with Previous / Next and "Page N" in the footer | One continuous list, pages of 100 appended as it scrolls; the footer says "N papers" ("N+ papers" while more remain) | #93 criterion 3 |
| ↑↓, `G`, ⌘A and Shift ranges stopped at the edge of the loaded page | They work on the loaded rows; moving near the end loads the next page | Same |
| Saving, Reload or a change elsewhere reloaded the list from page 1 (scroll reset) | The same list is reloaded in place (rows kept until enough are in) | Keep the place in a long list |
| `Settings::valid` required the eight columns in their fixed order | Any order of the eight known columns, each exactly once | Column reordering |
| Text columns shrank through flex; the table could clip when too many columns were shown | Explicit widths (`column_widths`); whole columns leave from Journal when even the minimums do not fit | No clipping, exact edge drag |
| Context toolbar labels were dropped only when the Inspector was a drawer | Also whenever the main pane is narrower than 720 | Dragging the panes wide never clips it |
| Navigation and Inspector had their own border lines | A splitter on each inner edge is the line | Draggable edges |
| The frame-timing harness phase `list_pages` clicked "Next ›" | `list_far_wheel`, `list_to_end`, `list_compact`, `list_cards`; `--list-only` | The button no longer exists |

Tests changed for these (in `crates/desktop/tests`): `workbench_state` — the two #98 paging tests
became `a_failed_next_page_keeps_rows_and_cursor_and_can_be_retried` and an updated
`stale_page_errors_cannot_cancel_a_new_navigation_after_reload` (same guarantees for appended pages),
and `page_summary_counts_papers_in_the_singular_and_plural` expects the new footer text; `components`
— the #90 key slice ends before the three new #93 bindings, which a new assertion lists;
`shell_session` — the `UiSession` literal gained `scroll`. `scripts/benchmarks/test_frame_timing.py`
also checks the new keys the harness types. No other existing test changed.

## Automated

| Area | Test (`crates/desktop/tests/list_views.rs` unless named) |
|---|---|
| Item heights from the #87 metrics (table rows stay 32 / 24), cycling the forms | `three_forms_follow_the_density_and_keep_table_rows_at_32_and_24` |
| Card grid: columns per width (never below one), paper ↔ item mapping, ↑↓ step | `the_card_grid_maps_papers_to_rows_of_cards_and_never_goes_below_one` |
| `list_layout` setting: default Table, pre-#93 file loads, round trip, unknown value refused | `the_list_form_is_a_setting_and_older_files_load_as_table` |
| Header drag reorder, Move left / right, any order valid, duplicates / missing refused, Title stays visible | `columns_reorder_by_drag_and_any_order_of_the_known_columns_is_valid` |
| Drawn widths: Title takes the rest / text columns give way to their minimum | `the_table_draws_configured_widths_with_title_taking_the_rest_or_giving_way_first` |
| Edge drag follows the pointer, clamps, Title gives the room, persistable | `a_dragged_column_edge_follows_the_pointer_and_title_gives_the_room` |
| Reset order and widths keeps the shown columns | `reset_restores_order_and_widths_but_keeps_the_shown_columns` |
| Narrow lists: whole columns leave from Journal, Title never | `narrow_lists_drop_whole_columns_from_journal_before_anything_is_clipped` |
| Splitter drags clamp to §8's ranges and keep the main pane ≥ 480 (no collapse of the other pane) | `splitter_drags_clamp_to_the_pane_range_and_keep_the_main_pane_wide_enough` |
| Drag past half the minimum collapses; dragging back opens again | `dragging_far_past_the_minimum_collapses_and_dragging_back_opens_again` |
| Keyboard / palette steps use the same bounds | `keyboard_steps_resize_within_the_same_bounds` |
| Prefetch decision (margin, one in flight, end of list) and refill target | `the_next_keyset_page_is_prefetched_before_the_end_is_reached` |
| 10,000 papers scrolled 30 rows at a time: every visible row loaded, 100 requests, no duplicates | `scrolling_through_ten_thousand_papers_appends_pages_without_explicit_paging` |
| A refresh keeps the old rows until enough are in, continues with `follow_up`, keeps the selection; failure keeps the rows; another filter is a new list | `a_refresh_keeps_the_rows_on_screen_until_enough_are_loaded_again` |
| Saved scroll position: load pages, then scroll; shorter list; ≤ 5,000 | `a_saved_scroll_position_loads_its_pages_then_scrolls_there` |
| `ui-session.json` `scroll`: per open list, omitted while empty, old files load, capped, deleted lists dropped | `list_scroll_positions_are_saved_per_open_list_and_old_files_still_load` |
| Widths / form / columns / density in `ui-settings.json`, open state in `ui-session.json` | `pane_state_lives_in_the_two_files_the_adr_names` |
| Commands registered, ⌥⌘1–3, ⌘1–⌘4 / ⌘B / ⌥⌘B unchanged, palette finds them | `view_commands_are_registered_with_conflict_free_shortcuts` |
| Bindings table: new keys after the old ones, no duplicate keys in a context | `components::bindings_table_registers_exactly_the_keys_the_host_bound_before` |
| Every list command is connected and dispatched (native lane) | `native::list_view_ui::tests::every_list_command_is_connected` |
| Appended / failed / stale pages (continuous list) | `workbench_state::a_failed_next_page_keeps_rows_and_cursor_and_can_be_retried`, `::stale_page_errors_cannot_cancel_a_new_navigation_after_reload` |

## In the running app (Linux, Xvfb)

Setup: Ubuntu 24.04 container, Xvfb 1320 × 860 (`-screen 0 1320x860x24`), Mesa lavapipe
(`VK_ICD_FILENAMES` pointing at `lvp_icd.json`), no window manager; debug build of this branch
(`citation-manager`, `papersd`, `papers` copied to a `bin/` directory with the pinned PDFium in
`lib/citation-manager/`, its SHA-256 checked against `scripts/pdfium/runtime-lock.json`). Two libraries:
(1) the 29 fictional records of the #90 run (collections "Reading list" › "Transformers", tag #ml, two
PDFs), started with a `ui-settings.json` written before #93 (no `list_layout`; it loaded as Table);
(2) the #30 generator's 10,000 synthetic papers (seed 30, `scripts/benchmarks/representative_seed.rs`
through `frame_timing.py`, 20 PDFs × 4 pages) for continuous scrolling. Screenshots 01–14 were taken
with a build that lacked only the last fix (a pane collapsed by dragging keeps the width it had before
the drag); 15 onwards with the committed code (formatting aside). Driven with xdotool (keys go to
the window under the pointer, so the pointer stays inside the window in narrow-window steps). Every
result below was checked on its screenshot; files were checked where stated. No screenshot shows a
file path.

### List forms

| Step | Result | Screenshot |
|---|---|---|
| Library in Table, one paper selected | pass | [01](ISSUE_93/01-table.png) |
| ⌥⌘2 (Ctrl+Alt+2): two-line rows, the same paper selected, status "List view: Compact" | pass | [02](ISSUE_93/02-compact.png) |
| ⌥⌘3: Cards, three per row at this width, same selection; `ui-settings.json` has `"list_layout":"Cards"` (checked in the file) | pass | [03](ISSUE_93/03-cards.png) |
| In Cards ↓ then →: down one row of cards (+3), then the next card | pass | [04](ISSUE_93/04-cards-keys.png) |
| Footer switch "Table": back to the table | pass | [05](ISSUE_93/05-footer-table.png) |
| View menu › List view lists the three with Ctrl+Alt+1/2/3, the current one checked | pass | [12](ISSUE_93/12-view-list-submenu.png) |
| Palette "show list": the three commands with their shortcuts | pass | [20](ISSUE_93/20-palette-list-views.png) |
| Sort by Journal (header), then ⌥⌘3: the cards keep Journal A→Z and the selection | pass | [14](ISSUE_93/14-sort-kept-cards.png) |

### Columns

| Step | Result | Screenshot |
|---|---|---|
| Drag the Year header onto Author: a "Year" chip follows the pointer, Author's header highlights | pass | [06](ISSUE_93/06-column-drag.png) |
| Drop: Year is first; status "Moved the Year column"; saved order in `ui-settings.json` | pass | [07](ISSUE_93/07-column-moved.png) |
| Drag Author's right edge 61 px right: the edge follows the pointer, Title narrows, Journal / PDF stay; saved Author 206, Title 212 | pass | [08](ISSUE_93/08-column-resize.png) |
| Right-click the header: column toggles, Move left ▸, Move right ▸, Reset order and widths | pass | [09](ISSUE_93/09-columns-menu.png) |
| Keyboard only: ↓ to Move right, → into it, ↩ on Year: Year moves after Author | pass | [10](ISSUE_93/10-move-right-menu.png) [11](ISSUE_93/11-moved-by-keyboard.png) |
| Dark: dragging the Title header | pass | [42](ISSUE_93/42-dark-column-drag.png) |

### Panes

| Step | Result | Screenshot |
|---|---|---|
| Drag the navigation's edge from 220 to ~300 (mid-drag) | pass | [15](ISSUE_93/15-nav-splitter-drag.png) |
| Drag the Inspector's edge left: navigation 298, Inspector 462 saved (`ui-settings.json`); the context toolbar switches to icon-only actions and nothing is clipped | pass | [16](ISSUE_93/16-panes-resized.png) |
| Drag the navigation edge to x = 40: the navigation becomes the rail; drag the Inspector edge to the right edge: it hides. `ui-session.json` panes both `false`; the saved widths stay 298 / 462 | pass | [17](ISSUE_93/17-both-collapsed-by-drag.png) |
| ⌘B, ⌥⌘B (Ctrl+B, Ctrl+Alt+B): both back at 298 / 462 | pass | [18](ISSUE_93/18-reopened-by-keys.png) |
| Hover the Inspector splitter: tooltip "Inspector width" with how to resize / hide and its shortcut; double-click: the Inspector hides (`inspector_open: false`) | pass | [19a](ISSUE_93/19a-splitter-tooltip.png) [19](ISSUE_93/19-double-click-hides-inspector.png) |
| View menu › Panes and palette "inspector": toggles (checked), Widen / Narrow, Reset Pane Widths. Reset Pane Widths from the palette (in an earlier session with a build of this branch) wrote 220 / 380 | pass | [13](ISSUE_93/13-view-panes-submenu.png) [21](ISSUE_93/21-palette-panes.png) |
| Window 1000 wide: the Inspector becomes a drawer (⌥⌘B opens it), list and toolbar unclipped | pass | [22](ISSUE_93/22-narrow-1000.png) [23](ISSUE_93/23-narrow-1000-drawer.png) |
| Window 680 wide: rail + drawer; Table, Cards (2 per row) and Compact all fit without horizontal clipping | pass | [24](ISSUE_93/24-narrow-680.png) [25](ISSUE_93/25-narrow-680-cards.png) [26](ISSUE_93/26-narrow-680-compact.png) |
| Dark: the narrow window's drawer | pass | [43](ISSUE_93/43-dark-narrow-drawer.png) |

### Tabs, search and restart

| Step | Result | Screenshot |
|---|---|---|
| ⌘-click "Reading list" (new tab), select "Annotation tools…" in Compact | pass | [27](ISSUE_93/27-reading-list-tab-compact.png) |
| ⌃Tab to Library, select "Explaining recommendation…"; ⌃Tab back: Reading list still has its selection; ⌘[ back to Library: its selection too | pass | [28](ISSUE_93/28-library-tab-other-selection.png) [29](ISSUE_93/29-reading-list-selection-kept.png) [30](ISSUE_93/30-back-library-selection-kept.png) |
| Search "reading" (results tab); ⌥⌘3; ⌘1 then ⌘[: the query, results and the hit cursor are unchanged | pass | [31](ISSUE_93/31-search-results.png) [32](ISSUE_93/32-search-kept-after-form-switch.png) [33](ISSUE_93/33-search-kept-after-back.png) |
| Quit (⌘Q) with Cards, moved / resized columns, panes 298 / 462, sort Journal, three tabs; start again: all of it is back. Start-up did not rewrite `ui-settings.json` (`cmp` with a copy taken before the quit: identical) | pass | [34](ISSUE_93/34-restart-restores-layout.png) |
| Dark: cards and compact rows | pass | [40](ISSUE_93/40-dark-cards.png) [41](ISSUE_93/41-dark-compact.png) |

### 10,000 papers: continuous scrolling and its saved position

| Step | Result | Screenshot |
|---|---|---|
| Start: the first page, footer "100+ papers · Default order" | pass | [50](ISSUE_93/50-10k-first-page.png) |
| 150 wheel ticks: rows 274–294 on screen, "400+ papers" — pages were appended while scrolling, no button | pass | [51](ISSUE_93/51-10k-wheel-continues.png) |
| Vim `G` ×140 (debug build, 200 ms apart): each `G` reaches the last loaded row and the next page follows; stopped at paper 3,899, "4000+ papers" | pass | [52](ISSUE_93/52-10k-G-loads-pages.png) |
| Release build, `G` until the end (harness phase `list_to_end`): "10000 papers", no "+" | pass | [frame-timing/…/shot-list-end](ISSUE_93/frame-timing/linux-local-m610-final1/shot-list-end.png) |
| Quit: `ui-session.json` has `"scroll":[{"object":{"List":"Library"},"row":3880}]` (checked in the file). Start again: the list loads its pages and shows rows 3880–3899 with paper 3,899 selected | pass | [53](ISSUE_93/53-10k-restart-restores-row.png) |
| ⌘-click "Bench collection 0" (new tab, its own list from the top), ⌃Tab back: Library at row 3880 again | pass | [54a](ISSUE_93/54a-10k-other-tab.png) [54](ISSUE_93/54-10k-tab-back-restores-row.png) |
| ⌘R (Reload) there: the rows stay at 3880 while the list reloads ("4000+ papers" again) | pass | [55](ISSUE_93/55-10k-reload-keeps-place.png) |
| ⌥⌘3: cards starting at paper 3,879 (the row of cards that holds 3,880) | pass | [56](ISSUE_93/56-10k-cards-same-place.png) |

## Frame timing with 10,000 papers (the #86 / M6-3 method)

Same harness as [#86](ISSUE_86.md) (`scripts/benchmarks/frame_timing.py`, release build, recorder
`CM_FRAME_TIMING` + GPUI `ZED_MEASUREMENTS`, private Xvfb 1400 × 900, xdotool, nearest-rank
quantiles), on the #30 library of 10,000 papers (seed 30; 20 PDFs × 4 pages, enough for the list
phases), with `--list-only`. On this host the harness's Xvfb needed `VK_ICD_FILENAMES` set to the
lavapipe ICD (without it the GUI drew 4 frames and nothing more — a first run discarded for that
reason). The baseline is origin/main (4e16635) built and run with its own harness on the same
library and host. Raw files: [ISSUE_93/frame-timing/](ISSUE_93/frame-timing/).

New phases: `list_far_wheel` — 300 wheel ticks 20 ms apart down the table (prefetching across about
six pages; ~600 papers loaded at the end); `list_to_end` — vim `G` ×120, 150 ms apart (each press
jumps to the last loaded paper, the Inspector shows it, the next page arrives), reaching all 10,000;
`list_compact` / `list_cards` — 2 × (60 down + 60 up) wheel ticks in those forms. `list_wheel` and
`list_keys` are #86's.

"app" = render → paint (no present), "GPUI" = draw + present (lavapipe software rendering).

| Run | Phase | app n | app p50 / p95 / max (ms) | >16.7 / >8.3 | GPUI n | draw+present p50 / p95 / max (ms) |
|---|---|---:|---:|---:|---:|---:|
| #93 final1 | list_wheel | 205 | 6.35 / 8.25 / 11.12 | 0 / 9 | 205 | 22.9 / 27.1 / 40.7 |
| #93 final1 | list_keys | 188 | 7.32 / 11.01 / 14.06 | 0 / 35 | 166 | 25.6 / 36.0 / 50.3 |
| #93 final1 | list_far_wheel | 136 | 9.17 / 14.67 / 20.96 | 2 / 99 | 136 | 38.9 / 53.2 / 61.9 |
| #93 final1 | list_to_end | 307 | 6.67 / 33.53 / 46.89 | 96 / 125 | 278 | 40.1 / 71.9 / 89.2 |
| #93 final1 | list_compact | 158 | 5.60 / 8.97 / 14.85 | 0 / 10 | 158 | 30.6 / 39.6 / 50.6 |
| #93 final1 | list_cards | 155 | 7.92 / 11.45 / 15.57 | 0 / 46 | 155 | 36.4 / 53.3 / 73.0 |
| #93 final2 | list_wheel | 205 | 2.30 / 3.22 / 4.32 | 0 / 0 | 205 | 15.1 / 19.0 / 24.1 |
| #93 final2 | list_keys | 195 | 6.74 / 10.74 / 29.01 | 3 / 26 | 168 | 23.1 / 29.1 / 52.0 |
| #93 final2 | list_far_wheel | 197 | 7.15 / 9.98 / 13.05 | 0 / 73 | 197 | 23.5 / 28.0 / 32.1 |
| #93 final2 | list_to_end | 311 | 5.64 / 26.48 / 40.62 | 95 / 96 | 272 | 23.3 / 44.9 / 56.8 |
| #93 final2 | list_compact | 155 | 5.18 / 6.25 / 8.43 | 0 / 1 | 155 | 20.7 / 24.7 / 27.8 |
| #93 final2 | list_cards | 156 | 7.01 / 9.90 / 12.22 | 0 / 21 | 156 | 25.9 / 32.6 / 39.5 |
| main baseline | list_wheel | 205 | 4.78 / 8.83 / 14.58 | 0 / 19 | 205 | 25.1 / 31.1 / 42.8 |
| main baseline | list_keys | 184 | 7.09 / 9.87 / 15.56 | 0 / 33 | 168 | 27.5 / 32.8 / 41.1 |
| main baseline | list_pages (Next ›) | 8 | 23.05 / 27.47 / 27.47 | 5 / 5 | 8 | 44.5 / 52.2 / 52.2 |

Reading:

- **Continuous scrolling meets the 60 Hz app budget.** In every scrolling phase (wheel, far wheel
  across pages, keys, compact, cards) the p95 is 3.2–14.7 ms, below 16.7 ms; the few frames above it
  (≤ 3 per phase) are the frames a new page lands in. The 120 Hz budget (8.3 ms) is exceeded at p95
  in most phases, as on main (`list_wheel` 8.83, `list_keys` 9.87). Two earlier runs of the same code
  before the last commit gave `list_wheel` p50 6.7–7.1 / p95 10.0–10.6 ms; `final2`'s 2.3 / 3.2 ms
  `list_wheel` is an outlier I could not explain (its span shows the list moving for 9.7 s).
- **Jumps exceed it, as page switches did.** `list_to_end` (each `G` draws a screen of new rows and the
  Inspector's new paper) has 95–96 of ~310 frames over 16.7 ms (p95 26–34 ms) — about one per `G` press;
  the frames between them are ~6 ms. On main the comparable operation, a page switch with Next ›, took
  23–27 ms in 5 of 8 frames. With all 10,000 papers loaded, scrolling frames stayed ~6 ms (no cost
  that grows with the number loaded).
- **Not like for like with main:** main's lists hold 50 rows, so its `list_wheel` / `list_keys` stop
  moving at the end of the page and the rest of those phases are cheaper, stationary frames; #93's
  keep scrolling through new rows. A diagnostic run of this branch with prefetching switched off
  (`list_far_wheel` stops at row 100) gave far-wheel p50 5.3 ms against 7.2–9.2 ms with it, i.e. the
  difference is drawing new rows, not loading.
- present (lavapipe, CPU rasterising) is over budget everywhere, on main as well (see #86): not a
  property of this change, and not representative of a GPU.

## Not verified here

- macOS and a real GPU / display: only Linux under Xvfb with lavapipe (the frame numbers above are
  software rendering in a shared VM; #86's caveats apply).
- `G` jumps in a 10,000-paper list are over the 60 Hz budget (above); not optimised in this change.
- The splitter's own ←/→ (16 px) was not exercised: the splitter is focusable by clicking, but the
  `Library` context binds Tab to field navigation, so it is not a Tab stop; the palette's Widen /
  Narrow commands (20 px) are the keyboard path that was checked (Reset Pane Widths in the running app,
  steps in the unit tests).
- IME / text input are untouched by this change and were not re-tested.
- A file written by this build read by an older build (it falls back to the default layout, ADR §20):
  reasoned from `deny_unknown_fields`, not run.
- Drag-and-drop with a real mouse and trackpad (only xdotool's synthetic pointer); touch and
  high-DPI scaling.
