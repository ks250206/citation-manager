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
| `paper.open`, `citation.copy` | Selection; open paper details, copy its citation (#97: `citation.copy` now uses `Requirement::Cite`) |
| `paper.new`, `paper.save` | Ready library; manual draft/create/save |
| `paper.add_by_doi`, `import.bibliography` | Ready library; request DOI or BibTeX/RIS preview and explicit review |
| `search.focus`, `focus.restore`, `palette.open` | Connected UI handler; library search field, navigation focus, palette |

All are disconnected until the host explicitly connects them. Even palette.open/citation.copy do
not claim a palette/clipboard implementation exists here. `paper.open` means paper details; it does
not claim a PDF viewer is available. The small `commands::deferred` provider holds only known
design examples, with an issue and disabled reason, until their owner connects them. Every former
placeholder is connected now; #107 (M6-17) registered one new one, because the PDF toolbar names
Split before Split View exists, and #95 (M6-12) connected it (below), so `deferred_commands()` is
empty. The provider and `Requirement::Deferred` stay for the next feature that has to be named early:

| ID | Connecting owner | Reason |
|---|---|---|
| `pdf.split` | #95 (M6-12) — connected | was "Split View arrives with M6-12", shown disabled and never run until #95 |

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
#107 registered `pdf.split` for #95, which connected it).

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

## #95: Split View

`commands::pdf` (the #21 provider) connects the `pdf.split` ID that #107 registered as a deferred
placeholder (same ID, so a user keymap naming it stays valid) and adds five more, all dispatched
through `dispatch` / `run_invocation`:

| ID | Title | Requirement | Disabled reason outside its state |
|---|---|---|---|
| `pdf.split` | Split View — the PDF tab shown beside the PDF tab used before it, or beside itself | `PdfSplit` | `PdfRequired` ("Open a PDF first"); in a split `AlreadySplit` ("This tab is already a Split View") |
| `pdf.split_same` | Split View: This PDF Twice | `PdfSplit` | same |
| `pdf.split_sync` | Sync Split View Scrolling (on / off) | `Split` | `SplitRequired` ("Open a Split View first") |
| `pdf.split_other_pane` | Focus Other Split Pane | `Split` | same |
| `pdf.split_swap` | Swap Split View Sides | `Split` | same |
| `pdf.split_close` | Close Split View (the tab keeps the focused side as a PDF tab) | `Split` | same |

`Requirement::PdfSplit` is `Pdf` (a PDF tab shown, its paper loaded; the invocation captures that PDF
and `verify` refuses it with `TargetChanged` when another PDF is shown, or `AlreadySplit` when the tab
became a split) and not already a split. `Requirement::Split` needs `ActionContext::split` (a Split
View tab shown without a route) and nothing else: like `Ui` it ignores a busy library and does not
need the focused side's paper to be loaded, because these only change the view; its invocation
captures no target and `verify` refuses it outside a split. `pdf.toggle_outline` now uses
`Requirement::PdfOutline` (`Pdf`, but `OutlineInSplit` — "The outline is not shown in Split View" —
in a split, where no outline is drawn). In a split every other PDF command acts on the focused side
(`ActionContext::pdf` is that side's PDF once its paper is loaded). The decision is pure and tested
(`split_view::split_view_commands_are_available_exactly_when_they_can_act`,
`a_split_invocation_is_refused_when_what_it_captured_changed`).

Fixed bindings appended to `ui::shortcuts::FIXED` after the #94 slice, all in the window-wide
`Library` context so they work from either side and from the split's own bar: **⌘\\** (`Cmd+\`,
Ctrl+\ off macOS) Split View, **⌥⌘S** (`Cmd+Alt+s`) scroll sync, **⌥⌘O** (`Cmd+Alt+o`) the other
side. None of these keys was bound before in any context (`Cmd+Alt+1..3` are the list forms, ⌥⌘B the
Inspector; the PDF Vim handler ignores keys with modifiers); `components::bindings_table_registers_exactly_the_keys_the_host_bound_before`
bounds the #94 slice and checks the new one, and no two bindings share keys and context.
`pdf.split_same`, `pdf.split_swap` and `pdf.split_close` have no default key (palette, the split's
bar, the PDF toolbar). The contextual action "Split" of `Group::Pdf` (#107) is now runnable.
Design: [application-shell §23](application-shell.md#23-m6-1295split-view); evidence:
[ISSUE_95](../validation/ISSUE_95.md).

## #96: Smart collections

`commands::smart` adds four commands (`smart_commands()`, in the registry after the #95 PDF rows),
dispatched by the native host through `smart_command` (`palette_ui::CONNECTED`):

| ID | Title | Requirement | Disabled reasons |
|---|---|---|---|
| `search.save_smart` | Save as Smart Collection… | `SearchSave` | `SearchRequired` ("Open a Search tab first"), `EmptySearch` ("Type a search or add a filter first"), `SearchInTrash` ("Searches of the Trash cannot be saved: smart collections list active papers"), `InvalidSearch` ("Fix the search text first") |
| `smart.edit_query` | Edit Smart Collection Query | `SmartEditable` | `SmartRequired` ("Open a smart collection first"), `SmartNotEditable` ("This saved query cannot be shown in the Search tab; delete it and save a new search") |
| `smart.rename` | Rename Smart Collection… | `SmartValid` | `SmartRequired`, `SmartBroken` ("This smart collection's query cannot be evaluated: edit its query or delete it") |
| `smart.delete` | Delete Smart Collection… | `Smart` | `SmartRequired` |

How the requirements are decided:

- `ActionContext::search_save` (`SearchSave`) is computed by the pure `smart::search_save` from
  the Search tab's spec and scope.
- `ActionContext::smart` is the smart collection whose list is shown. `smart_valid` means its
  stored definition has no `error`.
- `smart_editable` means `smart::edit` can lay the definition out in the Search tab.
  - A definition whose tag or collection was deleted is still editable: the missing condition is
    dropped and the edit banner says so. This lets the owner repair it.
  - Rename is disabled for a broken definition, because an update re-validates the whole
    definition.
- A smart command captures `Target::Smart(id)`. `verify` re-checks `SearchSave`, and the host
  checks that the ID still exists before it acts.

Contextual actions:

- `Group::Smart` (Edit query / Rename / Delete) applies when the Collections pane has a smart
  collection focused, or when a smart collection's list has no selection.
- There is no "add to smart collection" command. `DisabledReason::SmartMembership` ("Smart
  collections are saved searches: papers appear in them when they match the query") is the
  reason the pure `dnd::resolve_papers` (#109) returns for a drop onto a smart collection, and
  for its disabled row in the paper menu's Add / Move to Collection list.

The decisions are pure and tested:

- `contextual_actions::smart_collection_actions_say_why_and_keep_their_target`;
- the `smart` module's unit tests.

None of these commands has a default key: they are in the Command Palette, the tree's context
menu, the smart collection header and the Search tab.

Design: [application-shell §24](application-shell.md#24-m6-1396スマートコレクション).
Evidence: [ISSUE_96](../validation/ISSUE_96.md).

## #97: Quick copy of citations

`commands::citation` (`citation_commands()`, in the registry after the #96 smart rows) adds eight commands.
The existing `citation.copy` (#16, ⌘⇧C, Vim `y`) keeps its ID, so a user keymap that names it stays valid. All
nine are dispatched through `dispatch` (`palette_ui::CONNECTED`):

| ID | Title | What it copies |
|---|---|---|
| `citation.copy` | Copy Citation | the selected papers in the format chosen last (ACS until one is chosen) |
| `citation.copy_as` | Copy Citation As… | opens the format menu, on the format chosen last (↩ copies in it) |
| `citation.copy_acs` / `_rsc` / `_nature` / `_ieee` / `_apa` | Copy Citation as ACS / RSC / Nature / IEEE / APA | that style; it becomes the format chosen last |
| `citation.copy_bibtex` / `_ris` | Copy as BibTeX / Copy as RIS | the public BibTeX / RIS form; it becomes the format chosen last |

All of them use the new `Requirement::Cite`:

- It needs a selection, like `Selection`. The invocation captures `Target::Papers` in list order (the open paper
  when nothing is ticked), and `verify` checks that target again.
- It is disabled in the Trash (`InTrash`, "Restore the papers from Trash first"), because the daemon cites
  active papers only.
- It is disabled above 5,000 papers with the new `DisabledReason::TooManyToCite` ("Copy at most 5000 papers at
  a time; export larger sets to a file").
- The decision is the pure `commands::cite_availability(trash, count)`, used by the registry and by `verify`.
  Tests: `citation_copy::availability_is_decided_by_one_pure_helper`, and the availability table and toolbar
  groups in `contextual_actions`.

Keys:

- ⌘⇧C (`PaperTable`) and Vim `y` keep running `citation.copy`.
- New fixed binding **⌥⌘C** (`Cmd+Alt+c`, Ctrl+Alt+C off macOS) for `citation.copy_as`, appended to
  `ui::shortcuts::FIXED` after the #95 slice. It is in the window-wide `Library` context, so it also works
  from the Inspector and a PDF tab. No fixed binding or default keymap entry used ⌥⌘C before
  (`components::bindings_table_registers_exactly_the_keys_the_host_bound_before` bounds the #95 slice and checks
  the new one, and no two bindings share keys and context;
  `citation_copy::shortcuts_reach_the_copy_commands_without_collisions` checks `default.json`).
- The per-format commands have no default key. They are in the palette, and a user keymap can bind them.

Contextual actions (#107):

- `Group::OnePaper` is now Open / Cite / Cite as / Edit.
- `Group::Papers` is now Cite / Cite as / Tag / Export.
- The host labels Cite with the count and format: "Cite (ACS)", "Cite 3 (ACS)". Cite as opens the format menu.

Other entry points:

- The row menu: "Copy 3 Citations (ACS)" and a "Copy Citation As" submenu.
- The Inspector, for one paper and for several: "Copy Citation (ACS)" / "Copy 3 Citations (ACS)" and "Cite as…".
- The PDF text toolbar: "Cite (ACS)".
- The palette's second line says what would be copied ("Copy 3 Citations (IEEE) in list order").

Design: [citation-copy](citation-copy.md) and [application-shell §25](application-shell.md#25-m6-1497引用のクイックコピー).
Evidence: [ISSUE_97](../validation/ISSUE_97.md).

## #109: Direct Manipulation

Every drop has a menu, key or palette equivalent that runs the same pure decision (`cm_desktop::dnd`)
and the same command; nothing can only be done by dragging.

`commands::shell` registers two commands (`Requirement::Ui`: they only change the view, so a busy
library does not disable them), dispatched through `dispatch` / `run_invocation` like the other
shell commands and connected in the palette:

| ID | Title | Default key | Disabled reason |
|---|---|---|---|
| `tab.move_left` | Move Tab Left — the active tab one place left, within the pinned or unpinned tabs | ⌃⇧PageUp (`Ctrl+Shift+PageUp`, also on macOS) | "The tab is already the first of its group" |
| `tab.move_right` | Move Tab Right | ⌃⇧PageDown (`Ctrl+Shift+PageDown`) | "The tab is already the last of its group" |

Both run `dnd::tab_step`, the same `TabPlan` a tab dropped on the strip runs
(`Workspace::move_tab` through `shell_go`, so the session is saved). The tab menu (right click on a
tab) gained the same two rows with their shortcut and reason.

Fixed bindings appended to `ui::shortcuts::FIXED` after the #97 key (⌥⌘C):

- `Ctrl+Shift+PageUp` / `Ctrl+Shift+PageDown` in the window-wide `Library` context. No binding
  used PageUp / PageDown with modifiers before.
- `Shift+F10` and `Menu` in the `TabList` context → `ShowActions`. The tab strip holds focus as a
  whole (F6 region), so the strip host now carries the `TabList` key context and opens the
  **active** tab's menu. Before, `TabList` had only ←/→; a segmented control inside the paper
  table already reached `ShowActions` through the `PaperTable` binding, so nothing else changes.

`components::bindings_table_registers_exactly_the_keys_the_host_bound_before` bounds the #95 slice
and the #97 key and checks the new slice; no two bindings share keys and context. Shortcut hints now keep a named
key's name after modifiers (`Ctrl+Shift+PageUp`, `Ctrl+Tab`; a single letter is still upper-cased).

Paper menus (row menu, ⇧F10 in the list, the Inspector's More):

- "Add to collection ▸" is shown in every list (before #109 a collection's own list offered only
  "Move to collection"). Each collection row is enabled or disabled with the reason from
  `dnd::resolve_papers`, the drop's decision ("All 3 papers are already in Thesis"; a smart
  collection "Saved search: lists what matches it"), and runs the same filing plan as a drop: add
  only, a count of papers that already had it, a partial failure reported with where it stopped,
  and an Undo that removes only what this run added.
- "Move to collection ▸" stays in a collection's list (unchanged: it adds to the target and removes
  from the collection shown).
- "Tags ▸ Add #tag" (several papers selected; disabled with the reason when all are known to
  have it) and checking a tag for one paper run the same resolution and plan; removing a tag is
  unchanged.

Esc during a drag cancels it. In the library Esc is bound to `Back`, and a bound key reaches its
action rather than key listeners, so the window root catches `Back` in the capture phase while a
drag is active (and the bare Esc key elsewhere); without a drag, Esc keeps its meaning.

Design: [application-shell §26](application-shell.md#26-m6-19109direct-manipulationドラッグ--ドロップ).
Evidence: [ISSUE_109](../validation/ISSUE_109.md).
