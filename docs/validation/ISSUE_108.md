# #108 M6-18: the Inspector — read-first header, collapsible sections, inline editing — validation

Design: [application-shell ADR §21](../ADR/application-shell.md#21-m6-18108inspector-の再設計) (with §2,
§4, §8, §14.4, §16, §17 and §20) and the #108 section of
[desktop-commands-keymap](../ADR/desktop-commands-keymap.md). Wireframe:
[inspector.svg](../design/shell/inspector.svg). Screenshots: [ISSUE_108/](ISSUE_108/).

## What changed

- **A read-first Inspector.** The right pane has two tabs, Details and PDF (the PDF viewer stays
  there until M6-11). Details shows, for one paper: the draft or conflict banner, the title
  (never cut off: it wraps), authors (three, then "et al."), year · journal, and the actions
  Open PDF (new `paper.open_pdf`), Copy citation, Edit and More (the list's row menu). Below
  are the collapsible sections Metadata, Abstract, Attachments, Collections, Tags, Notes &
  annotations (the former Notes tab) and Related papers, drawn with a new shared component,
  `disclosure` (M6-5 Gallery, Navigation group).
- **Honest empty states.** Nothing selected: "No paper selected" with how to select (the New
  paper form appears only after ⌘N or a DOI lookup's manual form). Missing values show "—",
  "No abstract — select to add one", "No PDF attached.", "Not in any collection.", "No tags.".
  Related papers says "Not available yet" and that nothing is fetched or guessed (no backend).
  Counts read "…" while their data loads.
- **Attachments open individually.** Each PDF has its own Open (to the PDF tab); long file
  names wrap, in Details and in the PDF tab's list. Storage has no "supporting information"
  kind, so none is inferred: the file name is shown.
- **Notes & annotations.** Selecting an annotation opens its PDF at its page (unchanged
  `ann_open`); the section also takes note search hits, the Note tab's "Show in paper" and
  `pdf.show_annotations`.
- **Sections remembered and reachable.** Collapsed sections are saved in `ui-session.json`
  (`inspector: {"collapsed": [...]}`, omitted while default; unknown names ignored). The
  "Sections ▾" menu and the palette commands `inspector.show_*` (7), `inspector.expand_all`,
  `inspector.collapse_all` expand a section and scroll to it. Default: Abstract and Notes
  collapsed (as in the wireframe).
- **Inline editing.** A value (click, or ↩ / Space when focused) turns into its form field; ↩
  keeps the value, Esc puts the earlier value back, Tab / ⇧Tab keep it and edit the next /
  previous value (header → Metadata → Abstract), leaving the field keeps it. Edit (toolbar, ↩ in
  the list) starts on the title. The fields are the existing details form, so every keystroke is
  the paper's #89 draft; saving is the banner's Review & save… (the existing `draft.save`
  preview) or ⌘S, as before. An inline edit is bound to the paper whose value was chosen
  (`inspector::begin_edit`, `TargetChanged` otherwise); showing another paper ends it and moves
  focus out of the hidden field.
- **Several papers.** "N papers selected", a summary computed from the loaded rows only (years,
  type, journal, with PDF, unsaved drafts; collections and tags are not compared, and the pane
  says so), the first 50 titles, and bulk actions Copy N citations, Export…, Tag and More (row
  menu: collections, Favorites, Trash). No single-paper editor.
- **Width 320.** `Settings::default().details_width` is 320 (application-shell §14.4); saved
  widths are kept; Reset Pane Widths goes to 320; the drawer starts below 1020.
- **Context toolbar.** Labels give way to icons at `720 + 120 × (actions − 3)` px of main pane
  (a paper with a draft has five actions; at the default window they clipped).
- No daemon, IPC, storage or migration change (`cm_protocol::settings` only changes the default
  width; the section state lives in the desktop-owned `ui-session.json`).

### Behaviour that changed on purpose

| Before | Now | Why |
|---|---|---|
| Inspector tabs Info / Notes / PDF; Info was the whole input form | Details (read-first sections) / PDF; Notes is a section of Details | #108 criteria 1–2 |
| Nothing selected showed an empty "New paper" form | An empty state; the New paper form only after ⌘N / a DOI lookup's manual form | #108 criterion 4 |
| ↩ in the list / Edit focused the first form field | Starts an inline edit of the title | Inline editing (criterion 3) |
| Collections & tags were a checkbox list of every collection and tag | The paper's collections (with paths) and tags, changed through Collections… / Tag menus (each change saved at once, as before) | Read-first; same requests |
| Default Inspector width 380 | 320 (saved widths kept) | application-shell §14.4 |
| Toolbar labels dropped only below a 720 px main pane | Also earlier when a draft adds actions | Five labelled actions clipped at the default window |
| `details_tab: "Notes"` in `ui-settings.json` opened the Notes tab | Read as Details + the Notes section | Notes tab removed |
| Search hits on notes opened the Notes tab | Open the Notes section | Same |
| Copy-annotations button showed the full source file name | Shortened on the button (full name in its tooltip) | Fits 320 px |

Tests changed for these: `shell_session` — the `UiSession` literal gained `inspector`. No other
existing test changed.

## Automated

| Area | Test (`crates/desktop/tests/inspector.rs` unless named) |
|---|---|
| Empty / one / several / loading / New paper modes (New paper only when asked; never another paper's form) | `nothing_one_or_several_selected_each_have_their_own_view` |
| Section order, default collapsed (Abstract, Notes), stable keys, one command per section | `sections_are_in_the_wireframe_order_and_abstract_and_notes_start_collapsed` |
| Toggle / open (jump) / expand-collapse all | `toggling_opening_and_expanding_all_change_only_what_they_name` |
| `ui-session.json`: omitted while default, round trip, restore, pre-#108 file, unknown section names, no values or titles | `section_state_is_saved_in_the_session_by_name_and_old_or_newer_files_still_load` |
| Every form field shown once (header, Metadata, Abstract), lined up with `details::values` | `every_form_field_is_shown_once_in_the_header_metadata_or_abstract` |
| Tab / ⇧Tab order and wrap | `tab_and_shift_tab_walk_the_values_in_display_order_and_wrap` |
| Inline edit bound to its paper (`TargetChanged`), several selected, busy, Paper tab | `an_inline_edit_only_starts_on_the_paper_it_was_chosen_on` |
| Multiple-selection summary from loaded rows only (years, same / mixed / missing, PDFs, drafts, missing rows) | `a_multiple_selection_summarises_only_what_the_loaded_rows_say` |
| Header lines for missing values | `the_header_lines_say_what_is_missing_instead_of_leaving_gaps` |
| Collection paths, cycle-safe | `collection_paths_name_the_parents_and_stop_at_cycles` |
| Commands registered; Open PDF captures its paper and is refused (`TargetChanged`) for another; Open PDF / Edit single-paper; bulk actions capture all; no new key | `inspector_commands_are_registered_and_open_pdf_keeps_its_paper` |
| Default width 320 = `INSPECTOR_DEFAULT`, saved 380 still valid, drawer below 1020 | `the_inspector_defaults_to_320_and_becomes_a_drawer_below_1020` |
| Toolbar labels vs. action count | `the_context_toolbar_drops_its_labels_earlier_when_a_draft_adds_actions` |
| Every Inspector command reaches `dispatch` (native lane) | `native::inspector_ui::tests::every_inspector_command_is_connected` |
| Every contextual action connected or deferred; bindings table unchanged | `native::actions_ui::tests::every_contextual_action_is_connected_or_deferred`, `components::bindings_table_registers_exactly_the_keys_the_host_bound_before` (unchanged, passing) |

## In the running app (Linux, Xvfb)

Setup: Ubuntu container, Xvfb 1320 × 860 × 24, Mesa lavapipe (`VK_ICD_FILENAMES` pointing at
`lvp_icd.json`), no window manager; debug build of this branch (`citation-manager`, `papersd`,
`papers` in a `bin/` directory with the pinned PDFium in `lib/citation-manager/`, SHA-256 checked
against `scripts/pdfium/runtime-lock.json`). A new library with 8 fictional BibTeX records
(`papers import`); paper A ("Solid electrolyte interphase growth … morphology", 2024, a long title)
got two PDFs with `papers add file --attach-to`: `sei-main.pdf` (3 pages) and
`sei-supporting-information-with-a-very-long-file-name.pdf` (2 pages); paper B ("Grain boundary
transport …") one PDF. Collections Thesis › Chapter 2 and Reading list and tags #battery / #sei were
created in Settings. No `ui-settings.json` existed at the first start (the default width 320 was
written). Driven with xdotool; every result was checked on its screenshot, library values with
`papers show` and the clipboard with `xclip` where stated. No screenshot shows a file path.

Builds: 01–19 were taken with a build that differed from the committed code in the Notes section's
row layout (long PDF names in annotation rows, the copy-annotations button) and in the New paper
mode with a row still selected; 20–39 with a build that lacked only the latter fix; 40–47 and the
Gallery with the committed code (formatting and two unused function parameters removed
afterwards aside). The steps each shot proves do not touch those differences.

### Header, sections, empty states

| Step | Result | Screenshot |
|---|---|---|
| Start, nothing selected | "No paper selected" with ↑↓ / ↩ / Ctrl+Alt+B; Inspector 320 wide | [01](ISSUE_108/01-nothing-selected.png) |
| Select A | Title in full (4 lines), authors with "et al.", "2024 · Electrochimica Acta", Open PDF / Copy citation / Edit / More; Metadata with "—" for empty values; Abstract collapsed | [02](ISSUE_108/02-one-paper.png) |
| Scroll | Attachments (2, long name wrapped, each with Open), Collections (paths), Tags (badges), Notes collapsed with its count, Related papers "Not available yet … nothing is fetched or guessed" | [03](ISSUE_108/03-sections-scrolled.png) |
| Collections… / Tag menus | Every collection (with path) / tag, the paper's checked | [04](ISSUE_108/04-collections-menu.png) [05](ISSUE_108/05-tag-menu.png) |
| Paper C (no PDF), hover Open PDF | Disabled, tooltip "No PDF is attached to this paper" | [43](ISSUE_108/43-no-pdf-open-disabled.png) |

### Inline editing, drafts and the preview

| Step | Result | Screenshot |
|---|---|---|
| Click the year, Ctrl+A, type 2025 | The year becomes a field ("↩ done · Esc cancel · Tab next"); the Unsaved draft banner appears with the first keystroke | [06](ISSUE_108/06-inline-edit-year.png) |
| ↩ | Field closes, focus ring on the year (2025); list row shows "Draft"; the toolbar has five actions and switched to icons (nothing clipped) | [07](ISSUE_108/07-kept-as-draft.png) |
| Edit the title, type " (draft typo)", Esc | The title is back as it was | [08](ISSUE_108/08-editing-title.png) [09](ISSUE_108/09-esc-restores-title.png) |
| ↩ on the focused title, Tab, Tab Tab | Authors, then Journal become the field in turn | [10](ISSUE_108/10-tab-to-authors.png) [11](ISSUE_108/11-tab-to-journal.png) |
| Select B, then A again | B shows its own values (no draft); A's draft (2025) and banner are back | [12](ISSUE_108/12-switch-to-b.png) [13](ISSUE_108/13-back-to-a-draft-restored.png) |
| Review & save… | The existing preview: only Year 2024 → 2025 (the cancelled title and the Tab-walked values are unchanged) | [14](ISSUE_108/14-review-and-save-preview.png) |
| Save | "Saved locally", banner gone, list shows 2025; `papers show` A: `year: 2025` | [15](ISSUE_108/15-saved.png) |
| Edit A's year to 1999 (field open), click B, type "77" | B shows 2019 and has no draft; `papers show` B: `year: 2019`; the typed keys went nowhere | [32](ISSUE_108/32-editing-a-year.png) [33](ISSUE_108/33-moved-to-b-mid-edit.png) |
| Back to A | Draft 1999 kept for A | [34](ISSUE_108/34-a-draft-kept.png) |
| Discard (banner) | "Draft discarded" toast with Undo; A shows 2025 | [35](ISSUE_108/35-discarded-with-undo.png) |

### Attachments and annotations

| Step | Result | Screenshot |
|---|---|---|
| Open PDF (header) | PDF tab, `sei-main.pdf` page 1 | [16](ISSUE_108/16-open-pdf-main.png) |
| Details › Attachments › Open on the second PDF | PDF tab with the supporting-information PDF (its name wraps in the list) | [17](ISSUE_108/17-open-supporting-information.png) |
| Highlight text on its page 2, and on `sei-main.pdf` page 3 | Highlights saved (two annotations on two PDFs) | [18](ISSUE_108/18-highlight-on-si-page-2.png) |
| Sections ▾ | All seven sections (collapsed ones marked), Expand all, Collapse all | [19](ISSUE_108/19-sections-menu.png) |
| Quit and start again | The Notes section opened by the earlier jump is still open (`ui-session.json`: `"inspector":{"collapsed":["abstract"]}`); both annotations listed with their PDFs | [20](ISSUE_108/20-restart-keeps-notes-open.png) |
| Select the page-2 annotation (main PDF was shown last) | PDF tab switches to the supporting-information PDF, page 2, highlight selected | [21](ISSUE_108/21-annotation-opens-si-page-2.png) |
| Palette "Inspector: Notes", select the page-3 annotation | Details scrolled to Notes; then `sei-main.pdf` page 3 with the highlight | [22](ISSUE_108/22-palette-jump-to-notes.png) [23](ISSUE_108/23-annotation-opens-main-page-3.png) |

### Several papers

| Step | Result | Screenshot |
|---|---|---|
| Ctrl-click two more rows | "3 papers selected", Years 2020–2025, Type article, "2 different journals", With PDF 1 of 3, the three titles, no editor | [24](ISSUE_108/24-three-selected.png) |
| Copy 3 citations | Toast "Copied 3 citations"; `xclip` shows the three citations (stored values) | [25](ISSUE_108/25-copied-three-citations.png) |
| More / Tag | Row menu (Open in Tab and Edit disabled "Select only one paper", Copy 3 citations, Export 3 papers…, Add to collection ▸, Tags ▸, Move 3 papers to Trash); Tag: Add #battery / Add #sei | [26](ISSUE_108/26-several-more-menu.png) [27](ISSUE_108/27-several-tag-menu.png) |

### Keyboard, sections, other views

| Step | Result | Screenshot |
|---|---|---|
| F6 to the Inspector, Tab to the title, ↓ ↓ | Focus ring on the title, then the year | [28](ISSUE_108/28-keyboard-focus-title.png) [29](ISSUE_108/29-keyboard-down-to-year.png) |
| ↩ | The year becomes the field | [30](ISSUE_108/30-keyboard-enter-edits-year.png) |
| ↩ on a list row | Edit: the title becomes the field | [31](ISSUE_108/31-enter-in-list-edits-title.png) |
| Palette "inspector", then "Inspector: Collections" (all collapsed but Attachments) | The section commands with their descriptions; Collections expanded and scrolled into view | [46](ISSUE_108/46-palette-inspector-commands.png) [47](ISSUE_108/47-palette-jump-to-collections.png) |
| Collapse All (palette), expand Attachments; quit, start | Same sections open after the restart | [44](ISSUE_108/44-collapsed-all-then-attachments.png) [45](ISSUE_108/45-restart-same-sections.png) |
| Window 680 × 800, Ctrl+Alt+B | Drawer: title, actions and Metadata unclipped; scrolled: both attachments in full; PDF tab: both names wrapped | [36](ISSUE_108/36-narrow-680-drawer-details.png) [37](ISSUE_108/37-narrow-680-attachments.png) [38](ISSUE_108/38-narrow-680-pdf-view.png) |
| Open (Paper tab) | The same Details full width | [39](ISSUE_108/39-paper-tab.png) |
| ⌘N (Ctrl+N) with A selected | The New paper form with Preview | [40](ISSUE_108/40-new-paper-form.png) |
| Dark theme; edit the year | Header, sections and the draft banner in Dark | [41](ISSUE_108/41-dark-one-paper.png) [42](ISSUE_108/42-dark-draft-banner.png) |
| Component Gallery, Navigation | `disclosure`: open with count, closed, hover, focus (Light / Dark, Comfortable) | [60](ISSUE_108/60-gallery-disclosure-light.png) [61](ISSUE_108/61-gallery-disclosure-dark.png) |

### Reading layout (Expand) of a list — PR #120 review

`inspector_mode` treated every full-width Details view as a Paper tab, so the reading layout of a
List / Search tab showed "Loading paper…" for a New paper form and skipped the multiple-selection
summary. Now only a Paper tab forces its paper (`inspector::shown`, test
`only_a_paper_tab_forces_its_paper_the_reading_layout_keeps_the_list_states`); the reading layout
also keeps the header's More (it is still the list's Inspector). Run with the committed code:

| Step | Result | Screenshot |
|---|---|---|
| One paper selected, Expand | The paper full width, with More | [48](ISSUE_108/48-reading-layout-one-paper.png) |
| Three selected, Expand | "3 papers selected", summary and bulk actions | [49](ISSUE_108/49-reading-layout-three-selected.png) |
| ⌘N (Ctrl+N), Expand | The New paper form, not "Loading paper…" | [50](ISSUE_108/50-reading-layout-new-paper.png) |
| Open a paper in a Paper tab | The Paper tab shows its paper (no More) | [51](ISSUE_108/51-paper-tab-shows-its-paper.png) |

### Edits that could not be kept as a draft — PR #120 review

When A's edits cannot be kept as a draft (#89: over 64 KiB, or 100 drafts), moving to another
paper is refused. A tab switch that restored another paper's selection then left the Inspector at
"Loading paper…" with A's fields and Save / Discard out of reach. Now the Inspector keeps showing A
(`inspector::shown(.., held)`, test `edits_that_could_not_be_kept_as_a_draft_keep_their_paper_shown`).
Its fields stay editable. Its header actions are replaced by a note, because those actions act on
the list selection. The banner offers the form's own Save (⌘S) and Discard: the draft actions
would act on the selection, so they are not offered. Once the edits are saved or discarded, the
list's selected paper is shown. Setup: B was added to "Reading list"; that tab, with B selected,
is open beside Library. Run with the committed code:

| Step | Result | Screenshot |
|---|---|---|
| Library: select A, paste a 76,800-character abstract into its inline field | "Unsaved edits — not kept as a draft (too large …)", Save Ctrl+S / Discard | [52](ISSUE_108/52-oversized-abstract-not-kept.png) |
| Switch to the Reading list tab (B selected) | B is selected in the list; the Inspector still shows A with its banner and the note "The list selects another paper: save or discard these edits to act on it." instead of Open PDF / Copy citation / Edit / More | [53](ISSUE_108/53-other-tab-selects-b-a-held.png) |
| Click A's year | Still editable in place | [54](ISSUE_108/54-held-paper-still-editable.png) |
| Esc, then Discard | "Metadata edits discarded"; the Inspector shows B | [55](ISSUE_108/55-discard-then-b-shown.png) |
| Repeat, then Save | "Saved locally"; the Inspector shows B; `papers show` A has the 76,800-character abstract | [56](ISSUE_108/56-save-then-b-shown.png) |

Then, with A's stored abstract now 76,800 characters, so any edit of A is too large to keep:

| Step | Result | Screenshot |
|---|---|---|
| Library: A's year 2025 → 2026, ↩ | "Unsaved edits" banner; the status bar says the changes were not kept as a draft (before this run, the inline edit's status claimed "kept as a draft"; fixed) | [57](ISSUE_108/57-year-edit-not-kept.png) |
| Switch to the Reading list tab (B selected) | A is held with its banner and the note | [58](ISSUE_108/58-held-again.png) |
| Edit A's year back to 2025 in place | "No unsaved changes: the form matches the stored paper"; the Inspector shows B (no "Loading paper…") | [59](ISSUE_108/59-edited-back-b-shown.png) |
| Library: C's year → 2022 (kept as a draft), select D, ⌘-click C | C's draft is restored ("Unsaved draft … restored"); the Inspector shows "2 papers selected" with "Unsaved drafts 1", not C alone | [62](ISSUE_108/62-c-has-kept-draft.png) [63](ISSUE_108/63-draft-paper-ctrl-clicked-keeps-summary.png) |

### Older kept draft, and Tab in the full-width Details — PR #120 review

- A paper can have a kept draft and then an edit the store cannot record (too large). The store
  keeps the older draft, but the banner still said "Unsaved draft — Kept for this paper". The
  form now counts as kept only when the store holds its values (`DraftStore::keeps_form`, test
  `drafts::the_form_counts_as_kept_only_when_the_store_holds_its_values`). Otherwise the banner
  warns and offers Save / Discard. The inline edit's status message uses the same check.
- In a Paper tab and in the reading layout, ↩ at the end of an inline edit leaves focus on the
  value row. Tab / ⇧Tab then did nothing, because only the docked Inspector and its drawer were
  a Tab region. The full-width Details now tracks a focus region of its own: Tab moves on as in
  the docked Inspector, and stray focus from hidden fields is sent there.

Run with the committed code:

| Step | Result | Screenshot |
|---|---|---|
| Library: C, with the year draft kept earlier | "Unsaved draft — Kept for this paper" | [64](ISSUE_108/64-c-kept-draft-banner.png) |
| Paste a 74,999-character abstract into C, ↩ | "Unsaved edits — Too large to keep: only an older draft of this paper is kept. Save or discard these edits." with Save Ctrl+S / Discard | [65](ISSUE_108/65-c-oversized-edit-not-kept.png) |
| Paper tab of B: edit the journal, ↩ / Tab / ⇧Tab ⇧Tab | Focus ring on the journal, then Open PDF, then back to the year | [66](ISSUE_108/66-paper-tab-enter-keeps-focus.png) [67](ISSUE_108/67-paper-tab-tab-moves-on.png) [68](ISSUE_108/68-paper-tab-shift-tab-back.png) |
| Reading layout (Expand) of D: edit the year, ↩, Tab Tab | Focus on the year, then (via the journal) on Open PDF | [69](ISSUE_108/69-reading-layout-enter-keeps-focus.png) [70](ISSUE_108/70-reading-layout-tab-moves-on.png) |

## Not verified here

- macOS and a real GPU / display: only Linux under Xvfb with lavapipe.
- A captured action refused with `TargetChanged` in the GUI (the selection changing between
  drawing a value and its click): covered by the unit tests only; the GUI run shows the related
  case of moving to another paper with a field open (32–34).
- Drag-and-drop of PDFs onto "Drop PDFs to attach" (no file was dropped in this run); the file
  picker of Attach PDF… (Xvfb has no file chooser service).
- IME composition in an inline field (no IME in Xvfb).
- The "Unsaved edits (not kept as a draft)" banner (only reached with oversized or > 100 drafts),
  and the conflict banner inside the new header (unchanged #89 code; not re-run here).
- A section jump to a section near the end scrolls only as far as the content allows (the
  heading is visible, not at the top); seen in 22, not changed.
- Screen readers (the disclosure reports `aria_expanded`, values their label; not checked with a
  reader).
- A `ui-session.json` written by this build read by an older build: `inspector` is an unknown
  field there, so that build falls back to its default window (same as #93's `scroll`); reasoned,
  not run.
- Frame timing of the new Inspector was not measured.
