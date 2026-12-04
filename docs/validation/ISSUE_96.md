# #96 M6-13: Smart collections (saved searches as collections: storage, read-only API, desktop tree, tabs, explicit edit / rename / delete) — validation

Design:
- [library-organization-query ADR "Smart collections"](../ADR/library-organization-query.md#smart-collections96--m6-13)
  covers the schema, the definition, evaluation and the error state.
- [application-shell ADR §24](../ADR/application-shell.md#24-m6-1396スマートコレクション) covers the desktop.
- The #96 sections of [desktop-commands-keymap](../ADR/desktop-commands-keymap.md#96-smart-collections),
  [rest-api](../ADR/rest-api.md), [mcp-server](../ADR/mcp-server.md), [cli](../ADR/cli.md) and
  [search-dsl](../ADR/search-dsl.md#canonical-text-96) cover the commands, the read-only transports and the canonical text.

Screenshots: [ISSUE_96/](ISSUE_96/). Measurements: [ISSUE_96/frame-timing/](ISSUE_96/frame-timing/).

## What changed

- **Storage (new migration).** `20261204T090000Z_issue-96_001_smart-collections.sql` adds the
  `smart_collections` table: ID, name, sort order, revision, `query_version`, the canonical `query` text and
  `options_json`. `options_json` holds the sources and the chip filter, with tags and collections by ID.
  - The manifest gained one entry. No applied migration changed; the storage test checks every earlier
    checksum.
  - There is no membership table, and deleting a smart collection deletes only its row.
- **Definition (`cm_core::smart_collections`).** `SmartQuery { version: 1, query, sources, filter }`.
  - `query` is #46 DSL text in the canonical form of the new `search::query::canonical`: a fixed point that
    round-trips through the parser.
  - `filter` holds the conditions the Search tab adds as chips (years, PDF, type, author, tags and
    collections by ID).
  - A definition with neither text nor filter is refused, because it would list every paper. So are
    unsupported versions, bad values and sources left empty while there is text.
- **Evaluation: one path with the Search tab.** `LibraryFilter::smart_collection` lists a smart collection's
  current members. Inside the page's read transaction, the definition is read and its text goes through
  `search::service::matching_papers`. That is the Search tab's `plan`, normalization variants, short-term rule
  and paper-level AND, made exhaustive instead of ranked and paged. The filter predicates are then added, and the
  page is sorted and continued like any list.
  - A result is exact or an error, never partial. Timeouts and invalid text are `InvalidInput`.
- **Error state.** A stored row is listed with `error` and has no members in any of these cases: its version is
  unknown, its options are damaged, its text does not parse or is not canonical, or a tag or collection it names
  was deleted.
  - Listing its papers fails with `InvalidInput` and the reason on IPC, REST (400 `invalid_input`), MCP (tool
    error) and the CLI (`invalid_input`). It is never widened to the whole library.
- **IPC writes** (desktop only): `CreateSmartCollection`, `UpdateSmartCollection` (name, order and definition,
  revision + 1) and `DeleteSmartCollection`, under the organization write / delete capabilities.
- **Read-only transports:**
  - REST: `GET /smart-collections`, `GET /smart-collections/{id}` and `GET /smart-collections/{id}/papers`,
    with OpenAPI in `docs/openapi.json`.
  - MCP: `list_smart_collections` and `get_smart_collection`.
  - CLI: `papers smart list` and `papers smart show NAME|ID`. Completions were regenerated.
  - All need `papers:read` / read access only. No write route, tool or subcommand was added.
- **Desktop:**
  - `Scope::Smart(SmartCollectionId)` is a list scope keyed by ID, used by tabs, Favorites, Recents and saved
    list views.
  - A "SMART COLLECTIONS" tree section uses its own Lucide `folder-search` icon, which brings the bundled
    count from 44 to 45 (`docs/LICENSES.md`). A definition that cannot be evaluated shows a warning icon.
  - "Save as Smart Collection…" on the Search tab.
  - Edit Query (the definition is laid out in a Search tab with a "Save query" banner), Rename… and Delete… are
    explicit commands with disabled reasons.
  - A header on the smart list shows the summary and the "cannot be added to by hand" hint, or the error box.
  - Dropping papers on a smart collection is refused with the reason. The paper menu's Add to collection lists
    smart collections as disabled rows with a reason.
  - One reconcile routine (`smart_reconcile`) handles rename, redefinition and deletion.
  - New `list_first_page` frame-timing span, and `frame_timing.py --smart`.

### Behaviour that changed on purpose

| Before | Now | Why |
|---|---|---|
| Papers could not be dragged onto the collection tree | A paper row (or the selection it belongs to) drags onto a collection, which adds it, as in the menu. On a smart collection the drag shows a refusing cursor and danger tint, and the drop is refused with the reason | #96 "drop … refused with a clear reason"; the drop target needed a drag source |
| A disabled menu row with a long reason squeezed its label to nothing | The label keeps at least 120 px, and the reason is cut with an ellipsis | Found in the run: the smart row's name disappeared |
| Closing a deleted collection's tab always showed "A deleted collection's tab was closed" | Not for a smart collection's tab: its own Delete already says so | One notice per action (shot 27 shows the double notice before the fix) |
| `Scope` had Library / Trash / Collection | + `Smart`. The Search tab's scope chip maps a smart list to "All library" (`Scope::searchable`) | A search is never keyed by a smart collection |
| CLI completions lacked `smart` (stale after the backend commit) | Regenerated | `checked_in_completions_match_the_grammar` |

A `ui-session.json` that holds `Scope::Smart` cannot be read by an older build, which falls back to the
default window. The ADR (§6.5) accepts this; it was not run.

## Criteria

| #96 criterion | Status | Evidence |
|---|---|---|
| Save an M6-7 search (filters or DSL) as a named smart collection | **Done** | `smart::tests::a_search_round_trips_through_its_definition`, `save_availability_and_reasons`; storage `definitions_are_stored_canonical_revised_and_deleted_without_touching_papers`; shots 02–04 |
| Opening one meets the normal collection-switch p95 (< 100 ms) | **Partly.** At 10,000 papers on Linux / Xvfb / lavapipe, a smart collection opens about as fast as a normal collection in the same run: `list_first_page` p95 77 / 92 / 116 ms vs 113 ms. The 100 ms target itself is **not met on this host**, by the normal collections either (p95 106–113 ms, software rendering included). The 10,000-member smart collection is the slowest: p95 116 ms, and 145 ms before the unranked membership change. See Measurements | `frame-timing/linux-local-m613-smart2/` (after), `…-smart1/` (before) |
| Read-only REST, MCP, CLI with OpenAPI and contract tests | **Done** | `tests/integration/daemon/rest.rs` (smart routes, 404, OpenAPI routes / scopes table); `crates/mcp/tests/stdio_server.rs`; `crates/cli/tests/cli.rs::smart_collections_list_and_show_their_current_members`; `docs/openapi.json` |
| New migration + manifest, applied migrations unchanged | **Done** | `applied_migrations_and_their_checksums_are_unchanged`, `migration_applies_to_an_existing_library_and_keeps_its_data`; `scripts/check_migrations.py` |
| Distinct tree icon | **Done** (`folder-search`; warning icon when broken) | shots 04, 21 |
| M6-11 tab contract | **Done** (keyed by ID, restored with sort / scroll / selection / form, closes when deleted) | `crates/desktop/tests/smart_collections.rs`; shots 18–20, 29–30 |
| Edit Query / Rename / Delete are explicit | **Done** (header, tree menu, palette, contextual toolbar; reasons) | `contextual_actions::smart_collection_actions_say_why_and_keep_their_target`; shots 13–17, 25–26 |
| Drag / "add to collection" onto a smart collection refused with a reason | **Done** | `smart::tests::papers_are_never_added_to_a_smart_collection`; shots 09, 10, 12 |
| Invalid stored query → error state, never everything | **Done** | storage `stored_definitions_that_do_not_evaluate_are_error_states`; core `stored_definitions_that_do_not_check_are_errors_not_everything`; shots 21, 21b |
| Membership via the same search path as the Search tab | **Done** (`matching_papers` shares `plan` and the FTS match; it asks for the matching papers without ranking) | storage `members_follow_the_search_path_and_chip_conditions_by_id` (compares with the Search service's own results); `unranked_fts_papers_are_the_papers_of_every_fts_row`; `smart_search_equivalence` (the desktop's Search tab path vs the saved definition, chips + short PDF terms; R1 fix 2) |
| Deleting a smart collection never deletes papers | **Done** | storage `definitions_are_stored_canonical_revised_and_deleted_without_touching_papers`; shot 27 (10 papers before and after) |
| Per-smart-tab list view state restored on restart; deleted → tab closes cleanly | **Done** | `a_smart_tab_and_its_list_view_survive_a_restart_by_id`, `a_deleted_smart_collection_closes_its_tab_and_is_forgotten`, `a_smart_views_sort_scroll_and_selection_are_session_changes`; shots 18–19, 27–30 |
| GUI run under Xvfb with screenshots | **Done (Linux / Xvfb / lavapipe only)** | below |

## Automated

| Area | Tests |
|---|---|
| Canonical DSL text: round trip, fixed point, normalization | `cm_core::search::query::canonical_tests` (2) |
| Definition validation, canonical form, a condition required, strict JSON, name rule, error not everything | `cm_core::smart_collections::tests` (6) |
| Storage: create / update (revision) / delete without touching papers; members by the search path and chip IDs; error states (version, damaged options, non-canonical text, deleted tag / collection); paging and sort like a collection; migration checksums; migration on an existing library | `crates/storage/tests/smart_collections.rs` (6) |
| REST: the three routes (normal case, unknown ID 404), every response validated against `docs/openapi.json`, each `ENDPOINTS` row's unauthenticated / insufficient-scope / revoked cases | `tests/integration/daemon/rest.rs` |
| MCP list / get / unknown ID | `crates/mcp/tests/stdio_server.rs` |
| CLI list / show by name and by ID, text output, not found, read-only grant | `crates/cli/tests/cli.rs::smart_collections_list_and_show_their_current_members`; completions test |
| Desktop pure rules: save availability and reasons; search ↔ definition round trip; Trash / empty; deleted references dropped when editing; non-editable definitions; drops refused; error-box text; closed-tab notice; change classification by ID; name rule; scope ↔ filter | `cm_desktop::smart::tests` (11) |
| Session: restore by ID with views / scroll / selection, Favorites, Recents; deleted → dropped and forgotten; fingerprint sees sort / scroll / selection / object; stale refresh and next-page replies after a redefinition; smart and collection filters never mix | `crates/desktop/tests/smart_collections.rs` (5) |
| Commands: reasons for every requirement, the target kept and re-verified | `crates/desktop/tests/contextual_actions.rs::smart_collection_actions_say_why_and_keep_their_target` |
| Frame-timing span | `frame_timing::tests::a_list_first_page_ends_with_the_frame_after_the_page_arrived` |
| Harness: smart rows, the session file, switch latencies | `scripts/benchmarks/test_frame_timing.py` `SmartCollections` (3) |

## In the running app (Linux, Xvfb)

Setup:
- Ubuntu container with Xvfb 1320 × 860 × 24, Mesa lavapipe and no window manager.
- Debug builds of this branch (`citation-manager`, `papersd`, `papers`) with the pinned PDFium (SHA-256
  `1c251efc…a723`).
- The #95 library: 9 fictional papers and the collection "Reading list". papersd applied the new migration on
  first start.
- A fresh window session, driven with xdotool. Results were checked on the screenshots, in `ui-session.json`,
  the library database and `papers smart list|show`.

Builds:
- Shots 01–20 and 25–28 were taken with the build of 1975e94.
- Shots 21–24 and 29–30, and the in-app add / edit pass (06–07), were taken with 190a20d, which holds the fixes
  that run found. Shot 21b was taken with 571c117.

What was done and seen:
- **Create from a search (01–04).** "SMART COLLECTIONS: None yet — run a search, then Save as Smart Collection…".
  - The search was `interphase` with target Papers (2 papers). "Save as Smart Collection…" opened a dialog
    with the name pre-filled, and it was renamed "Interphase papers".
  - The tree then had a `folder-search` row, distinct from the folder icon of "Reading list".
- **Open (05).** The list shows the 2 matching papers. The header reads "Smart collection · “interphase” in
  Papers", with Edit query / Rename / Delete and the hint. The scope chip says "All library".
- **A matching paper appears; an edited one leaves (06–08).**
  - With the smart list open, Ctrl+N "Interphase stability of zinc anodes" went through the import preview.
    The destination was "collection none", because a smart collection is not a destination. The new paper
    appeared in the smart list after the commit (06).
  - Renaming "Interphase chemistry of silicon anodes" to "Surface chemistry …" in the Inspector removed it from
    the list on save (07).
  - A paper added by `papers import` (another process) appeared after the toolbar's refresh (08). Lists do not
    follow changes from other processes by themselves; that is the existing behaviour.
- **Drop refused (09–12).**
  - Dragging "Binder design…" over the smart row tints it with the danger color; the cursor is
    OperationNotAllowed, which is not captured by the screenshot.
  - Dropping it gave "Smart collections are saved searches: papers appear in them when they match the query" in
    the status bar and a toast, and nothing was written.
  - The same drag onto "Reading list" added the paper ("Added to Reading list: 1 paper").
  - The paper menu's Add to collection lists the smart collection as a disabled row with "Saved search: lists
    what matches it" (12, after the fix).
- **Edit query (13–15).**
  - Edit query opened a Search tab with the definition and a "Editing the query of “Interphase papers”" banner.
  - Adding ` year:2022..2025` and pressing Save query replaced the definition (revision 2).
  - The smart tab came back with 2 papers (2024, 2025); the 2021 paper had dropped out.
- **Rename (16–17).** The tab, the tree and the breadcrumb all became "Recent interphase work". The ID, the open
  tab and the view stayed.
- **Restart (18–20).** The list was sorted by Year, a paper selected, the Compact form chosen and the smart
  collection added to Favorites from its tree menu, then the app was quit. The saved session
  (`19-session-before-restart.json`) stores only IDs: `{"List":{"Smart":"01a24179-…"}}` in tabs, favorites,
  recents, selections and views. After the restart, the same tab was active with the same sort, selection,
  Compact form and Favorites entry (20).
- **Invalid stored query (21–24).**
  - With the app stopped, a row "Hand-edited (broken)" with the text `"unterminated phrase` was inserted into
    the database.
  - On start the tree showed a warning icon. The list showed the error box ("…quoted value needs a closing
    double quote…") and no rows. Rename was disabled ("…cannot be evaluated…"). `papers smart list` reported
    the same error, and `papers smart show` refused with it.
  - Edit query laid the text out in the Search tab, where Save query stayed disabled until the quote was
    closed (22). Saving repaired the definition: the icon became `folder-search` again, with 0 matches (23).
  - The empty list now says "No paper matches this smart collection's query yet." and does not offer to add
    papers (24).
  - A row saved with `query_version = 2` (21b) gives "…saved with definition version 2, which this version of
    the app cannot evaluate. Delete it and save a new search." Edit query and Rename are disabled; only
    Delete is offered.
- **Delete (25–30).**
  - The tree menu's Delete… on the open, favorited "Recent interphase work" showed the confirmation "Only the
    saved search is deleted. No paper is deleted, moved or changed; its tabs close." (26).
  - After confirming, the tab closed, Favorites lost the entry and the library still had 10 papers (27–28).
    Shot 27 shows the second, generic notice that was removed afterwards.
  - After a restart the deleted collection did not come back (29).
  - With the app stopped, all smart rows were then deleted from the database while a smart tab was open. On
    start: "Window restored: 1 tab(s) closed because their paper or collection no longer exists …". The tab was
    not widened to the Library (30).

## Measurements: switching to a smart collection (the M6-3 harness)

`scripts/benchmarks/frame_timing.py` is the #86 / #94 / #95 harness. It uses a release build, the recorder
`CM_FRAME_TIMING` plus GPUI `ZED_MEASUREMENTS`, a private Xvfb at 1400 × 900, lavapipe and xdotool, with
nearest-rank quantiles. It was extended with `--smart`:

    VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
    python3 scripts/benchmarks/frame_timing.py --xvfb --list-only --smart \
        --pdfium <pinned libpdfium.so> --out m613-smart2

**Library.** The #30 generator at the harness defaults: seed 30, 10,000 papers, 1,000 PDFs × 20 pages, indexed
by papersd before the GUI starts. The PDFs matter here because the smart collections search all sources, pages
included.

**Smart collections.** `smart_rows` writes three of them into the library:
- `needle`: the needle titles, about 1/7 of the papers. All three search every source: bibliographic, annotations and pages.
- `transport`: a word every paper matches, so 10,000 members.
- Filter only: years 2010–2014 with one tag.

**Phase.** `ui-session.json` opens the tabs Library, collection 0, smart needle, collection 1, smart all and
smart filters. After the list phases, `smart_switch` presses Ctrl+Tab 48 times, eight rounds of the six tabs.
- Every switch loads a new list.
- `list_first_page` measures from the list request to the frame that shows its first page. It includes
  papersd evaluating the saved search inside the page's read transaction.
- "input → shown" adds the time from the key to the request.

**Host.** 4 vCPU Xeon 2.10 GHz, 16 GB, Docker, no GPU.

Two runs, each from a fresh library:
- `m613-smart1`: the GUI and papersd built from 190a20d.
- `m613-smart2`: built from a141ae1, which adds the unranked membership search (`SearchIndex::fts_papers`).
  Nothing else differs that affects the list path.

Raw files: [ISSUE_96/frame-timing/](ISSUE_96/frame-timing/). `CARGO_TARGET_DIR` is replaced by `<target>`, and
the library and prefix are left out.

`list_first_page` per tab kind, in ms. Collection n = 16 and every other kind n = 8, so p95 is the maximum for
those:

| Tab kind | smart1 p50 / p95 | smart1 input → shown p50 / p95 | **smart2 p50 / p95** | smart2 input → shown p50 / p95 |
|---|---:|---:|---:|---:|
| Library (all 10,000) | 76.6 / 102.1 | 106.4 / 132.8 | **69.1 / 84.7** | 97.9 / 113.8 |
| Normal collection | 78.7 / 106.4 | 108.5 / 136.4 | **77.8 / 112.6** | 106.4 / 141.8 |
| Smart: needle (~1,400 members) | 77.9 / 99.9 | 108.0 / 131.3 | **72.3 / 77.1** | 100.9 / 106.4 |
| Smart: filters only | 78.8 / 87.9 | 108.6 / 124.3 | **73.6 / 92.0** | 102.4 / 120.7 |
| Smart: every paper (10,000 members, FTS over bibliographic, annotation and page sources, 20,000 pages) | 137.6 / 144.9 | 166.8 / 174.3 | **83.0 / 116.5** | 112.0 / 146.2 |

The whole `smart_switch` phase, over all 48 switches:

| Run | app frame p50 / p95 / max (ms) | GPUI draw + present p95 (ms) | `list_first_page` p50 / p95 / max | `tab_switch` p50 / p95 | RSS GUI + papersd after |
|---|---:|---:|---:|---:|---:|
| smart1 | 10.2 / 31.9 / 47.1 | 53.6 | 79.4 / 141.7 / 144.9 | 14.4 / 24.5 | 202.6 MiB |
| smart2 | 9.8 / 28.8 / 53.0 | 49.2 | 75.5 / 108.0 / 116.5 | 15.3 / 33.3 | 202.5 MiB |

Reading:

- **Smart collections match normal collections on this host.** A smart collection of a selective search
  (needle) or of filters only opens as fast as a normal collection in the same run. Its p95 is at or below
  the collection p95: 77 / 92 ms against 113 ms.
- **The every-paper smart collection was slow before the fix.** With 10,000 members it was about 60 ms slower
  at p50 in smart1: 138 ms against 79 ms.
  - The cause was the membership query asking the ranked `fts` for every row, which computes bm25 and sorts
    10,000+ rows only for the set to be used.
  - An informal timing with Python `sqlite3` on the generated library, the word "transport": the ranked words
    and trigram queries took 34.7 + 43.0 ms; the unranked `SELECT DISTINCT paper_id` took 14.3 + 27.9 ms.
  - After the change (smart2) it is 83 ms at p50. Its p95 is 116 ms against the collections' 113 ms in the same
    run.
- **The absolute 100 ms target is not met on this host, by any kind.** The normal collections' own p95 is
  106 / 113 ms, and their input → shown is about 140 ms.
  - Most of the span is the GUI's first frame of the new list under lavapipe software rendering: GPUI
    draw + present p95 is about 50 ms.
  - A real GPU was not available, so whether the target is met on a typical desktop is **not verified**.
- Switching tabs to an already-loaded list (`tab_switch`) stays at 15 ms p50.
- RSS after the 48 switches is 202 MiB, the same in both runs.
- These are two runs on one host at one scale. n = 8 per smart kind, so a single slow switch sets its p95.

## R1 review fixes (PR #124, Codex)

1. **The evaluation deadline is enforced inside SQLite (P2).**
   - Before: membership was evaluated with an index that had no interrupt handler, so
     `set_deadline` did nothing. The unranked FTS lookup, the filter-only lookup and the chip
     scope could run past the 10 s budget. A query without short terms never compared the
     elapsed time before returning success. On the desktop this ran on the library worker, so a
     broad saved query could hold up later operations.
   - Fix, the connection: `LibraryDb`'s connection now has the same deadline-backed progress
     handler the search readers have (`fts::interruptible`). The deadline is set only while one
     smart collection is evaluated (`smart::members_within`), and a guard clears it however the
     evaluation ends. Any statement still running at the deadline fails with
     `SQLITE_INTERRUPT`. The read transaction stays open, and the library query rolls it back.
   - Fix, the checks: `matching_papers` checks the deadline before every FTS call. An answer
     that arrives after the deadline is also the timeout error ("took too long to evaluate"),
     never a late success.
   - Tests (`crates/storage/src/repositories/smart.rs`):
     - `the_connection_interrupts_a_statement_only_past_its_deadline`: a heavy statement is
       interrupted once the deadline has passed, and runs normally before it or when cleared.
     - `an_evaluation_past_its_budget_is_the_timeout_error_and_the_connection_stays_usable`:
       covers FTS, chip scope plus FTS, and a short-term scan. Each returns the timeout error.
       Afterwards the deadline is cleared, the connection is out of the transaction, a heavy
       statement and a write run, and the same definition lists its members.
     - `a_long_running_member_query_is_interrupted_inside_sqlite`: 3,000 papers with a 200 µs
       budget ends at once and leaves the connection usable.
2. **Chips the DSL cannot say narrow the search as in the Search tab (P2).**
   - Before: the Search tab turns a Type, Author or no-PDF chip into a prefilter. It searches
     only the papers a library query with the chips finds (`request.papers`), which makes the
     filter narrowing, so short terms are also scanned in PDF page text. The saved definition
     carried those chips only as list predicates. A Type-only or Author-only saved search
     therefore lost short-substring matches in PDFs.
   - Fix, the chip scope: when the definition has such a chip, the repository first finds the
     active papers the chips allow, with the list's own predicates (`queries::chip_papers`).
     They become the evaluation's paper scope (`MatchScope::papers`): an empty scope matches
     nothing, otherwise it is the filter's `papers`, exactly as the Search tab's request has
     them.
   - Fix, the paper filter: the FTS and scan SQL now passes the paper filter as one JSON
     parameter, so the scope may hold more papers than SQLite's parameter limit.
   - The one intended difference: the Search tab searches only the first 500 prefiltered
     papers and says so. A smart collection is exhaustive.
   - Test: `crates/daemon/tests/smart_search_equivalence.rs`, run with `desktop-bootstrap`.
     - It runs the desktop's own Search tab path: `unified::plan`, the prefilter library query
       and `unified::narrow`, then the search service page by page.
     - It compares that with the definition `smart::definition` saves, listed through the
       library query.
     - Cases: Type, Author, Author + Year and no-PDF chips, with a 2-character term that occurs
       only inside longer PDF page tokens, for the All and PDF text targets. Also a longer term,
       no chip, and a chip nothing matches.
     - With the fix disabled, the first case failed: the Search tab found 2 papers, the smart
       collection 1.
3. **Self-review for siblings.**
   - Other places where the two paths could differ:
     - Sources, normalization and short terms share `plan` and `SourceSet`.
     - Year, tag, collection and PDF chips are DSL conditions in the Search tab and the same
       ID filter here.
     - The Search tab's FTS candidate cap is the documented paging difference; membership is
       exhaustive.
   - Other evaluation paths: none. REST, MCP, CLI, export and the desktop all list members
     through the library query.
   - The definition write paths (`decode`, `check_references`) do not run the search.

## Security fix (PR #124, Codex, Medium): smart collection members need the full-text read scopes

- **Verified.** A smart collection's members come from the full-text search over its stored
  sources, page text and annotations included. Before the fix:
  - `Command::Query` with `smart_collection` was authorized as `LibraryQuery`, which needs
    `papers:read` only.
  - A grant with `papers:read` + `papers:write`, but without `files:read` or `annotations:read`,
    could save a page-only or annotation-only term and read which papers match. That is a
    term-by-term oracle over content it may not read.
  - The direct IPC tests below returned the members with the fix disabled.
- **Fix, at the authorization layer.** `Command::operation` maps a query with `smart_collection`
  set to `Operation::FulltextSearch`. Every surface goes through it: REST, MCP, CLI and direct
  IPC.
  - The requirement and the refusal are the full-text search's own: `LibraryRead`, or
    `papers:read + files:read + annotations:read`. That gives `Denial::Forbidden(FulltextSearch)`,
    and REST 403 `forbidden` with the same `required_scopes`.
  - Like the search, the requirement does not depend on the stored sources. No source is
    dropped for a weaker caller, so the members never differ by caller.
- **Scope table.** The `ENDPOINTS` rows changed: `GET /smart-collections/{id}/papers`, MCP
  `get_smart_collection` and `papers smart show` now list `FulltextSearch` with the three read
  scopes. `docs/openapi.json` was regenerated.
- **Decision on definitions.** Listing and getting definitions stays `papers:read`.
  - A definition (name, canonical DSL text, sources, filter by ID) is library metadata the
    owner wrote, like a collection name, and holds no extracted text. That follows
    api-tokens-grants, where `papers:read` covers "papers, collections/tags, queries".
  - Recorded in [api-tokens-grants](../ADR/api-tokens-grants.md) ("#96: smart collection members
    are a full-text search").
  - The desktop's bootstrap grant holds every capability and is unaffected.
- **Tests per surface.**
  - REST (`every_endpoint_normal_case_matches_the_contract`): a `papers:read + papers:write`
    token is refused the members with 403 `forbidden`. Its `required_scopes` are identical to
    `GET /search`'s refusal. It still gets the definition (200). A token with the three read
    scopes gets the members. The generic `every_endpoint_enforces_exactly_its_scopes` now
    checks the row's three scopes too.
  - MCP (`smart_collection_members_need_the_full_text_read_scopes`): a metadata + write grant
    lists definitions over IPC but is refused the members, with the same operation as
    `Command::Search`. A grant with the three read capabilities gets them, and the
    `get_smart_collection` tool returns members with papers-mcp's default read grant.
  - CLI (`smart_collections_list_and_show_their_current_members`): the same checks over IPC with
    the CLI's credential. `papers smart show` with the metadata grant exits 5, and with a read
    grant prints the members.
  - Protocol: `smart_collection_members_are_authorized_as_a_full_text_search`.
  - With the operation mapping disabled (papersd rebuilt), the MCP and CLI tests failed: the
    members came back.
- **Already true before this fix.** papers-mcp and the `papers` CLI narrow every session to a
  `LibraryRead`-based ceiling, so a grant holding only fine-grained capabilities cannot use
  those adapters at all. Through them, the oracle was reachable only by direct IPC clients and
  REST. The fix is in the daemon, so it covers both.

## Self-review (the five classes from earlier reviews)

1. **Persistable state is in the session fingerprint.** Smart tabs, Favorites, Recents, views, scroll and
   selection are all `ObjectRef::List(Scope::Smart(id))` entries in `UiSession`, and the fingerprint is taken
   over its text (`a_smart_views_sort_scroll_and_selection_are_session_changes`). The edit banner
   (`SmartEdit`), the dialog and the last listing failure are transient and deliberately not saved.
2. **Async replies are bound to the context that asked for them.**
   - Writes keep the Organization lane's ticket (`awaiting`), so a reply for another ticket is ignored, and a
     replaced write is reported.
   - Save query acts only while the Search tab that started the edit is shown.
   - List pages carry the library generation. A redefinition bumps it (`Library::invalidate`), so an older
     refresh or "More" reply is dropped (`rows_of_an_edited_definition_are_dropped_and_a_late_reply_is_stale`).
3. **Never keyed by name.** Tabs, views, favorites, recents, the definition's tags and collections, IPC / REST /
   MCP all use IDs. The CLI accepts a name only when exactly one smart collection has it (`conflict`
   otherwise).
   - Rename alone keeps the rows; Edit Query or a changed `error` invalidates them and resets the view's scroll
     and selection (`smart::changes`, `changes_are_keyed_by_id`).
   - A deleted tag or collection changes `error`, so it is a redefinition too.
4. **Availability comes from pure helpers with tests**: `smart::search_save`, `edit`, `file_into`,
   `menu_reason`, `error_text`, `closed_tabs_need_notice`, and the `Requirement`s in `commands`, with every
   disabled reason asserted.
5. **One reconcile routine.** Every organization reply goes through `smart_reconcile(before)`, which handles
   Renamed, Redefined and Deleted. Its result is followed by the shell's `forget`, which closes tabs and drops
   Favorites and Recents. The same `object_exists` rule is used on restore.

## Not verified here

- macOS and a real GPU / display: only Linux under Xvfb with lavapipe. The harness's `--smart` phase was not run
  on the macOS runner.
- The < 100 ms switch p95 itself. It was not met on this host by smart or normal collections (106–117 ms; see
  Measurements). Whether it holds with GPU rendering is unmeasured.
- The GUI pass (shots) ran before the unranked membership change (a141ae1). That change returns the same papers
  (`unranked_fts_papers_are_the_papers_of_every_fts_row`, and the storage membership tests pass on it), and the
  smart2 benchmark exercised it in the GUI, but the screenshot flows were not repeated on it.
- The OperationNotAllowed drag cursor itself: Xvfb screenshots do not capture the cursor. The danger tint and the
  refusal were seen.
- Keyboard-only drag alternatives: there is no keyboard "move to smart collection", because there is no such
  operation; only the disabled menu row was checked.
- A broken stored definition over REST (400 `invalid_input`) and MCP (tool error): the integration tests
  cannot write a broken row through IPC, so these paths were not exercised there. The storage error and IPC
  `InvalidInput` they map are tested; the CLI refusal was seen in the app run (21).
- Two windows or two processes editing the same smart collection at once. Only the desktop writes, and lane
  tickets guard one window; concurrent writers were reasoned, not run.
- A smart collection whose evaluation times out (`MAX_TIMEOUT_MS`) in the app. The SQLite interruption and the
  timeout error are covered by storage tests with a shortened budget (R1 fix 1); a 10 s evaluation was not
  provoked in the GUI.
- A Type / Author / no-PDF chip scope larger than the Search tab's 500-paper prefilter: the smart collection is
  exhaustive there and the Search tab is not (documented difference). Only the ≤ 500 case is compared.
- The search path's sources other than Papers, and chip filters (year / type / author / tag / collection chips)
  through the GUI: covered by the storage and desktop unit tests. The GUI run used text, Papers and a `year:` DSL
  clause.
- An older build reading a session that holds `Scope::Smart`: reasoned (falls back to the default window), not run.
- Screen readers, IME in the name field, high-DPI, narrow windows.
- Reordering smart collections (`sort_order` is stored, but there is no UI), nesting, and searching inside a smart
  collection: out of scope.
