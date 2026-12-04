# #97 M6-14: Quick copy of citations (ACS, RSC, Nature, IEEE, APA, BibTeX, RIS) — validation

Design:
- [citation-copy ADR](../ADR/citation-copy.md): the decision for an in-house formatter over a CSL processor, the
  exact style rules and their deviations, the order, the plain-text clipboard, and the BibTeX / RIS form.
- [application-shell §25](../ADR/application-shell.md#25-m6-1497引用のクイックコピー): the desktop entry points.
- The #97 sections of [desktop-commands-keymap](../ADR/desktop-commands-keymap.md#97-quick-copy-of-citations),
  [bibliography-exchange](../ADR/bibliography-exchange.md#public-form-for-the-clipboard-97) and
  [DEPENDENCIES](DEPENDENCIES.md#97-引用のクイックコピー2026-12-04).

Screenshots: [ISSUE_97/](ISSUE_97/).

## What changed

- **Formatter (`cm_core::citation`).** ACS, RSC, Nature, IEEE and APA as plain text. It is pure and in-house:
  no crate was added and `Cargo.lock` is unchanged.
  - It covers journal articles, books (with editions), book chapters, conference papers, theses and other
    kinds.
  - Name rules: many authors and "et al." per style; corporate names; names in CJK scripts (family name first,
    no initials).
  - Missing fields are left out.
  - With more than one paper the list is numbered with the style's markers: `(1)`, `1`, `1.`, `[1]`; APA has
    none.
- **Request (`LibraryRequest::Cite`).** It names the papers in order and the format. The reply
  (`LibraryReply::Citations`) gives format, count and text.
  - It is authorized as `PaperGet` (read-only).
  - The daemon reads the papers in the requested order and formats them off the UI thread.
  - BibTeX and RIS use the #13 serializers in a new public form: standard types, no `cm-v1` extension.
  - Bounds: 1–5,000 unique papers, 16 MiB of text. Trashed or missing papers are refused.
- **Desktop.**
  - The existing `citation.copy` (⌘⇧C, `y`) now copies in the format chosen last.
  - New commands: `citation.copy_as` (⌥⌘C, the format menu) and one per format (ACS, RSC, Nature, IEEE, APA,
    BibTeX, RIS).
  - All of them use `Requirement::Cite`. It is disabled in the Trash, and above 5,000 papers with
    `TooManyToCite`.
  - They are reachable from the palette, the row menu (plus a "Copy Citation As" submenu), the Inspector (one
    paper and several), the context toolbar (Cite / Cite as for one paper and for several) and the PDF text
    toolbar.
  - Every label says how many papers and which format: "Copy 3 Citations (ACS)", "Cite 3 (ACS)",
    "IEEE — 3 citations, list order".
  - A toast and the status bar say "Copied 3 citations (Nature)".
  - The reply is bound to its copy by a serial. Stale replies are dropped. A reply that arrives after the
    selection changed is not copied.
  - The format chosen last is saved in `ui-session.json` (`"citation"`).
- **Removed:** the previous one-off formatter `details::citation_text`, which wrote a loose APA-like line from
  the rows shown in the list, and its test. There is now one path for every copy.

### Behaviour that changed on purpose

| Before | Now | Why |
|---|---|---|
| ⌘⇧C / `y` / "Copy citation" wrote an APA-like line made from the loaded row | The daemon formats the stored paper in the format chosen last (ACS at first) | #97: the formats asked for, one code path |
| The single-paper status showed the copied line | Toast and status say "Copied 1 citation (ACS)" | The count and format are what the person needs to check |
| Copy citation worked in the Trash | It is disabled there ("Restore the papers from Trash first") | The daemon reads active papers only (`Get` treats trashed papers as not found) |
| The several-papers context toolbar was Tag / Export | Cite / Cite as / Tag / Export; one paper: Open / Cite / Cite as / Edit | #97: copy from the toolbar for one and several papers |

### Review fix: BibTeX values in the styles

The first version printed the book title, publisher, edition and university of a BibTeX import as the importer
keeps them, raw: `Wiley \& Sons`, `{Protected} Handbook`, `{\"O}kologie`. They are now decoded when the citation
is made (`cm_metadata::citation::citation_extras`, with the importer's decoder), so they print as `Wiley & Sons`,
`Protected Handbook`, `Ökologie`. Storage is unchanged, so libraries imported earlier are covered. RIS values
are used as stored. The public BibTeX was already right (decoded, then escaped once) and is now pinned by a test.
See the [ADR](../ADR/citation-copy.md#where-the-fields-come-from).

## Criteria

| #97 criterion | Status | Evidence |
|---|---|---|
| Copy the selected paper(s) as ACS, RSC, Nature, IEEE, APA, BibTeX, RIS | **Done** | `cm_core::citation::tests` (21); `crates/metadata/tests/public_copy.rs` (3); `crates/metadata/tests/citation_extras.rs` (3); `crates/daemon/tests/citation_copy.rs` (7); every format read back from the X clipboard in the app (below) |
| ADR: CSL processor vs in-house, licences, DEPENDENCIES policy | **Done** (in-house; CC BY-SA 3.0 styles not shipped; no crate added) | [citation-copy ADR](../ADR/citation-copy.md); [DEPENDENCIES #97](DEPENDENCIES.md#97-引用のクイックコピー2026-12-04) |
| From the command palette | **Done** | shots 05, 18; the `ieee`, `copy as ris` and five-style runs below |
| From the context menu | **Done** | shots 07–09 |
| From a keyboard shortcut | **Done** (⌘⇧C = Ctrl+Shift+C, ⌥⌘C = Ctrl+Alt+C on Linux) | shots 02–04; `citation_copy::shortcuts_reach_the_copy_commands_without_collisions`; `components::bindings_table_registers_exactly_the_keys_the_host_bound_before` |
| From the Inspector and the context toolbar (#107 registry) | **Done** | shots 12–17, 20–21; `contextual_actions::the_toolbar_follows_the_selection_and_focus`, `every_entry_point_runs_the_same_invocation` |
| Multi-selection: count and order explicit ("Copy 3 citations (ACS)") | **Done** | labels in shots 05–08, 12–16; `citation_copy::labels_say_how_many_papers_in_which_format` |
| Order defined, documented and tested | **Done** (list order, top to bottom; IEEE numbers follow it) | ADR "Which papers, in which order"; `library_list::the_selection_is_listed_top_to_bottom_whatever_the_click_order`; `citation_copy::the_target_is_the_selection_in_list_order`; daemon `every_format_follows_the_requested_order`; shot 06 (rows clicked 4, 1, 2 → copied 1, 2, 4) |
| GUI run under Xvfb with screenshots | **Done (Linux / Xvfb / lavapipe only)** | below |

## Automated

| Area | Tests |
|---|---|
| Five styles, hand-checked strings: article, many authors / et al. per style (ACS and RSC all, Nature > 5, IEEE > 6, APA 21+), book (with editions), chapter with one and several editors, conference paper, thesis, missing fields, title only, non-ASCII and CJK names, corporate authors, mononyms, hyphenated initials, DOI prefixes, page ranges, URL endings, list markers and order | `cm_core::citation::tests` (21) |
| Public BibTeX / RIS: exact output, parses again, file export unchanged | `crates/metadata/tests/public_copy.rs` (3) |
| BibTeX values kept raw by the importer (`Wiley \& Sons`, `{Protected}` book title, `{\"O}`, `{\'\i}`) are decoded for the styles; unknown commands stay literal; the importer's `raw:` / `protection:` / `expression:` entries are not read; RIS values are used as stored; BibTeX wins over RIS | `crates/metadata/tests/citation_extras.rs` (3) |
| Daemon on a real library: every format in the requested order (c, a, b), stored values, no marker for one paper, trashed / missing / duplicate / empty / > 5,000 refused, an unrepresentable BibTeX key names the paper, 1,000 papers; a chapter imported through the real BibTeX parse / preview / commit path is cited in plain text in every style while the stored value stays raw and the public BibTeX escapes `\&` once | `crates/daemon/tests/citation_copy.rs` (7) |
| Authorization: `Cite` is read-only `PaperGet` | `cm_protocol::ipc` `citing_is_authorized_as_reading_the_papers` |
| Commands: one per format, registered once, all `Requirement::Cite`; one pure availability helper (Trash, none, 5,000, 5,001); target in list order, re-verified; labels; the reply bound to its copy (stale serial, duplicate reply, selection changed, same papers in another order, mismatched count or format, errors, abandon); keys without collisions | `crates/desktop/tests/citation_copy.rs` (6) |
| Session: the format chosen last is omitted while ACS, saved, seen by the fingerprint (saved and flushed on quit), restored; an unknown value is refused | `shell_session::the_last_citation_format_is_saved_flushed_and_restored` |
| Toolbar groups, availability table, every entry point → the same invocation | `crates/desktop/tests/contextual_actions.rs` (updated) |
| Every citation command is connected | `native::citation_ui::tests::every_citation_command_is_connected` |
| List order independent of click order and following the sort | `library_list::the_selection_is_listed_top_to_bottom_whatever_the_click_order` |

## In the running app (Linux, Xvfb)

Setup:
- Ubuntu container with Xvfb 1320 × 860 × 24, Mesa lavapipe and no window manager.
- Debug builds of this branch (`citation-manager`, `papersd`, `papers`) with the pinned PDFium.
- A new library with five papers imported by `papers import` from a BibTeX file:
  - Foster et al. 2019, a JACS article with 5 authors and a DOI;
  - 山田太郎 & 佐藤花子 2021, a Japanese article;
  - Atkins, de Paula & Keeler, a book (11th edition, publisher);
  - Vaswani et al. 2017, a NeurIPS conference paper with 8 authors;
  - the IPCC 2023 report, with a corporate author and a URL.
- Driven with xdotool. The clipboard was read back with `xclip -selection clipboard -o` from the X CLIPBOARD
  selection that the app owns. This is the real clipboard, not a test seam.

Builds:
- Shots 01–09 were taken with a build of the working tree before two style fixes that run found: conference
  papers in Nature lost their title, and book editions were not cited.
- Shots 11–22 and the five-style run were taken with the build that has the fixes. Nothing in the desktop
  path differs between the two builds.
- The palette change listed at the end of this section was made after the run. It does not change what is
  shown.

What was done and seen, with the clipboard as read:

**One paper, ⌘⇧C (01–02).** Foster selected. The Inspector shows "Copy Citation (ACS)" and "Cite as…".
Ctrl+Shift+C gave the toast "Copied 1 citation (ACS)":

    Foster, J. C.; Varlas, S.; Couturaud, B.; Coe, Z.; O'Reilly, R. K. Getting into Shape: Reflections on a New Generation of Cylindrical Nanostructures' Self-Assembly Using Polymer Building Blocks. J. Am. Chem. Soc. 2019, 141 (7), 2742–2753. DOI: 10.1021/jacs.8b08648.

**⌥⌘C (03–04).** Ctrl+Alt+C opened the format menu at the row with ACS checked and highlighted. ↓ ↩ chose RSC
("Copied 1 citation (RSC)"), and the Inspector button became "Copy Citation (RSC)":

    J. C. Foster, S. Varlas, B. Couturaud, Z. Coe and R. K. O'Reilly, J. Am. Chem. Soc., 2019, 141, 2742–2753.

**Several papers, palette (05–06).**
- Vaswani (row 4) was clicked, then Ctrl+click on Foster (row 1) and 山田 (row 2).
- Ctrl+K and `ieee` showed "Copy Citation as IEEE — Copy 3 Citations (IEEE) in list order".
- ↩ gave "Copied 3 citations (IEEE)", in list order, not click order:

      [1] J. C. Foster, S. Varlas, B. Couturaud, Z. Coe, and R. K. O'Reilly, “Getting into Shape: Reflections on a New Generation of Cylindrical Nanostructures' Self-Assembly Using Polymer Building Blocks,” J. Am. Chem. Soc., vol. 141, no. 7, pp. 2742–2753, 2019, doi: 10.1021/jacs.8b08648.
      [2] 山田太郎 and 佐藤花子, “高分子電解質の界面設計,” 高分子論文集, vol. 78, no. 3, pp. 101–110, 2021.
      [3] A. Vaswani et al., “Attention Is All You Need,” in Advances in Neural Information Processing Systems, 2017, pp. 5998–6008.

**Context menu (07–09).**
- Right-clicking the selection shows "Copy 3 Citations (IEEE)  Ctrl+Shift+C" and "Copy Citation As ›".
- The submenu rows read "ACS — 3 citations, list order" … "RIS — 3 citations, list order", with IEEE checked.
- Nature gave the following. This was the old build: the third line had no title. The fixed build gives
  `Vaswani, A. et al. Attention Is All You Need. In Advances in Neural Information Processing Systems 5998–6008 (2017).`,
  see shot 12.

      1. Foster, J. C., Varlas, S., Couturaud, B., Coe, Z. & O'Reilly, R. K. Getting into Shape: Reflections on a New Generation of Cylindrical Nanostructures' Self-Assembly Using Polymer Building Blocks. J. Am. Chem. Soc. 141, 2742–2753 (2019).
      2. 山田太郎 & 佐藤花子. 高分子電解質の界面設計. 高分子論文集 78, 101–110 (2021).
      3. Vaswani, A. et al. in Advances in Neural Information Processing Systems 5998–6008 (2017).

**Restart keeps the format (10–11).**
- The app was quit. The session file ([10-session-after-quit.json](ISSUE_97/10-session-after-quit.json))
  ends with `"citation":"nature"` and holds only IDs.
- After a restart with the fixed build, the same three papers were selected and the Inspector said "Copy 3
  Citations (Nature)".

**Inspector (12–14).** "Copy 3 Citations (Nature)" gave the text below. Shot 12 is pixel-identical to 09: the
same selection, label, toast and status, since only the clipboard text differs:

    1. Foster, J. C., Varlas, S., Couturaud, B., Coe, Z. & O'Reilly, R. K. Getting into Shape: Reflections on a New Generation of Cylindrical Nanostructures' Self-Assembly Using Polymer Building Blocks. J. Am. Chem. Soc. 141, 2742–2753 (2019).
    2. 山田太郎 & 佐藤花子. 高分子電解質の界面設計. 高分子論文集 78, 101–110 (2021).
    3. Vaswani, A. et al. Attention Is All You Need. In Advances in Neural Information Processing Systems 5998–6008 (2017).

"Cite as…" opened the format menu (Nature checked). APA gave "Copied 3 citations (APA)":

    Foster, J. C., Varlas, S., Couturaud, B., Coe, Z., & O'Reilly, R. K. (2019). Getting into Shape: Reflections on a New Generation of Cylindrical Nanostructures' Self-Assembly Using Polymer Building Blocks. J. Am. Chem. Soc., 141(7), 2742–2753. https://doi.org/10.1021/jacs.8b08648
    山田太郎, & 佐藤花子. (2021). 高分子電解質の界面設計. 高分子論文集, 78(3), 101–110.
    Vaswani, A., Shazeer, N., Parmar, N., Uszkoreit, J., Jones, L., Gomez, A. N., Kaiser, L., & Polosukhin, I. (2017). Attention Is All You Need. In Advances in Neural Information Processing Systems (pp. 5998–6008).

**Context toolbar (15–17, 20–21).**
- With the Inspector hidden, the toolbar for three papers reads "Cite 3 (APA)", "Cite as ˅", "Tag ˅" and
  "Export ˅".
- "Cite as" → BibTeX gave "Copied 3 citations (BibTeX)":

      @article{foster2019,
        title = {Getting into Shape: Reflections on a New Generation of Cylindrical Nanostructures' Self-Assembly Using Polymer Building Blocks},
        journal = {J. Am. Chem. Soc.},
        volume = {141},
        number = {7},
        pages = {2742–2753},
        doi = {10.1021/jacs.8b08648},
        year = {2019},
        author = {Foster, Jeffrey C. and Varlas, Spyridon and Couturaud, Benoit and Coe, Zachary and O'Reilly, Rachel K.},
      }

      @article{yamada2021,
        title = {高分子電解質の界面設計},
        journal = {高分子論文集},
        volume = {78},
        number = {3},
        pages = {101–110},
        year = {2021},
        author = {山田, 太郎 and 佐藤, 花子},
      }

      @inproceedings{vaswani2017,
        title = {Attention Is All You Need},
        volume = {30},
        pages = {5998–6008},
        year = {2017},
        booktitle = {Advances in Neural Information Processing Systems},
        author = {Vaswani, Ashish and Shazeer, Noam and Parmar, Niki and Uszkoreit, Jakob and Jones, Llion and Gomez, Aidan N. and Kaiser, Lukasz and Polosukhin, Illia},
      }

- For one paper (Foster), the toolbar reads "Open", "Cite (APA)", "Cite as ˅" and "Edit" (20). "Cite (APA)" gave:

      Foster, J. C., Varlas, S., Couturaud, B., Coe, Z., & O'Reilly, R. K. (2019). Getting into Shape: Reflections on a New Generation of Cylindrical Nanostructures' Self-Assembly Using Polymer Building Blocks. J. Am. Chem. Soc., 141(7), 2742–2753. https://doi.org/10.1021/jacs.8b08648

**RIS from the palette (18).** With the same three papers selected, "Copy as RIS" gave the following. The
author lines of Foster and Vaswani are abridged here with `…`:

    TY  - JOUR
    TI  - Getting into Shape: Reflections on a New Generation of Cylindrical Nanostructures' Self-Assembly Using Polymer Building Blocks
    AU  - Foster, Jeffrey C.
    …
    AU  - O'Reilly, Rachel K.
    JO  - J. Am. Chem. Soc.
    VL  - 141
    IS  - 7
    SP  - 2742–2753
    DO  - 10.1021/jacs.8b08648
    ID  - foster2019
    PY  - 2019
    ER  - 

    TY  - JOUR
    TI  - 高分子電解質の界面設計
    AU  - 山田, 太郎
    AU  - 佐藤, 花子
    JO  - 高分子論文集
    VL  - 78
    IS  - 3
    SP  - 101–110
    ID  - yamada2021
    PY  - 2021
    ER  - 

    TY  - CONF
    TI  - Attention Is All You Need
    AU  - Vaswani, Ashish
    …
    VL  - 30
    SP  - 5998–6008
    ID  - vaswani2017
    PY  - 2017
    ER  - 

**A book and a corporate author in every style, from the palette (19).** The Atkins book and the IPCC report
were selected, and "Copy Citation as ACS" … "APA" were run one after another:

    (1) Atkins, P.; de Paula, J.; Keeler, J. Atkins' Physical Chemistry, 11th ed.; Oxford University Press, 2018.
    (2) Intergovernmental Panel on Climate Change. Climate Change 2023: Synthesis Report. IPCC Reports 2023. https://www.ipcc.ch/report/ar6/syr/

    1 P. Atkins, J. de Paula and J. Keeler, Atkins' Physical Chemistry, Oxford University Press, 11th edn, 2018.
    2 Intergovernmental Panel on Climate Change, IPCC Reports, 2023, https://www.ipcc.ch/report/ar6/syr/

    1. Atkins, P., de Paula, J. & Keeler, J. Atkins' Physical Chemistry 11th edn (Oxford University Press, 2018).
    2. Intergovernmental Panel on Climate Change. Climate Change 2023: Synthesis Report. IPCC Reports https://www.ipcc.ch/report/ar6/syr/ (2023).

    [1] P. Atkins, J. de Paula, and J. Keeler, Atkins' Physical Chemistry, 11th ed. Oxford University Press, 2018.
    [2] Intergovernmental Panel on Climate Change, “Climate Change 2023: Synthesis Report,” IPCC Reports, 2023. [Online]. Available: https://www.ipcc.ch/report/ar6/syr/

    Atkins, P., de Paula, J., & Keeler, J. (2018). Atkins' Physical Chemistry (11th ed.). Oxford University Press.
    Intergovernmental Panel on Climate Change. (2023). Climate Change 2023: Synthesis Report. IPCC Reports. https://www.ipcc.ch/report/ar6/syr/

**Trash (22).**
- The IPCC report was moved to the Trash, and the Trash list was opened with it selected.
- Cite (APA) and Cite as are disabled. The tooltip of Cite reads "Copy Citation  Ctrl+Shift+C" and "Restore
  the papers from Trash first".
- Ctrl+Shift+C put "Copy Citation — Restore the papers from Trash first" in the status bar and left the
  clipboard unchanged (still Foster in APA).

Found in the run and fixed before the commit:
- Nature dropped the title of a conference paper. It used the book-chapter form, which names the book only. A
  conference paper now keeps its title: "Title. In Proceedings …".
- Book editions stored by the import (BibTeX `edition`, RIS `ET`) were not cited. They are now cited in every
  style (`a_book_edition_is_cited_in_each_styles_words`).
- The palette computed the selection once per row while drawing. It now computes it once per frame.

## Not verified here

- **Other platforms.** Only Linux under Xvfb with lavapipe was run. Not run: macOS (⌘⇧C / ⌥⌘C with the real
  Cmd key, NSPasteboard), Windows, Wayland.
- **Pasting into other applications** (word processors, reference managers): the text was only read back with
  xclip. There is no rich-text entry to test.
- **Vim `y` in the app.** Only the keymap tests cover it (`y` resolves to `citation.copy`).
- **The PDF text toolbar's "Cite (ACS)" in the app.** The library had no PDF. The label code is shared with the
  context toolbar.
- **A reply that arrives after a newer copy, or after the selection changed.** Unit tests only. In the app,
  replies came back in well under a second and the race could not be provoked by hand.
- **The 5,000-paper limit in the app.** The disabled state is covered by unit tests. A selection of more than
  5,000 papers was not built in the GUI. The daemon test cites 1,000 papers twice (IEEE and BibTeX) in a debug
  build.
- **The style rules are checked against hand-written expectations from the publishers' guides.** They were not
  checked against a CSL processor or the publishers' own tools. The known deviations are listed in the ADR.
- **The fields an import puts in the wrong place are cited as stored**: a CJK name written "given family" in
  BibTeX, the en dash in BibTeX `pages` and RIS `SP`, and, in RIS, the BibTeX `booktitle` / `publisher` that
  RIS does not carry. The last two are shared with the file export; see the
  [bibliography-exchange ADR](../ADR/bibliography-exchange.md#public-form-for-the-clipboard-97).
- **An older build reading a session with `"citation"`**: it falls back to the default window
  (`deny_unknown_fields`, ADR §6.5). This is reasoned, not run.
- **Dark theme, high-DPI, screen readers.**
