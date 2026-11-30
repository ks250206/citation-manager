# #92 M6-9: Universal Add — one dialog for DOIs, links, titles, BibTeX, RIS, PDFs and folders — validation

Design: [application-shell ADR §19](../ADR/application-shell.md#19-m6-992universal-add) (keys in
[desktop-commands-keymap](../ADR/desktop-commands-keymap.md#92-add-papers-universal-add), pasted-text
limit in [bibliography-exchange](../ADR/bibliography-exchange.md#recovery-and-resource-policy)).
Screenshots: [ISSUE_92/](ISSUE_92/).

## What changed

- **One dialog, "Add Papers".** The header ＋ Add, the toolbar's Add (nothing selected), ⇧⌘N
  (Ctrl+Shift+N on Linux) and the palette's "Add Papers…" open it. It has one field, a drop area
  with "Choose files…" / "Choose folder…", a line saying what the input is, the destination
  (Collection combobox and tag chips with "+ Tag") and the main button, which changes with the input:
  Fetch metadata / Fetch N DOIs, Add paper / Add N papers, Add N PDFs… / Add folder…. "Enter details
  manually…" opens the New paper form (⌘N, unchanged) filled with the title, DOI or link.
- **Classification** (`cm_desktop::universal_add`, GPUI-free): DOIs in every spelling the core
  normalizer accepts (bare, `doi:`, doi.org / dx.doi.org links), DOIs in publisher link paths, arXiv
  IDs and abs / pdf links (looked up as arXiv's DataCite DOI `10.48550/arXiv.<id>`, the arXiv ID kept as
  an external ID), lists of up to 20 DOIs, BibTeX and RIS with entry counts, titles (1–3 lines, ≤ 500
  characters), web links without a DOI (never fetched), and refusals with a reason (no words, prose,
  control characters, other URL schemes, more than 20 DOIs, more than 1 MiB).
- **Routing and settling:** a DOI is looked up only on Fetch; a title, the fetched DOIs and pasted or
  dropped BibTeX / RIS become an #33 preview with the chosen destination. `settle` saves it at once
  (Create for every row, the existing commit) when no row is a duplicate (exact or possible), repeated,
  or in error, no record was rejected and everything fits in one batch; otherwise the existing Import
  review opens with a banner saying why. PDFs and folders go to the existing PDF inspection with the
  chosen destination. After a save: a toast with Undo (moves the new papers to Trash).
- **Clipboard:** read only by the field's own paste (⌘V). A paste with line breaks or longer than 300
  bytes is kept as a block (first 6 lines shown) instead of being joined into the one-line field
  (`TextInput::block_paste`, `PastedBlock`; no other field changes).
- **Drag and drop:** the whole dialog accepts PDFs, one folder, or one .bib / .ris file and highlights
  while dragging. The Inspector's "Drop PDFs as new papers" became "Drop files to add papers" and opens
  the dialog with what was dropped.
- **IPC (additive):** `ImportRequestUi::ParseText { text, format }` parses pasted BibTeX / RIS (≤ 1 MiB,
  `MAX_PARSE_TEXT_BYTES`) into the same retained parse as `Parse`, authorised as `ImportParseFile`.
  `cm_protocol::exchange` re-exports `normalize_doi` and the provider outcome types. No storage,
  migration or protocol-version change.

### Behaviour that changed on purpose

| Before | Now | Why |
|---|---|---|
| ＋ Add opened a menu: New paper, Add paper by DOI…, Add PDFs…, Import BibTeX…, Import RIS… | ＋ Add (and the toolbar's Add, ⇧⌘N, the palette) opens Add Papers; the menu is gone | #92: one entrance |
| `add.menu` "Add…" (the menu) | Same ID, "Add Papers…", bound to ⇧⌘N | ID kept so keymaps stay valid |
| "Add Paper by DOI" focused the Inspector's DOI field | "Add Paper by DOI…" opens Add Papers | Same |
| "Import BibTeX…" / "Import RIS…" opened a file picker and went straight to Import review | They open Add Papers and the file picker; a clean file is saved at once, anything else goes to Import review | #92 criteria 5 and 6 |
| `view.pdfs` "Add PDFs" | "Go to Add PDFs" (the PDF inspection / attach screen) | "Add Papers…" is the place to start; ranks first for "add" |
| Inspector "Drop PDFs as new papers" started a PDF inspection | "Drop files to add papers" opens Add Papers with the files | #92 criterion 7 |
| BibTeX / RIS batches and PDF registrations went to the list's destination at the time of each preview | To the destination chosen when they were added | #92 criterion 4 |
| A bibliography whose every batch was done stayed "paused" when another import started, and was reported as "stopped at N / N" | Not kept, not reported | Seen in the run below (a finished paste showed as waiting) |
| Toast Undo of one Trash / Restore of the paper the Inspector shows reloaded it through the bulk path | Uses the Inspector's own Trash / Restore | The bulk path re-read a paper that had just left the list (error in the status bar) |
| Empty list: "Add one from the Add menu (new paper: ⌘N, DOI, PDFs, BibTeX/RIS)…" | "Add papers with Add (⇧⌘N: a DOI, link, title, BibTeX/RIS or PDFs; new paper by hand: ⌘N)…" | The menu is gone |

Tests changed for these (in `crates/desktop/tests`): `components` — the #90 key slice now ends
before the new #92 key, and a new assertion checks ⇧⌘N → `AddPapers` and that ⌘N stays New paper;
`contextual_actions::every_entry_point_runs_the_same_invocation` — 7 contextual actions with a
shortcut (Add now has ⇧⌘N), was 6; `import_flow_state::review_tab_needs_attention_only_for_pending_or_paused_reviews`
— extended for finished bibliographies. No other existing test changed.

## Automated

| Area | Test (`crates/desktop/tests/universal_add.rs` unless named) |
|---|---|
| DOI forms: bare, `doi:`, `DOI: `, doi.org / dx.doi.org / www.doi.org links, `<…>.`, case, percent-escapes; non-DOIs | `doi_forms_are_recognised_and_normalised` |
| Publisher links with a DOI (`/doi/`, `/doi/full/`, `/pdf/`, `.pdf`, `/full`), arXiv IDs and links (versions, old style), a bare number, links without a DOI, other schemes | `links_with_a_doi_or_an_arxiv_id_are_looked_up_others_are_not_fetched` |
| Several DOIs: lines, spaces, commas, dedupe, ≤ 20, a DOI inside prose | `several_dois_are_one_fetch_deduplicated_and_bounded` |
| BibTeX / RIS: entry counts, `@comment` / `@string` / `@preamble`, indented `@InProceedings(`, BOM and CRLF, an address in a title | `bibtex_and_ris_are_recognised_with_their_entry_counts` |
| Titles (whitespace, two lines, Japanese) vs. empty, whitespace, symbols, digits, control characters, prose, too long | `plain_text_is_a_title_and_garbage_is_refused_with_a_reason` |
| Very large pastes: > 1 MiB refused without scanning; just under is classified | `very_large_pastes_are_refused_without_being_scanned` |
| Block pastes and their preview lines | `pastes_with_lines_or_of_some_length_are_kept_as_blocks` |
| Drops: PDFs, folder, .bib / .ris; refusals for other files, mixed kinds, two folders, two bibliographies | `drops_route_pdfs_a_folder_or_one_bibliography_file` |
| Lookup failure reasons: offline (network / timeout), not found, rate limit with wait, HTTP, service down, invalid | `lookup_failures_say_why_offline_included` |
| A fetch of several DOIs: order, drafts, failures, arXiv ID kept, late replies ignored | `a_fetch_of_several_dois_collects_drafts_and_failures_in_order` |
| Settle: clean (warnings allowed) → Create all; exact / possible / repeated / error rows, rejected records, more batches, empty → review with its sentence | `clean_previews_are_saved_and_duplicates_or_problems_open_the_review` |
| Toast text, manual / link drafts, the detection lines | `texts_and_drafts_for_the_other_choices` |
| Collection list order and paths, cycles in stored data | `the_collection_list_puts_parents_before_children_with_their_paths` |
| `ParseText` with the real worker: BibTeX and RIS text, clean paste settles to Create and commits, a duplicate (DOI in another case) settles to review, > 1 MiB refused and the retained parse dropped | `cm-daemon` `mixed_import_review::pasted_bibliography_text_is_parsed_like_a_file_and_settles_or_reviews` |
| Finished bibliographies are not paused or reported as stopped | `import_flow_state::review_tab_needs_attention_only_for_pending_or_paused_reviews` |
| ⇧⌘N registered last, no duplicate keys, every key's command registered | `components::bindings_table_registers_exactly_the_keys_the_host_bound_before`, `components::every_command_a_key_names_is_registered` |
| Every GPUI binding parses; every contextual action connected | `native::tests::every_key_binding_parses_on_this_platform`, `native::actions_ui::tests::every_contextual_action_is_connected_or_deferred` (native lane) |

## In the running app (Linux, Xvfb)

Setup: Xvfb 1320 × 860 × 24, Mesa lavapipe, IBM Plex Sans; debug build of this branch
(`citation-manager`, `papersd`, `papers` in a `bin/` directory with the pinned PDFium in
`lib/citation-manager/`). New library seeded with 6 fictional BibTeX records (`papers import`, DOIs
under the 10.5555 test prefix); collections "Reading list" and "Thesis" and tags #battery and #ml
created in the Settings tab (not shown: that page names the private settings path). Driven with
xdotool; text put on the clipboard with `xclip` and pasted with Ctrl+V; file drops sent by a small XDND
drag source (python-xlib) over the dialog, files under a neutral `/srv/cm-demo/` directory. Real
network lookups went to Crossref / DataCite through the sandbox's HTTPS proxy (public DOIs
10.1038/nphys1170 and arXiv 1706.03762). "Offline" ran the app and its `papersd` in a network
namespace without any interface (`unshare -n`). Every result below was checked on its screenshot; no
screenshot shows a private path.

### Opening, the clipboard, a title (minimal steps)

| Step | Result | Screenshot |
|---|---|---|
| Clipboard holds `10.1038/nphys1170`; in "Reading list" press Ctrl+Shift+N | Add Papers opens with an empty field (the clipboard is not read; `xclip -o` still returns the DOI), Collection: Reading list, Add disabled | [01](ISSUE_92/01-open-empty-clipboard-not-read.png) |
| Type a title | "A title. It is added as a new paper with this title; nothing is fetched…", button "Add paper" | [02](ISSUE_92/02-title-detected.png) |
| ↩ | Saved without any other step: toast "Added “…” to Reading list" with Undo, the paper selected and shown | [03](ISSUE_92/03-title-saved-toast.png) |
| Undo | The paper moves to Trash ("Paper (in Trash)", Restore), no error in the status bar | [04](ISSUE_92/04-undo-moved-to-trash.png) |
| Paste a Japanese title, ↩ | Detected as a title and saved | [23](ISSUE_92/23-japanese-title.png) [24](ISSUE_92/24-japanese-title-saved.png) |
| Type the title of a seeded paper, ↩ | Not saved: Import review opens with "From Add Papers: 1 entry may already be in the library…" | [25](ISSUE_92/25-same-title-possible-duplicate-review.png) |

### DOIs and links (network only on Fetch)

| Step | Result | Screenshot |
|---|---|---|
| Paste `https://doi.org/10.1038/nphys1170` | "DOI 10.1038/nphys1170. Nothing is fetched until you press Fetch metadata…"; status bar "Local only" | [05](ISSUE_92/05-doi-pasted-nothing-fetched.png) |
| ↩ (Fetch) | "Fetching metadata for 10.1038/nphys1170 from Crossref / DataCite…", Stop button, status bar "Network: DOI lookup" | [06](ISSUE_92/06-doi-fetching.png) |
| Reply | "Measured measurement" (2009, Nature Physics) saved to Reading list at once, toast | [07](ISSUE_92/07-doi-fetched-and-saved.png) |
| Same DOI again as `doi:10.1038/NPHYS1170`, Fetch | Import review (the existing screen) with "From Add Papers: 1 entry is already in the library…"; Create disabled, Merge / Skip offered | [08](ISSUE_92/08-duplicate-opens-import-review.png) |
| Explicit Skip, Commit reviewed batch | "Import saved: 0 created, 0 merged, 1 skipped" | [09](ISSUE_92/09-review-skip-committed.png) |
| Paste an arXiv abs link and a non-existent DOI (two lines) | Kept as a block; "2 DOIs…", "Fetch 2 DOIs" | [10](ISSUE_92/10-two-dois-arxiv-link.png) |
| Fetch | "Attention Is All You Need" saved (DOI 10.48550/arxiv.1706.03762; `papers show` lists the external IDs doi and arxiv 1706.03762); the dialog stays with "1 of 2 DOIs could not be fetched: … No record … at Crossref or DataCite" and only the failed DOI left in the field | [11](ISSUE_92/11-partial-saved-failed-doi-kept.png) |
| Paste `https://www.example.org/lab/papers/interphase-overview` | "A web link without a DOI. Web pages are not fetched…", Add disabled, "Create with this link…" offered | [20](ISSUE_92/20-link-without-doi-not-fetched.png) |
| Create with this link… | New paper form with the URL filled (an unsaved new-paper draft) | [26](ISSUE_92/26-create-with-link-prefills-url.png) |

### BibTeX and RIS text, collection and tags

| Step | Result | Screenshot |
|---|---|---|
| Paste 3 BibTeX entries | Block with the first 6 lines and "… 12 more lines", "BibTeX · 3 entries. Read locally; nothing is fetched.", "Add 3 papers" | [12](ISSUE_92/12-bibtex-block-pasted.png) |
| + Tag → #battery | The list stays open with #battery checked; Esc closes only the list | [13](ISSUE_92/13-tag-list-battery-checked.png) [14](ISSUE_92/14-tag-chip-and-add-3.png) |
| Add 3 papers | "Added 3 papers to Reading list"; #battery in the navigation shows exactly those 3 | [15](ISSUE_92/15-three-saved-with-tag.png) [16](ISSUE_92/16-tag-filter-shows-the-three.png) |
| Paste 2 RIS records, ↩ | "RIS · 2 entries", saved ("Added 2 papers to Reading list") | [17](ISSUE_92/17-ris-pasted.png) [18](ISSUE_92/18-ris-saved.png) |
| After a clean one-entry paste, paste BibTeX with a seeded paper's DOI (as a doi.org link, other case) and a new entry | Import review with "1 entry is already in the library…", both rows to decide; no stale "Previous bibliography stopped" line | [19](ISSUE_92/19-bibtex-duplicate-opens-review.png) |
| Paste `%%%% ---- 1234` | "Not a DOI, link, title, BibTeX or RIS: a title needs words.", Add disabled | [21](ISSUE_92/21-garbage-refused.png) |
| Paste 1.1 MB of BibTeX | "Too large to paste (1075 KiB, at most 1024 KiB). Save it as a .bib or .ris file and drop the file here.", the dialog stays responsive | [22](ISSUE_92/22-too-large-refused.png) |

### Drag and drop, PDFs and folders

| Step | Result | Screenshot |
|---|---|---|
| Drag two PDFs over the dialog (held) | The drop area is highlighted | [30](ISSUE_92/30-drag-over-highlight.png) |
| Drop, choose Collection: Thesis | "anode-study.pdf, cathode-notes.pdf", "2 PDFs: read locally. Each PDF's metadata is checked and reviewed before it is saved.", "Add 2 PDFs…" | [31](ISSUE_92/31-two-pdfs-dropped-thesis.png) |
| Add 2 PDFs… | The existing Add PDFs screen inspects both files | [32](ISSUE_92/32-pdfs-handed-to-pdf-inspection.png) |
| Preview registration of the first | Import review shows "Fixed destination: collection Thesis" (the list shown is Reading list) | [33](ISSUE_92/33-pdf-preview-keeps-chosen-destination.png) |
| Create, Commit | Attachment saved; Thesis lists the paper with its PDF | [34](ISSUE_92/34-pdf-registered.png) [35](ISSUE_92/35-thesis-has-the-pdf-paper.png) |
| Drop a folder | "scans", "Include subfolders", "Add folder…" | [36](ISSUE_92/36-folder-dropped.png) |
| Drop a PDF and a .ris together | "Drop one kind at a time (1 PDF and 1 bibliography file)…", Add disabled | [37](ISSUE_92/37-mixed-drop-refused.png) |
| Drop a .docx | "meeting-notes.docx: only PDFs, folders and .bib / .ris files can be added." | [38](ISSUE_92/38-other-file-refused.png) |
| Drop a .ris file in Thesis; open the Collection list | "RIS file: read locally…", list None / Reading list / Thesis (checked) | [39](ISSUE_92/39-ris-file-and-collection-list.png) |
| Add papers | "Added 2 papers to Thesis", both listed in Thesis | [40](ISSUE_92/40-ris-file-saved-to-thesis.png) |
| Drop a PDF on the Inspector's "Drop files to add papers" | Add Papers opens with the PDF and "Add 1 PDF…" | [41](ISSUE_92/41-inspector-drop-opens-add-papers.png) |
| Esc | Closed, nothing added | [42](ISSUE_92/42-esc-closes-nothing-added.png) |

### Other entrances

| Step | Result | Screenshot |
|---|---|---|
| Palette, type "add" | "Add Papers… Ctrl+Shift+N" first, then "Add Paper by DOI…"; "Go to Add PDFs" below | [43](ISSUE_92/43-palette-add-papers-first.png) |
| Header ＋ Add | Opens Add Papers | [44](ISSUE_92/44-header-add-opens-dialog.png) |
| Palette "Import BibTeX…" | Opens Add Papers and asks for the file picker; Xvfb has no file chooser service, so the dialog says "The file picker could not open. Drop the files here instead." | [45](ISSUE_92/45-import-bibtex-command-opens-dialog.png) |

### Dark

The block, the tag list and chip, the save, a refusal, the drag highlight and a dropped folder in
Dark ([46](ISSUE_92/46-dark-bibtex-block-and-tag-list.png), [47](ISSUE_92/47-dark-tag-chip-ready.png),
[48](ISSUE_92/48-dark-two-saved.png), [49](ISSUE_92/49-dark-refusal.png),
[50](ISSUE_92/50-dark-drag-over.png), [51](ISSUE_92/51-dark-folder-dropped.png)). pass.

### Offline

| Step | Result | Screenshot |
|---|---|---|
| App and `papersd` without network; Fetch `https://doi.org/10.1038/nature14539` (not cached) | "Could not reach Crossref or DataCite for 10.1038/nature14539 (Crossref: network error, DataCite: network error). You may be offline. Nothing was saved; retry when connected, or enter the details manually." | [60](ISSUE_92/60-offline-fetch-says-why.png) |
| Enter details manually… | New paper form with the DOI filled | [61](ISSUE_92/61-offline-enter-manually-keeps-doi.png) |
| A title while offline | Saved locally as usual | [62](ISSUE_92/62-offline-title-still-saved-locally.png) |

### Not verified here

- The native file pickers ("Choose files…", "Choose folder…", Import BibTeX… / RIS…): Xvfb has no
  xdg-desktop-portal, so the picker reports an error (shown in 45). The paths a picker returns take the
  same code path as a drop (`add_set_paths`), which was exercised with real drops.
- Drops from a real file manager: the drops were sent by a minimal XDND source over GPUI's X11 target
  (the same `ExternalPaths` events); Wayland and macOS drops were not run.
- Rate-limit and HTTP-error reasons from the providers were not provoked against the real services
  (unit tests with provider outcomes); "service not running" likewise.
- IME composition in the dialog's field (no IME in Xvfb); Japanese text was pasted.
- A bibliography larger than one batch (100 entries) going to Import review because of its size is
  covered by `settle` unit tests, not by a GUI run.
- macOS was not run.
