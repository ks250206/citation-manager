# #47 headless backend baseline

Run from the checkout root on macOS, with the pinned Rust toolchain:

```sh
# Small release measurement/output smoke; no large data by default.
python3 scripts/benchmarks/run.py --query-samples 3 --import-samples 1 --out small
# Explicit opt-in: 10,000 query papers and three independent 1,000-paper imports.
python3 scripts/benchmarks/run.py --representative --out representative
```

The runner builds **release**, locked, default-feature examples. Large measurements
are not registered as tests or added to CI. `test = true` registers only the small
instrument tests in `cargo test --workspace --locked`: a 117-paper query fixture
and a 101-paper import checking the 100+1 boundary. Python discovery validates
nearest-rank quantiles, CSV round trips and rejection of missing/invalid samples,
wrong returned counts and preview writes. Tests have no speed thresholds.

Both examples are explicit benchmark entries, not production CLI commands. Their
source is here; two manifest registrations preserve the existing architecture:
storage owns the SQLite fixture/query example, daemon composes the existing
metadata parser and storage import API. No production algorithms or library
connection visibility are changed. No network or native/GUI feature is invoked.

Every invocation creates its own `0700` temporary root using `tempfile`, passes a
fresh subdirectory to `LibraryDirectory::prepare`, and deletes its own DB on drop.
There is no user-library path argument. LibraryDb enforces its existing private
DB/sidecar policy. Seed SQL uses a separate connection to that dedicated fixture
only, with foreign keys ON, WAL, FULL synchronous, no CREATE/URI and NOFOLLOW.
No PR #45 worker is used. Source bytes are generated synthetic data, never user
records. Output is kept in a new `0700 target/backend-benchmark/<name>`; the runner
refuses to overwrite results. Do not run workspace tests/builds or other heavy
work simultaneously with measurements.

Query fixture seed 47 is deterministic. Row `i` has `n=i+47`, two ordered
contributors (author/editor), two external IDs (DOI/synthetic accession), a
roughly 550-byte abstract, complete ordinary bibliography, Japanese/Greek text,
and extra JSON. Every row belongs to collections `n%10` and `(n%10+1)%10`, and tags
`n%8` and `(n%8+1)%8`. There are 10 collections and 8 tags. Titles contain `needle`
exactly when `n%7==0`. IDs and timestamps are fixed. The seed SHA-256 covers the
ordered serialized full fixture Papers. This is **direct SQL seed**, one
transaction plus checkpoint, not measured CRUD or product import throughput.

After seeding, the production migration runner validates history on reopening;
integrity/FK checks, exact table counts, all returned full metadata and expected
filter IDs are checked outside timing. Every query case is fully traversed in
50-paper ID-order pages, verifying the exact ordered expected IDs, next-cursor
presence and terminal page. Measured calls retrieve the first and (if present)
second bounded page, not an unbounded full result set. Cases are list, metadata
`needle`, no-hit sentinel, direct collection 0, tags 0 AND 1, tags 0 OR 1, and
collection 0 AND tag 0 AND `needle`. No sorting, trash, attachment, relevance,
PDF text or fulltext benchmark is claimed.

`reopened_connection_os_cache_uncontrolled` opens a fresh production connection
for **each timed page call**. This clears its connection-local SQLite cache but
does not evict OS storage caches; validation has already read the DB. Connection
opening/migration/history/baseline validation time is recorded separately as
`open_ms`, excluded from `elapsed_ms`. `warm_connection` retains one connection
per case/page and performs one untimed identical query before repeats. Cases and
conditions execute in a fixed order; conditions are not randomized. Query timers
include validation, SQL, full Paper materialization and cursor construction in
the real LibraryQueryService/adapter, excluding the harness's expected-value
comparisons. JSON/CSV serialization is outside those timers.
Only reopened conditions produce `connection_open` summary rows. Warm raw
`open_ms=0` is a sentinel for no timed open, not a zero-millisecond measurement.

Import fixture seed 47 generates BibTeX in memory, with diverse SHA-derived
titles, unique DOI/keys, two authors and an editor, Unicode, dates, journal,
abstract, keywords and URL. These are controlled unique records; the title
distribution deliberately avoids saturating the real match budget and is not a
natural-language duplicate workload. No matching limits or budgets are relaxed.
Each repeat starts with zero papers in an independent empty production DB; one
collection/tag destination is created before timing. Parser/source generation
and DB setup times are separate. Actual #13 `bibtex::parse`, #33 default-policy
ImportCoordinator preview, inspected normalized candidates, explicit Create
decisions and commit are used, in at most 10 sequential batches of at most 100.
There is no batch retry, automatic merge or file-wide transaction.

The fixture decision rule requires no error diagnostics, no exact persisted or
same-batch duplicates, and source hash agreement; it explicitly creates distinct
records even if nonexact suggestions appear. This is a synthetic caller decision,
not human confirmation, authentication, IPC, GUI or native-host approval proof.
Default TTL/capacity, stale/revision checks, atomicity and security semantics stay
unchanged. Before/after every preview the entire DB and WAL are SHA-256 compared,
and a second production connection checks committed counts. Each batch records
preview/decision/commit durations and real before/after counts. Reopening checks
all saved bibliography/external IDs and every collection/tag membership.

Import `total_ms` is wall time from parser start through the final batch's
count validation, including fixture review, hashes, readback and instrumentation
overhead. It excludes source generation, setup, and final reopen/full-content
verification (`post_reopen_validation_ms`). Summed parse+preview+commit times are
service intervals, not that total and not human waiting time. Import repeats are
fresh DBs with uncontrolled OS caches, not a cold-disk benchmark.

Outputs: `environment.json`, raw `query.json` and `import.json`, synthetic-only
per-batch `import.log`, build logs, `summary.json` and `summary.csv`. Raw timings
are kept; summaries use **nearest rank `sorted[ceil(p*N)-1]`**, no interpolation.
With three import repeats p95 is the maximum, not a stable tail estimate or a
confidence interval. Returned counts are part of each query sample and summary;
import rows report created counts. A nonzero exit or missing summary is failure.
The runner records the actual executable path returned by Cargo in its commands
and environment artifact metadata, including when `CARGO_TARGET_DIR` is set.
It also writes the standalone `import-batches.svg` from the same summary rows:
bars are p50 and whiskers are p95 in milliseconds. To regenerate CSV and chart
from existing raw data, without another measurement:

```sh
PYTHONPATH=scripts python3 - <<'PY'
import json
from pathlib import Path
from benchmarks.run import csv_text, import_chart, summarize
p = Path('target/backend-benchmark/representative')
env = json.loads((p / 'environment.json').read_text())
rows = summarize(json.loads((p / 'query.json').read_text()),
                 json.loads((p / 'import.json').read_text()),
                 env['query_samples'], env['import_samples'])
(p / 'summary.csv').write_text(csv_text(rows))
(p / 'import-batches.svg').write_text(import_chart(rows))
PY
```

Environment records Mac model/OS/CPU/RAM, Rust/Cargo, build environment/profile,
Git revision/status, harness and Cargo.lock hashes, dataset seed/size/hash and
sample counts. These headless API timings do **not** establish DESIGN §16's
16 GB whole-app workload, GUI latency/scroll/frame/startup targets, CPU/I/O/RSS,
PDF/FTS/jobs, crash/security regression or parent #30 acceptance. #15/#25/#23
gates and #34 HELD remain unchanged. No optional RSS measurement is made here.

API check: find-docs/Context7 `/rusqlite/rusqlite/v0.41.1` and locally pinned
`rusqlite-0.41.1/src/{lib,transaction}.rs` confirmed explicit open flags,
transactions and checkpoint support. See the
[upstream pinned README](https://github.com/rusqlite/rusqlite/blob/v0.41.1/README.md)
and [SQLite checkpoint documentation](https://sqlite.org/pragma.html#pragma_wal_checkpoint).

# #30 representative load (10,000 papers / 1,000 PDFs / 20,000 pages)

`representative.py` measures the whole headless stack through the real release `papersd`
and its authenticated IPC, plus (Linux/Xvfb, opt-in) the real GUI. Results and the exact
method, parameters and limits are in [ISSUE_30](../../docs/validation/ISSUE_30.md).

```sh
python3 scripts/benchmarks/representative.py --out NAME            # full scale
python3 scripts/benchmarks/representative.py --small --out NAME    # 200/20/80 smoke
DISPLAY=:99 python3 scripts/benchmarks/representative.py --gui --out NAME   # + GUI RSS
DISPLAY=:99 python3 scripts/benchmarks/representative.py --out x --reuse NAME --label L  # GUI rerun
```

It never runs in `cargo test` or PR CI; `.github/workflows/benchmark.yml` runs it manually on
a GitHub macOS arm64 runner (not the DESIGN §16.1 machine). Steps: release builds
(`papersd --features pdf-metadata`, the `bench_representative_ipc` and
`bench_representative_seed` examples), the pinned PDFium (`scripts/pdfium/fetch.py`, or
`--pdfium`) staged in the installed layout, `pdfgen.write_corpus` (seed 30, stdlib-only PDFs
with planted English/Japanese terms and a literal per-line oracle), direct-SQL seeding of the
papers plus `ManagedAttachments::import` of every PDF, automatic extraction by `papersd`
(sampled RSS/CPU, `/proc/<pid>/io` on Linux, `wait4` rusage), lazy-start warm starts through
the GUI/CLI `Launch` path, IPC query workload and exact recall, page renders over IPC (#85:
the first PDF's pages at the GUI's fit-width zoom over 3 connections, papersd RSS before/after;
the PDF viewer's daemon side, measured on macOS runners too), optional GUI phases.
Output: `target/representative-benchmark/<NAME>/{environment,seed,stats,index,warm,queries,renders,summary}.json`.
Quantiles are nearest rank. Only self-created libraries under that directory are touched.

# #86 GUI frame timing (perceived performance)

`frame_timing.py` runs the real release GUI on the same #30 library (10,000 papers / 1,000
PDFs / 20,000 pages, indexed first so no extraction job competes) with the opt-in recorder
enabled, drives it with scripted input and reports p50/p95/max against 16.7 ms (60 Hz) and
8.3 ms (120 Hz). Results and limits: [ISSUE_86](../../docs/validation/ISSUE_86.md).

```sh
python3 scripts/benchmarks/frame_timing.py --xvfb --out NAME                 # Linux, full scale
python3 scripts/benchmarks/frame_timing.py --xvfb --small --out NAME         # 200/20/80 smoke
python3 scripts/benchmarks/frame_timing.py --xvfb --reuse NAME --out NAME2   # same library, rebuilt GUI
python3 scripts/benchmarks/frame_timing.py --out NAME                        # macOS (Quartz events)
```

- **Recorder** (`crates/desktop/src/frame_timing.rs`): enabled only when `CM_FRAME_TIMING`
  names an absolute file at GUI start; otherwise every hook is a no-op and nothing is written.
  It records per-frame app work (root render → paint of an end marker; present excluded) and
  spans `list_scroll`/`pdf_scroll` (scroll offset moving), `pdf_first_page` (viewer created →
  first visible page painted) and `page_turn` (page jump → target page painted).
- **GPUI draw+present**: the harness also sets GPUI's own `ZED_MEASUREMENTS=1` and parses its
  `frame duration:` lines from stderr (whole `Window::draw` + `present`); they are paired with
  the recorder's frames by order when the counts agree.
- **Input**: Linux uses xdotool/xclip on a private Xvfb (`--xvfb`, 1400x900x24, lavapipe
  software Vulkan); macOS posts Quartz events via ctypes (ANSI key codes, window frame from
  `CGWindowListCopyWindowInfo`) and needs the Accessibility permission. Points are relative
  to the window content and may count from the right/bottom edge (the macOS runner's
  1024x768 display shrinks the window). If Return does not run the palette command, the
  harness clicks its first row and records `input_method`. A phase whose expected span never
  completed is reported `observed: false`.
- **Phases**: startup idle; list wheel scrolling; list j/k (selection + details); #93
  continuous scrolling (a 300-tick wheel scroll across keyset pages, `G` repeated until all
  papers are loaded, and wheel scrolling in the Compact and Cards forms; before #93 this was
  list paging with Next ›); open the first corpus PDF through the palette's "Open paper:// Link from
  Clipboard" (input → first page painted); Expand; vim `J`×19 / `K`×19 page turns; far jumps
  through the page field (mostly uncached pages); PDF wheel and j/k scrolling; idle. Frames are attributed to phases by Unix time.
  `--list-only` stops after the list phases (#93). On a host with several Vulkan ICDs and no GPU,
  set `VK_ICD_FILENAMES` to the lavapipe ICD; otherwise the GUI may draw a few frames and stop.
- Output: `target/frame-timing-benchmark/<NAME>/{environment,phases,frames,gpui-frames,summary}.json`,
  `gui.log` and screenshots. Manual workflow: `benchmark.yml` (`suite: frame-timing`).
