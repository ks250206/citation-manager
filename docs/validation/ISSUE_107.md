# #107 M6-17: Contextual Actions, Command Registry and Action Context — validation

Design: [application-shell ADR §16](../ADR/application-shell.md) and the #107 section of
[desktop-commands-keymap](../ADR/desktop-commands-keymap.md). Screenshots: [ISSUE_107/](ISSUE_107/).

## What changed

- **One definition per action.** `commands::Command` carries ID, title, description, icon and
  `Requirement`; the new requirements `OnePaper`, `Filing`, `Collection`, `Pdf` and `PdfText` make
  availability depend on the selection and focus. `DisabledReason::text` is the one sentence every
  entry point shows for a disabled action. Shortcuts still come from `ui::shortcuts::FIXED` and the
  user keymap (`KeyHints`).
- **Action Context** (`commands::context`, GPUI-free): focused content region (list, collection
  tree, PDF), selected / open papers, shown collection, open PDF and its text selection, Trash. It
  picks the toolbar group and turns a command into an `Invocation` with its target IDs captured
  (`invoke`); `verify` rechecks it when it runs and never swaps the target for the current selection.
- **One dispatch.** The native host's former `run_command` match is `dispatch`, reached only
  through `run_invocation` (verify, then dispatch) from the context toolbar, every menu row, the
  palette, the GPUI key bindings, the keymap and the PDF Vim keys. ↩ (Edit), ⌘↩ (Open) and ⌘C in the
  PDF pages now go through it as well.
- **Toolbar ⑥** draws the group from the registry: nothing selected Add ▾ / Import ▾; one paper
  Open / Cite / Edit; several Tag ▾ / Export ▾; collection Rename / New subcollection; PDF Annotate /
  Split / Find; PDF text Highlight / Add note / Copy. Disabled actions stay focusable, show their
  reason in the tooltip, and report it in the status bar when activated. The summary names the PDF
  or collection when the actions are for them.
- **Menus** build command rows from the same items (shortcut, enabled, reason in place of the
  shortcut). Rows that file papers carry the paper IDs they were built for. The tree's collection
  menu gained Rename… / New Subcollection… for that row's collection.
- **Keyboard:** ←/→ and Tab move within the toolbar; Esc returns to the list row / PDF / tree row the
  toolbar's actions were for; the palette's Esc returns to the element focused before it opened; ↩ in
  the Settings name field saves a rename or a new subcollection that the toolbar started; the PDF
  pages are a tab stop.
- **New commands:** `import.menu`, `paper.tag`, `collection.rename`, `collection.new_child`,
  `pdf.copy_selection`; `pdf.split` is deferred to M6-12 (#95) and never runs. Eight Lucide icons
  were vendored (44 in total).

### Behaviour that changed on purpose

| Before | Now | Why |
|---|---|---|
| ↩ / palette "Open paper" focused the form even with several papers selected | "Edit Paper", one paper only; with several it says "Select only one paper" | ADR §4: no single-paper editing in a multi-selection |
| ⌘↩ / "Open in Tab" with several selected opened the focused one | Disabled with the same reason | Same |
| Find in PDF / Add Page Note were enabled with no PDF open (then said so) | Disabled: "Open a PDF first"; Highlight: "Select text in the PDF first" | Availability says it before running |
| Palette Esc focused the main pane | Back to the element focused before the palette opened | ADR §7 rule 2 |
| Toolbar "Open" button only | The contextual group from the registry | #107 |
| Row-menu "Open" ran `paper.open` (edit form) | Rows "Open in Tab" and "Edit", plus "Export…" | Labels match what runs |
| Collection / tag rows of an open menu used the selection at click time | They carry the papers captured when the menu was built | #107 criterion 3 |
| Export from the palette always opened Settings | With papers selected it offers BibTeX / RIS for exactly those; with none, Settings as before | Toolbar "Export" for a multi-selection |

Tests changed for these (all in `crates/desktop/tests`): `commands_keymap` — the deferred-provider
test now expects only `pdf.split`, and the #21 availability test supplies an open PDF with selected
text; `palette` — the only deferred palette entry is `pdf.split`; `commands_keymap`, `palette`,
`pdf_export` — struct literals gained `..Default::default()` / `icon: None`. No other existing test
changed.

## Automated

| Area | Test |
|---|---|
| Toolbar group for every selection / focus state | `contextual_actions::the_toolbar_follows_the_selection_and_focus`, `::focus_decides_between_the_list_the_tree_and_the_pdf` |
| Availability of each contextual command in nothing / one / many / collection / PDF / text / Trash | `contextual_actions::availability_for_each_selection_state` |
| Every contextual action is a registered command with icon and description, reachable from the palette | `contextual_actions::every_contextual_action_comes_from_the_registry` |
| Disabled actions say why (item, invoke, menu row) | `contextual_actions::disabled_actions_say_why` |
| Split is shown but never runnable | `contextual_actions::unimplemented_actions_are_never_runnable` |
| Toolbar, menu, palette and shortcut produce the same invocation (and `verify` accepts it) | `contextual_actions::every_entry_point_runs_the_same_invocation` |
| Target captured at invocation: search reload, multi-select, running job, Trash, edit, PDF text, PDF switch, tree row | `contextual_actions::the_target_is_captured_when_the_action_is_chosen` |
| Shortcuts pass through text inputs and IME; contextual keys live in list / PDF contexts; Esc bindings | `contextual_actions::shortcuts_never_fire_inside_text_inputs_or_ime` |
| Every contextual action is connected to the native dispatch or deferred | `native::actions_ui::tests::every_contextual_action_is_connected_or_deferred` (native lane) |

## In the running app (Linux, Xvfb)

Setup: Xvfb 1320 × 860, Mesa software rendering; debug build of this branch (`citation-manager`,
`papersd`, `papers` in a `bin/` directory with the pinned PDFium in `lib/citation-manager/`). Library
seeded with 8 BibTeX records (`papers import`), a two-page text PDF attached to "Attention Is All You
Need" (`papers add file --attach-to`), collection "Reading list" and tag #ml created in the Settings
tab. Driven with xdotool; clipboard contents read with `xclip`. Every result below was checked on its
screenshot (or, for the clipboard, on the `xclip` output). Settings screenshots are cropped above
the Keyboard card, which shows the private settings path.

Builds: 10–14, 04 and 24–28 were taken on the implementation commit before the #113 review merge and
the two follow-up fixes (F6 pass-through, Settings-tab group); the paths they show did not change.
61–62 also predate the Settings-tab fix, so their toolbar still shows the open paper's actions there
(now Add / Import, as in 64–66). Everything else is from the final head.

### Toolbar in each selection state

| State | Toolbar | Result | Screenshot |
|---|---|---|---|
| Nothing selected | Add ▾ / Import ▾; the menus list New paper / DOI / PDFs / BibTeX / RIS and BibTeX / RIS | pass | [00](ISSUE_107/00-nothing-selected.png) [05](ISSUE_107/05-add-menu.png) [06](ISSUE_107/06-import-menu.png) |
| One paper | Open / Cite / Edit | pass | [01](ISSUE_107/01-one-paper.png) |
| Three papers (⇧↓ ⇧↓) | Tag ▾ / Export ▾ | pass | [02](ISSUE_107/02-many-papers.png) |
| Tag ▾ → "Add #ml" → "Tagged #ml: 3 papers" (no Undo, as #88 rules for tags) | | pass | [50](ISSUE_107/50-bulk-tag-menu.png) [51](ISSUE_107/51-bulk-tag-done.png) |
| Collection (tree row clicked) | Rename / New subcollection | pass | [60](ISSUE_107/60-collection-toolbar.png) |
| New subcollection → form with parent "Reading list", type, ↩ → "Transformers (in Reading list)" | | pass | [61](ISSUE_107/61-new-subcollection-form.png) [62](ISSUE_107/62-new-subcollection-created.png) |
| Tree menu of "Transformers" → Rename… (keyboard) → ↩ → "Attention models" | | pass | [64](ISSUE_107/64-tree-menu.png) [65](ISSUE_107/65-rename-form.png) [66](ISSUE_107/66-renamed.png) |
| PDF (page clicked) | Annotate / Split (disabled) / Find; summary "PDF · page 1" | pass | [21](ISSUE_107/21-pdf-focus.png) |
| Text selected in the PDF | Highlight / Add note / Copy; Highlight from the toolbar creates the highlight | pass | [23](ISSUE_107/23-pdf-text-selection.png) [29](ISSUE_107/29-highlight-toolbar.png) |

### Disabled actions give a reason

| Check | Result | Screenshot |
|---|---|---|
| Hover Split: "Split View — Split View arrives with M6-12 (#95)" | pass | [22](ISSUE_107/22-split-disabled-tooltip.png) |
| Row menu with three selected: Open in Tab / Edit disabled, "Select only one paper" in place of the shortcut | pass | [03](ISSUE_107/03-row-menu-many.png) |
| Palette "split": disabled row with the reason; ↩ runs nothing, status bar gives the reason | pass | [24](ISSUE_107/24-palette-split-disabled.png) [25](ISSUE_107/25-palette-split-enter-refused.png) |
| Keyboard: F6 to the toolbar, → → to Split (focusable while disabled), ↩: the status line changes from the previous message to the reason | pass | [27b](ISSUE_107/27b-pdf-split-focused.png) [27c](ISSUE_107/27c-pdf-split-enter-reason.png) |

### Keyboard only, Esc returns focus

| Check | Result | Screenshot |
|---|---|---|
| From the list: F6 ×5 reaches the toolbar (frame); → Open, → Cite (focus ring) | pass | [40](ISSUE_107/40-kbd-f6-toolbar.png) [41](ISSUE_107/41-kbd-right1.png) [42](ISSUE_107/42-kbd-right2.png) |
| ↩ on Cite copies the citation (clipboard checked) | pass | [43](ISSUE_107/43-kbd-enter-cite.png) |
| Esc returns to the list: ↓ then moves the selection to the next paper | pass | [44](ISSUE_107/44-kbd-esc-back-to-list.png) [45](ISSUE_107/45-kbd-down-moves-list.png) |
| From the PDF: F6 ×4 to the toolbar keeps the PDF actions; Esc returns to the pages (J turns the page) | pass | [27d](ISSUE_107/27d-pdf-esc-back-J.png) |
| Palette opened from the PDF pages: Esc returns to the pages (J turns to page 2) | pass | [26](ISSUE_107/26-palette-esc-back-to-pdf-J.png) |
| Row menu fully by keyboard (⇧F10, ↓, ↩) opens the Export submenu for the three captured papers | pass | [04](ISSUE_107/04-export-menu-from-row-menu.png) |

### Same action from every entry point

Cite with "Attention Is All You Need" selected; the clipboard was reset before each and read after:
each gave `Vaswani, A.; Shazeer, N. (2017). Attention Is All You Need. Advances in Neural
Information Processing Systems.`

| Entry point | Result | Screenshot |
|---|---|---|
| Shortcut ⌃⇧C | pass | [10](ISSUE_107/10-cite-shortcut.png) |
| Toolbar Cite | pass | [11](ISSUE_107/11-cite-toolbar.png) |
| Row menu → Copy citation | pass | [12b](ISSUE_107/12b-cite-menu-highlight.png) [12c](ISSUE_107/12c-cite-menu-done.png) |
| Palette "copy citation" ↩ | pass | [13a](ISSUE_107/13a-cite-palette.png) [13b](ISSUE_107/13b-cite-palette-done.png) |
| Vim `y` (keymap) | pass | [14](ISSUE_107/14-cite-vim-y.png) |

Copy with text selected in the PDF: ⌃C in the pages, toolbar Copy and palette "Copy Selected Text"
each put the same two selected lines on the clipboard.

| Entry point | Result | Screenshot |
|---|---|---|
| Shortcut ⌃C | pass | [28a](ISSUE_107/28a-copy-shortcut.png) |
| Toolbar Copy | pass | [28b](ISSUE_107/28b-copy-toolbar.png) |
| Palette | pass | [28c](ISSUE_107/28c-copy-palette.png) [28d](ISSUE_107/28d-copy-palette-done.png) |

## Not verified here

- macOS: not run (no macOS runner). Key spellings come from the same table; bindings parse on Linux.
- Target capture under a real race (a search reload or job finishing while a menu is open) was not
  reproduced in the GUI; it is covered by the pure tests above and by the menu rows carrying their IDs.
- Narrow windows: the toolbar buttons become icon-only below the Inspector-drawer width (code path
  from #106), not captured for the new actions.
- Screen reader output: buttons carry their reason as the accessible description; no assistive
  technology was run.
- IME composition in the GUI was not exercised; the keymap policy (editing / composing pass through)
  is tested.
