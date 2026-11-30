# #90 M6-7: unified search box, filter chips, incremental results and grouped hits — validation

Design: [application-shell ADR §18](../ADR/application-shell.md#18-m6-790統一検索) (and §5 / §7 for
the search box, the scope chip and the keys). Screenshots: [ISSUE_90/](ISSUE_90/).

## What changed

- **One search box.** The header box is the only content search. The Search tab's separate Author,
  From year, To year and Exact type fields and its "Full text" switch are gone; in their place the
  tab shows the target switch (All / Papers / PDF text / Notes), the filter chips with `×`,
  "+ Filter", and the scope line ("Searching in Reading list · Search the whole library instead").
- **Query model** (`cm_desktop::search::unified`, GPUI-free): `SearchSpec { text, target, chips }`.
  With text, one full-text request (`sources` from the target). Chips the #46 DSL can say (year,
  has PDF, tag, collection) are appended as DSL clauses; Type, Author and "No PDF" narrow the search to
  the papers a library query finds first (≤ 500, `SearchRequest::papers`; none → "no paper matches",
  never the whole library; more than 500 → said above the results). Without text, the scope's papers
  matching the chips in the paper table. The text is sent as typed, so the DSL works as before.
- **Incremental.** Each edit starts a generation (`Incremental`); the query is sent 200 ms after the
  last keystroke, IME composition is not counted. Results of the previous text are cleared at once
  and a reply is shown only for the current generation (any edit, chip, target, scope or tab change
  drops replies still on their way). Terms of 1–2 characters (the service's bounded literal scan) and
  unfinished DSL wait for ↩ / "Search now".
- **Results** grouped by kind: Papers, PDF text (one entry per paper, first two pages and "N more
  pages", expandable), Notes. ↓ from the box enters them; ↑↓ move, →/← expand / collapse, ↩ opens
  (paper, the PDF at the page with the find highlight, the note). The cursor is an ID (`RowKey`).
- **Scope chip** (`ScopeChip`): the place being browsed, or the whole library (⇧⌘F / click); the
  whole-library tab offers "Back to Reading list". Switching runs the query in that scope's Search tab.
- **View state** (`SearchViewState { spec, cursor, expanded, scroll }`) is kept per Search object, so
  tab switches and Back / Forward restore the query, cursor, open groups and scroll; it serializes
  for M6-11's saved tabs.
- **History**: searches run with ↩ or whose hit was opened, newest first, ≤ 20, in `ui-session.json`
  (`search_history`, omitted while empty), cleared from the clock menu or "Clear Search History".
- **Commands** (registry, palette, keys): `search.run`, `search.target_all|papers|pdf_text|notes`,
  `search.add_filter`, `search.history`, `search.clear_history`, `search.next_hit`,
  `search.previous_hit`, `search.open_hit`, `search.expand_hit`, `search.collapse_hit`. Keys only in
  the new `SearchResults` context (↑↓←→↩) and ↓ in `SearchBox` (the frame around the box).
- **Shared component:** `ui::components::filter_chip` (label button + `×`, tokens only), shown in
  the Component Gallery's Inputs group.
- No daemon, IPC, storage or migration change. `cm_protocol::search` re-exports the #46 parser
  (`query`), which the desktop uses to recognise short terms and unfinished DSL. Search talks only to
  the local daemon.

### Behaviour that changed on purpose

| Before | Now | Why |
|---|---|---|
| Search tab: text ran the literal metadata filter (`LibraryQuery.keyword`) unless "Full text" was on | Text always runs the full-text search (papers, PDF text, notes; narrowed by the target) | One search (#90), DSL-compatible |
| Author / year / type fields and "Full text" toggle in the Search tab | Filter chips, the target switch | #90 |
| ↩ needed to search | Searches as you type (200 ms), ↩ for 1–2 character terms | #90 |
| Full-text hits one per document in rank order | Grouped by kind; page hits one entry per paper | #90 |
| ⇧⌘F set "whole library" for the next ↩ | Runs the box's query in the whole-library Search tab at once; the chip / "Back to …" returns | ADR §5, no stale cross-scope results |
| `search.full_text` switched the tab to full-text mode | Focuses the box with the target All | The mode no longer exists |
| `search.focus` described as "not full-text search" | "Focus the search box (papers, PDF text and notes in the current scope)" | Same |
| Toolbar "PDF: any / attached / none" combobox in a Search tab | Hidden there (Has PDF / No PDF chips); unchanged in list tabs | One way to filter a search |
| Tag click in the navigation filtered the list shown | In a Search tab it adds / removes a tag chip; elsewhere unchanged | Same |
| `ui-session.json` held IDs only | Also the search history (text and chip names), omitted while empty | ADR §4 puts the history there; local only and clearable |

Tests changed for these (in `crates/desktop/tests`): `components` — the #106 key-table check now
slices the shell's keys and a new assertion lists the six #90 keys after them; `shell_session` — the
`UiSession` literal gained `search_history`. No other existing test changed.

## Automated

| Area | Test (`crates/desktop/tests/unified_search.rs` unless named) |
|---|---|
| Target → sources | `targets_choose_the_documents_searched` |
| Chips → DSL clauses, collection ID vs name, prefilter for Type / Author / No PDF | `chips_compile_to_dsl_or_a_prefilter` |
| One chip per kind, tags / collections by ID, `×`, bound | `chips_replace_their_kind_and_are_removed_with_their_x` |
| Year / Type / Author editor parsing | `typed_chips_parse_years_and_names` |
| No text → list of the scope with the chips | `no_text_lists_the_scope_matching_the_chips` |
| 1–2 character terms and unfinished DSL wait for ↩; ↩ runs them | `short_terms_and_unfinished_dsl_wait_for_enter` |
| Library / collection / Trash requests never mix | `scopes_never_mix` |
| Prefilter: none → nothing searched, > 500 → truncated and said | `prefilters_never_widen_the_search` |
| Debounce 150–250 ms, superseded generations dropped (also while waiting) | `incremental_search_debounces_and_drops_stale_replies` |
| Grouping by kind, pages by paper in page order, best page | `hits_are_grouped_by_kind_and_pages_by_paper` |
| ↑↓ / →← / ↩ over rows, cursor by ID | `keyboard_walks_rows_expands_groups_and_opens_hits` |
| History bounds, dedupe, clear, serde | `history_is_local_bounded_and_clearable` |
| Search tab view state round trip (M6-11 contract) | `search_view_state_round_trips_for_tab_restore` |
| Scope chip switch and return | `the_scope_chip_switches_and_returns_to_the_collection` |
| History in the session file only when kept | `the_search_history_is_the_only_text_in_the_session_and_only_when_kept` |
| New keys registered, no duplicates | `components::bindings_table_registers_exactly_the_keys_the_host_bound_before`, `components::every_command_a_key_names_is_registered` |
| Shared full-text results rerun per view (#113 review, unchanged) | `search_ui::*` |

## In the running app (Linux, Xvfb)

Setup: Xvfb 1320 × 860, Mesa lavapipe; debug build of this branch (`citation-manager`, `papersd`,
`papers` in a `bin/` directory with the pinned PDFium in `lib/citation-manager/`, digest checked).
Library: the 24 fictional records of the #106 run with collections "Reading list" › "Transformers"
and tag #ml, plus 5 fictional battery records imported with `papers import` (one Japanese title, one
`inproceedings`), an 8-page and a 4-page text PDF attached with `papers add file --attach-to` (text
extracted by papersd), three of them added to "Reading list" and one tagged #ml from the row menu,
and one page note written in the PDF viewer. Driven with xdotool; Japanese text pasted through the
clipboard. Every result below was checked on its screenshot; no screenshot shows a private path.

### Typing, grouped hits, keyboard and opening a page

| Step | Result | Screenshot |
|---|---|---|
| In "Reading list", ⌘F and type "interphase" slowly: "Searching as you type…" in the pane and the status bar, no results of the earlier text | pass | [01](ISSUE_90/01-typing.png) |
| 200 ms after the last key a "Search: Reading list" tab opens (no ↩): Papers 2 · PDF text 7 · Notes 1; the 8-page PDF is one entry "5 pages" with p. 1, p. 3 and "3 more pages" | pass | [02](ISSUE_90/02-collection-results.png) |
| Type " growth": the results follow (1 paper · 7 hits) | pass | [03](ISSUE_90/03-refined.png) |
| ↓ from the box enters the results; ↓ ↓ to the page group (accent row) | pass | [04](ISSUE_90/04-keyboard-group.png) |
| → expands it: p. 1, 3, 4, 6, 8 and "Show fewer pages" | pass | [05](ISSUE_90/05-expanded.png) |
| ↓ to p. 6, ↩: the Inspector's PDF shows page 6 / 8 with "interphase" highlighted, find "5 match(es) on 5 page(s)" | pass | [06](ISSUE_90/06-open-page-hit.png) |
| Dark: click p. 3 → page 3 / 8 highlighted; click the note → the PDF with that note selected | pass | [32](ISSUE_90/32-dark-open-page.png) [33](ISSUE_90/33-dark-open-note.png) |

### Scope (collection vs. whole library)

| Step | Result | Screenshot |
|---|---|---|
| "Search the whole library instead": a "Search" tab, chip "All library" (pressed), 4 papers · 11 hits incl. "Modelling the cathode electrolyte interphase" (not in the collection), "Back to Reading list" offered | pass | [07](ISSUE_90/07-scope-library.png) |
| "Back to Reading list": the collection's Search tab again, 3 papers · 10 hits, the outside paper absent | pass | [08](ISSUE_90/08-scope-back.png) |
| In the collection tab expand the group and move to p. 3, switch to the library tab, ⌘[: the collection tab returns with the group open and the cursor on p. 3 | pass | [09](ISSUE_90/09-history-restores-view.png) |

### Filter chips (each, and `×`)

| Chip | Result | Screenshot |
|---|---|---|
| "+ Filter" list: Year…, Has PDF, No PDF, Type…, Author…, Collection ▸, Tag ▸ | pass | [10](ISSUE_90/10-filter-menu.png) |
| Year… → "2018..2021" ↩: chip "2018–2021", the 2024 paper's pages gone (2 papers · 8 hits) | pass | [11](ISSUE_90/11-year-editor.png) [12](ISSUE_90/12-chip-year.png) |
| Has PDF: the paper without a PDF gone (1 paper · 7 hits) | pass | [13](ISSUE_90/13-chip-has-pdf.png) |
| `×` on Has PDF: back to 2 papers · 8 hits | pass | [14a](ISSUE_90/14a-chip-removed.png) |
| No PDF (prefilter): only "Interphase chemistry of silicon anodes" | pass | [14](ISSUE_90/14-chip-no-pdf.png) |
| Type… "inproceedings" (prefilter): only the garnet paper's 2 pages | pass | [15](ISSUE_90/15-chip-type.png) |
| Author… "Chen" (prefilter): only Chen's paper | pass | [16](ISSUE_90/16-chip-author.png) |
| #ml in the navigation inside a Search tab: chip "#ml", the tree item checked, only the tagged paper | pass | [17](ISSUE_90/17-chip-tag.png) |
| In the whole-library tab, Collection ▸ Reading list: chip "Collection: Reading list", the outside paper gone | pass | [18a](ISSUE_90/18a-collection-menu.png) [18](ISSUE_90/18-chip-collection.png) |
| No text, chip Has PDF: the collection's table shows its 3 papers with a PDF | pass | [28](ISSUE_90/28-chips-without-text.png) |

### Target, short terms, DSL, history

| Step | Result | Screenshot |
|---|---|---|
| PDF text / Notes / Papers: only that section | pass | [19](ISSUE_90/19-target-pdf-text.png) [20](ISSUE_90/20-target-notes.png) [21](ISSUE_90/21-target-papers.png) |
| Paste "電池" (2 characters): nothing sent, "“電池” is shorter than 3 characters: press ↩…" with "Search now" | pass | [22](ISSUE_90/22-short-term-waits.png) |
| ↩: the bounded scan finds "リチウム電池の界面設計", with the service's coverage notes | pass | [23](ISSUE_90/23-short-term-enter.png) |
| DSL typed directly: `interphase has:pdf year:2020..2024` → only the 2024 paper's pages | pass | [26](ISSUE_90/26-dsl.png) |
| `interphase tag:` while typing: "Finish the query, or press ↩…"; ↩ → the service's diagnostic with "Use “tag:anode”" | pass | [27a](ISSUE_90/27a-dsl-incomplete.png) [27](ISSUE_90/27-dsl-error.png) |
| Clock menu: "電池", "interphase" (↩ and an opened hit), "Clear search history" | pass | [24](ISSUE_90/24-history.png) |
| Clear: the menu says "No searches yet…"; `search_history` gone from `ui-session.json` (checked in the file) | pass | [25](ISSUE_90/25-history-cleared.png) |

### Light and Dark

Everything above is Light except 30–33. Dark: results with the cursor and an expanded group
([30](ISSUE_90/30-dark-results-keyboard.png)), the filter menu with its Collection submenu
([31](ISSUE_90/31-dark-filter-menu.png)), opening a page and a note ([32](ISSUE_90/32-dark-open-page.png),
[33](ISSUE_90/33-dark-open-note.png)). pass.

### Not verified here

- Stale replies are dropped by generation (unit test above); the GUI run cannot make a reply arrive
  late on purpose, so the screenshots only show that the pane never shows results of earlier text.
- IME composition (no IME in Xvfb): the rule "composition is not counted" is the existing
  `TextInput::is_composing`; Japanese text was pasted.
- After a restart a Search tab comes back without its query ([28a](ISSUE_90/28a-restored-blank-lists-scope.png)):
  saving the view state with the tab is M6-11's (`SearchViewState` is the contract).
- macOS was not run.
