# #106 M6-16: Application Shell implementation — validation

Design: [application-shell ADR](../ADR/application-shell.md) (§15 records what this issue
decided while implementing it). Screenshots: [ISSUE_106/](ISSUE_106/).

## What changed

- **Shell regions on every screen** (`crates/desktop/src/native/shell_ui.rs`):
  - ① a global header: Back / Forward, the search slot (scope chip + the search box, where the
    M6-7 component plugs in), Commands (⌘K) and ＋ Add;
  - ② global navigation (Library, Search, Recents, Favorites, Settings at the bottom), separated
    by a divider from ③ the collection tree (expand / collapse, saved), Trash and tags;
  - ④ an object tab strip, ⑤ a breadcrumb and ⑥ a context toolbar that says what is shown
    (screen · scope · selection count) and holds Open, ★ Favorite, the PDF filter, View and the
    Inspector toggle;
  - ⑦ the content host, ⑧ the Inspector (docked, or a drawer in a narrow window) and ⑨ the
    status bar, which now always shows "Local only".
- **Tabs and history** use `cm_desktop::shell::Workspace` unchanged: open (Reuse / Navigate /
  NewTab), close (⌘W), reopen (⇧⌘T), pin, duplicate, ⌃Tab / ⌃⇧Tab, app-wide Back / Forward
  (⌘[ / ⌘]). Added `Workspace::cycle` and `Workspace::forget` (a collection deleted while the
  window is open leaves its tabs and the history).
- **Content host:** List / Search tabs show the library list; Paper tabs (⌘↩, "Open") the
  details form at full width; Note tabs (from the Notes list, "Open in tab") a note in its
  paper's context; Settings is one tab with the Organize & export and API & integrations
  sections. Import review (now ⇧⌘I), Add PDFs and operation reports are routes over the active
  tab (breadcrumb parent or Close returns). PDF, Split and extension tabs show a placeholder
  until M6-11 / M6-12 / M7 add their content.
- **List state per object:** each List / Search object keeps its filter, search text and
  selection, so tab switches and Back / Forward bring them back.
- **Recents / Favorites:** Recents are the papers (a Paper tab or their PDF read), notes and collections actually opened;
  Favorites are explicitly starred papers and collections (toolbar ★, row menu, tree menu).
  Both are private, can be cleared, and are never library data.
- **Restore:** `ui-session.json` beside `ui-settings.json` (worker-written, 0700 / 0600, no
  links, atomic rename, 256 KiB) holds the tabs, history, Recents, Favorites, collapsed
  collections, selections and pane open state (`cm_desktop::shell::session`). Restore reads
  the file, checks with the daemon which papers, attachments and notes still exist (reads only),
  and never fetches, writes or renders. Deleted objects, unreadable or old files fall back to the
  Library with one notice. The file is written only after the next user change.
- **Window:** minimum 640 × 400; below 1080 (220 + 380 + 480 with today's Inspector width, see
  ADR §15) the Inspector becomes a drawer (⌥⌘B); below 700 the navigation is a 48 px rail with
  a collection drawer. Automatic collapse never changes the saved pane state; ⌘B / ⌥⌘B do.
  F6 / ⇧F6 move between regions with a visible focus frame.
- **IPC:** `LoadSession` / `SaveSession` were added (additive; the protocol version is
  unchanged), authorised as `SettingsRead` / `SettingsWrite` like the settings. No storage,
  migration or library data changed.

### Behaviour that changed on purpose

| Before | Now | Why |
|---|---|---|
| ⌘2 Import review | ⌘2 Search (focus the box / show the scope's search); Import review is ⇧⌘I | ADR §14.2 |
| Esc on Settings / PDF screens returned to the Library screen | Esc closes a drawer and returns focus to the main pane; it never switches tabs | ADR §7 (Back is ⌘[) |
| ⌘1 showed the Library screen | ⌘1 shows the Library list in the active list tab (or its tab) | ADR §3.2 |
| One top bar with screen tabs and a ⚙ Settings menu | Header + navigation; Settings in the navigation; View ▾ in the context toolbar keeps the old menu's items | ADR §2 |
| The keyword field sat above the list | The search box is in the header; Enter opens / reuses the Search tab of the current scope; author / year / type / Full text are in the Search tab | ADR §5 |
| Window minimum 1000 × 680 | 640 × 400 with collapse | ADR §9 |
| Clear filters also left the collection | Clear filters keeps the list's scope (it is where the list is, not a filter) | ADR §3.1 |

Tests changed for these: `components::bindings_table_registers_exactly_the_keys_the_host_bound_before`
(⌘2's action, the #106 keys after the #88 ones, no duplicate key + context) and
`components::shortcut_text_comes_from_the_table_not_from_views` (⌘2 → Search, ⇧⌘I → Import review,
the new keys). No other existing test changed.

Preview-before-save is unchanged: tab switches, Back and restore never confirm or discard a
draft; a Paper tab whose paper is blocked by another paper's unsaved edits says so instead of
replacing them. The network is used only on explicit actions (the status bar shows "Network: DOI
lookup" while one runs).

## Automated

| Area | Test |
|---|---|
| Recents keep opened objects newest first, never places; bound | `shell_session::recents_keep_opened_objects_newest_first_without_places` |
| Favorites only papers / collections, explicit, full is refused | `shell_session::favorites_are_explicit_papers_and_collections_only` |
| Session JSON round trip, IDs only, history survives the restart | `shell_session::a_session_round_trips_as_ids_only` |
| Deleted collection / paper: tabs closed (never widened), lists pruned, Library when nothing is left | `shell_session::deleted_collection_and_paper_fall_back_safely` |
| Corrupt, unknown-field, future-version, oversized and old files | `shell_session::corrupt_old_and_oversized_files_restore_the_library` |
| Oversized lists cut to bounds; hand-edited invalid favorite ignored | `shell_session::oversized_lists_are_cut_to_their_bounds` |
| Restore checks cover tabs, history, Recents and Favorites | `shell_session::referenced_papers_cover_tabs_history_and_lists` |
| ⌃Tab cycling records history | `shell_session::ctrl_tab_cycles_and_records_history` |
| A collection deleted while open closes its tabs and history | `shell_session::forgetting_a_deleted_collection_closes_its_tabs_and_history` |
| Scope ↔ library filter | `shell_session::scopes_map_to_library_filters` |
| Selection restore keeps focus and range anchor | `library_list::restored_selection_keeps_focus_and_range_anchor` |
| `ui-session.json` private, bounded, never follows links | `cm-daemon` `library_workbench::window_session_is_private_bounded_and_never_follows_links` |
| Key table: #106 keys, no duplicates, ⌘2 → Search | `components::*` (above) |
| Every GPUI binding parses | `native::tests::every_key_binding_parses_on_this_platform` |
| The #105 contract (unchanged) | `shell_contract::*` |

## In the running app (Linux, Xvfb)

Setup: Ubuntu 24.04 container, Xvfb 1320 × 860, Mesa lavapipe, IBM Plex Sans; debug build of
this branch (`citation-manager`, `papersd`, `papers` copied to a `bin/` directory with the pinned
PDFium beside it so PDFs render). Library seeded with 24 generated BibTeX records (`papers
import`), collections "Reading list" › "Transformers" and "Thesis" and tag #ml created in the
Settings tab, 5 + 3 records imported into the collections. Driven with xdotool; every result
below was checked on its screenshot. Screenshots that showed the private settings path are
cropped or masked.

### Walkthrough: Library → Collection → Search → Back / Forward → Settings → Library

| Step | Result | Screenshot |
|---|---|---|
| Library, select "Retrieval-augmented reading assistants"; toolbar says "List · in All papers · 1 selected" | pass | [01](ISSUE_106/01-walk-library-selection.png) |
| Click "Reading list" in the tree: the active list tab navigates; breadcrumb Library › Reading list; select "Annotation tools…" | pass | [02](ISSUE_106/02-walk-collection.png) |
| ⌘F, type "reading", ↩: a "Search: Reading list" tab, scope chip "In: Reading list", "Searching in Reading list", breadcrumb Library › Reading list › Search | pass | [03](ISSUE_106/03-walk-search-in-collection.png) |
| Select a hit, ⌘[: back to the Reading list tab, its selection and Inspector paper unchanged | pass | [04](ISSUE_106/04-walk-back-to-collection.png) |
| ⌘[ again: the Library list comes back (as a new tab, per the contract) with its earlier selection | pass | [05](ISSUE_106/05-walk-back-to-library.png) |
| ⌘] ⌘]: forward to the search, with its text "reading" and the selected hit restored; Forward disabled at the end | pass | [06](ISSUE_106/06-walk-forward-to-search.png) |
| Settings in the navigation: Settings tab, breadcrumb Settings › Organize & export | pass | [07](ISSUE_106/07-walk-settings-tab.png) |
| ⌘1: the Library tab again, selection still on the same paper | pass | [08](ISSUE_106/08-walk-library-again.png) |

### Regions, navigation, tabs

| Check | Result | Screenshot |
|---|---|---|
| Collection menu in the tree (Open, Open in New Tab, Search in Collection, Add to Favorites) | pass | [10](ISSUE_106/10-tree-collection-menu.png) |
| Favorites (⌘4): the starred collection and paper; star shown in the tree and toolbar; Remove submenu, Clear | pass | [11](ISSUE_106/11-favorites-list.png) |
| Recents (⌘3): the opened collection; Clear Recents | pass | [12](ISSUE_106/12-recents-list.png) |
| ⌘↩ on a row: Paper tab with the details at full width; breadcrumb Library › paper | pass | [13](ISSUE_106/13-paper-tab.png) |
| Reading a paper's PDF puts the paper in Recents (with the opened collection and note) | pass | [16](ISSUE_106/16-recents-after-reading-pdf.png) |
| ⌘2 from a list tab shows the open search ("neural" in Reading list), with its text | pass | [17](ISSUE_106/17-ctrl-2-shows-open-search.png) |
| Tab menu (Pin, Duplicate disabled for a list, Close ⌘W, Reopen ⇧⌘T). The tab's own tooltip overlaps the first entry in this capture | pass (cosmetic overlap noted) | [14](ISSUE_106/14-tab-menu.png) |
| Pinned tab moves to the left as an icon; ⌘-click on a collection opened it in a new tab | pass | [15](ISSUE_106/15-pinned-tab.png) |
| Import review (⇧⌘I) is a route over the active tab: breadcrumb … › Import review, Close | pass | [28](ISSUE_106/28-import-review-route.png) |
| ⌘2 focuses the header search box (no search open for this scope yet) | pass | [29](ISSUE_106/29-ctrl-2-search-box.png) |
| Note tabs: "Open in tab" on a note; the Note tab; "Show in paper" opens the Paper tab with the note selected | pass | [60](ISSUE_106/60-notes-open-in-tab-button.png) [61](ISSUE_106/61-note-tab.png) [63](ISSUE_106/63-note-show-in-paper.png) |

### Keyboard and focus

| Check | Result | Screenshot |
|---|---|---|
| F6 from the list: Inspector (accent frame) → header search → navigation → tab strip → context toolbar → list (status bar skipped); ↓ then moves the list selection | pass | [20](ISSUE_106/20-f6-inspector.png) [21](ISSUE_106/21-f6-header.png) [22](ISSUE_106/22-f6-navigation.png) [23](ISSUE_106/23-f6-tabs.png) [24](ISSUE_106/24-f6-toolbar.png) [25](ISSUE_106/25-f6-main-arrow-moves.png) |
| Esc on the Settings tab stays on Settings; ⌘W closes it (Library active); ⇧⌘T reopens it | pass | [26](ISSUE_106/26-esc-ctrl-w-ctrl-shift-t.png) |
| ⌃Tab activates the next tab; ⌘B collapses the navigation to the rail | pass | [27](ISSUE_106/27-ctrl-tab-ctrl-b.png) |

### Themes and density

| Check | Result | Screenshot |
|---|---|---|
| Dark, Comfortable | pass | [30](ISSUE_106/30-dark-comfortable.png) |
| Dark, Compact (toolbar 32, tabs 28, rows 24) | pass | [31](ISSUE_106/31-dark-compact.png) |
| Light, Compact | pass | [32](ISSUE_106/32-light-compact.png) |
| Light, Comfortable | pass | [01](ISSUE_106/01-walk-library-selection.png) |

### Narrow window

| Check | Result | Screenshot |
|---|---|---|
| 1000 px: the Inspector collapses; toolbar labels become icons | pass | [40](ISSUE_106/40-1000-inspector-collapsed.png) |
| ⌥⌘B opens the Inspector drawer over a scrim; Esc closes it | pass | [41](ISSUE_106/41-1000-inspector-drawer.png) |
| 680 px: the navigation is the rail; the Collections icon opens the tree drawer; header buttons are icons | pass | [42](ISSUE_106/42-680-rail-and-tree-drawer.png) |
| 640 × 400 (the minimum) still lays out | pass | [43](ISSUE_106/43-640x400-minimum.png) |
| Widening again docks both panes at their saved widths; `ui-session.json` still says both open | pass | [44](ISSUE_106/44-widened-panes-return.png) |

### Restore after restart

| Check | Result | Screenshot |
|---|---|---|
| Restart: tabs, the active tab, the list selection, favorites (star in the tree) and Back come back | pass | [50](ISSUE_106/50-restart-restored.png) |
| A collection deleted while the window is open: its pinned tab closes with a notice | pass | [51](ISSUE_106/51-delete-while-open-closes-tab.png) |
| A collection deleted while the app was closed (the earlier session file put back): its tab is dropped, Recents / Favorites pruned, one notice; the saved active Paper tab is shown | pass | [52](ISSUE_106/52-restart-deleted-collection-fallback.png) |
| Restore did not rewrite the file (`cmp` with the copy: identical) | pass | — |
| A truncated (corrupt) `ui-session.json`: the window starts at the Library with a notice; the file stays as it was until the next change | pass | [53](ISSUE_106/53-restart-corrupt-session-file.png) |
| A Note tab comes back after a restart (its annotation is checked first) | pass | [62](ISSUE_106/62-note-tab-restored.png) |

## Not verified here

- macOS: not run (no macOS runner in this session). The key bindings parse on Linux
  (`every_key_binding_parses_on_this_platform`); the ⌘ spellings are the same table.
- PDF, Split and extension tab content: out of scope (M6-11 / M6-12 / M7); only the placeholder
  and the restore rules were exercised by tests, not in the GUI.
- Screen reader output: the regions carry AccessKit roles (navigation, toolbar, tab list, main,
  complementary) but no assistive technology was run.
- Search text in a restored Search tab: not saved by design (M6-7 / M6-11 own the search
  state); after a restart the search tab shows its scope without the old text.

## Review follow-up (PR #113)

Three review findings, fixed with the decision logic outside `native/` so tests reach it.

| Finding | Fix | Test |
|---|---|---|
| A Paper tab blocked by another paper's unsaved edits stayed on "Loading paper…" after those edits were saved or discarded | The blocked paper is remembered (`shell::loads::PaperLoads::block`); after a save reply or Discard, `resume` loads it if its tab is still active and the editor does not show it. Unsaved edits are never replaced | `shell_loads::a_blocked_paper_tab_loads_its_paper_once_the_edits_are_saved_or_discarded` |
| A paper load (`LibraryRequest::Get` on the editor lane) that finished after the user switched tabs replaced the active tab's paper and selection, even when the switch started no load | Every such load now goes through `load_paper`, which records the expected paper; any tab activation (`enter_active`: switch, Back / Forward, close, restore) clears it and the pending hit / link target, and `Event::Loaded` is applied only when `PaperLoads::accept` matches. Search hits, `paper://` links, import / PDF results and the bulk refetch still apply when no navigation happened | `shell_loads::a_load_is_dropped_after_navigation_even_when_the_new_tab_starts_none`, `shell_loads::only_the_latest_load_is_accepted_and_only_once` |
| The shared full-text hits, request and "load more" cursor could belong to another view after a tab switch when the list filter was equal, so no reload reran the search | Each list / search view keeps the first page of the full-text request it last ran; on activation `search::on_activate` reruns it from page one when the shown results are another search's, clears them when the view has run none, and keeps them (with their pagination) when they are its own. Tab switches no longer rerun full text from the (possibly unsubmitted) search box text | `search_ui::activating_a_search_view_reruns_its_own_fulltext_query`, `search_ui::activating_keeps_results_that_are_the_views_own` |

The tests fail when the fix's logic is reverted (checked by making `navigated` keep the
expected paper, `resume` return nothing and `on_activate` always keep the results: 4 of the 5
new tests fail). Wiring them into the GPUI view (`shell_ui.rs`, `mod.rs`) has no unit test; it
was checked in the running app below.

Duplicate Search tabs of one scope still share one view state: the list state is kept per
object (`ObjectRef`), not per tab, until M6-11 stores view state in the tab. Two duplicates
therefore show the same query rather than another query's results.

### In the running app (Linux, Xvfb), before and after

Debug builds of the PR head before the fix (9989e62) and with it, each on its own library
seeded with 24 generated BibTeX records (`papers import`), Xvfb 1320 × 860, driven with xdotool.

| Scenario | Before | After |
|---|---|---|
| Open B's Paper tab; in the Library tab select A and edit its title; switch to B's tab ("Another paper has unsaved edits"); Ctrl+S | stays on "Loading paper…" (re-checked 10 s later) [70](ISSUE_106/70-before-blocked-paper-tab-stuck-loading.png) | B's details appear [71](ISSUE_106/71-after-blocked-paper-tab-loads-after-save.png) |
| Same, but Discard edits instead of saving | not run | B's details appear |
| Full-text "alpha" in the library's Search tab; the list tab to Trash, full-text "gamma" in a Trash Search tab; the list tab back to Library; then the library's Search tab | text "alpha" with the Trash hit "Gamma study number 2" [72](ISSUE_106/72-before-search-tab-shows-other-query.png) | text "alpha" with the three Alpha hits [73](ISSUE_106/73-after-search-tab-reruns-its-query.png); back on the Trash search, its Gamma hit again |
| A late paper load after a tab switch (finding 2) | not reproduced: a local `Get` answers within milliseconds, so the race could not be driven with xdotool | covered by the `shell_loads` tests only |
