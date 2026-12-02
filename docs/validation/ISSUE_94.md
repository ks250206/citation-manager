# #94 M6-11: Universal Object Tabs and the PDF workspace (per-tab state, restore, outline, page history, Focus mode, annotations) — validation

Design: [application-shell ADR §22](../ADR/application-shell.md#22-m6-1194universal-object-tabs-と-pdf-ワークスペース)
(with §2, §4, §6, §9, §12, §15–§21), the #94 section of
[desktop-commands-keymap](../ADR/desktop-commands-keymap.md#94-pdf-tabs-page-history-and-focus-mode) and
[pdf-viewer](../ADR/pdf-viewer.md). Wireframe: [pdf-dark.svg](../design/shell/pdf-dark.svg). Screenshots:
[ISSUE_94/](ISSUE_94/). Measurements: [ISSUE_94/frame-timing/](ISSUE_94/frame-timing/).

## What changed

- **PDF tabs are object tabs.** The viewer moved from the Inspector's second tab ("Details | PDF") into
  the PDF tab's main pane (`ObjectRef::Pdf`, which M6-16 only showed as a placeholder). One viewer
  exists, for the active PDF tab only: it is built from the tab's saved view and writes its view back
  into the tab when the tab is left (switch, close, a route over it). Inactive PDF tabs keep only their
  state; their page images are released (#85 path). The Inspector is Details only
  (`details_tab: "PDF"` in an old `ui-settings.json` is read as Details).
- **Per-tab view state** (`Tab::view: TabView`, `shell::pdf::PdfView`): page, zoom (fit width / fit
  page / whole percent), rotation and the tab's own page history. It goes with the tab through
  close / reopen, Duplicate tab (the copy starts on the same page, then moves alone) and restart;
  it is dropped when the tab shows another object. Saved in `ui-session.json` only when not the
  default. Lists and searches keep their state per object as before (M6-16); new: each list tab's
  own sort and each Search tab's query / cursor / open groups / scroll are saved (`views`).
- **One way to open a PDF.** Inspector Open PDF and each attachment's Open, a double click on a list
  row, search hits, `paper://` links, annotation cards, the Note tab's new Show in PDF and the PDF
  commands all go through `open_pdf`: the attachment's tab is reused, a page target is a step of
  that tab's page history. A paper without a PDF opens its Paper tab with "No PDF is attached to this
  paper." on top and the Attachments section open.
- **Outline.** Bookmarks are read with the document's first render (`RenderRequest::outline`, an
  additive flag; daemon → new `cm_pdf` `Operation::Outline`, bounded) and listed left of the pages,
  indented by depth, the current section marked; a click or ↩ jumps (page-history step).
- **Page history** per PDF tab: ⌥← / ⌥→ (pages focused) and the toolbar's ← / →; ⌘[ / ⌘] stay the
  app-wide history. Jumps are recorded (outline, page field, first / last, `gg` / `G`, hits, find
  matches, annotations, links); paging and scrolling are not.
- **Focus mode** (⇧⌘↩ / the toolbar's Focus): navigation, outline and sidebar hidden for that tab;
  saved panes untouched; ends when another tab is shown.
- **Annotation sidebar** in the Inspector's place: the Inspector's Notes & annotations list and state,
  limited to the tab's PDF, with a Page | All filter.
- **Floating toolbar** at a text selection: Highlight / Add note / Copy (the M6-17 `PdfText` group) and
  Cite, from the Command Registry with availability, reason and captured target.
- PDF tab titles and breadcrumbs use the file name ("tanaka-main.pdf — …"), read from the attachment
  lists of this session (not saved).
- **Measurement hook:** a `tab_switch` frame-timing span, and the M6-3 harness follows the PDF tab and
  measures tab switches and RSS with several PDF tabs (below).
- **IPC / storage:** additive only — `RenderRequest::outline` / `PdfCommand::Render { outline }`
  (`#[serde(default)]`), `RenderedPage::outline` (`skip_serializing_if`), same authorization
  (`PdfRender`). REST rendering sends `outline: false`. No storage, migration or protocol-version
  change. No new network use.

### Behaviour that changed on purpose

| Before | Now | Why |
|---|---|---|
| The PDF was read in the Inspector's PDF tab beside the list | In its own PDF tab (main pane); the Inspector is Details only | #94 criterion 1 / ADR §21 "until M6-11" |
| PDF tabs restored from a session showed "PDF tabs arrive with M6-11" | They show the PDF at the saved page | #94 |
| Open PDF on a paper without a PDF: status message only | Opens the Paper tab with a "No PDF is attached" banner | #94 criterion 2 |
| Sort was one global setting | Each list tab keeps its sort; a new list starts from the last chosen | #94 "ソート…をタブごとに保持" |
| Search tab query lost on restart | Restored (and searched again when shown) | #94 / ADR §18 contract |
| PDF toolbar had Copy | Copy is on the floating selection toolbar (⌘C and ⑥ unchanged) | Toolbar fits one row at the default window |
| "Drop files to add papers" under the Inspector's PDF view | In the Attachments section | The PDF view left the Inspector |
| Duplicate Tab of a PDF opened a copy at its first page | The copy starts with the original's view (page, zoom, history) | Comparing pages (#94) |

Tests changed: `shell_contract` / `shell_session` — the `SavedTab` / `UiSession` literals gained `view` /
`views`; `components::bindings_table_registers_exactly_the_keys_the_host_bound_before` — the #93 slice
is bounded and a #94 slice added; `daemon/tests/pdf_render.rs` — `RenderRequest` literals gained
`outline: false`. No assertion of an existing test changed.

## Criteria

| #94 criterion | Status | Evidence |
|---|---|---|
| Library / Collection, Paper, PDF, Search, Note in one strip | **Done** (strip and identity: M6-16 #106; PDF content: this issue) | `library_paper_pdf_search_and_note_share_one_strip_and_reuse_their_tab`; 01–10, 20 |
| Identified by kind + stable ID, reuse, explicit duplicates | **Already met by #105/#106**; duplicate now copies the view | `shell_contract` (unchanged), `duplicating_a_pdf_tab_copies_its_view_and_then_each_moves_alone`; 04, 28 |
| Switch / close / pin / reopen with the keymap | **Already met by #106** (⌃Tab, ⌘W, ⇧⌘T, Pin Tab); reopen brings the PDF page back | `closing_and_reopening_brings_the_page_back_and_navigating_away_drops_it`; 29–30 |
| Per-tab list search / sort / selection / scroll | Selection and scroll **already met by #106 / #93** (per object); sort and Search state **done** (saved) | `open_lists_and_searches_save_their_sort_and_query_and_restore_them`; 12–13, 08 |
| Per-tab PDF page / zoom; drafts only in M6-6 | **Done**; drafts **already in M6-6** (#89), shown unchanged in PDF / Paper tabs | `a_pdf_tab_keeps_its_page_while_another_tab_is_shown`; 10, 14–15, 20, 32 |
| Save order / pinned / active / view state; safe fallback | Order / pinned / active / history **already met by #106**; view state **done**; old files load, out-of-range clamped, deleted attachment → Paper tab | `the_session_saves_pdf_views_as_numbers_and_restores_them_without_rendering`, `old_sessions_load_and_out_of_range_views_are_clamped`, `a_deleted_attachment_restores_as_its_paper_without_the_pdf_state`; 08, 18, 20, 32 |
| Extension points for M7 | **Already defined by #105** (`ExtensionRef`, `EXTENSIONS`); M6-11 records how an extension adds view state and actions (ADR §22) | ADR §6.1, §22 |
| Several papers in tabs; no PDF → Paper tab saying so | **Done** | 09–10, 15, 31 |
| Outline, jump to chapters | **Done** | `outline_runtime` (PDFium), `the_outline_marks_the_section_being_read`; 25, 26, 29 |
| Page history Back / Forward incl. hits and citations; separate from app history | **Done** (hits, annotation cards, links, find, outline, page field) | `the_page_history_*` tests; 16, 17, 22 |
| Focus mode | **Done** | `focus_mode_belongs_to_one_pdf_tab_and_ends_when_another_is_shown`; 11, 27 |
| Floating annotation toolbar at selection (M6-17 actions) | **Done** | 23, 27 (Copy / Cite checked on the clipboard) |
| Annotation sidebar synced with Inspector / Notes | **Done** (same list and state) | 05, 21–22, 24 |
| Inactive PDF tabs defer / free rendering; restore renders nothing at once | **Done** | `renders` in `object_tabs`; RSS below (5 tabs < 1 tab after paging) |
| Memory and tab-switch time measured with the M6-2 / M6-3 procedures | **Done (Linux/Xvfb only)** | below |
| Running app: collection → search → PDF → note → list; restart; deleted attachment; unsaved draft; several PDFs | **Done (Linux/Xvfb)** | below |

## Automated

| Area | Test (`crates/desktop/tests/object_tabs.rs` unless named) |
|---|---|
| Five kinds in one strip, reuse of the same object | `library_paper_pdf_search_and_note_share_one_strip_and_reuse_their_tab` |
| A PDF tab keeps its page while others are shown; state is not identity | `a_pdf_tab_keeps_its_page_while_another_tab_is_shown` |
| PDF state only on PDF tabs | `a_view_only_sticks_to_the_kind_it_belongs_to` |
| Duplicate copies the view, then each moves alone; papers never duplicated | `duplicating_a_pdf_tab_copies_its_view_and_then_each_moves_alone` |
| Close / reopen keeps page, zoom, rotation; Navigate drops state | `closing_and_reopening_brings_the_page_back_and_navigating_away_drops_it` |
| Saved as numbers only, restored with pinned order and history; only the active tab may render | `the_session_saves_pdf_views_as_numbers_and_restores_them_without_rendering` |
| Deleted attachment → Paper tab without PDF state (restore and `forget`) | `a_deleted_attachment_restores_as_its_paper_without_the_pdf_state` |
| Pre-#94 session loads, hand-edited values clamped, unknown fields refused, default view not written | `old_sessions_load_and_out_of_range_views_are_clamped` |
| Page history steps, new jump drops forward, bound 50 | `the_page_history_steps_back_and_forward_and_a_new_jump_drops_forward` |
| Page history per tab and outside the app-wide history | `the_page_history_is_per_tab_and_separate_from_the_app_history` |
| Zoom saved in whole percent within 25–400 % | `zoom_is_saved_in_whole_percent_within_the_viewer_range` |
| Focus mode per tab, ends on switch, not saved | `focus_mode_belongs_to_one_pdf_tab_and_ends_when_another_is_shown` |
| Outline current section | `the_outline_marks_the_section_being_read` |
| List sort and Search state saved / restored / dropped for closed lists / old files | `open_lists_and_searches_save_their_sort_and_query_and_restore_them` |
| Outline from PDFium: nesting, Dest and GoTo, URI without page, no outline, a looping chain | `crates/pdf/tests/outline_runtime.rs` (pinned PDFium, `CM_PDFIUM_LIBRARY`) |
| `outline` flag additive on the wire | `cm-protocol` `ipc::pdf::tests::render_frames_without_the_outline_flag_still_read` |
| `tab_switch` span ends with the first frame after the switch | `frame_timing::tests::a_tab_switch_ends_with_the_first_frame_drawn_after_it` |
| New keys (⌥← / ⌥→ in `PdfViewer`, ⇧⌘↩), no clash, ⌘[ unchanged | `components::bindings_table_registers_exactly_the_keys_the_host_bound_before` |
| Harness: `paper://` links of further corpus PDFs | `scripts/benchmarks/test_frame_timing.py` `TabLinks` |

## In the running app (Linux, Xvfb)

Setup: Ubuntu container, Xvfb 1320 × 860 × 24, Mesa lavapipe (`VK_ICD_FILENAMES` → `lvp_icd.json`), no
window manager; debug builds of this branch (`citation-manager`, `papersd`, `papers` in a `bin/`
directory with the pinned PDFium, SHA-256 `1c251efc…a723` as in `scripts/pdfium/runtime-lock.json`).
A new library with the 8 fictional BibTeX records of the #108 run; paper A ("Solid electrolyte
interphase growth …") got `tanaka-main.pdf` (14 pages, outline 1 Introduction / 2 Methods (2.1, 2.2) /
3 Results / 4 Discussion / References) and `tanaka-si.pdf` (3 pages, no outline); paper B ("Grain
boundary transport …") `garnet.pdf` (6 pages, 4-entry outline); all generated fictional PDFs. A
collection "Reading list" (A, B and "Interphase chemistry of silicon anodes", no PDF) was created in
Settings. Driven with xdotool; results checked on the screenshots, in `ui-session.json`, and on the
clipboard with `xclip`.

Builds: 01–18 were taken with builds between commits 17b78fb and 046dfd6 (they lack: file names in PDF
tab titles, the one-row PDF toolbar, wrapped sidebar cards, the clamp of the floating toolbar — 05
still shows the unwrapped card); 20–32 with the code of this branch's last code commit. 03 of the very
first build is not included: it showed "This PDF has no outline" for a PDF with one, which found the
shared-cancellation bug fixed in 17b78fb.

### Collection → search → PDF → note → back to the list

- 01: the Reading list tab (Library tab navigated to the collection).
- 02–03: ⌘F "impedance" + ↩ → Search tab scoped to Reading list; page hits grouped per paper.
- 04: the p. 5 hit opens **the already open** tanaka-main PDF tab (reused, no new tab) at p. 5 with the
  find match marked and the outline's "2.2 Impedance" current; ← (page Back) is enabled.
- 17: ⌥← returns to p. 7 (where the tab was), ⌥→ back to p. 5 (crops of the toolbar).
- 05: a dragged selection, Highlight → the highlight is in the sidebar and selected in the PDF.
- 06: the card's ⤢ opens the Note tab; 07: the Reading list tab again — its selection (Lopez) and
  Inspector are as left.

### PDF workspace (final build)

- 20: restart; tabs restored with file names, "1 unsaved draft restored".
- 21: Reading list › Tanaka: the Inspector's Notes & annotations shows the same highlight as the
  sidebar; 22: clicking it opens the PDF tab at p. 5 with the highlight selected in both.
- 23: a selection shows the floating toolbar (Highlight / Add note / Copy / Cite). Copy put
  "Section text on page 5: impedance rises after 50 cycles." on the clipboard; Cite put the formatted
  citation of paper A (checked with `xclip`).
- 24: Add note from the floating toolbar → "Check SI table S3" page note; sidebar Page filter shows
  the two p. 5 annotations.
- 25: outline "3 Results" → p. 7; the Page filter says "No highlights or notes on this page."
- 26: ⇧Tab twice from the pages reached the outline row "4 Discussion" and ↩ jumped to p. 10 (no
  focus ring was visible on the row; see Not verified). The toolbar's ← twice then went 10 → 7 → 5.
- 27: Focus mode (⇧⌘↩): only the tab strip, toolbars and pages; the floating toolbar follows the
  selection; `ui-session.json` `panes` stayed `navigation_open: true, inspector_open: true`.
- 28: Duplicate Tab (palette) on tanaka-main at p. 5, page field 12 in the copy; ⌃⇧Tab to the original
  shows p. 5 with its own Forward; saved views: original `page 4, back [0, 6], forward [9, 6]`, copy
  `page 11, back [0, 6, 4]`.
- 29–30: garnet tab: outline "Results and discussion" → p. 4; ⌘W, ⇧⌘T → reopened at p. 4 with Back
  enabled. (Closing the tanaka-main original and reopening while its duplicate was open focused the
  duplicate instead — the ADR §6.3 rule that reopening never makes a second tab of an open object.)
- 11 / 09–10: earlier build — Focus mode; a second PDF (garnet) opened from the Inspector next to the
  list; switching back to tanaka-main showed p. 5 with the outline marking 2.2.

### Restart, deleted attachment, draft, several PDFs, sort

- 08 / 19 / 20: after a restart the tabs, the active tab, PDF pages (p. 7 / p. 5), their page history
  and the Search tab's query came back; the Search tab searched again only when it was shown (19:
  "20 result(s)" in the status bar after ⌃Tab passed through it on the way to the PDF tab, which is
  at p. 5 with Back enabled).
- 14–15 / 31: an inline edit (Issue = 42) on "Interphase chemistry of silicon anodes" became a draft;
  a double click on that row (no PDF) opened its Paper tab with "No PDF is attached to this paper." and
  the same draft banner; the draft survived both restarts (20, 32: "1 draft").
- 18 / 32: with the app stopped, the `tanaka-si.pdf` attachment row was deleted from the library
  database (its PDF tab was open, 32 with the final build); on start: "Window restored: 1 tab(s) now
  show their paper instead; 1 deleted item(s) left Recents / Favorites", the tab is paper A's Paper tab.
- 09–10, 20, and the harness run (5 PDF tabs): several PDFs open at once, each with its own page.
- 12–13: the Reading list tab kept "Year, oldest first" while the Library tab was sorted by Title.

### PDF view saved without leaving the tab (PR #121 review)

The review found that scrolling, page turns, zoom and rotation inside a shown PDF tab never scheduled
a session save (only tab changes and recorded jumps did), so quitting without switching tabs restored
the previous page. Reproduced with the build before the fix (lib of the runs above, garnet tab):
saved `page: 3` (p. 4); after `J J` (the viewer showed 6 / 6) and 3 s, `ui-session.json` still had
`page: 3`.

Fix (generalised after the second review round, below): every 250 ms the message pump compares a
hash of the text `ui-session.json` would get now with the last one written or scheduled
(`shell::session::SessionFingerprint`) and schedules the usual 600 ms debounced save when it differs;
the app's quit writes a save still waiting for its delay, or a change the check has not seen yet, and
waits up to 180 ms for it (as for drafts). The first fix (a PDF-only view comparison in the viewer) was
replaced by this.

With the fixed build (same library): `J J` → saved `page: 5` after 2 s; `+` twice → `Percent: 125`
(33); then `K` and Ctrl+Q right after (inside the 600 ms delay) → the file had `page: 4`; on restart the
tab showed 5 / 6 at 125 % (34). Wheel up eight steps → `page: 3`; Rotate → `turns: 1`, each within 2.5 s
and without a tab switch.

### Search edits and list sorts saved (PR #121 review, second round)

The review found the same gap for Search tabs (typing a query, chips, moving the result cursor only
repainted) and that a list sort equal to the global default was left out of the file, so after a
restart such a list took whatever the default had become. Fix: the session fingerprint above covers
every persisted value at once (tabs, PDF views, history, Recents, Favorites, tree, selections,
scroll, panes, search history, Inspector sections, list sorts, search state), and each initialised
list's sort is written as it is. Tests: `the_fingerprint_finds_a_change_to_every_persisted_value_once`
(one change per persisted value is seen once, the same state not again),
`a_list_sort_equal_to_the_default_is_still_written`. An idle window did not rewrite the file (mtime
unchanged over 4 s).

In the running app (same library, fixed build): on the Search tab the header query was replaced by
"interphase" (35) and Ctrl+Q pressed about 1 s later; the file had `text: "interphase"` and after a
restart the tab showed it with its results (36). The Library tab was sorted by Year while the Reading
list (inactive) also had Year, so both equalled the default; the file now listed both sorts. After a
restart the Library was sorted by Title first (the default became Title), then the Reading list was
shown: it was still Year (37, top: Library by Title; below: Reading list by Year).

### Late attachment replies and blocked PDF tabs (PR #121 review, third round)

1. **Open PDF while the attachments load, then another tab / Settings.** The pending open was only
   matched by paper, so its late reply activated the PDF anyway. It is now a `shell::pdf::PendingOpen`
   tied to the tab and object shown when it was asked; it is dropped when the active tab or its object
   changes or a route is shown, and any attachment list of another paper settles it (unless the
   requested paper's load is still outstanding). Test:
   `a_pending_open_pdf_is_finished_only_where_it_was_asked`.
   In the app: a double click on the garnet row immediately followed by Ctrl+, (xdotool, no delay).
   With the previous build the second of three tries ended on the garnet PDF tab although Settings
   had been opened after it (38, middle row). With the fixed build, after selecting another paper
   first each time, five tries all stayed on Settings (39); the status bar's "Opening the PDF…" left
   after the last try (40) shows that the waiting path was taken there. The race is timing-dependent:
   not every try reaches the waiting path, so the unit test is the deterministic evidence.
2. **A PDF tab held back by edits that cannot be kept as a draft** was only resumed for Paper tabs, and
   the reply that held it back only blocked Paper tabs. Both now use `shell::loads::form_paper` (a
   Paper tab's paper or a PDF tab's paper). Test:
   `shell_loads::a_pdf_tab_blocked_by_other_edits_is_resumed_like_a_paper_tab`. In the app (the 64 KiB
   draft size limit instead of the 100-draft limit): a 70,000-character abstract pasted into "A review
   of lithium metal anodes" (41, "Not kept as a draft"), then the garnet PDF tab: the sidebar showed
   "Loading annotations…" (42); Discard edits → the tab got its paper and the sidebar its list (43).
   The 100-drafts limit and an IME composition were not tried.

Audit of the same kind of assumption: search-hit / link opens (`find_search.open`) are cleared by
every navigation (`enter_active`) and do not navigate when their reply comes; outline replies only
store the outline; a pending page jump is dropped when the viewer shows another attachment. The other
`ObjectRef::Paper`-only matches decide display (Inspector mode, Edit's target, inline-edit focus)
and are right for PDF tabs as they are.

### A route over the active list or search (PR #121 review, fourth round)

With Import review, Add PDFs or a report shown over the active Search (or list) tab, the snapshot read
the hidden list as "not shown" and wrote the tab without its query, chips, cursor and sort, so a quit
under the route restored an empty search. Reproduced with the f82d582 build: "garnet" searched in a
Search tab (file: `Search: "garnet"`), Ctrl+Shift+I (Import review, 44) → after 3 s the file had no
search state; after Ctrl+Q and a restart the Search tab was empty (45).

Fix: entering a route keeps the active list's live state (as switching tabs does), and the snapshot
reads an open list's selection, scroll, sort and search live only for the active tab while it is shown
(`shell::session::list_state_source`), otherwise from the kept view. Audit of the same kind in the
snapshot: (a) the tab-switch path under a route re-read the hidden list and kept scroll position 0 —
it now keeps the state taken when the route came up; (b) while a restored scroll position is still
loading, the list reported its top (0), so a save in that window dropped the position — it now keeps
the position being restored (`list_layout::saved_top`); (c) PDF views were already safe (a route
saves the viewer's view into its tab before the viewer goes; a page not yet laid out is kept as the
saved one); Inspector sections, Recents, Favorites, the tree and panes do not depend on what is shown.
Test: `a_list_hidden_by_a_route_or_still_restoring_is_saved_as_kept_not_empty`.

With the fixed build, the same steps: under the route the file still had `Search: "garnet"` (46), and
after Ctrl+Q and a restart the Search tab showed "garnet" with its result (47).

### PDF tab actions while its paper loads (PR #121 review, fifth round)

While a PDF tab's paper loads, or another paper's unsaved edits hold the form, the viewer already shows
the new PDF but the form still has the previous paper. Copy Link paired that previous paper with the
new PDF's attachment. Reproduced with the d38efae build (the 64 KiB blocker of the third round on "A
review of lithium metal anodes", then the garnet PDF tab, palette "Copy Link to Paper/Page"): the
clipboard had `paper://01a2331f-7b8f-…/attachment/01a2331f-95c8-…/page/1` — the review's paper ID with
garnet's attachment, a link `continue_open` rejects.

Fix: `shell::pdf::pdf_action_paper` decides what a PDF-tab action may use. Actions that only *name* the
PDF take the tab's paper (Copy Link now builds the link from the tab's paper and attachment; Cite
already acted on the tab's paper). Actions that *write* or use the loaded paper's annotation data run
only when the loaded paper (form and annotation history) is the tab's: Highlight, Add note (floating
toolbar, annotation bar, palette, vim `h`), Find / Annotate (the PDF Action Context), the annotation
bar's Note, Undo / Redo (buttons and ⌘Z / ⇧⌘Z in the pages), and — as the last line —
`ann_record`, through which every annotation create / update / delete / confirm / place goes.

Audit (everything the PDF tab enables): Copy Link — fixed (tab's paper); Cite, Open in Tab — tab's
paper (`papers = [pdf.paper]`), Edit — refused (`TargetChanged`) until the form shows it; Highlight /
Add note / Copy selected text, Find, Annotate, Place note — disabled (Action Context without a PDF);
selected-annotation bar (comment, colour, delete, place) — only for annotations of the tab's
attachment, which the other paper's list cannot contain; annotation Undo / Redo — disabled and refused
(they would have undone the *other* paper's change); sidebar — "Loading annotations…"; Save PDF… — the
viewer's attachment (no paper); Note tab's Show in PDF — the note's own paper; draft actions — the
tab's paper's draft. Open in Finder does not exist in this app. Test:
`a_pdf_tab_names_its_own_paper_and_writes_only_once_that_paper_is_loaded`.

In the app with the fixed build and the same blocker: Copy Link gave
`paper://01a2331f-7b84-…/attachment/01a2331f-95c8-…/page/1` (garnet's paper and attachment); a text
selection showed Highlight / Add note / Copy disabled and Cite enabled, Cite copied the garnet
citation, the annotation bar's Highlight / Note were disabled, vim `h` was refused (48, top). After
Discard edits the same selection enabled every action and the sidebar loaded (48, bottom). Copy
selected text is also disabled while the paper loads (it needs the PDF Action Context); the refusal
reads "Open a PDF first", the existing reason text, not a loading-specific one.

### Pending jumps and finds belong to their tab (PR #121 review, sixth round)

A page jump waiting for a PDF's pages was keyed by attachment only, so with two tabs on one PDF a
jump asked for in tab A (a link, an annotation, a hit) and still pending when the user switched to
the duplicate B was applied to B and recorded in B's page history. Now a jump is a
`shell::pdf::PendingJump` with the requesting tab: only that tab's viewer takes it, and if that tab
is left before its pages load the jump is written into its saved view (`PdfView::jump`, a step of
its page history), so it is still there when the user comes back. Every place that asks for a jump
goes through `request_jump` (the active PDF tab on that attachment, else nothing): open by link /
annotation / hit, first / last page right after opening, find results and find next / previous.

Audit of other per-attachment state: the PDF find (query, matches, current match) was also shared by
duplicate tabs and its first-match jump could land in B — it now records the tab it was started in;
switching to another tab (a duplicate included) resets it, and its jumps go only to that tab.
Search-hit / link opens waiting for attachments are cancelled by any navigation (unchanged). Saved
page, zoom, rotation and page history are per tab (`TabView`); the restore target lives in each tab's
own viewer. The outline is per document on purpose (same for both tabs). The selected annotation is
per paper (both tabs' sidebars show the same selection, a list selection, not a position). The
"focus the pages" flag after an open only moves keyboard focus. Test:
`a_pending_jump_belongs_to_the_tab_that_asked_even_on_a_duplicate`.

In the app (fixed build): garnet tab A at p. 1, Duplicate Tab B moved to p. 2 (49, top). From the
Library tab with the garnet paper selected, the palette's "Open paper:// Link" for p. 5 was run and
Ctrl+Tab sent in the same xdotool call: B still showed 2 / 6 (49, middle); back on A it showed 5 / 6
with page Back enabled (49, bottom); saved views A `page: 4, back: [0]`, B `page: 1`. Whether the jump
was applied in A before the switch or parked into A's view depends on timing and was not
distinguished; the pre-fix behaviour was not re-run in the app (the unit test covers the rule).

### Deferred page and page-history availability (PR #121 review, seventh round)

A PDF tab opened with a saved page keeps that page in its viewer (`restore_page`) until the pages
are laid out. Back / Forward took it as "the current page" before checking whether that side of the
history had an entry, so ⌥→ (or "Next Location in PDF") pressed in that window with an empty forward
side dropped the saved page and the tab opened at page 1. Now `PageHistory::step_from` consumes the
deferred page only when the step has a destination; otherwise it is left in place. The two commands
are also only available with a page on that side: `Requirement::PdfHistory { forward }` reads
`ActionContext::page_back` / `page_forward` (the active PDF tab's viewer), so the palette shows them
disabled with "No other location in this PDF's history yet" and the keys are refused, as the toolbar
arrows already were. Tests: `a_page_history_step_keeps_the_deferred_page_when_that_side_is_empty`,
`previous_and_next_location_are_available_only_with_a_page_on_that_side`.

Self-review of the whole M6-11 diff (`git diff origin/main...HEAD -- crates/`) for state consumed on
a path that then bails out, availability that does not match, async replies applied after the
context changed, and state keyed by attachment / paper that belongs to a tab. Fixed:

- The Back / Forward case above (state consumed, then bail-out; availability mismatch).
- Code that names "the page shown" read the viewer's laid-out page (0, i.e. page 1, until the first
  layout) while a saved page was still pending: Copy Link's page, the page of a new note / a note
  placed from a selection / the annotation-open fallback, the page counter and the action context
  summary, the sidebar's "Page" filter and the outline's current section. These now use
  `shown_page()` (the pending saved page if any, else the laid-out page).
- A search-hit / link open whose PDF tab could not be opened (tab strip full) still armed the
  "find this hit once the attachments arrive" state, so a later attachments reply could start a find
  and jump in whatever PDF tab was active. It now returns when the requested PDF is not the active tab.

Checked and left as is: the outline reply is applied only after the stale-reply check and keyed by
document; `PendingOpen` is cancelled by any navigation (third round); jumps are tab-bound (sixth
round); `jump_recorded` has no bail-out; vim `gg` / `G` and the page field go through the same jump
path; zoom / rotation changes before layout keep the pending page; the note tab's "Show in PDF" goes
through `request_jump`. Known and not changed in this round: J / K paging pressed before the first
layout is overridden by the saved page (fixed in the eighth round below); while a PDF tab's paper is
still loading, the PDF actions (page history and Find included) are disabled, as in the fifth round.

In the app (debug build, Xvfb, `lib.final`, garnet tab saved at page 5 with one Back entry and an
empty forward side): the app was started and ⌥→ sent 125 times during the first 4 s, starting as
soon as the window existed; the tab showed 5 / 6 with "Page 5 of 6" in view and the toolbar's
Forward arrow disabled. The palette filtered to "location" showed "Next Location in PDF" disabled
with "No other location in this PDF's history yet" and "Previous Location in PDF" enabled; after ⌥←
(to page 1) the palette showed the opposite. Whether any of the 125 key presses arrived before the
first layout was not observed directly; the pre-fix build was not re-run in the app (the unit test
covers the rule). Correction found in the eighth round: during that run an earlier instance of the
app (started by hand, not stopped by the driver's stop command) was still running on the same
display, so the ⌥→ presses and the palette check may have reached that older, already laid-out
window. The ⌥→ check was repeated with a single instance in the eighth round (below); the palette
availability result is still covered by `previous_and_next_location_are_available_only_with_a_page_on_that_side`.

### Page turns before the pages are laid out (PR #121 review, eighth round)

Next / Previous Page used before a reopened PDF tab's first render was lost: the toolbar enabled
Previous from the saved page (`shown_page()`), but the turn went to `Viewer::jump`, which scrolled a
pane with no pages and left the saved page in place, so the saved page was then restored; the
palette, the keymap and vim J / K also turned from `current_page()`, which is 0 before layout.

Option (a) of the review was taken: a page move made before the document's page count is known (or
while the saved page still waits for the first page) moves the deferred page instead. Option (b)
(refusing page turns until the count is known) would need another disabled reason threaded through
the toolbar, the palette, the keymap and vim for a window of well under a second, and still leave
the page field, outline, first / last and history steps with the same problem; (a) fixes all of them
in one place and keeps the inputs working. All page moves now go through `Viewer::jump`, which uses
`shell::pdf::move_page`: with the count known and nothing deferred it scrolls now (clamped);
otherwise it replaces the deferred page (clamped to the count when known, else to the saved-page
bound), applied once the pages are laid out. Turns go through `Viewer::turn` / `viewer_turn`
(`shell::pdf::turn_target` from `shown_page()`, not a history step): toolbar ‹ / ›, the palette and
keymap's Next / Previous Page, vim J / K. Recorded jumps (`jump_recorded`: page field, outline, first
/ last, vim gg / G, hits, finds, annotations, links) record from `shown_page()` and then use `jump`;
Back / Forward use `step_from` and then `jump`. Zoom and rotation keep a deferred page deferred
instead of scrolling to `current_page()`. No page-moving input reads `current_page()` now; it remains
only as the fallback of `shown_page()` (nothing deferred) and in zoom / rotation when nothing is
deferred. (There are no default arrow / PgUp / PgDn / Space bindings for page turns; a user keymap
binding to `pdf.next_page` / `pdf.previous_page` takes the same palette path. vim j / k scroll by
pixels and are not page moves.) Test: `a_page_turn_before_the_pages_are_laid_out_moves_the_deferred_page`.

In the app (debug build, Xvfb, `lib.final`, one instance, garnet tab saved at page 5): the app was
started and ‹ (Previous Page) clicked as soon as the PDF tab's toolbar was painted. The screenshot
taken right after the click showed "4 / …" (page count not known yet), no page drawn and "Reading
the outline…"; 8 s later the tab showed 4 / 6 with "Page 4 of 6" in view, and the saved session
then held `page: 3` (0-based). Before the fix the click would have been overridden by the saved page 5;
the pre-fix build was not re-run in the app. Repeat of the seventh-round check with a single
instance (saved page 4, empty forward side): a click on the pages and three ⌥→ sent as soon as the
toolbar was painted (the screenshot then showed 4 / 6 with no page drawn yet, so the count was known
but whether the saved page had been applied was not observed); 8 s later the tab showed 4 / 6 with
"Page 4 of 6" and Forward disabled.

## Memory and tab-switch time (the M6-2 / M6-3 methods)

`scripts/benchmarks/frame_timing.py` (#86's harness, release build, recorder `CM_FRAME_TIMING` + GPUI
`ZED_MEASUREMENTS`, private Xvfb 1400 × 900 with `VK_ICD_FILENAMES` set to the lavapipe ICD, xdotool,
nearest-rank quantiles), extended in this issue: after #86's PDF phases it opens 4 more corpus PDFs
through their `paper://` links (`pdf_tabs_open`, 5 PDF tabs + the Library tab) and presses ⌃Tab 12
times, 1.5 s apart (`tab_switch`), while `ps` samples the GUI and the papersd it started every 0.5 s
(the #30 / M6-2 RSS method; values 3 s after each step).

    VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
    python3 scripts/benchmarks/frame_timing.py --xvfb --papers 2000 --pdfs 20 --pages 20 --tabs 5 \
        --pdfium <pinned libpdfium.so> --out m611-tabs1

Library: the #30 generator, seed 30, 2,000 papers, 20 PDFs × 20 pages (not the 10,000 / 1,000 scale:
tab switching does not depend on the number of papers, and the run had to fit this session). Host:
4 vCPU Xeon 2.1 GHz, 16 GB, Docker, no GPU. GUI binary SHA-256 `debfcb5d…7e7b`, built from 953b7d2 plus
the two desktop edits committed right after in 96f435c (Tab in the PDF tab, jumps before layout); a no-op
`cargo build --release` of the final tree produced the same SHA-256. Raw files:
[ISSUE_94/frame-timing/linux-local-m611-tabs1/](ISSUE_94/frame-timing/linux-local-m611-tabs1/)
(`CARGO_TARGET_DIR` replaced by `<target>`).

RSS (MiB, `ps`; `rss.json` — its `total_rss_mib` field is `null` in this run because of a harness bug
fixed afterwards, so the totals below are the sums of the recorded GUI and papersd values):

| Step | GUI | papersd | Total |
|---|---:|---:|---:|
| Library list, no PDF | 162.1 | 17.1 | 179.2 |
| One PDF tab, first page | 179.3 | 28.5 | 207.8 |
| One PDF tab after J ×19, page jumps, wheel and j/k (all 20 pages rendered) | 245.2 | 29.0 | 274.2 |
| 5 PDF tabs open (4 more opened by link) | 222.8 | 29.0 | 251.8 |
| After 12 tab switches through all tabs | 223.1 | 29.0 | 252.1 |

Frames and spans ("app" = render → paint; "GPUI" = draw + present, lavapipe software rendering):

| Phase | app n | app p50 / p95 / max (ms) | >16.7 / >8.3 | GPUI p50 / p95 / max (ms) | spans (ms, p50 / p95 / max) |
|---|---:|---:|---:|---:|---|
| pdf_open (link → PDF tab) | 29 | 6.14 / 12.36 / 27.33 | 1 / 5 | 32.0 / 565.9 / 565.9 | input → first page 213.6; `pdf_first_page` 206.2; `tab_switch` 17.1 |
| page_turn_forward (J ×19) | 38 | 3.84 / 10.81 / 11.18 | 0 / 12 | 39.3 / 46.7 / 48.3 | `page_turn` n=19 9.9 / 18.8 / 18.8 |
| page_jump (page field ×8) | 66 | 2.89 / 16.43 / 20.73 | 3 / 16 | 37.1 / 66.9 / 69.5 | `page_turn` n=8 157.2 / 196.6 / 196.6 |
| pdf_wheel | 205 | 3.09 / 4.26 / 11.72 | 0 / 2 | 31.8 / 37.1 / 47.9 | — |
| pdf_tabs_open (4 links) | 98 | 4.48 / 12.57 / 24.77 | 2 / 12 | 35.3 / 57.0 / 59.5 | `pdf_first_page` n=4 143.0 / 152.2 / 152.2; `tab_switch` n=4 10.7 / 15.7 / 15.7 |
| **tab_switch (⌃Tab ×12)** | 65 | 5.85 / 9.68 / 27.44 | 2 / 8 | 29.6 / 45.5 / 52.1 | **`tab_switch` n=12 18.1 / 36.6 / 36.6**; `pdf_first_page` n=10 115.3 / 174.1 / 174.1 |

Reading:

- **Memory does not grow with PDF tabs.** Five open PDF tabs (251.8 MiB) use less than one PDF tab
  after paging through all its pages (274.2 MiB): when a tab is left its viewer and page images go,
  and each newly shown tab holds only its visible pages. Switching through all tabs twelve times
  changed nothing (252.1). All values are below the #83 / #85 350 MB "one PDF open" bound; not like
  for like with #85's 263.4 MiB (10,000-paper library, other host load).
- **Tab switch:** the first frame of the new tab arrives 18 ms (p50) / 37 ms (p95) after the key (the
  span includes waiting for the next frame); the frames themselves are within the 60 Hz budget at p95
  (9.7 ms). Returning to a PDF tab renders its pages again: first page 115 ms (p50) / 174 ms (p95),
  the price of freeing inactive tabs (criterion 8). Switches to the Library tab and from PDF to PDF are
  mixed in these numbers (12 switches over 6 tabs).
- No baseline: tab switching did not exist before this issue (#86 recorded it as "not measured, M6-11").
- `page_jump` page turns (157 / 197 ms) and present times are of the same kind as #86's (lavapipe CPU
  rasterising; a jump to an unrendered page waits for PDFium); not changed by this issue.

## Not verified here

- macOS and a real GPU / display: only Linux under Xvfb with lavapipe; the harness was not run on the
  macOS runner (its Quartz driver got ⌃Tab and ⌘⇧↩ in this issue but was not exercised).
- The 10,000-paper / 1,000-PDF scale of #30 for the tab measurements (2,000 / 20 × 20 used).
- An attachment removed **while** its PDF tab is open (the "This PDF is no longer attached" state): no
  operation in the app removes an attachment; only the restore path (deleted while the app was
  stopped) was run.
- Focus ring on outline rows reached with Tab: the row was focused (↩ jumped) but no ring was seen in
  the screenshot.
- Rotation and fit-page saved per tab (unit tests only; the GUI run used fit width).
- An outline whose read fails (shown as "This PDF has no outline" rather than an error) and outlines
  in encrypted or damaged PDFs (covered only by the loop case in `outline_runtime`).
- Screen readers, IME, drag-and-drop of tabs (M6-19), high-DPI scaling.
- A `ui-session.json` written by this build read by an older build: with PDF state or `views` it falls
  back to the default window (`deny_unknown_fields`, ADR §6.5); reasoned, not run.
- Split View (M6-12) — out of scope; only the contract was kept.
