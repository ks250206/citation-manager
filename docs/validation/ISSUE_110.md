# #110 M6-20: Visual regression — baselines of the finished screens and integrated UI validation

The procedure (environment, tolerance, masks, update rule) is in
[VISUAL_REGRESSION](VISUAL_REGRESSION.md), and the end-to-end task is in
[M6_WALKTHROUGH](M6_WALKTHROUGH.md). This page has the results.

**The baselines postdate #126** (M6-19 direct manipulation: menus, the tab strip, drag images and
toasts). Main `1d7ef14` (#126 merged) was merged into this branch, and every baseline was
regenerated from that build with the update procedure. The 32 images that existed before the
merge came out byte-identical; the merge added the row-menu scene (`menu-*`, 2 images), which
shows the #126 menus.

## What was added

- **Capture mode** (`crates/desktop/src/visual.rs`, GPUI glue in `native/visual_ui.rs`).
  - It is entered only when `CM_VISUAL_SCENE` names a scene file. A normal run never takes these
    branches.
  - Scene steps go through the app's own paths:
    - keys through GPUI's dispatch
    - text through the input handler
    - paste through the clipboard and Ctrl+V
    - commands through `try_command`, the palette's path; `run_command` now uses it too, so there
      is still one code path
    - tree navigation through `navigate`
  - Settling: the client is wrapped (`Tracked`) to count requests in flight. A step runs, and the
    ready file is written, only after 30 quiet frames with nothing in flight.
  - `hold` withholds one request kind, for the loading state.
  - Toasts do not expire in capture mode.
  - The window opens at the scene's size.
- **Fixture** (`scripts/visual/fixture.rs`, cm-storage example `visual_fixture`).
  - Content: 11 papers, including long titles, 11 authors, Japanese titles and authors,
    LiFePO₄ / H₂O / Li₇La₃Zr₂O₁₂ / Na₂S₂O₃·5H₂O, and a literal-name author.
  - Organization: 4 collections (nested; one empty), 4 tags (one Japanese).
  - PDFs and annotations: 4 generated PDFs (two attachments on one paper; subscripts in the PDF
    text) and 2 annotations.
  - Everything is fixed: IDs, timestamps and import-style citation keys.
  - Tested to be byte-identical across runs.
- **Harness** (`scripts/visual/run.py`) and **comparer** (`scripts/visual/imagediff.py`, standard
  library only).
  - The harness checks the font SHA-256s, stages the binaries with PDFium, indexes the fixture
    once, and gives each scene a private Xvfb.
  - Output: expected / actual / diff PNGs, `report.json` and `environment.json`.
  - `--update --reason` writes baselines plus the manifest.
- **Scenes** (`scripts/visual/scenes.json`): 14 scenes, 34 images.
- **CI:** `linux-native` step "Visual regression (Xvfb, lavapipe)", after the PDFium fetch. The
  artifact `visual-regression` is uploaded always.
- **Tests:**
  - `scripts/test_visual_regression.py` (21 tests):
    - codec round trip, every PNG filter, RGBA, PPM
    - tolerance, budget, size and masks
    - mask rules
    - scene expansion and the required screens
    - standard and narrow widths
    - every baseline matches the manifest and its window size, with no stray files
  - `visual::tests` (9): scene parsing, absolute path, settling, ready file, every request kind
    forwarded and tracked, held kinds, settings file = defaults, scene steps / commands valid.
  - `visual_fixture` (3): byte-stable library, well-formed PDFs, unique keys.
- **Docs:**
  - [VISUAL_REGRESSION](VISUAL_REGRESSION.md)
  - [M6_WALKTHROUGH](M6_WALKTHROUGH.md)
  - [CONTRIBUTING](../CONTRIBUTING.md#ui-の基準画像m6-20-110): the baseline-update rule
  - [DEPENDENCIES](DEPENDENCIES.md#110-ui-の基準画像比較2026-12-04): fonts and tools with
    licences
  - [TEST_MATRIX](TEST_MATRIX.md)

## Criteria

| Criterion | Status | Evidence |
|---|---|---|
| Reproducible procedure: fixed papers, PDFs, tags and collections; fixed Xvfb resolution, DPI, fonts, theme and clock | **done** | `fixture.rs` (fixed IDs, dates and keys; byte-stable test); Xvfb `<W>x860x24 -dpi 96 -nocursor`; scale 1; fonts hash-pinned in `environment.json` and isolated by a private fontconfig; theme and density per variant; `TZ=UTC`, `C.UTF-8`, fixed dates (no scene shows the current time); toasts kept, no caret blink or animation |
| Baselines: Library (single, multi), Search, Inspector, Universal Add / Import review, PDF, Split View, empty / loading / error | **done** | `tests/visual/linux-xvfb-lavapipe/`: `library-single-*` (6), `library-multi-*` (3), `search-*` (3), `inspector-*` (2), `import-review-*` (2), `pdf-*` (3), `split-*` (2), `empty-*` (2), `loading-*` (2), `error-*` (2), plus `tabs-*` (2), `cards-*` (2), `menu-*` (2), `cite-*` (1). `test_every_required_screen_has_light_dark_and_both_densities` |
| Light/Dark, Compact/Comfortable, standard and narrow width | **done** | Every required screen has Light and Dark. Both densities are covered (Library: both themes × both densities). Widths: 1320 standard; 900 (Inspector drawer, < 1020); 760; 680 (navigation rail, < 700). `test_standard_and_narrow_widths` |
| Follows the M6-4 tokens (#87) and the M6-15 spec (application-shell ADR) | **done** (by measurement and review, not by an automated rule) | Measured on the baselines (logical px = device px at scale 1): header toolbar 36 / 32, tab strip 32 / 28, context toolbar 36 / 32, list rows 32 / 24 (Comfortable / Compact), navigation 220, Inspector 320. All as ADR §8. Drawer below 1020 and rail below 700 (§9). Colours come only from `tok()` (existing `test_color_tokens.py`). Each image was reviewed by eye in both themes |
| CI diff: tolerance, masks and environment documented; no loose thresholds; no whole-screen masks | **done** | Channel tolerance 4, budget 10 px, size must match. Masks need a reason and are capped at 2 % in total (`validate_masks`, tested). **No scene uses a mask.** [VISUAL_REGRESSION](VISUAL_REGRESSION.md) |
| Expected / actual / diff kept as CI artifacts | **done** | `ci.yml`: upload `visual-regression` (`actual/`, `diff/` with `.expected/.actual/.diff.png`, `report.json`, `environment.json`, app logs), `if: always()` |
| Baseline update records its intent in the PR, diff reviewed | **done** | `--update` requires `--reason` and records it plus SHA-256s in `manifest.json`. A hand-copied PNG fails both the check ("baseline not in manifest") and the unit test. The PR rule is in CONTRIBUTING and VISUAL_REGRESSION ("Visual baselines" section with the images) |
| Never mix macOS and Linux; macOS "not run" | **done** | Only `linux-xvfb-lavapipe/` exists (the test rejects other files). `run.py` refuses non-Linux. macOS is "not run" in VISUAL_REGRESSION and TEST_MATRIX |
| Layout stress: theme and density, shrunk window, long titles, Japanese, formulae, multiple attachments, multiple tabs | **done** (bugs below) | Scenes `tabs-*` (7 tabs with long, Japanese and formula titles), `cards-*` (narrow cards), the `-w680/-w760/-w900` variants, `inspector-*` (two attachments, Japanese tag) |
| End-to-end walkthrough in the real app, including restart restore | **done** | [M6_WALKTHROUGH](M6_WALKTHROUGH.md): 8 steps passed. Each is checked in the database, on the clipboard or in `ui-session.json`, and mapped to its baseline |
| Functional and performance results kept separate; image match never a pass | **done** | Walkthrough table vs the walkthrough's separate frame-timing section. Stated in each doc |

## Decisions

- **Capture inside the app, not by pointer scripting.**
  - The scenes need the app's real state: selection, loading, errors, toasts and the Import
    review.
  - Driving the app by its own keys and commands gives identical state every run. Waiting for
    "no request in flight, no frame for 30 ticks" removes sleeps.
  - Pointer hover would make results depend on the pointer position (Xvfb `-nocursor`; the
    scenes do not move the pointer).
  - The cost is one env-gated module (`visual.rs`). It is never active unless the variable is
    set, and it is documented.
- **One comparer, standard library only.** No Pillow, so it runs on a bare runner.
  - PNGs are written with filter 0 and zlib 9 and no ancillary chunks. The same pixels give the
    same bytes, so the SHA-256 in the manifest is meaningful.
  - Adaptive per-row filters were tried and were about 20 % larger on these flat screens.
- **Tolerance 4 / budget 10, no masks.** Three full runs on clean builds were bit-identical
  (max channel delta 0). The tolerance only covers rasteriser rounding if a lavapipe update
  introduces it. Masks exist only for a future truly dynamic region, capped at 2 %.
- **Fonts:**
  - IBM Plex Sans is the app's Linux UI font (`.SystemUIFont`).
  - IPAGothic covers Japanese. The `fonts-ipafont-gothic` package has a single TTF.
  - DejaVu Sans covers what IBM Plex lacks (for example ⁺ U+207A).
  - All are copied after a SHA-256 check into a private fontconfig directory, so no runner font
    can leak in.
- **CI:** one step in `linux-native` after the PDFium fetch. That job already has the GPUI
  libraries, the pinned PDFium and the cargo cache. A separate job would rebuild GPUI from
  scratch. The step needs the extra apt packages
  `fonts-ipafont-gothic fonts-dejavu-core`.
- **Baselines** are made with `--repeat 2` (both captures identical) and committed with the
  reason in the manifest.
  - 34 PNGs, 3,684,538 bytes in total (3.51 MiB; 3,690,867 bytes with `manifest.json`). The
    largest is 154 KB (`inspector-light-comfortable`).

## Determinism

- **Final baselines** (build merged with main `1d7ef14`): `--update --repeat 2`. Every scene was
  captured twice and both captures were identical.
- **Three full checks on the merged build**, each after
  `cargo clean -p cm-desktop -p cm-daemon -p cm-storage` and a rebuild, with a fresh `--out`
  (new fixture, new Xvfb per scene): **34 / 34 match, 0 differing pixels, max channel delta 0,
  in all three runs.** Each run takes about 2 minutes on 4 cores (121–123 s of scenes, plus
  fixture indexing).
- **The CI-style run** in the check list below (a fourth run, on the final commit) also matched
  34 / 34, 0 differing pixels, max channel delta 0.
- **Before the merge**, the 32-image set passed five clean-build runs with zero differences
  (two on the first baseline set, three on the final pre-merge set).
- **The check catches changes.** After the citation-key and breadcrumb changes, the old
  baselines failed exactly the scenes those changes touch, with expected / actual / diff images.
  The fixture's citation keys appear in the Inspector of `library-single-*`, `tabs-*` and
  `cards-dark-compact` (606–633 px), and the breadcrumb in `tabs-light-compact-w760`.

## Layout bugs found and fixed

| Bug | Where | Fix |
|---|---|---|
| Search: a PDF-text snippet longer than its row was cut mid-glyph at the card edge, with no wrap. Worst at narrow widths | `unified_search_ui::snippet`: one flex-wrap box per highlight run, each unbounded | The snippet is one `StyledText` with the matches as highlight ranges, so it wraps at the row's width |
| Cards: a title clamped to two lines was cut mid-glyph (`…Fe²⁺/Fe³⁺ redo`) | `list_view_ui` card title: `line_clamp(2)` without an overflow style | `text_ellipsis()`: the second line ends in "…" |
| Breadcrumb at narrow widths: the current level disappeared (`Library › Readin` and no "Batteries") | `breadcrumb` component: crumbs were `whitespace_nowrap` and could not shrink | Ancestors shrink and end in "…"; the current level keeps its width up to the whole bar (ADR §9 "パンくずは左から「…」に畳む") |
| Empty collection said "No matching papers … or clear filters" with no filter set | `list_view_ui` empty state | An unfiltered empty collection says "This collection is empty." and how papers get into it. A filtered list keeps the old text; the filter test is one shared `list_filtered()` |
| (fixture) The highlight in the PDF scenes was drawn one line above its text | `fixture.rs` quad positions ignored the author and blank lines | Quads computed from the line positions `pdf()` writes and Helvetica's glyph widths |
| (fixture) BibTeX copy produced `@article{,` because the fixture had no citation keys; real imports always allocate one | `fixture.rs` | Import-style keys (`Vaswani2017Attention`, …) |
| (harness) The PNG decoder corrupted RGBA images with Up / Average / Paeth filters (alpha removed from the row the next row is predicted from) | `imagediff.decode_png` | It now copies the row before dropping alpha. The test covers every filter for RGB and RGBA |

## Not fixed (listed)

| Finding | Why not here |
|---|---|
| A tooltip's two-line description overflows its card: the second line ("Tag menu)") is drawn below the card, over the Inspector (the Tag and Collections… buttons). GPUI lays out tooltips at min-content size and the text then wraps at the card's 320 px maximum. See [screenshot](M6_WALKTHROUGH/bug-tooltip-overflow.png). Before #126 the tooltip also stayed over the menu its button opened; on the merged build opening the menu dismisses it | The card is the shared `tooltip_card` used by every tooltip, and the cause is GPUI's tooltip layout. A fix (for example a definite card width) changes every tooltip and needs a Component Gallery review. No baseline can guard it, because the scenes run without a pointer |
| The tab strip scrolls when the tabs do not fit (`tabs-light-compact-w760`) instead of shrinking tabs to 150 and offering an overflow menu (ADR §9) | A missing tab-strip feature (overflow menu), not a layout fix. #126 left the strip's sizing as it was: the `tabs-*` baselines are byte-identical before and after the merge |
| The loading state's status bar keeps the previous message ("Library loaded") beside the hourglass | Cosmetic. The list itself says "Loading library…" |

## Checks (final commit)

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0 |
| `python3 scripts/check_architecture.py` | exit 0 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0 |
| `cargo clippy -p cm-desktop --all-targets --features native-gpui --locked -- -D warnings` | exit 0 |
| `cargo clippy -p cm-daemon --all-targets --features desktop-bootstrap --locked -- -D warnings` | exit 0 |
| `cargo test --workspace --locked` | exit 0: 965 passed, 0 failed, 1 ignored (the existing `normalize::matches_reference_vectors`, which needs generated vectors; unchanged by this issue) |
| `cargo test -p cm-daemon -p cm-desktop --features cm-daemon/desktop-bootstrap --locked` | exit 0: 532 passed |
| `cargo test -p cm-desktop --features native-gpui --locked` | exit 0: 373 passed |
| `python3 -m unittest discover -s scripts -p 'test_*.py'` | exit 0: 111 tests OK |
| `scripts/visual/run.py` (as in CI: build the `cm-daemon` bins and `visual_fixture`, then run) | exit 0: 34 / 34 match, 0 px over tolerance |

## Not verified here

- **macOS:** not run, by design. There are no macOS baselines.
- **CI itself:** the new step has not run on GitHub yet; no PR was opened. The runner's Mesa,
  Xvfb and ImageMagick versions may differ from the ones the baselines were made with (recorded
  in the manifest). A difference is reported as a warning, and the pixels decide.
  - If lavapipe output changes between Mesa versions by more than the tolerance, the baselines
    must be regenerated in the CI image (from the artifact), with a reason.
  - The local environment matches `ubuntu-24.04`'s package set, but this was not proven on a
    hosted runner.
- **Pointer-driven states:** hover, tooltips and drag images are not in the baselines. Scenes
  run without a pointer. The row menu is covered as opened by keyboard (Shift+F10, `menu-*`).
- **Focus rings:** no scene captures a keyboard-region focus ring. Focus was checked in the
  walkthrough only.
- **The walkthrough's build:** it was first run by hand before the merge, on the fixture as it
  was before the citation keys were added (that run is how the empty BibTeX key was found). The
  recorded run is the scripted rerun on the merged build and the final fixture.
