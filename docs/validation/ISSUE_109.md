# #109 M6-19: Direct Manipulation — drag and drop of papers, collections and tabs — validation

Design: [application-shell ADR §26](../ADR/application-shell.md#26-m6-19109direct-manipulationドラッグ--ドロップ)
(with §6.2, §19, §23 and §24) and the #109 section of
[desktop-commands-keymap](../ADR/desktop-commands-keymap.md#109-direct-manipulation).
Screenshots: [ISSUE_109/](ISSUE_109/).

## What changed

- **One pure decision per kind of drag** (`cm_desktop::dnd`, new). `resolve_papers` (papers onto a
  collection, a tag, a smart collection, Trash or the Library), `resolve_tab_drop` / `tab_step` (tabs
  along the strip or onto a side of the Split View shown) and `resolve_files` (files from the operating
  system) return either a plan or a `Refusal` with one sentence. The hover label, the drop, the menu
  rows and the keys all use them; a drag has no operation of its own.
- **Papers → collections and tags add, never move or remove.** A drag carries the selection the row
  belongs to (or the row), in list order, taken when the drag starts (`PaperPayload::snapshot`).
  Each step reads the paper's memberships first and does not write when it is already there
  (`bulk::add_member_step`), so there are no duplicates; the steps are the existing single-paper
  requests through the existing bulk runner (`bulk::run`, Organization lane, stops at the first
  failure). No IPC, storage or migration change.
- **Counts, partial failure and Undo.** "Add 2 papers to Reading list · 1 already in it" while
  hovering (from what the source list and the Inspector already know); afterwards "Added 2 papers to
  Reading list (1 already in it)", or "Added 2 of 5 papers … stopped at paper 4: <reason>; 1 paper not
  tried". The toast's Undo removes only what this run added (`dnd::filing_undo`). The undo travels
  with the run (`BulkRun::undo`, bound to its lane and ticket) — the separate `bulk_undo` field of
  #88 is gone, and Trash / Restore use the same mechanism.
- **Refusals.** Trash ("Dropping never deletes papers: use Move to Trash to delete them"), the
  Library, smart collections (§24's reason), a drag out of the Trash, a deleted collection / tag,
  another bulk change running, and "All 3 papers are already in Reading list". A refused drop writes
  nothing and says why (status line and toast).
- **Tabs.** Drop on the left / right half of a tab to go before / after it (an accent bar shows
  where); pinned and unpinned tabs stay in their groups. Drop on a pane of the Split View shown to
  put that PDF there (`place_in_split`, §23's hook; the same PDF on both sides stays possible).
  New commands `tab.move_left` / `tab.move_right` (⌃⇧PageUp / ⌃⇧PageDown, palette, tab menu), and
  ⇧F10 / Menu with the tab strip focused opens the active tab's menu. The order is part of the saved
  session (fingerprint → `ui-session.json` within 250 ms, flushed on quit).
- **Files from the operating system** open Add Papers' review (§19, the same `route_files`); nothing
  is copied, moved or sent until it is confirmed there. A banner says what a drop would do, or why
  not (an unsupported file, Add Papers busy).
- **Start / drop / refusal / cancel are distinct** (`dnd::DragTracker`, `start_text` / `end_text`).
  Esc during a drag, or releasing where nothing takes the drag, cancels: "Drag cancelled. Nothing
  changed".
- **Menus.** The paper menu's "Add to collection ▸" is offered in every list, each collection enabled
  or disabled with the drop's reason, and runs the drop's plan; "Move to collection ▸" (the #84 move)
  remains in a collection's own list. "Tags ▸ Add #tag" runs the same plan. Smart collections'
  disabled rows now come from the same resolution (`smart::FileTarget` / `smart::file_into` removed).

### Behaviour that changed on purpose

| Before | Now | Why |
|---|---|---|
| Dropping papers on a collection added them with plain add requests (#96's drop) | Each paper's memberships are read first; papers already there are counted, not written; the toast has Undo | #109: no duplicates, counts, Undo |
| In a collection's list the menu offered only "Move to collection" | "Add to collection" everywhere, "Move to collection" in a collection's list | Menu equivalent of the drop (add) |
| "Add #tag" (several papers) always enabled; result "Tagged #x: N papers" | Disabled with the reason when every paper is known to have it; "Tagged 2 papers #x (1 already had it)" with Undo | Same plan as the tag drop |
| Papers could be dropped on collections (added) and smart collections (refused) only | Also on tags (adds the tag); Trash and the Library are drop targets that refuse with a reason | #109 criteria: tags, refused targets explained |
| Shortcut hints upper-cased named keys (`Ctrl+TAB`) | Named keys keep their name (`Ctrl+Tab`, `Ctrl+Shift+PageUp`) | Readability of the new keys |

Tests changed for these: `library_list` — the `BulkReport` literals gained `changed`, the `BulkRun`
literal gained `undo`; `components::bindings_table_registers_exactly_the_keys_the_host_bound_before`
bounds the #95 slice and the #97 key and checks the #109 slice (after merging #97); `components::display_follows_the_platform` adds the
named-key case; `smart::tests::papers_are_never_added_to_a_smart_collection` now asks
`dnd::resolve_papers`.

## Criteria

| #109 criterion | Status | Evidence |
|---|---|---|
| Drag one or more papers onto a collection to add them (never move / remove; no duplicates) | **Done** | `a_multi_selection_dropped_on_a_collection_adds_only_missing_memberships_and_undoes_them`; `dnd::tests::papers_dropped_on_a_collection_or_tag_are_added_with_a_count`; shots 01–02, 10–11 (still in Reading list after adding to Thesis), 04 (`papers list` unchanged) |
| Show the target, count and whether the drop is allowed | **Done** | drag image + highlighted row: shots 01, 03, 05, 07–10, 13, 19, 52 |
| Refuse Trash, smart collections and other invalid targets with a reason | **Done** | `dnd::tests::invalid_targets_and_sources_are_refused_with_a_reason`, `invalid_and_cancelled_drops_change_nothing`; shots 05–09 |
| Papers onto a tag add the tag (bulk, explicit partial failure) | **Done** (partial failure: tests only) | `a_tag_drop_reports_a_partial_failure_and_undoes_what_it_added`, `dnd::tests::a_run_reports_added_already_and_a_partial_failure_and_undoes_only_what_it_added`; shots 13–15 |
| Reorder PDF (and other) tabs by drag; persisted and restored | **Done** | `dnd::tests::tabs_drop_before_or_after_another_tab`, `pinned_and_unpinned_tabs_stay_in_their_groups`, `a_reordered_strip_is_a_session_change_and_comes_back_after_a_restart`; shots 27–30, 48–49 |
| Drag a PDF tab onto the left / right side of Split View (keep the same-PDF-twice path) | **Done** | `dnd::tests::a_pdf_tab_drops_on_a_side_of_the_split_shown`, `a_pdf_tab_dropped_on_a_split_side_uses_the_split_hook_and_is_saved`; shots 31–37 |
| OS file drop → the M6-9 add / review path, no implicit file moves or network | **Done** | `dnd::tests::files_go_to_the_add_review_or_are_refused_like_it_would`; shots 42–45 (driven with a real XDND drag source) |
| Start / drop / cancel / failure distinguished; a cancel changes nothing | **Done** | `dnd::tests::a_drag_starts_ends_once_and_a_cancel_changes_nothing`, `invalid_and_cancelled_drops_change_nothing`; shots 22–26 |
| Undo for undoable operations | **Done** for memberships and tags (only what was added). Tab moves and Split placement are view changes without a toast Undo (reversible with the same drag, the keys or Back) | `a_multi_selection_…_undoes_them`, `a_filing_runs_undo_goes_only_to_its_own_reply`; shots 14–15, 20–21 |
| Menu and keyboard equivalents | **Done** | `tab.move_left` / `tab.move_right` (⌃⇧PageUp / Down, palette, tab menu), ⇧F10 on the tab strip, "Add to collection ▸", "Tags ▸ Add #tag", "Show in Left / Right Side of Split View" (§23); shots 17–18, 29, 38–41, 46–47, 50–51 |
| Tests for multi-select, existing membership, invalid drop, partial failure, tab reorder + restore | **Done** | below |
| Driven in the real app under Xvfb with screenshots | **Done (Linux / Xvfb / lavapipe only)** | below |

## Automated

| Area | Test (`crates/desktop/tests/direct_manipulation.rs` unless named) |
|---|---|
| The payload is the selection at drag start, in list order, deduplicated; a row outside the selection is dragged alone | `dnd::tests::a_drag_carries_the_selection_it_started_on_in_list_order`, `the_drag_payload_is_the_selection_at_drag_start` |
| Papers onto a collection or a tag: the plan, its count and label | `dnd::tests::papers_dropped_on_a_collection_or_tag_are_added_with_a_count` |
| What is known (collection list, tag filter with match all, the Inspector's paper) is counted; a drop that changes nothing is refused | `dnd::tests::known_members_are_counted_and_a_drop_that_changes_nothing_is_refused` |
| The list's facts (collection, tags, Trash) hold only for its loaded rows: with a tag-filtered or Trash list hidden behind a PDF tab, the tab's paper (Inspector Tag menu, palette) is judged by its own memberships and deletion date and "Add #tag" adds the tag; the list's rows keep the inherited fact (PR #126 review) | `dnd::tests::list_facts_hold_only_for_the_list_rows_and_the_trash_comes_from_each_paper`, `a_hidden_list_says_nothing_about_the_pdf_tabs_paper` |
| Trash, Library, smart collection, from the Trash, deleted target, busy, no papers: refused with a reason | `dnd::tests::invalid_targets_and_sources_are_refused_with_a_reason`; `smart::tests::papers_are_never_added_to_a_smart_collection` |
| Summary text: added / already / partial failure / nothing; Undo only of what was added | `dnd::tests::a_run_reports_added_already_and_a_partial_failure_and_undoes_only_what_it_added` |
| Multi-selection with an existing membership through the real bulk runner and a fake daemon that keeps memberships: no duplicate write, Undo removes only the added ones | `a_multi_selection_dropped_on_a_collection_adds_only_missing_memberships_and_undoes_them` |
| A tag drop whose third step fails: "stopped at paper 3", one paper not tried, Undo of the first two | `a_tag_drop_reports_a_partial_failure_and_undoes_what_it_added` |
| Invalid and cancelled drops send nothing | `invalid_and_cancelled_drops_change_nothing` |
| The Undo belongs to its run: a stale ticket's reply gets none | `a_filing_runs_undo_goes_only_to_its_own_reply` |
| Tabs: before / after, same spot, pinned groups, edges, gone | `dnd::tests::tabs_drop_before_or_after_another_tab`, `pinned_and_unpinned_tabs_stay_in_their_groups` |
| Reordered strip changes the session fingerprint and is restored in order | `a_reordered_strip_is_a_session_change_and_comes_back_after_a_restart` |
| Split sides: PDF tabs only, not the split itself, the same PDF allowed; the hook places it and the session keeps it | `dnd::tests::a_pdf_tab_drops_on_a_side_of_the_split_shown`, `a_pdf_tab_dropped_on_a_split_side_uses_the_split_hook_and_is_saved` |
| Files: PDFs / folder / bibliography to the review; unsupported and Add Papers busy refused | `dnd::tests::files_go_to_the_add_review_or_are_refused_like_it_would` |
| Drag life: start, drop, refuse, Esc, release elsewhere — each ends once; texts | `dnd::tests::a_drag_starts_ends_once_and_a_cancel_changes_nothing` |
| Commands registered and connected; bindings table; named keys in hints | `native::dnd_ui::tests::the_tab_move_commands_are_registered_and_connected`, `components::bindings_table_registers_exactly_the_keys_the_host_bound_before`, `components::display_follows_the_platform` |

## In the running app (Linux, Xvfb)

Setup: Ubuntu container, Xvfb 1320 × 860 × 24, Mesa lavapipe (`VK_ICD_FILENAMES` pointing at
`lvp_icd.json`), no window manager; debug build of this branch (`citation-manager`, `papersd`, `papers`
in a `bin/` directory with the pinned PDFium in `lib/citation-manager/`, SHA-256 checked against
`scripts/pdfium/runtime-lock.json`). A new library with 8 fictional BibTeX records (`papers import`);
two got a generated fictional PDF (`papers add file --attach-to`). Collections Reading list and Thesis,
tags #battery and #sei were created in Settings, and the search "electrolyte" was saved as the smart
collection "Electrolytes (smart)". Driven with xdotool (press, move in steps, release); files from the
"operating system" with a small XDND drag source (python-xlib) that offers `text/uri-list`. Library
contents were checked with `papers list --collection` / `--tag` where stated. No screenshot shows a
file path.

Builds: 01–21 and 25–37 were taken with a build that lacked the later fixes listed under "Found while
driving" (Esc, status after a Split drop or a file drop, the double full stop, named keys in hints, the
keyboard tab menu); 38 shows the old hint text ("PAGEUP") and 44–45 the old double full stop. 22–24 and
40–52 are the committed code. What each shot proves does not depend on those differences.

### Papers onto collections and tags

| Step | Result | Screenshot |
|---|---|---|
| Library: Chen added to Reading list earlier (single drag); select Tanaka, Lopez, Chen; drag over Reading list | Drag image next to the pointer: "3 papers / ✓ Add 2 papers to Reading list · 1 already in it" (Chen's membership known from the Inspector); row highlighted; status "Dragging 3 papers: drop on a collection or a tag to add it (Esc cancels)" | [01](ISSUE_109/01-drag-three-over-reading-list.png) |
| Release | "Added 2 papers to Reading list (1 already in it)" with Undo; `papers list --collection "Reading list"`: the 3 papers | [02](ISSUE_109/02-added-two-one-already.png) |
| Same three again (the Library list does not know Tanaka / Lopez are members) | Hover still offers the add; the drop writes nothing: "Nothing changed: 3 papers already in Reading list"; still 3 members | [03](ISSUE_109/03-all-already-refused.png) [04](ISSUE_109/04-after-refused-drop.png) |
| Reading list's own list, all three onto Reading list | Refused while hovering: "⊘ All 3 papers are already in Reading list"; on release "… Nothing changed" | [05](ISSUE_109/05-reading-list-onto-itself-refused.png) [06](ISSUE_109/06-refused-nothing-changed.png) |
| Same drag over the smart collection, Trash, Library | "⊘ Smart collections are saved searches: papers appear in them when they match the query", "⊘ Dropping never deletes papers: use Move to Trash to delete them", "⊘ Every paper is already in the Library" | [07](ISSUE_109/07-over-smart-refused.png) [08](ISSUE_109/08-over-trash-refused.png) [09](ISSUE_109/09-over-library-refused.png) |
| …then over Thesis, release | "✓ Add 3 papers to Thesis"; "Added 3 papers to Thesis"; the Reading list still lists all three (added, not moved) | [10](ISSUE_109/10-over-thesis.png) [11](ISSUE_109/11-added-to-thesis.png) |
| Three papers onto #sei, then Undo | "✓ Tag 3 papers #sei"; "Tagged 3 papers #sei" with Undo; Undo: "Removed #sei from 3 papers"; `papers list --tag sei`: none | [13](ISSUE_109/13-over-tag-sei.png) [14](ISSUE_109/14-tagged-sei.png) [15](ISSUE_109/15-tag-undone.png) |
| Library: Abe and Okafor (in no collection) onto Thesis, then Undo | "Added 2 papers to Thesis" (Thesis: 5); Undo "Removed from Thesis: 2 papers"; Thesis back to the earlier 3 — Undo did not touch them | [19](ISSUE_109/19-two-over-thesis.png) [20](ISSUE_109/20-two-added-to-thesis.png) [21](ISSUE_109/21-undo-thesis.png) |
| Thesis' list, three selected, right click | Row menu: Add to collection ▸ (Thesis disabled "All 3 papers are already in Thesis", the smart collection disabled "Saved search: lists what matches it"), Move to collection ▸ (Reading list) | [16](ISSUE_109/16-row-menu-in-thesis.png) [17](ISSUE_109/17-add-to-collection-submenu.png) [18](ISSUE_109/18-move-to-collection-submenu.png) |
| Library: Moreau, right click › Add to collection › Thesis | "Added 1 paper to Thesis" with Undo (the drop's plan); `papers list --collection Thesis` lists it | [50](ISSUE_109/50-row-menu-add-to-collection.png) [51](ISSUE_109/51-menu-add-to-thesis-same-command.png) |
| Drag Moreau (Inspector shows its collections) over Thesis | "⊘ This paper is already in Thesis" | [52](ISSUE_109/52-inspector-known-membership-refused.png) |

### Cancelling

| Step | Result | Screenshot |
|---|---|---|
| Drag Moreau over Thesis, Esc with the button still down, release over Thesis | The drag image goes at Esc; status "Drag cancelled. Nothing changed"; Thesis still 3 | [22](ISSUE_109/22-dragging-over-thesis.png) [23](ISSUE_109/23-esc-cancelled-button-still-down.png) [24](ISSUE_109/24-released-over-thesis-after-esc.png) |
| Drag two papers over the empty list area, release | "Drag cancelled. Nothing changed"; Reading list unchanged | [25](ISSUE_109/25-over-nothing.png) [26](ISSUE_109/26-dropped-outside-cancelled.png) |

### Tabs and Split View

| Step | Result | Screenshot |
|---|---|---|
| Tabs Library, garnet PDF, sei PDF, Search; drag Search over the left half of Library | Accent bar on Library's left edge, "✓ Move the tab here" | [27](ISSUE_109/27-tab-over-library-left-half.png) |
| Release | Search first, "Tab moved"; `ui-session.json` already lists Search first | [28](ISSUE_109/28-search-tab-moved-first.png) |
| ⌃⇧PageDown on the garnet tab | It moves one place right | [29](ISSUE_109/29-ctrl-shift-pagedown-moves-right.png) |
| ⌃⇧PageUp and Ctrl+Q at once (within the 250 ms check), start again | `ui-session.json` written on quit with garnet back before sei; the restarted window has the same order | [30](ISSUE_109/30-restart-restores-order.png) |
| Palette "Split View: This PDF Twice" | garnet on both sides (the same-PDF path) | [31](ISSUE_109/31-split-this-pdf-twice.png) |
| Drag the sei tab onto the right pane, release | Pane outlined with "✓ Show in the right side of Split View"; sei on the right | [32](ISSUE_109/32-tab-over-right-side.png) [33](ISSUE_109/33-sei-on-right.png) |
| garnet tab onto the right, then sei onto the left | sei left, garnet right | [34](ISSUE_109/34-tab-over-left-side.png) [35](ISSUE_109/35-sei-left-garnet-right.png) |
| Drag the Library tab onto a pane | "⊘ Only a PDF tab can be shown in a side of Split View"; on release "… Nothing changed", panes unchanged | [36](ISSUE_109/36-list-tab-over-split-refused.png) [37](ISSUE_109/37-refused-split-unchanged.png) |
| Right click the garnet tab › Move Tab Right | Tab menu with Move Tab Left / Right and their keys; "Tab moved" | [38](ISSUE_109/38-tab-menu-move-items.png) [39](ISSUE_109/39-menu-move-tab-right.png) |
| F6 to the tab strip, ⇧F10, ↓ ↓ ↩ | The active (Split) tab's menu at the tab; Move Tab Left runs | [40](ISSUE_109/40-shift-f10-on-strip-opens-active-tab-menu.png) [41](ISSUE_109/41-keyboard-menu-move-tab-left.png) |
| Palette "move tab" | Move Tab Left / Right with descriptions and keys; ↩ moves the active tab | [46](ISSUE_109/46-palette-move-tab-commands.png) |
| Right click the first tab | Move Tab Left disabled: "The tab is already the first of its group" | [47](ISSUE_109/47-first-tab-move-left-disabled.png) |
| Pin Search; drag the garnet tab onto it | "⊘ Pinned tabs stay at the start: pin this tab first"; on release "… Nothing changed", order unchanged | [48](ISSUE_109/48-unpinned-over-pinned-refused.png) [49](ISSUE_109/49-pinned-refused-strip-unchanged.png) |

### Files from the operating system

| Step | Result | Screenshot |
|---|---|---|
| XDND drag of `dropped-preprint.pdf` over the window | Banner "✓ Review 1 PDF in Add Papers (nothing is saved until you confirm)"; status "Dragging 1 file …" | [42](ISSUE_109/42-os-files-over-window.png) |
| Drop | Add Papers with the PDF queued ("read locally … reviewed before it is saved"); Cancel; `papers list`: still 8 papers | [43](ISSUE_109/43-os-drop-opens-add-review.png) |
| XDND drag of `notes.txt` | Banner "⊘ notes.txt: only PDFs, folders and .bib / .ris files can be added."; on drop a refusal toast and nothing opens | [44](ISSUE_109/44-os-unsupported-file-refused.png) [45](ISSUE_109/45-unsupported-dropped-nothing-opened.png) |

### After merging #97 (quick copy of citations)

Run with the merge commit (#97's citation commands plus this branch), same library:

| Step | Result | Screenshot |
|---|---|---|
| Okafor and Moreau selected, right click | The row menu has both features: Copy 2 Citations (ACS), Copy Citation As ▸ (#97) and Add to collection ▸, Tags ▸ (#109); Add to collection lists Reading list, Thesis and the smart collection disabled with its reason | [53](ISSUE_109/53-after-97-merge-row-menu-add-to-collection.png) |
| Hover Copy Citation As | #97's format submenu (ACS … RIS, "2 citations, list order") | [54](ISSUE_109/54-after-97-merge-row-menu-copy-citation-as.png) |
| Drag the two onto #battery | "✓ Tag 2 papers #battery"; "Tagged 2 papers #battery" with Undo; `papers list --tag battery` lists both | [55](ISSUE_109/55-after-97-merge-drag-onto-tag.png) [56](ISSUE_109/56-after-97-merge-tagged.png) |

### Found while driving (fixed in the second commit)

- The drag image was drawn at the grabbed element's origin, far left of the pointer for a wide row: it is
  now padded by the grab offset so it sits just below-right of the pointer.
- **Esc did not cancel a drag** in the library: Esc is bound to Back there, and a bound key reaches its
  action, not the root's key listener. The drop after Esc still added the papers (two papers were added to
  the Reading list this way during the run). The root now also catches Back in the capture phase while a
  drag is active (shots 22–24 after the fix).
- ⇧F10 on the tab strip did nothing: the strip, not a tab, holds focus, so the `TabList` context and the
  handler moved to the strip host (it opens the active tab's menu).
- The status line kept "Dragging a tab …" after a drop on a Split pane and "Dragging 1 file …" after a file
  drop; a refusal reason ending with a full stop got a second one; hints showed `Ctrl+Shift+PAGEUP`.

### Review fix: list facts only for the list's rows (PR #126)

A review found that the list's facts were applied to any paper a menu acted on. With the Library filtered
by one tag (or showing the Trash) and a PDF tab active, the hidden list still sets the filter, so the
Inspector's Tag menu on the tab's paper refused "#tag" as "This paper already has #tag" (or refused it as
in the Trash) although the paper is not in that list. `Known` now carries the list's loaded rows
(`rows`, only while the rows shown belong to the current filter) and the papers known to be in the
Trash (`trashed`: rows of the Trash list, and rows or the Inspector's paper with a deletion date). The
collection and tag facts apply to those rows only; any other paper is judged by its own loaded
memberships, and the payload is "from the Trash" only when one of its papers is known to be trashed.

Paths checked for the same mistake: a paper drag starts only on a list row (the list and Search use the
same rows), so it keeps the inherited facts; the hover estimate and the drop use the same `Known`; the
Inspector's Tag menu and the palette's Add to collection / Tags menus (`menu_payload`) now judge a PDF
tab's paper by itself; the row menu acts on the selected rows; the smart-collection refusal does not use
list facts and still comes first; the command availability for palette commands already limits the
Trash reason to the Library tab (`browsing`). Covered by the two tests in the table above; not re-driven
in the app.

## Self-review (the five classes from earlier reviews)

1. **Persistable state is in the session fingerprint.** The tab order is `Workspace::snapshot()`, part of
   `UiSession`; reorders go through `shell_go`, so the fingerprint changes and the 250 ms check and the
   quit flush save it (`a_reordered_strip_is_a_session_change_and_comes_back_after_a_restart`; shot 30
   with Ctrl+Q right after the move). The drag tracker and hover are transient and not saved.
2. **Async replies are bound to the context that asked.** A filing run's undo is stored in its `BulkRun`,
   which `BulkSlot` binds to (lane, ticket); a reply for another ticket gets no Undo
   (`a_filing_runs_undo_goes_only_to_its_own_reply`). The membership read and the write of each step are
   one `Step` of that run.
3. **Never keyed by name.** Targets, payloads and plans hold `CollectionId` / `TagId` / `PaperId` /
   `TabId`; the name in a plan is only for its text.
4. **Availability comes from pure helpers with reasons**: `resolve_papers`, `resolve_tab_drop`,
   `tab_step`, `resolve_files`, each refusal asserted with its text; menus use the same functions.
5. **One code path per behaviour.** A drop and its menu row both call `file_papers` (papers) or
   `run_tab_plan` (tabs); the Split side uses §23's `place_in_split`; files use §19's
   `add_open_with_paths`. The #96 `smart::file_into` and the #88 `bulk_undo` field were replaced, not
   duplicated.

## Not verified here

- macOS, Windows and a real GPU / display: only Linux under Xvfb with lavapipe. The drag cursor shape is not in
  Xvfb screenshots.
- A partial failure in the app: no failing write could be provoked from the GUI; it is covered by
  `a_tag_drop_reports_a_partial_failure_and_undoes_what_it_added` (fake daemon failing the third step) and the
  pure summary test.
- The read-then-add race (another process adds the same membership between a step's read and its write):
  reasoned (the storage add is idempotent, so no duplicate), not run.
- OS file drops from a real file manager: driven only with a minimal XDND source on X11; Wayland and macOS
  drag sources were not run. A folder and a .bib dropped from the OS, and a drop while Add Papers is busy, are
  covered by `files_go_to_the_add_review_or_are_refused_like_it_would` only.
- Dragging papers from the Cards and Compact forms, from Search results, and from the Trash (refused): the
  same row code; only the Table form was driven.
- The ⇧F10 tab menu's position is estimated from the tab index (shot 40 is in place for the third tab; a
  scrolled strip with many tabs was not tried).
- Dark theme, high-DPI, narrow windows, screen readers.
- Out of scope (§26): tabs to another window, papers dragged out to the OS, collection hierarchy by drag,
  creating a Split by dropping on a PDF tab.
