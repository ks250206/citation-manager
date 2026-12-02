# #52: headless desktop commands and JSON keymap

Status: accepted for the additive child #52 of #16. Base: `9e7e66e3e284a047096eae0707b823233206fe8c`.
This implements the pure portion of DESIGN §11.2–3; it does not change existing M1 handlers.
#16 still depends on #15 and remains open. #34 is HELD; #23/#25 gates remain closed.

## Ownership and contracts

`desktop::commands` owns descriptions and UI availability; `desktop::keymap` owns schema,
validation and deterministic resolution. Neither opens files, dispatches commands, registers GPUI
handlers, persists settings, nor calls a service. Only additive module registration and the existing
pinned serde/serde_json dependency edges are shared. Native views, service_client, settings I/O,
protocol, daemon, storage and SQL are untouched.

`CommandRegistry::register(Command)` permits feature-owned descriptors with dotted ASCII IDs,
Unicode titles/descriptions, and a small resource requirement. Duplicate/invalid IDs return
`RegistryError` and leave existing entries intact. The registry is deliberately not a complete
product-wide command enumeration. Future features add descriptors in their own modules; changing
shared meanings requires the existing CONTRIBUTING contract process.

`CommandContext` supplies connected handler IDs, library readiness, selection and busy state.
Its default has no connected handlers. Ui commands need a handler; library commands also require
a ready/non-busy library; selection commands also require selection. This is presentation availability,
**never** a grant, permission check, import approval or service authorization. Merely recognizing an
ID does not connect a handler. Host-reported connection does not enable a Deferred descriptor.
A match returns its current availability and is still only a request. #16 must recheck at dispatch
and use the existing reviewed import workflow; later service authorization belongs to #25/#26.

Known M1 descriptors (library/import dispatch ownership stays with #16):

| IDs | Resource requirement / meaning |
|---|---|
| `library.select_next`, `library.select_previous`, `library.select_first`, `library.select_last` | Ready library, navigate visible library/search rows |
| `paper.open`, `citation.copy` | Selection; open paper details, copy its citation |
| `paper.new`, `paper.save` | Ready library; manual draft/create/save |
| `paper.add_by_doi`, `import.bibliography` | Ready library; request DOI or BibTeX/RIS preview and explicit review |
| `search.focus`, `focus.restore`, `palette.open` | Connected UI handler; library search field, navigation focus, palette |

All are disconnected until the host explicitly connects them. Even palette.open/citation.copy do
not claim a palette/clipboard implementation exists here. `paper.open` means paper details; it does
not claim a PDF viewer is available. The small `commands::deferred` provider holds only known
design examples, with an issue and disabled reason, until their owner connects them. Every former
placeholder is connected now; #107 (M6-17) registered one new one, because the PDF toolbar names
Split before Split View exists:

| ID | Connecting owner | Reason |
|---|---|---|
| `pdf.split` | #95 (M6-12) | "Split View arrives with M6-12" — shown disabled with this reason, never runs |

`pdf.save` was connected by #20: `commands::pdf_export` registers "Save Current PDF…"
(Selection requirement) and the native host dispatches it ([pdf-export](pdf-export.md)).
`pdf.highlight_selection`, `pdf.show_annotations` and `search.full_text` were connected by #21:
`commands::pdf` registers them with the other PDF navigation/find/link commands.
`api.open_settings` was connected by #26: `commands::api` registers it with
`api.new_token` and `api.new_mcp_profile` (UI requirement).
#90 (M6-7) added `commands::search` for the unified search box: `search.run`, the four
`search.target_*`, `search.add_filter`, `search.history`, `search.clear_history` and the results
keys `search.next_hit` / `previous_hit` / `open_hit` / `expand_hit` / `collapse_hit` (fixed keys
in the `SearchResults` and `SearchBox` GPUI contexts only, never in a text input's own context).
`search.focus` now focuses that box (papers, PDF text and notes), and `search.full_text` focuses
it with the target All ([application-shell §18](application-shell.md)).

The connecting feature removes/replaces its placeholder through the normal module integration;
registration cannot overwrite another descriptor. PDF navigation/search/annotations are #21,
PDF export #20 and API settings #26. No speculative PDF/tool ID list or auth semantics are frozen.

## Version 1 schema

The complete document replaces the keymap; it is not a patch or a merge with defaults:

```json
{
  "version": 1,
  "bindings": [
    {"context": "library", "mode": "normal", "keys": ["g", "g"], "command": "library.select_first"},
    {"context": "search", "mode": "normal", "keys": ["/"], "command": "search.focus"},
    {"context": "library", "mode": "vim_off", "keys": ["Cmd+k"], "command": "palette.open"}
  ]
}
```

- All fields are required. Unknown/duplicate JSON object fields, invalid UTF-8, malformed/trailing
  JSON, unknown context/mode and non-integer versions reject the document.
- `context`: exactly `library` or `search`. No implicit global-context precedence.
- `mode`: exactly `normal`, `insert` or `vim_off`. Host selects one effective mode; Vim OFF is
  explicit, not an alias for Normal. Context and mode scopes are disjoint.
- `keys`: 1–4 abstract event tokens, not concatenated text (`["g","g"]`, not `["gg"]`).
  A token is at most 32 UTF-8 bytes and ASCII. Letters are case-sensitive (`g`/`G`).
  Printable ASCII characters, `Space`, `Plus`, `Enter`, `Esc`, `Tab`, `Backspace`, `Delete`,
  `Up`, `Down`, `Left`, `Right`, `Home`, `End`, `PageUp`, `PageDown` are supported.
  Modifiers `Cmd`, `Ctrl`, `Alt`, `Shift` use `+`; duplicates reject. Order normalizes, so
  `Cmd+Ctrl+k` conflicts with `Ctrl+Cmd+k`. Modified letters must be lowercase with explicit
  Shift (`Cmd+Shift+k`); bare shifted characters are literal (`G`, not `Shift+g`).
  Explicit Shift with printable non-letters (including named `Plus`) rejects; use the
  resulting literal instead (`Cmd+?`, not `Cmd+Shift+/`). This avoids layout-dependent
  aliases hiding collisions. The plus character itself is spelled `Plus` because `+`
  separates modifiers (`Cmd+Plus`); the native adapter must use this spelling. When a
  platform reports Shift together with an unshifted non-letter key, the adapter uses the produced
  character instead (`Cmd+?`, `Cmd+Plus`); without a produced character it does not
  guess a layout and the event does not match.
  `⌘K` is display notation, represented by `Cmd+k` in JSON. Unicode text is not a shortcut token.
- `command` must exactly match a registered descriptor; a known disabled command is valid.
- At most 64 KiB input, 256 bindings, nesting depth 8 (root counts as 1). The byte cap runs before
  parsing; an escape-aware structural scan enforces depth before serde recursion/allocation.
  Array and string allocation is bounded by total input bytes; binding/sequence limits then apply.
- Duplicate sequences, including different commands bound to the same sequence, reject. Either
  ordering of a strict prefix (`g` and `gg`) in the same context **and mode** rejects. Siblings
  (`gg` and `gt`) and the same key in disjoint scopes are valid. No ambiguous delayed dispatch.
- `UnreachableBinding` rejects a non-Cmd/Ctrl key anywhere in an Insert/VimOff sequence,
  and unmodified `Esc` after a sequence's first key in any mode. The resolver necessarily
  passes through or cancels these events, so accepting such bindings would be misleading.
  Modified `Ctrl+Esc` and Normal sequences beginning with `Esc` remain valid.
- `Diagnostic` has a code, schema path, optional related binding index and JSON line/column.
  Paths never include user contents; at most 64 diagnostics are returned. Validation reports a
  bounded set, not every possible error. Syntax/schema errors stop before semantic checks.

`Keymap::parse` returns only a completely validated immutable keymap or diagnostics. There is no
partly applied map. `load_or_default` returns `LoadedKeymap {source: User|Defaults, diagnostics, keymap}`.
Every rejected user document gets the same validated built-in defaults and explicit diagnostics.
If the registry cannot validate those defaults, `DefaultKeymapError` includes both failures; it does
not panic, invent missing commands or silently erase defaults. A valid empty binding list deliberately
unbinds everything and remains `User`. No setting file path, save format/migration, or filesystem
persistence policy is implemented.

The checked-in `keymap/default.json` is version 1: in Library/Search Normal, `j`, `k`, `gg`, `G`,
`Enter`, `/`, `y`, `Esc` request next/previous/first/last/open/search/copy/restore-focus. `Cmd+k`
requests the palette in all three modes, subject to editing/IME priority below. This file uses the
same parser/validation as user input.

## Input policy and finite resolution

`InputState` is supplied per event, with context, effective mode, editing flag and IME composing
flag. One `KeyResolver` belongs to one focus owner and owns its immutable keymap. No keymap
operation mutates host focus or mode. In particular, resolving `/` merely requests search focus;
#16 changes to Insert after it successfully focuses the field. The editor's own Escape handling
ends editing/changes to Normal, resets the resolver and restores focus; this layer does not steal
that editor event. Mode transitions are data supplied on the next event, not simulated focus proof.

1. Editing **or** IME composing: return PassThrough for every key, including Enter, Escape and
   Cmd/Ctrl shortcuts, and clear pending state. This conservative policy lets native editing/IME
   handlers decide. A disabled command cannot bypass this rule.
2. Insert/VimOff: also pass through every non-Cmd/Ctrl event, including navigation/deletion keys,
   Alt dead-key input and unmodified characters. Even valid custom bindings cannot override this.
   Cmd/Ctrl shortcuts may resolve when neither editing nor composing. Vim OFF never enables the
   Normal `j/k/gg/G` layer. Actual text controls must report editing even if Vim is OFF.
3. A changed InputState, explicit reset, 1,000 ms inactivity or backwards monotonic time drops the
   prefix. Each event has caller-supplied monotonic milliseconds; no threads/timers are spawned.
   An expired prefix is logically dropped before the next event; the host resets/hides any pending
   indicator on its own timer. At most four keys can be pending/matched.
4. In navigation Normal, Escape with a prefix returns Cancelled and clears it. Without a prefix,
   it follows the map (`focus.restore` in defaults). A mismatch drops the prefix and retries only
   the current event as a fresh sequence; an unknown event passes through. Earlier prefix events
   are not replayed. Completion returns Command with fresh availability, then clears state.

#16 must translate real platform/layout events to canonical tokens; for an unsupported event or
Unicode text event it must pass through and reset. It must reset on **every** focus loss/change,
mouse navigation, successful focus/mode transition, map replacement, and cancellation, even if no
key event occurred during that transition. Recreate the resolver to replace its map. Calling code
must not consume PassThrough or execute disabled Command results. Auto-repeat/layout behavior,
accessibility and multi-window routing require native acceptance by that connecting feature.

## Integration still owned by #16

After #15 acceptance and normal main integration, connect library/import and navigation handlers
through their host; add palette UI/fuzzy matching/MRU/shortcut display and settings I/O separately.
Revalidate persisted bytes with this parser, expose diagnostics/fallback to the user, report true
editing/composition/focus state, and preserve native editing and mouse behavior. The #52 tests
prove only the supplied-data policy and finite resolver, not real GPUI focus, event bubbling,
keyboard layouts, IME composition, macOS behavior or clipboard behavior. No UI was launched for
this child. See [#52 evidence](../validation/ISSUE_52.md). No #15/#16 acceptance box is completed here.

## #16: native dispatch, Command Palette and persistence

`desktop::palette` (framework-free) ranks every registered descriptor by a case-insensitive
subsequence score over the title (word starts and contiguous runs weigh more), falling back to
the dotted ID below any title match. An empty query lists recent commands first. `record` keeps a
most-recent-first history of at most 16 registered IDs. Ranking never executes anything.

`commands::workbench` is an additive provider for the #15 workbench (screens, filters, Trash,
reading layout, export entry, Vim toggle, keymap reload/copy). The native host connects every
library and workbench ID through one `run_command`, which rechecks availability before running.
Deferred descriptors remain disabled and show their issue in the palette (#20, #21 and #26 connected theirs;
#107 registered `pdf.split` for #95).

Keys: platform shortcuts (⌘ on macOS, Ctrl on Linux) are GPUI bindings — ⌘K palette, ⌘N/⌘S/⌘F,
⌘1–⌘4 / ⌘, / ⇧⌘I places and the #106 shell keys (application-shell ADR §7), ↑↓/↩/Esc in the
table. Keys the bindings do not consume in the table go through
`KeyResolver` with `KeyStroke::from_platform` (primary modifier → `Cmd`, produced character for
unmodified printable input). Vim off uses mode `vim_off`, so plain letters pass through. Text
inputs are never routed through the resolver; their ↩ submits only outside IME composition.

Persistence: `Settings` gains `vim` (default on) and `recent_commands` (≤16 dotted IDs); both are
`serde(default)`, so earlier settings files keep loading. The worker reads an optional private
(0600, ≤64 KiB) `keymap.json` beside the settings file and returns the bytes; the desktop validates
the whole document and falls back to the defaults with diagnostics shown in Organize & export ›
Keyboard. "Copy Default Keymap JSON" puts the built-in document on the clipboard as a template.
The `Cmd` token in keymap files means the platform primary modifier.

## #84: list commands, table keys and popup menus

New library IDs (all connected, all shown in the palette): `import.ris` (Import RIS…; the
existing `import.bibliography` is now titled Import BibTeX…), `add.menu` (opens ＋ Add),
`paper.actions` (the row menu for the selection), `library.select_all`, `library.columns`
(column toggles) and `library.sort_author` / `_title` / `_year` / `_journal` / `_added`
(running the same sort again reverses it). `paper.move_to_trash` and `citation.copy` now act
on the whole selection when several rows are selected.

GPUI table bindings added in the `PaperTable` context: Shift+↑/↓ extend the selection,
⌘A / Ctrl+A select all, Shift+F10 and the Menu key open the row menu, Delete and ⌘⌫ /
Ctrl+Backspace move the selection to Trash (restore in the Trash view), ⌘⇧C / Ctrl+Shift+C
copy citations. They work with Vim keys on or off and are listed as fixed shortcuts in the
palette and next to menu items. A `Menu` key context (↑/↓, Tab/Shift+Tab, →/←, ↩, Space,
Esc) belongs to the popup menus, which are siblings of the `Library` context like the palette,
so workbench shortcuts cannot fire behind an open menu. Menu entries and their keyboard
navigation are framework-free (`cm_desktop::menu`) and unit-tested.

## #107: Command Registry + Action Context (contextual actions)

`Command` gains an optional `icon`; `Requirement` gains `OnePaper` (exactly one paper, the open
one: Edit, Open in Tab), `Filing` (one or more active papers, not in Trash: Tag), `Collection`,
`Pdf` (a PDF open in the viewer: Find, Add Page Note) and `PdfText` (text selected in it:
Highlight, Copy Selected Text). `CommandContext.action` is the new `ActionContext`
(`commands::context`): focused content region, selected / open papers, shown collection, open
PDF and text selection, Trash. Every `DisabledReason` has one sentence (`DisabledReason::text`)
that the toolbar tooltip, menu row, palette row and status bar all show.

`commands::invoke` checks availability and captures the command's target (`Target`: papers,
collection, PDF, PDF text span) into an `Invocation`; `commands::verify` rechecks it when it runs.
The target is never replaced by the selection at run time; for actions on what is shown (the open
paper's form, the open PDF, its text selection) a changed object is refused with
`TargetChanged`. The native host has one dispatch (`dispatch`) reached only through
`run_invocation`, from the toolbar, menus, palette and every key. New IDs: `import.menu`,
`paper.tag`, `collection.rename`, `collection.new_child`, `pdf.copy_selection` (⌘C in the PDF
pages); `pdf.split` is deferred (above). `paper.open` is retitled "Edit Paper" (what ↩ always
did). Design: [application-shell §16](application-shell.md);
evidence: [ISSUE_107](../validation/ISSUE_107.md).

## #92: Add Papers (Universal Add)

`add.menu` keeps its ID (user keymaps naming it stay valid) and now opens the Add Papers dialog
instead of the ＋ Add menu: title "Add Papers…", description "Paste a DOI, link, title, BibTeX or
RIS, or drop PDFs, a folder or a .bib/.ris file". It gets the fixed key **⇧⌘N / Ctrl+Shift+N**
(`Bound::AddPapers`, `Library` context, appended after the #90 keys); ⌘N stays `paper.new`
(the manual form). The header ＋ Add, the toolbar's Add (nothing selected) and the palette run it;
the toolbar Add no longer shows a menu chevron. Other entries route to the same dialog:
`paper.add_by_doi` ("Add Paper by DOI…", opens it for a DOI; nothing is fetched until Fetch),
`import.bibliography` / `import.ris` (open it and the file picker; the chosen file is handled like
a drop). `view.pdfs` is retitled "Go to Add PDFs" (the PDF inspection / attach screen the dialog
hands PDFs to). The ＋ Add popup menu (`MenuKind::Add`) is removed; the dialog's Collection and
Tag lists are popup menus (`MenuKind::AddCollection` / `AddTags`). Inside the dialog, ↩ in the
field runs the main button (Fetch / Add) and Esc closes it (the `Dialog` context). Design:
[application-shell §19](application-shell.md); evidence: [ISSUE_92](../validation/ISSUE_92.md).

## #93: list forms, columns and panes

`commands::views` (additive provider) registers the list forms `list.view_table`,
`list.view_compact` and `list.view_cards`, `library.reset_columns`, and the pane commands
`layout.widen_navigation` / `layout.narrow_navigation` / `layout.widen_inspector` /
`layout.narrow_inspector` / `layout.reset_panes` (all `Ui`, all connected by the native host
through one `list_command` arm of `dispatch`). The pane toggles stay the #106 commands
`layout.toggle_navigation` (⌘B) and `layout.toggle_inspector` (⌥⌘B).

Fixed bindings appended to `ui::shortcuts::FIXED` in the `Library` context: ⌥⌘1 / ⌥⌘2 / ⌥⌘3
(`Cmd+Alt+1..3`; Ctrl+Alt+1..3 off macOS) for Table / Compact / Cards. ⌘1–⌘4 remain the
global navigation (application-shell §14.2), ⇧⌘3/⇧⌘4 were avoided (macOS screenshots), and
`Cmd+Ctrl+…` cannot be used because Cmd and Ctrl are the same key off macOS. No other binding
uses these keys in any context (`components::bindings_table_registers_exactly_the_keys_the_host_bound_before`
checks the table and that no two bindings share keys and context). In the Cards form the
`PaperTable` handler moves ↑/↓ by one row of cards and ←/→ by one card; ←/→ are not bound in
the table otherwise, so this adds no binding. A focused splitter takes ←/→ (the M6-5
component). The resizing and column commands have no default key (palette and menus only).
Design: [application-shell §20](application-shell.md); evidence:
[ISSUE_93](../validation/ISSUE_93.md).

## #108: the Inspector

`commands::inspector` (additive provider) registers `paper.open_pdf` ("Open PDF", `OnePaper`:
the Inspector's primary action; `verify` refuses it with `TargetChanged` when another paper is
shown by the time it runs), the section commands `inspector.show_metadata`,
`inspector.show_abstract`, `inspector.show_attachments`, `inspector.show_collections`,
`inspector.show_tags`, `inspector.show_notes`, `inspector.show_related` (palette titles
"Inspector: …"), `inspector.expand_all`, `inspector.collapse_all` and `inspector.sections` (the
Inspector's "Sections ▾" menu), all `Ui` except Open PDF and all connected through one
`inspector_command` arm of `dispatch`. Edit (`paper.open`, ↩ in the table) now starts an inline
edit of the title instead of focusing the first form field; its availability and captured target
are unchanged.

No binding is added. Inside the Inspector's Details the M6-5 `Tree` context gives ↑/↓ between its
values, section headings and buttons; ↩ / Space on a value or heading is GPUI's keyboard click.
In an inline edit the existing bindings get one more meaning each: Tab / ⇧Tab (`NextField` /
`PreviousField`) keep the value and edit the next / previous one, Esc (`focus.restore`) puts the
value back and stays in the Inspector, and ↩ is the text field's own Submit. Outside an inline
edit they behave as before. Design: [application-shell §21](application-shell.md); evidence:
[ISSUE_108](../validation/ISSUE_108.md).

## #94: PDF tabs, page history and Focus mode

`commands::pdf` (the #21 provider) registers four more PDF commands, all `Pdf` (a PDF tab shown,
its paper loaded) and connected through `dispatch`: `pdf.page_back` ("Previous Location in PDF")
and `pdf.page_forward` ("Next Location in PDF") — the PDF tab's own page history, which records
jumps (outline, page field, first / last page, vim `gg` / `G`, search hits, find matches,
annotations, links) but not paging or scrolling — `pdf.toggle_outline` ("Show / Hide Outline")
and `pdf.focus_mode` ("Focus Mode": only the PDF; saved panes untouched). The two page-history
commands use `Requirement::PdfHistory { forward }`: besides `Pdf` they need a page on that side of
the active tab's history (`ActionContext::page_back` / `page_forward`), else they are disabled with
`DisabledReason::NoPageHistory` ("No other location in this PDF's history yet") in the palette and
refused from the keys, matching the toolbar arrows.

Fixed bindings appended to `ui::shortcuts::FIXED` after the #93 list forms: **⌥← / ⌥→**
(`Alt+Left` / `Alt+Right`, Alt off macOS too) in the `PdfViewer` context for the page history
(application-shell §6.4; ⌘[ / ⌘] stay the app-wide history in `Library`), and **⇧⌘↩**
(`Cmd+Shift+Enter`, Ctrl+Shift+Enter off macOS) in `Library` for Focus mode. None of these keys
was bound before in any context (⌘↩ in `PaperTable` is Open in Tab; the PDF Vim handler ignores
keys with Alt). `components::bindings_table_registers_exactly_the_keys_the_host_bound_before`
checks the new slice.

The PDF commands that used to switch the Inspector to its PDF view (`pdf.next_page` …
`pdf.find`, `pdf.zoom_*`, `pdf.add_note`) now act on the active PDF tab, or open the open paper's
chosen PDF in its tab first; `pdf.first_page` / `pdf.last_page` are page-history jumps.
`pdf.show_annotations` in a PDF tab shows its annotation sidebar instead of going to the list.
`paper.open_pdf` opens the PDF tab, or the paper's Paper tab saying that no PDF is attached.
A double click on a list row (no key) does the same as `paper.open_pdf` for that paper. The PDF
toolbar's Copy button moved to the floating toolbar at a text selection, which shows the
`Group::PdfText` contextual actions (Highlight / Add note / Copy) and Cite from the registry.
Design: [application-shell §22](application-shell.md); evidence:
[ISSUE_94](../validation/ISSUE_94.md).
