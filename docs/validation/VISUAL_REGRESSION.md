# Visual regression (#110, M6-20): environment, tolerance and baseline updates

The finished screens of the desktop app are captured in fixed scenes and compared with
committed baselines on every CI run (`linux-native`, step "Visual regression (Xvfb, lavapipe)").
This page is the procedure. The results of #110 itself are in [ISSUE_110](ISSUE_110.md), and the
end-to-end walkthrough is in [M6_WALKTHROUGH](M6_WALKTHROUGH.md).

A matching image is **never** a pass for behaviour or performance. The image diff only shows
that the pixels did not change. Behaviour has its own tests and the walkthrough; performance
has `scripts/benchmarks/frame_timing.py` (M6-3).

## Running it

```sh
cargo build -p cm-daemon --bins --features desktop-bootstrap --locked
cargo build -p cm-storage --example visual_fixture --locked
python3 scripts/pdfium/fetch.py --platform linux-x64 target/pdfium-linux   # once
python3 scripts/visual/run.py --build-dir target/debug \
    --pdfium target/pdfium-linux/lib/libpdfium.so --out target/visual
```

- **Options:**
  - `--scene NAME` runs one scene or a whole scene group, and can be repeated.
  - `--repeat N` captures each scene N times; all captures must be identical.
- **Exit status:**
  - 0: every scene matches.
  - 1: a scene differs, has no baseline, or its baseline is not recorded in the manifest.
  - 2: the run itself failed (environment, fixture, app error or timeout).
- **Output** (`--out`; the directory is replaced on each run, and only a directory this script
  created is ever deleted):
  - `actual/<scene>.png` for every scene.
  - `diff/<scene>.expected.png`, `.actual.png` and `.diff.png` for each scene that differs. The
    diff shows the expected screen in light grey, differing pixels in red and masks in blue.
  - `report.json`, with per scene: result, differing pixels, largest channel delta, bounding box
    and seconds.
  - `environment.json`, with the package versions of this run.
  - `work/<scene>/app.log`.
- **CI** uploads `actual/`, `diff/`, `report.json`, `environment.json` and the app logs as the
  `visual-regression` artifact, whether the step passed or failed.

## What a scene is

`scripts/visual/scenes.json` lists the scenes. Each scene has steps and variants: theme ×
density × window width.

- **Naming:** a variant is called `<scene>-<theme>-<density>`, plus `-w<width>` when the width
  is not the standard 1320. The height is always 860.
- **Every scene starts from the same place:**
  - A fresh copy of one fixed library, seeded by `scripts/visual/fixture.rs`.
    - 11 papers, 4 collections (one empty), 4 tags (one Japanese) and 4 generated PDFs.
    - Two annotations, fixed IDs and fixed timestamps.
    - The PDFs are indexed by papersd once per run, before any scene.
  - A complete settings file (`scripts/visual/settings.json`) with only the theme and density
    set per variant.
- **Capture mode** (`crates/desktop/src/visual.rs`) is entered only when the environment
  variable `CM_VISUAL_SCENE` names a scene file. Unset, which is every normal run, nothing in it
  runs.
  - The app performs the steps through its own paths: key presses through GPUI's key dispatch,
    typed text through the input handler, a paste through the clipboard and Ctrl+V, Command
    Registry IDs the way the Command Palette runs them, and tree navigation.
  - Before each step and before the screenshot, it waits until no request to papersd is in
    flight and nothing has been drawn for 30 frames (about 0.5 s).
  - A `hold` step withholds one kind of request, so a loading state stays on screen.
  - Toasts do not expire in capture mode.
  - The app then writes the ready file.
  - The harness grabs the screen until two consecutive grabs are identical.

## Run environment (Linux only)

| What | Pinned to |
|---|---|
| OS / runner | Ubuntu 24.04 (`ubuntu-24.04` in CI) |
| Display | private Xvfb per scene, `-screen 0 <W>x860x24 -dpi 96 -nocursor`, no window manager; the window is the scene's size |
| Rendering | GPUI's wgpu renderer on Vulkan with Mesa lavapipe (`VK_ICD_FILENAMES=…/lvp_icd.json`, package `mesa-vulkan-drivers`) |
| Scale | `GPUI_X11_SCALE_FACTOR=1` |
| Fonts | a private fontconfig file lists only these files, copied after a SHA-256 check (`scripts/visual/environment.json`): IBM Plex Sans (`fonts-ibm-plex`, the app's Linux UI font), IPAGothic (`fonts-ipafont-gothic`, Japanese), DejaVu Sans and Sans Bold (`fonts-dejavu-core`, symbols IBM Plex lacks such as ⁺). If a hash differs, the run stops: the baselines would not apply |
| Locale, time | `LANG=LC_ALL=C.UTF-8`, `TZ=UTC`. The fixture's dates are fixed (2026-11-02), and no scene shows the current time |
| Home | a private `HOME` / `XDG_*` per run, and a private library and settings directory per scene |
| Theme, density | set per variant in the settings file (never "System") |
| PDFium | the pinned build from `scripts/pdfium/fetch.py`, staged as `<prefix>/lib/citation-manager/libpdfium.so` |

- The package versions are recorded in the manifest (`environment`) and in every run's
  `environment.json`.
- When they differ from the baselines', the run prints a warning but does not fail. The pixels
  decide, so a Mesa or ImageMagick update that changes nothing visible passes.
- **macOS is not run.** There are no macOS baselines, and `run.py` refuses to run on anything
  but Linux. Metal and Core Text rasterise differently from lavapipe and FreeType. Mixing
  platforms in one baseline set would force a tolerance loose enough to hide real changes. The
  directory name `tests/visual/linux-xvfb-lavapipe/` says which platform the images are for.
  macOS appearance is checked by hand (DESIGN.md §42 / the M6 issues), not by this job.

## Tolerance and masks

Set in `scenes.json` and checked by `scripts/test_visual_regression.py`:

- **Channel tolerance 4.**
  - A pixel differs when any of R, G, B differs by more than 4 (of 255).
  - This absorbs rounding in software rasterisation and blending. A colour token change moves a
    channel by much more than 4, so it still fails.
- **Pixel budget 10.**
  - A scene passes with at most 10 differing pixels. That is 0.001 % of a 1320 × 860 screen.
  - One moved glyph, a 1 px shift of a border or a changed icon changes hundreds of pixels.
- **Size:** a different image size never passes.
- **Masks** are rectangles excluded from the count.
  - Each needs a written reason, must lie inside the screen, and all of a scene's masks together
    may cover at most 2 % of it.
  - They are for a truly dynamic region only, such as a clock. Never use one to hide a screen or
    a flaky area.
  - **No scene has a mask today.** Nothing in the scenes depends on time, the pointer or
    animation.
- **Never** loosen the tolerance, add a mask or delete a scene to make a run pass. Fix the
  cause, or update the baseline as below.

## Updating baselines (intentional UI change)

1. Make the UI change. Run the check: the changed scenes fail, and `target/visual/diff/` shows
   what moved.
2. Regenerate only what the change explains, with the reason:

   ```sh
   python3 scripts/visual/run.py --build-dir target/debug \
       --pdfium target/pdfium-linux/lib/libpdfium.so --out target/visual \
       --scene <scene or group> --repeat 2 --update --reason "M6-xx: what changed and why"
   ```

   - `--update` refuses to run without `--reason`.
   - It writes a baseline only when the repeated captures are identical.
   - It records the reason, the environment and each image's SHA-256 in
     `tests/visual/linux-xvfb-lavapipe/manifest.json`.
   - A PNG copied in by hand does not match its manifest entry. Both the check and
     `test_visual_regression.py` reject it.
3. Run the whole check once more without `--update`. It must exit 0.
4. In the pull request, under a **"Visual baselines"** heading:
   - List the regenerated scenes and the reason, the same as `--reason`.
   - Link or attach the expected / actual / diff images from the failing run in step 1. CI's
     `visual-regression` artifact of the previous commit has them.
   - The reviewer compares the old and new PNGs (GitHub shows image diffs) and confirms that only
     the intended areas changed.
5. Baselines are made on Linux in the pinned environment above. A baseline produced elsewhere,
   such as on macOS or with other fonts, is not accepted.

[CONTRIBUTING](../CONTRIBUTING.md#ui-の基準画像m6-20-110) has the same rule in short.

## Adding a scene

- Add it to `scenes.json` with a `screen` description and the steps.
- Steps:
  - `key` (GPUI syntax, for example `"shift-down"`, `"ctrl-f"`)
  - `type`
  - `paste`
  - `command` (a Command Registry ID; it must be enabled at that point, or the scene fails with
    the reason)
  - `navigate` (`library`, `trash`, `{"collection": name}`, `{"smart": name}`)
  - `hold` (a request kind, such as `query`)
- Unit tests check the steps: `visual::tests::harness_scenes_use_valid_steps_and_registered_commands`
  checks that every command exists and every key parses.
- Generate the new baseline with `--update --reason`, look at the image, and commit it.
