# #88 M6-5: shared UI components and Component Gallery — validation

## What changed

- **Components** in `crates/desktop/src/ui/components/` (GPUI, `native-gpui` only): `button`
  (primary / secondary / danger / ghost, icon-only, toggle, selected), `icon` (`icon`,
  `chrome_icon`), `tooltip`, `menu`, `context_menu`, `popover`, `dialog`, `toast`, `tabs`
  (tab list, segmented), `splitter`, `text_input`, `combobox`, `toolbar`, `breadcrumb`,
  `tree_item` (and list items), `section_header`, `empty_state`, `loading_state`.
  - Every component takes its colours from `tok()` and its sizes from `dims()`.
  - Interactive parts are GPUI tab stops with a keyboard focus ring (`focus_visible`): an
    inner 2 px accent ring, or `on_accent` on primary buttons. Enter / Space press them.
  - Every interactive part has an AccessKit role and label, plus its state where GPUI exposes
    one (selected, expanded, toggled, level, key shortcut, description).
  - The `native/text_input.rs` editor is wrapped, not rewritten. The only change inside it is
    an AccessKit role and a label (its placeholder) on its root element; the IME code is
    untouched.
- **New metrics (#105 §8 / §14):** `toolbar_height` 36 / 32, `tab_height` 32 / 28 and
  `chrome_icon` 16 / 16, plus `toolbar_control_height()`. The #87 values are unchanged (row
  height stays 32 / 24).
- **Shortcut text comes from the keymap:**
  - `ui::shortcuts::FIXED` is now the one table the host registers its GPUI key bindings
    from. The test `bindings_table_registers_exactly_the_keys_the_host_bound_before` fixes the
    same keys, contexts and order as before, so no key changed.
  - The PDF Vim keys are dispatched from `VIEWER_VIM`.
  - Tooltips, menus, the palette, button labels ("Save Ctrl+S"), the status-bar hints and the
    palette footer all read their shortcut text from these tables and from the user's
    `keymap.json`, through `KeyHints`.
  - The hand-written `fixed_shortcut` table and the `shortcut("S")` calls were removed.
- **Toasts** (`ui::toast` queue + `toast` component), bottom right above the status bar:
  - Shown for save, copy (citation, link, PDF text), Trash / Restore, annotation delete,
    import commit, the end of PDF registration, and bibliography and PDF export.
  - Undo is offered only where a request that already exists reverses the operation:
    - Trash ↔ restore, through the same `lifecycle` request (one paper or several).
    - Annotation delete, through the existing annotation undo history. The toast is withdrawn
      as soon as a newer annotation edit, or an undo, makes it stale.
  - No daemon, IPC or storage API was added.
- **Screens migrated:**
  - Top bar: `toolbar`, `segmented` tabs, Add and Settings as buttons that show they are open,
    and the reload icon button. All of them have tooltips.
  - Sidebar: `section_header`, list items, and the collections as a `tree` of `tree_item`s.
  - Library list:
    - A breadcrumb (Library › collection path / Trash); its ancestors are links.
    - The PDF filter is a `combobox`.
    - Invalid year filters get an error ring (`text_field`).
    - Empty and loading states use `empty_state` / `loading_state`.
    - The footer is a bottom `toolbar`.
  - Details pane: a `tab_list` in a `toolbar`, a Reading toggle button, Save with a tooltip,
    and Move to Trash as a danger button.
  - Settings: a breadcrumb and a `segmented` switcher.
  - Command Palette: `dialog_scrim` / `dialog_panel`, key chips via `kbd`.
  - Every popup menu (row, Add, Settings, Columns, PDF filter): `context_menu` / `menu`.
  - PDF viewer and Notes tab:
    - Page, zoom, rotate, copy, undo / redo and find controls are buttons with tooltips.
    - The annotation colour opacity is the token `theme::ANNOTATION_FILL_ALPHA`.
  - Every remaining `button` / `icon_button` / `primary_button` / `hint` call in the other
    screens now builds the shared component.
- **Focus:**
  - A menu returns keyboard focus to wherever it was when it opened (#105 §7, rule 2).
  - If a focused control disappears, focus goes to the nearest focusable ancestor, otherwise
    to the list or the workbench, so the app's shortcuts keep working.
- **Component Gallery:** run it with
  `cargo run -p cm-desktop --features native-gpui --bin component-gallery`.
  - There are six screens (buttons, navigation, menus, inputs, feedback, layout). Each shows
    normal / hover / pressed / selected / disabled / focus / error as they apply.
  - It has Light / Dark and Compact / Comfortable switches, and these flags:
    `--group --scheme --density --size --ready-file`.
- **Check:** `scripts/check_architecture.py` (`check_color_tokens`) rejects these colour
  literals in `native/`, `ui/components/` and `gallery.rs`:
  - numeric `rgb` / `rgba` / `hsla` arguments,
  - any hex literal inside such a call,
  - 6- or 8-digit hex constants,
  - `Hsla { … }` / `Rgba { … }`,
  - named GPUI colours.

  Colours a person picks for an annotation are content: they are mapped in
  `crate::annotations`, outside the checked paths.
- **CI:** the new `linux-native` step "Component Gallery screenshots (Xvfb)" does four things:
  - installs `xvfb imagemagick mesa-vulkan-drivers fonts-ibm-plex`,
  - records the package versions and the font match,
  - builds the gallery and runs `scripts/gallery_screenshots.py`: 24 PNGs at 1280×900, one
    private Xvfb per screen,
  - uploads them as the `component-gallery` artifact. The upload uses
    `actions/upload-artifact` at the SHA the other steps pin, runs `if: always()` and has
    `if-no-files-found: error`.

  `target/component-gallery` is removed after the cache restore, like the other non-cargo
  outputs.

No migration was added or changed. Preview-before-save is unchanged: Save and the import and
PDF reviews keep their preview / commit paths, and toasts only report their results.

### Behaviour that changed on purpose

- **Top bar:** it is now 36 px (`toolbar_height`), was about 45. The Add and Settings menus
  open just under it.
- **PDF filter:** the button that cycled any → attached → none is now a combobox with a list,
  operable with ↑ ↓ ↩ Esc.
- **Buttons:**
  - Enabled buttons are tab stops and take focus when clicked, the usual desktop behaviour.
    The focus-lost fallback covers buttons that then disappear.
  - The Delete / Move to Trash buttons hover in `danger_soft` instead of `button_hover`.
- **Menus:** they return focus to the control that had it (for example the Settings button)
  instead of always going to the table.
- **Shortcut hints:** the status-bar hint spells Shift+↓ instead of ⇧. All shortcut text now
  comes from the bindings table.
- **Tests:** no existing test needed changes. `CommandRegistry` now derives `Clone`, which
  `KeyHints` needs.

## Automated

| Area | Test |
|---|---|
| The bindings table registers exactly the keys, contexts and order bound before #88; the only additions are component navigation | `cm-desktop` `components::bindings_table_registers_exactly_the_keys_the_host_bound_before` |
| Every command a key names is registered; the PDF Vim key table resolves | `components::every_command_a_key_names_is_registered` |
| Shortcut text for every command that had hand-written text before is derived from the table | `components::shortcut_text_comes_from_the_table_not_from_views` |
| Platform display (Ctrl+ / ⌘, arrows, sequences) | `components::display_follows_the_platform` |
| Palette column follows the user keymap and key mode; menus and tooltips prefer the binding that works in every mode; title and description come from the registry | `components::hints_read_the_users_keymap_and_mode` |
| Toast expiry, longer Undo, dedupe, at most 3, Undo handed back once, stale undo withdrawn | `components::toasts_expire_stack_and_undo_once` |
| New metrics, `toolbar_control_height`, and the #87 values unchanged | `components::shell_metrics_are_added_without_changing_the_87_values` |
| Annotation opacity token | `components::annotation_opacity_is_a_token` |
| Every GPUI binding still parses (now built from the table) | `native::tests::every_key_binding_parses_on_this_platform` |
| Colour-literal rule: tokens pass, and each literal form fails in each checked path | `scripts/test_color_tokens.py` `ColorTokenRuleTests` |
| Comments, strings, raw strings, lifetimes, the theme module and annotation colours are ignored; file:line is reported; the repository passes | `scripts/test_color_tokens.py` `ColorTokenRuleTests` |
| Screenshot plan covers 6 groups × Light / Dark × Compact / Comfortable; group names and the fixed size match the gallery | `scripts/test_color_tokens.py` `GalleryScreenshotPlanTests` |

## Reproducible gallery rendering (Linux, Xvfb)

Environment:
- Ubuntu 24.04 container, Xvfb 2:21.1.12, Mesa lavapipe 25.2.8 (software Vulkan, no GPU),
  `fonts-ibm-plex` 6.1.1. GPUI resolves `.SystemUIFont` to IBM Plex Sans on Linux.
- Debug build at this branch's head.

Reproducibility:
- `scripts/gallery_screenshots.py` was run twice on the same build. All 24 PNGs were
  **byte-identical** between the two runs (`cmp`).
- This shows the rendering is reproducible in this environment. That CI's own two runs agree
  is not yet shown; M6-20 will see it in the artifacts.

The 24 screenshots are in [ISSUE_88/gallery/](ISSUE_88/gallery/), named
`<group>-<light|dark>-<comfortable|compact>.png`, for example:
- [buttons-light-comfortable](ISSUE_88/gallery/buttons-light-comfortable.png)
- [buttons-dark-comfortable](ISSUE_88/gallery/buttons-dark-comfortable.png)
- [navigation-dark-compact](ISSUE_88/gallery/navigation-dark-compact.png)
- [menus-light-comfortable](ISSUE_88/gallery/menus-light-comfortable.png): the tooltips show
  the keymap's Ctrl+S / Ctrl+K / Delete / J.
- [inputs-light-comfortable](ISSUE_88/gallery/inputs-light-comfortable.png)
- [feedback-dark-comfortable](ISSUE_88/gallery/feedback-dark-comfortable.png)
- [layout-light-compact](ISSUE_88/gallery/layout-light-compact.png)

Each file was opened and checked.

### Live interaction in the gallery (xdotool)

| Check | Result | Screenshot |
|---|---|---|
| Tab moves keyboard focus to a live button; the focus ring shows | pass | [g01](ISSUE_88/live/g01-keyboard-focus-ring.png) |
| Enter, then Space, on the focused button pressed it twice ("clicked 2 times") | pass | [g02](ISSUE_88/live/g02-enter-space-press.png) |
| Hovering an icon-only button shows its tooltip: "Reload Library · Ctrl+R · Re-run the current library query" | pass | [g03](ISSUE_88/live/g03-tooltip-icon-button.png) |
| Tab list: → → moves focus Library → Import review → PDFs | pass | [g04](ISSUE_88/live/g04-tablist-arrow-focus.png) |
| Tab list: ↩ selects the focused tab | pass | [g05](ISSUE_88/live/g05-tablist-enter-selects.png) |
| Combobox: click opens the list on the current choice; ↓ ↩ chose "attached" | pass | [g07](ISSUE_88/live/g07-combobox-chose.png) |
| Dialog opens over a scrim | pass | [g08](ISSUE_88/live/g08-dialog-open.png) |
| Esc closes the dialog | pass | [g09](ISSUE_88/live/g09-dialog-esc-closed.png) |
| Toast Undo runs and removes the toast | pass | [g10](ISSUE_88/live/g10-toast-undo-removed.png) |
| Splitter, keyboard: Tab-focused, → → resizes the pane by 2 × 16 px (260 → 292) | pass | [g11](ISSUE_88/live/g11-splitter-keyboard.png) |
| Splitter, pointer: a drag resized the pane to 422 px | pass | [g12](ISSUE_88/live/g12-splitter-drag.png) |

## In the running app (Linux, Xvfb)

Setup:
- Built with `cargo build -p cm-daemon --bins --features desktop-bootstrap` and `-p cm-cli`.
- Run with `citation-manager --library <private dir> --settings <private file>` on a private
  1320×860 Xvfb.
- The library was seeded with `papers import` from 24 generated BibTeX records, with no PDFs.
- Driven with xdotool. Every result below was checked on its screenshot.

| Check | Result | Screenshot |
|---|---|---|
| Light Comfortable: 36 px top bar (`toolbar`, segmented tabs, Add / Settings / reload), sidebar headers, breadcrumb "Library › All papers", "PDF: any" combobox, details tabs, footer toolbar | pass | [01](ISSUE_88/app/01-library-light-comfortable.png) |
| Status-bar hints from the table ("Ctrl+K commands … Ctrl+S save") | pass | [01](ISSUE_88/app/01-library-light-comfortable.png) |
| Tooltip on reload: "Reload Library", Ctrl+R and the command description, all from the registry and keymap | pass | [02](ISSUE_88/app/02-tooltip-reload.png) |
| PDF combobox opens a list with the current choice checked and highlighted | pass | [04](ISSUE_88/app/04-combobox-open.png) |
| ↓ ↩ chose "attached"; with no PDFs the table shows the `empty_state` | pass | [05](ISSUE_88/app/05-pdf-attached-empty-state.png) |
| Delete on a row: "Moved to Trash" toast with Undo | pass | [06](ISSUE_88/app/06-toast-trash-undo.png) |
| Clicking Undo restored the paper (24 papers again; the details pane shows "Move to Trash"); the toast says "Restored 1 paper" and offers the opposite | pass | [07](ISSUE_88/app/07-toast-undo-restored.png) |
| Ctrl+Shift+C: "Copied citation" toast. An edited title then saved with Ctrl+S: "Saved locally" toast. Toasts stack, at most 3 | pass | [09](ISSUE_88/app/09-toast-saved.png) |
| "20x4" in From year, then ↩: error ring on both year fields, error in the status bar, no layout shift | pass | [10](ISSUE_88/app/10-year-filter-error.png) |
| Settings menu (`context_menu`): shortcuts Ctrl+, and Ctrl+K from the table; Vim keys checked; no tooltip over the open menu | pass | [11](ISSUE_88/app/11-settings-menu.png) |
| Esc closes the menu and returns focus to the Settings button (keyboard focus ring) | pass | [12](ISSUE_88/app/12-menu-esc-focus-returns.png) |
| Command Palette drawn with the dialog components; its footer keys come from the table | pass | [13](ISSUE_88/app/13-palette-dialog.png) |
| Switch Theme (System → Light → Dark): whole window Dark | pass | [14](ISSUE_88/app/14-library-dark-comfortable.png) |
| Tooltip in Dark | pass | [15](ISSUE_88/app/15-dark-tooltip.png) |
| Toggle Density → Compact: toolbar 32, tabs 28 and denser rows | pass | [16](ISSUE_88/app/16-library-dark-compact.png) |
| Settings (Ctrl+,): breadcrumb "Library › Settings" and the segmented switcher (screenshot cropped above the Keyboard card, which prints the private library path) | pass | [17](ISSUE_88/app/17-settings-breadcrumb-dark-compact.png) |
| Collections in the sidebar `tree` (child indented) | pass | [20](ISSUE_88/app/20-library-tree-dark-compact.png) |
| Clicking the child: breadcrumb "Library › Reading list › Transformers" | pass | [21](ISSUE_88/app/21-breadcrumb-subcollection.png) |
| Clicking the "Reading list" crumb navigated to the parent collection | pass | [22](ISSUE_88/app/22-breadcrumb-parent-clicked.png) |
| Trash toast in Dark Compact | pass | [23](ISSUE_88/app/23-dark-compact-trash-toast.png) |

Note on [23](ISSUE_88/app/23-dark-compact-trash-toast.png): the collection was empty, so
Delete acted on the paper still open in the details pane. That is the pre-#88 selection
behaviour; only the toast is new here.

## Not covered

- **Annotation-delete toast and its Undo** were not run in the app: there was no PDF in this
  run. The PDF toolbar tooltips and the "PDFs finished" / "Save Current PDF" toasts were not
  exercised either. The code paths compile and the queue logic is unit-tested.
- **Not seen live:**
  - Import commit toasts.
  - Bibliography export toasts.
  - Dark-mode focus rings in the app, as opposed to the gallery.
- **Screen readers:** the AccessKit roles and labels were not read back with a screen reader
  (no AT-SPI / VoiceOver here). They are set through GPUI's API only.
- **macOS:** not run (⌘ glyphs, Metal rendering, VoiceOver).
- **Splitter:** the shell does not use it yet. Resizing panes is M6-10's (#93); the component
  is in the gallery.
- **Keys:** no key was changed. ⌘2 → ⇧⌘I and the ⌘1–⌘4 / F6 / ⌘[ ⌘] keys are M6-16 / M6-17's.
  Tab in the workbench still moves only between form fields, so outside the gallery buttons
  and tabs are reached with the pointer or are focused by menus returning focus. Tab moves
  through them in the gallery.
- **CI:** the gallery step was not run on a GitHub runner from here. Byte-for-byte equality is
  shown locally only.
- **Full-screen baselines** and image diffs are M6-20's.
