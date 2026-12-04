# M6 end-to-end walkthrough: find → read → organize → cite (#110, M6-20)

One person's task, done in the real app (debug build of `citation-manager` and `papersd`, the
pinned PDFium) on the visual-regression fixture library:

1. Find a paper about LiFePO₄.
2. Read the PDF where the hit is, and annotate it.
3. File the paper in a collection and tag it.
4. Copy its citation.
5. Check that focus can be moved by keyboard.
6. Quit, start again, and check that the tabs and history come back.

The app was driven with real X input (xdotool keys, clicks and drags) on Xvfb 1320 × 860, in the
pinned font and lavapipe environment of [VISUAL_REGRESSION](VISUAL_REGRESSION.md). Capture mode
was **off** (no `CM_VISUAL_SCENE`). Each result was checked in the app, in the library database
or on the clipboard. A screenshot alone counts for nothing.

**Functional and performance results are recorded separately.** The functional results are in
the table below. The M6-3 frame-timing measurement is under
[Performance](#performance-m6-3-frame-timing-separate-from-the-above). A matching baseline image
is not evidence for either.

Date: 2026-12-04. Code: branch `claude/issue-110-visual-regression`, from main `dc77b29`, before
#126.

## Steps, results and baselines

| # | Step (what was done) | Result | Checked by | Walkthrough screenshot | Baseline of this screen |
|---|---|---|---|---|---|
| 1 | **Find.** Ctrl+F, type `LiFePO`, Enter | **pass.** The Search tab opened. It found 2 papers by title / abstract, one of them Japanese, with the match marked, and PDF text on p. 1 and p. 2. The status bar said "4 result(s)" | screen | [01](M6_WALKTHROUGH/01-find.png) | `search-light-comfortable`, `search-dark-compact`, `search-light-comfortable-w760` |
| 2 | **Read.** Click the p. 2 PDF-text hit | **pass.** A PDF tab opened at page 2 / 2 with the match in orange. The in-PDF Find bar was pre-filled with `LiFePO` ("2 match(es) on 2 page(s)") | screen | [02](M6_WALKTHROUGH/02-read-pdf-hit.png) | `pdf-light-comfortable`, `pdf-dark-compact`, `pdf-light-comfortable-w900` |
| 3 | **Annotate.** Drag across "Cells were cycled at C/10 between 2.5 V and 4.2 V.", then click Highlight. Type a comment and click Save | **pass.** The highlight was drawn over exactly that line and listed in the Annotations pane. Undo became enabled. The database has a row: `('highlight', page 1, 'Cells were cycled at C/10 between 2.5 V and 4.2 V.', 'C/10 protocol for the thesis', 'yellow')` | screen + `annotations` table | [03](M6_WALKTHROUGH/03-annotate.png) | `pdf-*` (highlight and note on page 1 of the fixture) |
| 4 | **Organize.** In the Library tab, select the paper and use Ctrl+K "collections" → "Inspector: Collections". Then Collections… → Thesis, and Tag → #要確認 | **pass.** The Inspector listed Reading list, Thesis and Reading list › Batteries (3), and the tags #battery #cathode #要確認 (3). A toast said "Tagged #要確認: 1 paper". In the database: collections `Reading list, Batteries, Thesis`; tags `battery, cathode, 要確認`. Notes & annotations showed 1 | screen + `paper_collections` / `paper_tags` | [04](M6_WALKTHROUGH/04-organize.png) | `inspector-light-comfortable`, `inspector-dark-comfortable` |
| 5 | **Cite (#97).** Press `y` in the list (Copy Citation, ACS). Then Ctrl+K "copy bibtex", Enter | **pass.** The toast said "Copied 1 citation (ACS)". The clipboard had `Tang, M.; Chiang, Y.-M.; Berg, H. Olivine LiFePO₄ cathodes: phase-field modelling of Li⁺ insertion and Fe²⁺/Fe³⁺ redox. Journal of Power Sources 2019. DOI: 10.5555/visual.lifepo4.` (`UTF8_STRING`, subscripts and superscripts kept). The BibTeX copy produced an `@article{…}` record with the authors, DOI and abstract. The Inspector's button then read "Copy Citation (BibTeX)": the last format is remembered | `xclip -o -selection clipboard` | [05](M6_WALKTHROUGH/05-cite.png) | `cite-light-comfortable` (three papers) |
| 6 | **Focus.** F6, F6, Tab | **pass.** F6 moved to the Inspector region, which got a visible accent ring. The second F6 moved to the header search field (ring and caret). No focus was lost to an invisible element | screen | [06](M6_WALKTHROUGH/06-focus-f6.png) | none: no baseline shows a focus ring (the scenes run without keyboard-region focus); `library-single-*` shows the keyboard selection |
| 7 | **Restart.** Ctrl+Q (the GUI exited). Start the app again on the same library and settings | **pass.** `ui-session.json` held the three tabs, the history (4 entries), the selection and the search. After the restart, the tabs Library, Search and `lifepo4-main.pdf` were back. The Library tab was active, the paper was still selected and the Inspector showed it | screen + `ui-session.json` | [07](M6_WALKTHROUGH/07-restart.png) | `tabs-light-comfortable`, `tabs-light-compact-w760` (tab strip) |
| 8 | **History after the restart.** Ctrl+[ (Back), twice | **pass.** The first Back opened the PDF tab at page 2, with the new highlight and its comment in the Annotations pane. The second opened the Search tab with `LiFePO` in the search field and the p. 2 hit still the cursor | screen | [08](M6_WALKTHROUGH/08-back-restored-pdf.png) | `pdf-*`, `search-*` |

## What the walkthrough found

| Finding | Status |
|---|---|
| The tooltip of Inspector buttons that open a menu (Collections…, Tag) stays on top of the open menu and covers its first items. Its two-line description also overflows the tooltip card ([screenshot](M6_WALKTHROUGH/bug-tooltip-over-menu.png)). The card is laid out by GPUI at min-content size, then painted with the text wrapped at 320 px | **Not fixed.** The menus change in #126; see ISSUE_110 "Not fixed" |
| BibTeX copy of a paper without a citation key gives `@article{,`. Imports always allocate a key (`citation_keys::allocate`); the first fixture inserted papers without one. The exporter emits an empty key by design and reports it as a diagnostic | The fixture now gives every paper an import-style key (`Vaswani2017Attention`, …). The exporter is unchanged (#97 behaviour) |
| After Back into the Search tab, the Inspector shows the paper last opened while the search says "nothing selected" | As specified (`inspector::mode`: a paper opened without a list selection stays shown; #108 tests) |

## Performance (M6-3 frame timing, separate from the above)

PENDING
