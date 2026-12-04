# #95 M6-12: PDF Split View (two PDFs side by side, independent panes, scroll sync, shared render cache, saved and restored) — validation

Design: [application-shell ADR §23](../ADR/application-shell.md#23-m6-1295split-view) (with §4, §6, §22), the #95
section of [desktop-commands-keymap](../ADR/desktop-commands-keymap.md#95-split-view) and
[pdf-viewer](../ADR/pdf-viewer.md). Wireframe: [split-view.svg](../design/shell/split-view.svg). Screenshots:
[ISSUE_95/](ISSUE_95/). Measurements: [ISSUE_95/frame-timing/](ISSUE_95/frame-timing/).

## What changed

- **Split View tabs have content.** `ObjectRef::Split { left, right }` (defined by M6-15, shown as "not available"
  until now) draws two PDF panes side by side under a "Split View" bar (Sync scrolling, Swap sides, Close split,
  Other side, Focus mode, annotation sidebar). Each side has its file and paper name above a compact toolbar
  (page turn, page field, zoom −/+, fit width, page history ← / →).
- **Opening:** ⌘\ / Ctrl+\ (`pdf.split`, the PDF context toolbar's Split that #107 showed disabled, the palette)
  pairs the PDF tab shown (left) with the PDF tab used before it (right), or with itself when there is no other
  PDF tab; "Split View: This PDF Twice" (`pdf.split_same`) always shows one PDF twice; the tab menu of another
  PDF tab has "Split View with Current PDF". Both sides start where their tabs were; the PDF tabs stay open.
  An open split of the same pair is reused.
- **Per-side view state** (`TabView::split: SplitView { left, right, sync, focus }`, each side a `PdfView`):
  page, zoom, rotation and page history per side, the focused side and scroll sync, saved in `ui-session.json`
  (numbers and IDs only, omitted while default) and restored; carried by duplicate, close / reopen.
- **The focused side** has the keyboard, the find bar, the annotation bar, the floating selection toolbar, the
  annotation sidebar and the form: annotation writes and their undo go to that side's paper only, and only once
  it is loaded (the M6-11 `pdf_action_paper` / `pdf_tab_writable` rules). A press anywhere in the other side, ⌥⌘O
  (`pdf.split_other_pane`), the bar's Other side or Tab into its pages moves the focus there first.
- **Independent per side:** pages, zoom, rotation, page history, text selection, find (a side's find is parked
  in its viewer while the other side is focused, still marks its matches, and is searched again when the side is
  focused); the other side draws its paper's annotations.
- **Scroll sync** (`pdf.split_sync`, ⌥⌘S, off by default, saved): relative and page-for-page
  (`ScrollSync`, `pdf_viewer::page_position`), without echo at a clamped end.
- **One render cache for both sides:** `LibraryView::page_cache` (the single-PDF 64 MB / 48-page budget), keys
  carry the rotation (`RenderKey::turns`), one window-wide render serial, page metadata shared by both sides,
  no duplicate in-flight renders.
- **Swap sides / Close split** (`pdf.split_swap`, `pdf.split_close`, from the wireframe): trade sides with
  their views; turn the tab into the focused side's PDF tab (Back returns to the split).
- **Missing attachment:** on restore (or `Workspace::forget`) a split that lost a side becomes the other side's
  PDF tab with that side's view; both lost → closed; never another paper. While open, a side whose attachment
  left its paper's list shows "This PDF is no longer attached to the paper." with Open paper.
- **M6-19 hook:** `Workspace::set_split_side` + `LibraryView::place_in_split(source_tab, side)`; the tab menu's
  "Show in Left / Right Side of Split View" uses it now.
- **Measurement hook:** `frame_timing.py --split` (second PDF, ⌘\, page both sides, synced wheel, RSS at each step).
- **IPC / storage:** none. No protocol, daemon, storage or migration change.

### Behaviour that changed on purpose

| Before | Now | Why |
|---|---|---|
| `pdf.split` (PDF toolbar "Split") was a deferred placeholder, disabled with "Split View arrives with M6-12 (#95)" | Connected (`Requirement::PdfSplit`) | #95 |
| A restored Split tab showed "Split view is not available in this build" | Shows the two PDFs | #95 |
| A split with one missing side was restored as the other PDF at its first page | …at the side's saved page / zoom / history | §6.5 + #95 "never linked to the wrong paper" |
| `Workspace::forget` judged a split by the split object itself | By both of its PDFs (as restore did) | Consistency (found while testing) |
| PDF toolbar's page-history arrows ran the `pdf.page_back` / `forward` commands (refused while the paper loads although enabled) | Step the page history directly (pure navigation; enabled exactly when a page is on that side) | Availability must match what the control does (PR #121 lesson 5) |
| `pdf.toggle_outline` was available in any PDF context | Disabled in a split with "The outline is not shown in Split View" | Same lesson |
| A PDF tab's "no longer attached" check used only the form's attachment list | Also the list last read for that paper this session (never while that paper's list is loading) | Needed for the unfocused side of a split |
| Leaving a PDF tab reset its find but left the find bar open (stale query, no matches) | The bar closes with it | Find belongs to its pane (shot 10 shows the old behaviour, 23 the fix) |
| Each viewer had its own render cache | One cache for the window | #95 shared render cache |

Tests changed: `object_tabs` — the `TabView` / `PendingJump` literals gained `split` / `side` (no assertion
changed); `components::bindings_table_registers_exactly_the_keys_the_host_bound_before` — the #94 slice is
bounded and a #95 slice added; `contextual_actions`, `palette`, `commands_keymap` — Split is no longer the one
deferred command: the PDF group's Split is enabled, `deferred_commands()` is empty, the deferred-command
behaviour is tested with a test-registered descriptor instead (`unimplemented_actions_are_never_runnable`), the
toolbar shortcut count is 8 (⌘\), and the requirement list of the availability table includes `PdfSplit`.
`commands_keymap::former_placeholders_are_connected_providers_and_only_split_is_deferred` was renamed
`…_and_none_is_deferred`.

## Criteria

| #95 criterion | Status | Evidence |
|---|---|---|
| Two papers, or two pages of one paper, side by side | **Done** | `opening_a_split_starts_each_side_where_its_tab_was_and_reuses_the_pair`; 01, 10–11 |
| Scroll sync on / off | **Done** (relative, page for page, saved) | `scroll_sync_moves_the_other_pane_by_the_same_pages_without_echo`, `the_reading_position_is_in_pages_whatever_the_zoom`; 03–05, 15 |
| Annotations, search, zoom independent per side | **Done** (writes to the focused side's paper; find parked per side; zoom / rotation / history per side) | `the_focused_side_decides_the_pdf_the_form_and_the_commands_act_on`, `a_jump_belongs_to_the_pane_that_asked_even_on_the_same_pdf`; 05–09, 12 |
| Shared render cache, within the M6-2 budget | **Done** — one cache and budget; RSS measured (below): split with both sides paged 261.9 MiB total vs one PDF tab paged 274.9 MiB, under 350 MB | `both_panes_share_one_render_cache_and_a_rotation_is_its_own_image`; frame-timing run |
| M6-11 tab contract: left / right paper + attachment, page, zoom, sync saved and restored | **Done** (also rotation, page history, focused side) | `a_split_is_saved_as_numbers_and_comes_back_with_both_sides_focus_and_sync`, `duplicate_close_and_reopen_keep_both_sides`, `every_split_view_change_is_seen_by_the_session_fingerprint`; 15 |
| Missing attachment → error or fallback, never the wrong paper | **Done** (restore and `forget`: other side's PDF tab with its view; while open: per-side "no longer attached") | `a_split_whose_attachment_is_gone_becomes_the_other_sides_pdf_tab_never_another_paper`, `a_pdf_opened_from_elsewhere_goes_to_the_pane_that_shows_it_never_another_paper`; 22 |
| Hook for M6-19 drag and drop (not the drag itself) | **Done** (`set_split_side` / `place_in_split`) | `the_m6_19_hook_puts_a_pdf_into_one_side_and_keeps_the_other`; 21 |
| GUI operated under Xvfb with screenshots | **Done (Linux / Xvfb / lavapipe only)** | below |

## Automated

| Area | Test (`crates/desktop/tests/split_view.rs` unless named) |
|---|---|
| Open a split from two tabs' views; reuse the pair; order is identity; same PDF twice; full strip refused | `opening_a_split_starts_each_side_where_its_tab_was_and_reuses_the_pair` |
| Focused side decides the PDF, the form paper (writes) and the panes' order; `NotSplit` | `the_focused_side_decides_the_pdf_the_form_and_the_commands_act_on` |
| Only the shown split renders, both sides; a route covers it | `only_the_shown_tab_renders_both_panes_of_a_split_share_that` |
| Opened PDF goes to the side showing it (focused first), matched by paper and attachment | `a_pdf_opened_from_elsewhere_goes_to_the_pane_that_shows_it_never_another_paper` |
| Partner: last-shown other PDF tab, closed tabs and duplicates excluded, restored tabs use neighbours | `split_view_pairs_with_the_pdf_tab_used_before_it` |
| M6-19 hook: one side replaced, other kept, focus moves, views clamped, splits only | `the_m6_19_hook_puts_a_pdf_into_one_side_and_keeps_the_other` |
| Swap sides / Close split | `swap_sides_and_close_split_keep_each_pdf_with_its_own_view` |
| Saved as numbers, restored with both sides / focus / sync / history; default not written; clamped; unknown fields refused; split view only on splits | `a_split_is_saved_as_numbers_and_comes_back_with_both_sides_focus_and_sync` |
| Missing side on restore and at run time; both missing; replacement only the split's own PDFs | `a_split_whose_attachment_is_gone_becomes_the_other_sides_pdf_tab_never_another_paper` |
| Duplicate, close / reopen keep both sides | `duplicate_close_and_reopen_keep_both_sides` |
| Every split change schedules a save (session fingerprint) | `every_split_view_change_is_seen_by_the_session_fingerprint` |
| Jumps bound to the pane, also on one PDF twice; parked into that side's view | `a_jump_belongs_to_the_pane_that_asked_even_on_the_same_pdf` |
| Scroll sync: off, relative, no echo, clamped end, both moved, not laid out, just arrived | `scroll_sync_moves_the_other_pane_by_the_same_pages_without_echo` |
| Page positions independent of zoom, round trip | `the_reading_position_is_in_pages_whatever_the_zoom` |
| Shared cache: rotation is part of the key, `retain` drops only what no side shows, one budget | `both_panes_share_one_render_cache_and_a_rotation_is_its_own_image` |
| Command availability (split / same / sync / other / swap / close / outline), busy library, loading side | `split_view_commands_are_available_exactly_when_they_can_act` |
| Captured invocations refused when the PDF changed or the tab became / stopped being a split | `a_split_invocation_is_refused_when_what_it_captured_changed` |
| A pane that loses the form on any path (also `shell_go`: Show in Right Side) draws its paper's latest annotations, keyed by paper (R3) | `a_pane_that_loses_the_form_on_any_path_draws_its_papers_latest_annotations` |
| New keys (⌘\, ⌥⌘S, ⌥⌘O), no clash | `components::bindings_table_registers_exactly_the_keys_the_host_bound_before` |
| Harness: the split partner link, ⌘\ on the macOS driver | `scripts/benchmarks/test_frame_timing.py` `test_the_split_view_partner_is_the_last_pdf_never_the_first` |

## In the running app (Linux, Xvfb)

Setup as in #94: Ubuntu container, Xvfb 1320 × 860 × 24, Mesa lavapipe, no window manager; debug builds of this
branch (`citation-manager`, `papersd`, `papers`) with the pinned PDFium (SHA-256 `1c251efc…a723`). The #94 library
(8 fictional BibTeX records; paper A "Solid electrolyte interphase growth …" with `tanaka-main.pdf`, 14 pages with
an outline; paper B "Grain boundary transport in garnet electrolytes" with `garnet.pdf`, 6 pages) plus a paper
"Supplementary impedance data for SEI growth" registered from the fictional `tanaka-si.pdf` (3 pages) with
`papers add file --yes`, and a fresh window session. Driven with xdotool; results checked on the screenshots, in
`ui-session.json`, the library database (read-only) and the clipboard (`xclip`).

Builds: 01–14 were taken with the build of commit 87a726a; 15–23 with the final code (87a726a plus the find-bar
fix found in 10, see "Behaviour that changed on purpose"). An earlier exploratory pass with intermediate builds
found and fixed: a wrapped two-row side toolbar (made compact), the restore notice wording for splits, and the
availability / keyboard paths below.

- **Two papers (01–02):** garnet and tanaka-main PDF tabs, ⌘\ on garnet → "garnet.pdf | tanaka-main.pdf", left
  focused. A click in the right side moved the focus there (sidebar switched to tanaka's annotations, the form
  loaded tanaka); J ×3 paged only the right side (4 / 14, left 1 / 6).
- **Sync (03–05):** ⌥⌘S on, J ×2 on the right → right 6 / 14, left followed to 3 / 6. Eight wheel steps on the
  *unfocused* left side → both moved (left 4, right 7; the focus stayed right). ⌥⌘S off, the left side's + twice
  (the press focused it) → left 80 %, right still 59 %; wheel on the left moved the left only.
- **Annotation in one side (06):** a drag on the left side's page 5 and Highlight → the highlight is on garnet
  (database: `highlight, page_index 4, garnet.pdf, "Grain boundary transport…"`), the right side unchanged.
- **Find in one side (07–09):** ⌥⌘O, `/impedance` ↩ in the right side → "14 match(es) on 14 page(s)", jump to the
  first match (page Back enabled); the left side has no find. A click in the left side: the find bar went away
  with the right side's focus, the right side still marks its matches (08); ⌥⌘O back: the bar and query returned
  and the search ran again from the current match (09).
- **One PDF twice (10–12):** on the tanaka-main PDF tab, palette "Split View: This PDF Twice". Page field 5 on the
  right, 10 on the left (11; both show the shared highlight / note on p. 5 on the right). The sidebar's p. 5 card
  jumped the *focused* (left) side to 5 and stayed in the split (12). Shot 10 shows a stale "impedance" find bar
  carried over from the previous split: fixed (the bar closes when its pane goes away), checked in 23.
- **Swap / close (13–14):** Swap sides on "garnet | tanaka-main" → "tanaka-main | garnet", tanaka kept the keyboard
  and each kept its zoom (80 % moved right with garnet). Close split → the tab became the tanaka-main PDF tab at
  that side's page.
- **Restart (15):** ⌘\ on the tanaka-main PDF tab paired it with garnet (nearest PDF tab, restored session); right
  side to page 4, zoom +, ⌥⌘S on; Ctrl+Q. Saved (`15-session.json`): left `page 0, back [6]`, right `page 3,
  Percent 67, back [0]`, `sync: true`, `focus: Right`. After the restart the split came back exactly (sync on,
  right focused, 4 / 6 at 67 %, Back enabled on both sides).
- **A side's paper still loading (16–19):** the #94 blocker (a 70,000-character abstract pasted into "A review of
  lithium metal anodes", "Not kept as a draft") holds the form, so the split's focused side (garnet) never gets its
  paper: the sidebar says "Loading annotations…", Highlight / Note / Undo are disabled, a selection's floating
  toolbar has Highlight / Add note / Copy disabled and Cite enabled; vim `h` was refused ("Highlight Selection —
  Open a PDF first"); Cite copied garnet's citation ("Lopez, A.; Weber, L. (2019). Grain boundary transport…",
  the focused side's paper, `xclip`). ⌥⌘O: the other side is also "loading". Discard edits → the focused side's
  paper (tanaka) loaded and its annotations appeared.
- **Tab menu and the M6-19 hook (20–21):** with garnet shown at p. 3, the tanaka-si tab's menu "Split View with
  Current PDF" → "garnet.pdf | tanaka-si.pdf" (left at p. 3). On that split, the tanaka-main tab's menu "Show in Left
  Side of Split View" → "tanaka-main.pdf | tanaka-si.pdf" (tanaka-si kept on the right, left focused).
- **Missing attachment (22):** left side to page 9, Ctrl+Q; with the app stopped, the `tanaka-si.pdf` attachment row
  was deleted from the library database (the `search_attachments_ad` trigger dropped and re-created around the
  delete, because it calls a function only the app registers). On start: "Window restored: 1 tab(s) now show their
  paper instead; 1 Split View(s) lost a PDF that is no longer attached and show the other PDF; …"; the split tab is
  now the tanaka-main PDF tab at 9 / 14 with Back enabled (its side's history). The tanaka-si PDF tab became its
  Paper tab (#94 rule).
- **Find stays with its pane (23):** a find in the garnet PDF tab, then ⌘\ → the split starts without that find bar.

## Memory (M6-2 budget) and frame times (the M6-3 harness)

`scripts/benchmarks/frame_timing.py` (#86 / #94 harness, release build, recorder `CM_FRAME_TIMING` + GPUI
`ZED_MEASUREMENTS`, private Xvfb 1400 × 900, lavapipe, xdotool, nearest-rank quantiles), extended with `--split`:

    VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
    python3 scripts/benchmarks/frame_timing.py --xvfb --papers 2000 --pdfs 20 --pages 20 --tabs 1 --split \
        --pdfium <pinned libpdfium.so> --out m612-split1

Library: the #30 generator, seed 30, 2,000 papers, 20 PDFs × 20 pages (the #94 scale). After #86's one-PDF phases
(the first corpus PDF in a PDF tab, J ×19, page jumps, wheel, j / k), `second_pdf_open` opens the last corpus PDF
by its link, `split_open` presses Ctrl+\ (left: the second PDF, right: the first), `split_page_left` /
`split_page_right` page each side through all 20 pages (J ×19 after a click in that side), and
`split_sync_wheel` turns sync on and wheels the left side up and down 60 steps twice. RSS of the GUI and the
papersd it started, `ps` every 0.5 s, value 3 s after each step (#30 / M6-2 method). Host: 4 vCPU Xeon 2.3 GHz,
16 GB, Docker, no GPU. GUI binary SHA-256 `4b4b5b2f…cf48`, built from the tree of 87a726a (the later find-bar fix
does not touch rendering or caching). Raw files:
[ISSUE_95/frame-timing/linux-local-m612-split1/](ISSUE_95/frame-timing/linux-local-m612-split1/)
(`CARGO_TARGET_DIR` replaced by `<target>`; screenshots of the split steps included).

RSS (MiB, `rss.json`):

| Step | GUI | papersd | Total |
|---|---:|---:|---:|
| Library list, no PDF | 162.8 | 17.6 | 180.4 |
| One PDF tab, first page | 181.1 | 29.0 | 210.2 |
| One PDF tab, all 20 pages paged through (+ jumps, wheel, j / k) | 245.4 | 29.5 | 274.9 |
| Two PDF tabs (second opened, the first inactive) | 221.2 | 29.5 | 250.8 |
| **Split View of the two, just opened** | 223.1 | 29.6 | **252.7** |
| **Split View, both sides paged through all 20 pages** | 232.3 | 29.6 | **261.9** |
| **Split View, after synced wheel scrolling** | 232.3 | 29.6 | **262.0** |

Frames and spans ("app" = render → paint; "GPUI" = draw + present, lavapipe software rendering):

| Phase | app n | app p50 / p95 / max (ms) | >16.7 / >8.3 | GPUI p50 / p95 / max (ms) | spans (ms, p50 / p95 / max) |
|---|---:|---:|---:|---:|---|
| pdf_open (link → PDF tab) | 29 | 6.60 / 17.43 / 26.26 | 2 / 10 | 24.9 / 714.8 / 714.8 | input → first page 162.6; `pdf_first_page` 155.6 |
| page_turn_forward (J ×19, one PDF, Focus mode) | 50 | 3.27 / 11.20 / 15.89 | 0 / 9 | 32.6 / 46.8 / 56.9 | `page_turn` n=19 12.5 / 22.0 / 22.0 |
| pdf_wheel (one PDF) | 206 | 2.34 / 3.92 / 10.49 | 0 / 2 | 26.5 / 34.6 / 37.9 | — |
| second_pdf_open | 24 | 2.46 / 9.27 / 20.63 | 1 / 2 | 24.6 / 49.8 / 49.8 | input → first page 115.3 |
| **split_open (Ctrl+\\)** | 8 | 4.50 / 8.43 / 8.43 | 0 / 1 | 27.9 / 32.7 / 32.7 | input → first page 141.2; `pdf_first_page` 112.1; `tab_switch` 20.2 |
| **split_page_left (J ×19)** | 49 | 4.33 / 6.98 / 8.37 | 0 / 1 | 25.8 / 33.8 / 34.7 | `page_turn` n=19 12.9 / 28.7 / 28.7 |
| **split_page_right (J ×19)** | 44 | 4.37 / 8.34 / 10.95 | 0 / 3 | 26.5 / 33.0 / 35.8 | `page_turn` n=19 14.6 / 25.8 / 25.8 |
| **split_sync_wheel (both sides move)** | 207 | 4.00 / 5.98 / 12.19 | 0 / 2 | 23.6 / 29.9 / 39.4 | — |

Reading:

- **Within the budget.** With both sides paged through every page of two 20-page PDFs, the GUI + papersd total is
  261.9 MiB, below the #83 / #85 350 MB "one PDF open" bound and below one PDF tab paged through the same 20 pages
  (274.9 MiB) in the same run: the two sides share the single 64 MB cache, and each side is half as wide, so a
  page bitmap at fit width has about a quarter of the pixels of the full-width tab's. Synced scrolling added
  nothing (262.0). Opening the split from two PDF tabs added 1.9 MiB (252.7 vs 250.8).
- **Frames:** drawing two sides costs about 1 ms more per frame at p50 than one PDF (4.0–4.4 vs 2.3–3.3 ms) and
  stays within the 60 Hz budget at p95 in every split phase (≤ 8.4 ms); synced scrolling (both sides move every
  frame) p95 6.0 ms. Page turns in a side are as fast as in a PDF tab (`page_turn` p50 12.9 / 14.6 vs 12.5 ms).
  The split's first page arrived 141 ms after the key.
- One run, one host, the 2,000 / 20 × 20 scale; not like for like with #85's 10,000-paper figures.

## R2 review fixes (PR #122, Codex)

1. **Live viewers after an operation that reassigns a side's view.** Viewers were matched to a (tab, side,
   attachment) slot only, so on a split showing one PDF twice (left p. 2, focused right p. 10) Close split saved
   p. 10 into the tab but kept the left viewer (same tab, side `Left`, same attachment) and showed p. 2; Swap
   sides likewise left the pages where they were while moving the focus, and the next capture wrote those stale
   views back. Fix: `Tab::pane_epoch` (not saved) is bumped by every operation that reassigns a pane's saved view
   — `swap_split`, `unsplit`, `set_split_side` (the M6-19 hook and "Show in Left / Right Side"), the
   replacement in `forget`, and Navigate. A viewer remembers the epoch it was built for; `sync_viewer` reuses it
   only for the same epoch, a stale viewer's view is never written back (`viewer_current`: `sync_viewer`,
   `capture_pdf_view`, the session snapshot), and a pending jump or find keyed to that tab is dropped with it.
   Saving a viewer's own view and moving the focus do not bump it. "Split View with Current PDF" and ⌘\ create a
   new tab or reuse an unchanged one, so they were not affected. Test:
   `operations_that_reassign_a_sides_view_start_a_new_pane_epoch`. In the app (debug build of this fix, same
   library): "tanaka-main.pdf twice", left p. 2, right p. 10 focused (r2-01); Swap sides → left 10 / 14 focused,
   right 2 / 14 (r2-02); Close split → the PDF tab at 10 / 14, saved `page: 9` (r2-03).
2. **Pending paper loads on a focus change.** `focus_split_side` invalidated the outstanding paper load only when
   the newly focused side's paper differed from the form's, so focus B (load started) → back to A before B
   arrived left B's load authorized, and its reply replaced the form while A was focused. Fix: every focus change
   calls `PaperLoads::navigated` first (and drops a search hit / link waiting for attachments,
   `find_search.open`, as navigation does), then loads the new side's paper if the form does not hold it. All
   focus paths go through `focus_split_side` (click, ⌥⌘O, Other side, a side's toolbar or page field,
   `open_pdf`); Swap / Close / the hook go through `shell_go` → `enter_active`, which already invalidates. Test:
   `a_paper_load_for_the_side_that_lost_the_focus_is_never_applied` (the `PaperLoads` sequence the host now
   runs). Not reproduced in the app: in this 9-paper library every paper is on the list page, so focusing a side
   sets the form synchronously and no load is in flight.

3. **A change of the focused side alone (round 2).** "Show in Right Side of Split View" with B's own PDF tab, on
   a split A (left, focused) | B, moved the focus to B without changing the split's object, so `shell_go` (which
   compared only the active tab and object) skipped `enter_active`: the right side was focused while the form,
   annotations and undo stayed on A, and B's annotation actions stayed disabled. Structural fix: `shell_go` now
   compares `Tab::shown_key` (tab, object *and focused side*), so any workspace change of the focused side
   re-enters; and both entry points — `enter_active` (PDF and Split tabs) and `focus_split_side` — end in one
   routine, `reconcile_focused_paper`, which invalidates the pending load, a waiting Open PDF and a waiting hit /
   link unconditionally and then shows the focused side's paper and attachment. The paths that change the focused
   side are therefore all covered: `focus_split_side` (click, ⌥⌘O, Other side, a side's controls, `open_pdf`),
   and through `shell_go` Swap sides, Close split and `set_split_side` (hook / tab menu). Test:
   `a_change_of_the_focused_side_alone_is_a_change_of_what_is_shown`. In the app: the tab menu of tanaka-main's
   own PDF tab on "garnet.pdf | tanaka-main.pdf" (r2-04) → the right side is focused, the sidebar lists tanaka's
   annotations, and a selection there has Highlight / Add note / Copy enabled (r2-05).

Self-review for the same two classes across the split code: the parked find and the per-side selection live in
the viewer and go with a rebuilt viewer; scroll-sync positions are reset whenever viewers are rebuilt; the
outline, attachment lists (`attached`) and annotation lists (`notes`) are keyed by document / paper, not by slot;
render replies are matched by key and serial and their requests are cancelled when a viewer goes; find replies
by generation (bumped by the reset); `PendingOpen` by tab and object (both change on swap / close). No other
sibling was found.

## R3 follow-up (PR #122 deferred review finding)

**A pane that loses the form on a `shell_go` path drew an old annotation list.** Split A | B on different papers,
B focused then A (so a list was kept for each), a highlight added to A, then "Show in Right Side of Split View" on
B's PDF tab: the focus moved to B through `shell_go` → `enter_active` → `reconcile_focused_paper`, which skipped
the snapshot that only `focus_split_side` took. `show_paper` replaced A's live list, and A's pane drew the list
kept when A last lost the focus: the new highlight vanished (a deleted one would reappear) until A was focused
again. Display only; the database had the highlight.

Structural fix: the outgoing paper's list is kept where the form's annotation list changes paper, the one place
every path passes through (`reset_annotations`, reached from `set_editor` for every paper change, also when a paper
load arrives later): `PaperNotes::open_paper` (`crate::annotations`) opens the new paper in the annotation history
and files the list the form had read under the paper it was read for (never the incoming one), when a Split View
pane still shows that paper (`split::split_shows`) or a list was kept for it before (Note tabs). A list never read
(`loaded` false) is not written. The snapshot in `focus_split_side` is removed. Paths checked: `focus_split_side`
(click, ⌥⌘O, Other side, a side's controls, `open_pdf` into a side), and through `shell_go` → `enter_active` Swap
sides and Close split (focused paper unchanged: nothing to keep), `set_split_side` (`place_in_split`, the tab
menu's Show in Left / Right Side), `open_pdf` into a tab, and any other tab; all replace the form's paper only
through `set_editor` → `reset_annotations`.

Test: `a_pane_that_loses_the_form_on_any_path_draws_its_papers_latest_annotations` (`split_view.rs`) runs the
scenario with the workspace and the form's transition as the host drives it (added and deleted highlight, B's list
never replaced by A's, Swap sides, a list never read, a paper no pane shows). With the snapshot taken only on the
focus moves inside the split (the previous behaviour, simulated by disabling the write in `open_paper` and
snapshotting before those focus moves) it fails at A's pane: the old list (deleted highlight present, new one
missing); with the fix it passes.

In the app (Linux, Xvfb 1320 × 860, lavapipe, debug builds, the same fictional library as the R2 shots, fresh
window session): garnet and tanaka-main PDF tabs, Ctrl+\ on tanaka-main → "tanaka-main.pdf | garnet.pdf"; a click
in the right side, then the left; a highlight dragged on page 1 of tanaka-main (left); the garnet tab's menu "Show
in Right Side of Split View".

- r3-00, build of 53aea18 (before): the right side (garnet) is focused and the left side no longer shows the
  page 1 highlight, although it is stored (library database, read-only: `highlight, page_index 0`).
- r3-02, build of this change (after): the same steps; the left side still shows the page 1 highlight.

Not run in the app: the deleted-annotation variant (covered by the test only), a paper load still in flight
when the focus moves (every paper of this library is on the list page, as in R2), and macOS. Still open, not
part of this finding: an edit whose reply (or reload) arrives after the form has already left its paper is not
written into the kept list, so the pane shows that edit only once its paper is shown again.

## Not verified here

- macOS and a real GPU / display: only Linux under Xvfb with lavapipe. ⌘\ on macOS (GPUI's key name for the
  backslash with Cmd) and the Quartz driver's backslash key code were not exercised; the harness was not run on
  the macOS runner.
- Scale: 2,000 papers / 20 × 20-page PDFs, one run; not the 10,000 / 1,000 scale of #30.
- An attachment removed **while** a split shows it (the per-side "This PDF is no longer attached" state): the app
  has no operation that removes an attachment, so only the restore path was run (as in #94). The rule is shared with
  the PDF tab's and covered only by code review.
- Keyboard-only switching by Tab into the other side's toolbar or page field, then ↩ / Space (the `ensure_pane`
  path): reasoned and compiled, not driven in the app; the mouse, ⌥⌘O and the bar's Other side were.
- Rotation and Fit page per side in the GUI (Rotate is only in the palette for a side; unit tests cover the
  rotation in the cache key and the saved view).
- Scroll sync with documents of very different page sizes or a side at a much higher zoom (unit tests only).
- Annotations of the unfocused side when its paper's list changes elsewhere while the split is open (e.g. from a
  Note tab): that side draws the list last read for its paper until it is focused again (documented limit).
- Screen readers, IME in the side's page field, high-DPI, a window narrower than 1320 px (the side toolbars wrap
  to two rows when the page count is two digits, e.g. "10 / 14", see 11).
- A `ui-session.json` with a split written by this build read by an older build: falls back to the default window
  (`deny_unknown_fields`, ADR §6.5); reasoned, not run.
- Drag and drop of tabs into a side (M6-19): only the hook exists, used by the tab menu.
- Resizable sides (the wireframe's "resizable"): not built; the sides are half and half.
