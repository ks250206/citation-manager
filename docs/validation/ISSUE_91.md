# #91 M6-8: search text normalization — validation

Design: [search-normalization ADR](../ADR/search-normalization.md). Base `09e76df`; Linux
container (4 vCPU), Rust 1.99.1, debug builds, pinned bundled SQLite 3.54.1.

## What changed

- `cm_core::search::normalize` (version 1): NFKC from generated Unicode 15.1.0 tables
  (`scripts/unicode/generate_nfkc_tables.py`), dashes → `-`, segment-wise with original byte
  ranges; Greek names/letters as query variants; `scan_text` for the short-term scan.
- `search::fold` and the search service normalize like the index when it reports
  version 1 (snippets/highlights/`matched_fields` map back to the original text); an index
  still at version 0 is searched exactly as before #91.
- Storage: migration `20261130T090000Z_issue-91_001_search-normalization.sql` (new file and
  manifest entry; applied migrations untouched): `normalization`/`normalized_through` in
  `search_index_state`, version-1 FTS tables over the view `search_documents_v1`
  (`cm_search_normalize_v1`), version-gated triggers. SQL functions registered on every
  cm_storage connection (rusqlite `functions` feature, no new crate).
- Migration path: `SqliteSearch::normalize_batch`/`normalize` (bounded, resumable steps),
  `search.rebuild` runs them with progress/cancel when the version is behind, papersd
  submits that job at start (`normalize:v1`). Full `rebuild()` produces version 1.
- Desktop in-PDF find and stored-text match counts use the same normalization.
- Writers that bypass cm_storage must register the functions; tests and benchmark seeders
  that write through raw connections do so (`cm_storage::fts::register_search_functions`),
  and the Python-loaded DOI fixture loads with the search triggers suspended and a rebuild.

## Tests

| Test | Shows |
|---|---|
| `core search::normalize::tests` (8) | each variant class (sub/superscript digits, every `DASHES` entry and NFKC-produced dashes, width, half-width/decomposed kana, ligatures, µ, Greek symbols, Hangul, canonical ordering), idempotence, segments contiguous and mapping to original ranges, scan lowercase, Greek variants (`metal`/`alphabet` not expanded, `beta2` → `β2`), version-1 golden output |
| `core …normalize::tests::matches_reference_vectors` (ignored; run with generated vectors) | equals Python NFKC (+ dash map) for all 1,112,064 scalar values and 200,000 generated sequences of starters, composable seconds, combining marks, jamo and Hangul: **1 passed** |
| `core search::fold` (2) | normalized folding: `Li6` → `Li₆`, `li-mg` → `Li–Mg`, `lithium` → `ＬＩＴＨＩＵＭ`, `ガラス` → `ｶﾞﾗｽ`, `café` → `café`; version 0 keeps variants distinct |
| `storage fts::normalization_tests::notation_variants_find_each_other_and_highlight_the_original_text` | real SQLite: `Li6PS5Cl`/`Li₆PS₅Cl`/`Li⁶PS⁵Cl` find each other (titles and a PDF page), five dash spellings, `α-Fe2O3`/`alpha-Fe2O3`/`ALPHA-Fe₂O₃`/`α`, `β`/`beta`, `LLZO`/`ＬＬＺＯ`; highlights `Li₆PS₅Cl`, `Li₆`, `Li–Mg`, `α-Fe₂O₃`, `ＬＬＺＯ` |
| `…pre_normalization_library_migrates_in_resumable_batches` | a library at the last pre-#91 migration is upgraded: version 0 active, old results (`Li6PS5Cl` finds only the ASCII spelling); steps of 4 with writes between them (update before the cursor, insert after it, page delete, annotation), `verify()` healthy after every step, connection dropped and reopened mid-migration, resumes at 8/12, switches (generation + 1), `PRAGMA integrity_check` ok, #18 indexes empty, results equal a full rebuild |
| `…normalization_run_reports_progress_stops_and_resumes` | progress before every step; a stop keeps the committed step; the next run resumes at it |
| `…full_rebuild_completes_a_pending_normalization` | damage-recovery rebuild during a pending migration ends at version 1 |
| `…new_library_starts_normalized_and_raw_writers_need_the_function` | fresh library at version 1; a raw connection without the function cannot insert a paper (error names the function), with it can; `PRAGMA integrity_check` and reads need no function |
| `storage fts::tests` (existing, adjusted) | trigger projection == rebuild through every source change; corruption of the version-1 shadow tables is detected and rebuilt; kana forms now find each other through the service |
| `storage migrations::tests` (existing) + `scripts/check_migrations.py --base origin/main` | registry/manifest checks with the new file; baseline checksums preserved |
| `daemon_fulltext::pre_normalization_index_is_migrated_by_a_job_at_start` | papersd submits `search.rebuild` for a pre-#91 index at start; the job succeeds with `{documents: 3, normalization: 1}`; `Li6PS5Cl` then finds both spellings over IPC; an explicit rebuild stays at version 1 |
| `daemon_recovery::damaged_search_index_found_over_ipc_is_rebuilt_by_a_daemon_job` (adjusted) | damage of the version-1 structure records is detected over IPC and rebuilt |
| `desktop search_ui::find_in_page_and_counts_use_the_search_normalization` | in-PDF find: `li6ps5cl`, `Li₆`, `Li-Mg`, `ガラス` (→ `ｶﾞﾗｽ`, 4 layer chars), `film`/`fi` (→ `ﬁ`); counts over stored text |
| `scripts/test_unicode_tables.py` | committed tables equal the generator output (skipped on a Python with another Unicode version); variant-class entries present |

## Recall and false hits before/after (`storage fts::normalization_measure`)

Same synthetic library (180 papers, 540 projection documents: paper records and two PDF pages
each) indexed at the last pre-#91 migration, measured with the #91 migration pending
(**before**, version-0 indexes) and again after the resumable migration (**after**,
version 1). Each paper carries one spelling of one concept in its title, abstract or a page;
every sixth paper a near-miss page (`Li6PS5Br argyrodite`, `LiMg alloy`, `alphabet soup`,
`metal oxide`, `β-Li₃PS₄`). Oracle: a document is expected when it contains, ASCII
case-insensitively, any hand-written spelling of the query's concept (independent of the
normalizer). `Literal` is the #18 literal oracle (the query text itself). `AllPages` scope,
window covering the corpus, every result page collected, `coverage.complete` asserted.
Full JSON: [ISSUE_91/summary.json](ISSUE_91/summary.json) (same `recall` entry fields as
#30: term, scalars, scope, expected, found, recall, false_positives).

| Concept | Term | Scalars | Expected | Literal | Before found (recall) / false hits | After found (recall) / false hits |
|---|---|---:|---:|---:|---:|---:|
| formula | `Li₆PS₅Cl` | 8 | 36 | 12 | 12 (0.3333) / 0 | 36 (1.0) / 0 |
| formula | `Li6PS5Cl` | 8 | 36 | 12 | 12 (0.3333) / 0 | 36 (1.0) / 0 |
| formula | `Ｌｉ６ＰＳ５Ｃｌ` | 8 | 36 | 12 | 12 (0.3333) / 0 | 36 (1.0) / 0 |
| dash | `Li-Mg` | 5 | 36 | 8 | 36 (1.0) / 0 | 36 (1.0) / 0 |
| dash | `Li–Mg` (en) | 5 | 36 | 7 | 36 (1.0) / 0 | 36 (1.0) / 0 |
| dash | `Li—Mg` (em) | 5 | 36 | 7 | 36 (1.0) / 0 | 36 (1.0) / 0 |
| dash | `Li−Mg` (minus) | 5 | 36 | 7 | 36 (1.0) / 0 | 36 (1.0) / 0 |
| dash | `Li‐Mg` (U+2010) | 5 | 36 | 7 | 36 (1.0) / 0 | 36 (1.0) / 0 |
| greek | `α-Fe₂O₃` | 7 | 36 | 9 | 9 (0.25) / 0 | 36 (1.0) / 0 |
| greek | `alpha-Fe2O3` | 11 | 36 | 18 | 18 (0.5) / 0 | 36 (1.0) / 0 |
| greek | `α-Fe2O3` | 7 | 36 | 9 | 9 (0.25) / 0 | 36 (1.0) / 0 |
| greek | `Alpha-Fe2O3` | 11 | 36 | 18 | 18 (0.5) / 0 | 36 (1.0) / 0 |
| width | `LLZO` | 4 | 36 | 18 | 18 (0.5) / 0 | 36 (1.0) / 0 |
| width | `ＬＬＺＯ` | 4 | 36 | 18 | 18 (0.5) / 0 | 36 (1.0) / 0 |
| kana | `ガラス` | 3 | 36 | 12 | 12 (0.3333) / 0 | 36 (1.0) / 0 |
| kana | `ｶﾞﾗｽ` | 4 | 36 | 12 | 12 (0.3333) / 0 | 36 (1.0) / 0 |
| kana | `ガラス` (decomposed `カ`+U+3099) | 4 | 36 | 12 | 12 (0.3333) / 0 | 36 (1.0) / 0 |
| greek | `α` | 1 | 36 | 18 | 18 (0.5) / 0 | 36 (1.0) / 0 |
| greek | `alpha` | 5 | 36 | 24 | 24 (0.5) / 6 | 42 (1.0) / 6 |

Findings:

- After the migration every spelling finds every document of its concept (recall 1.0 for
  all 19 queries) with no new false hits. The only false hits, before and after, are the 6
  `alphabet soup` pages for the typed word `alpha` (a substring match of what was typed, as
  in #18); `α` alone finds no `alphabet` (its name variant is token-only).
- Dashes were already matched before #91: unicode61 splits tokens at every dash, so the
  phrase `li mg` matched all five spellings. Normalization adds the trigram and scan paths
  and highlights, not recall, for this corpus.
- Before #91, results equal the literal oracle (found = literal for every query except the
  dash phrases), i.e. the version-0 path keeps the #18 behaviour until the switch.
- Not covered by this corpus: dash variants inside short (1–2 scalar) terms, Greek names
  typed inside longer words, capital Greek letters in the scan, and text with soft hyphens
  (deliberately not normalized).

Other numbers from the same run (debug build, in-memory DB, nearest rank of 31 warm runs;
indicative only, they vary between runs):

- Migration of the 540 documents: 10 steps (9 copying up to 64 documents each, then the
  switch), 16.2 ms in total.
- Index size (DBSTAT allocated bytes, `search_*` objects plus `fulltext_pages`): 364,544
  before (version-0 indexes filled, version-1 empty), 360,448 after (version-1 filled,
  version-0 emptied). The normalized text is not stored.
- Latency per query, before → after, for the 17 queries other than `α`/`alpha`: p50
  1.52–3.04 ms, p95 1.72–3.64 ms → p50 2.19–4.87 ms, p95 2.46–6.67 ms (Greek terms run 2–3
  variants); `α` 5.6 / 10.9 → 9.1 / 12.6 ms
  (scan over normalized text plus the `alpha` token); `alpha` 2.1 / 2.3 → 11.1 / 14.8 ms
  (adds the 1-scalar `α` variant, i.e. a short-term scan). Per-query values are in the JSON.
- The 10k papers / 20k pages representative benchmark (#30, `scripts/benchmarks/
  representative.py`, needs PDFium and a release build) was **not** rerun for #91; its
  recall entries and latencies are not claimed here.

Reproduce: `cargo test -p cm-storage --lib fts::normalization_measure -- --nocapture`.

## Verification (this branch)

All commands with `CARGO_TARGET_DIR` set to a private directory, `CARGO_PROFILE_DEV_DEBUG=0`,
`CARGO_INCREMENTAL=0`:

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0 |
| `python3 scripts/check_architecture.py` | passed (12 crates; `cm-storage/test-support` is a test-only feature) |
| `python3 scripts/check_migrations.py --base origin/main` | 7 checksums/IDs valid; baseline preserved |
| `python3 -m unittest discover -s scripts -p 'test_*.py'` | 85 tests OK |
| `python3 scripts/unicode/generate_nfkc_tables.py --check` | exit 0 (Python 3.13, Unicode 15.1.0) |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0 |
| `cargo clippy -p cm-desktop --all-targets --features native-gpui --locked -- -D warnings` | exit 0 |
| `cargo clippy -p cm-daemon --all-targets --features desktop-bootstrap --locked -- -D warnings` | exit 0 |
| `cargo test --workspace --locked` | **711 passed, 0 failed, 1 ignored** (89 result lines; the ignored test is the reference-vector test) |
| `cargo test -p cm-daemon -p cm-desktop --features cm-daemon/desktop-bootstrap --locked` | **336 passed, 0 failed** (46 result lines) |
| `CM_NFKC_VECTORS=<generated> cargo test -p cm-core --lib matches_reference_vectors -- --ignored` | 1 passed (1,312,064 vectors) |

Not run here: the PDFium runtime lanes (`cm-pdf --features runtime`, `fulltext_runtime`)
and the macOS jobs of CI; nothing in them was changed except through the shared search
service.
