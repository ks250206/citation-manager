# #89 M6-6: per-paper editing drafts — validation

Design: [application-shell ADR §17](../ADR/application-shell.md) (with §4 and §10) and the
updated workbench rule in [library-workbench](../ADR/library-workbench.md). Screenshots:
[ISSUE_89/](ISSUE_89/).

## What changed

- **Drafts in memory** (`cm_desktop::drafts`, GPUI-free): every edit of the details form is kept
  as the open paper's draft. Selection changes, tab switches, Back / Forward, search hits and New
  leave it in the store; showing the paper again (Inspector or Paper tab) puts it back. Moving never
  saves or discards. A form whose edits cannot be kept (100 drafts, 64 KiB per draft / 1 MiB in all,
  an IME conversion, a new paper filled from a DOI lookup) still blocks as before; that is now the
  only use of `shell::loads::PaperLoads::block`. The new-paper form's edits are kept too (one slot,
  brought back by New).
- **Badge and actions in place:** list rows show a "Draft" or "Conflict" badge (new shared
  `ui::components::badge`, also in the Component Gallery). A click on the badge opens the paper's
  draft actions; the row menu, the context toolbar (new `Draft` / `DraftConflict` groups), the
  palette and a status-bar "N drafts" list offer the same commands from the Command Registry:
  `draft.save` (Save Draft (Preview)…), `draft.discard`, `draft.resolve`, `draft.list`
  (`Requirement::Draft` / `DraftConflict`, reasons `NoDraft` / `NoConflict`). They act on the one
  paper captured when chosen, whether or not it is open.
- **Save still previews and confirms:** Save (preview) re-reads the stored paper, shows the fields
  that would change (stored now → after saving) and sends the existing `LibraryRequest::Update` only
  when Save is pressed; unedited data (identifiers, contributor structure, extra data) is taken from
  the stored paper. ⌘S in the form does the same check without the preview. Discard has Undo.
- **Conflicts:** a draft remembers the stored values and `updated_at` it started from; a stored
  version with a later `updated_at` (#84's text comparison, now `library::is_newer`) is a conflict.
  The row badge turns "Conflict", the open form shows a banner, and ⌘S / Save (preview) open a field
  diff (stored now vs. your draft, with Changed here / elsewhere / in both / Same change) instead of
  writing. Choices: Keep my draft (three-way rebase onto the new version, draft wins where both
  changed), Take stored (same rebase, stored wins where both changed), Discard draft, Later. None of
  them saves.
- **Restart:** the store is written to `ui-drafts.json` beside `ui-settings.json`, 400 ms after an
  edit and once more on quit. Start-up reads it only. Corrupt or older files are reported and
  replaced on the next change; a newer version, an oversized file or one the worker refuses is left
  untouched for the session.
- **IPC (additive):** `Command::LoadDrafts` / `SaveDrafts(String)`, `Reply::Drafts`, authorised as
  `SettingsRead` / `SettingsWrite`, same private-file rules as `LoadSession` / `SaveSession`
  (0700 / 0600, no links, atomic rename), bounded at 1 MiB. The worker stores text; the desktop
  validates it. No storage, migration or protocol-version change.

### Behaviour that changed on purpose

| Before | Now | Why |
|---|---|---|
| Selecting another paper, New, a search hit or a Paper tab with unsaved edits was refused ("Save or explicitly discard them…") | The edits stay as that paper's draft and the move happens | #89 criterion 1 |
| A Paper tab for another paper showed "Another paper has unsaved edits" | Shown only when the edits could not be kept as a draft | Same |
| ⌘S on an existing paper sent Update directly | It reads the stored paper first; a newer version opens the conflict diff instead of overwriting | #89 criterion 4 |
| Typing and then undoing every change left the form "dirty" | The form is clean again when it matches the stored paper (no draft) | The draft store compares values |
| Discard edits had no Undo | Discard (button, menu, toolbar, palette) shows a toast with Undo | Drafts are user data |
| Quit lost unsaved edits | Drafts are written on quit (within GPUI's 200 ms quit wait) and restored | #89 criterion 3 |

No existing test changed. New: `crates/desktop/tests/drafts.rs` (12),
`contextual_actions::draft_actions_follow_the_papers_draft_and_conflict`,
`cm-daemon` `library_workbench::editing_drafts_are_private_bounded_and_never_follow_links`; the
native `every_contextual_action_is_connected_or_deferred` covers the two new toolbar groups.

## Automated

| Area | Test |
|---|---|
| Edits stay with their paper across moves; returning gives them back | `drafts::edits_stay_with_their_paper_when_moving_between_papers` |
| Reverting every edit removes the draft; malformed values refused | `drafts::reverting_every_edit_removes_the_draft` |
| A draft edited again keeps its base (a conflict stays one) | `drafts::editing_a_draft_again_keeps_its_base_so_a_conflict_stays_one` |
| Conflict = newer `updated_at` by the #84 comparison | `drafts::a_newer_stored_version_is_a_conflict_by_the_84_text_comparison` |
| Field diff with the side of each change | `drafts::the_conflict_diff_shows_each_field_and_the_side_that_changed_it` |
| Rebase: Keep my draft / Take stored / nothing left | `drafts::rebasing_keeps_the_drafts_edits_on_the_new_version` |
| Save preview rows; Update keeps unedited data; invalid values not saved | `drafts::the_save_preview_lists_what_the_update_would_change` |
| File round trip (paper drafts and the new-paper form) | `drafts::drafts_round_trip_through_the_private_file` |
| Corrupt, unknown-field, older, newer and oversized files | `drafts::corrupt_old_future_and_oversized_files_are_handled_safely` |
| Malformed / duplicate entries dropped and counted | `drafts::malformed_and_duplicate_entries_are_left_out_and_counted` |
| Count and size bounds; a full store still edits existing drafts | `drafts::the_number_and_size_of_drafts_are_bounded` |
| Edits made before the file arrived win over the file | `drafts::merging_a_read_file_keeps_edits_made_before_it_arrived` |
| Toolbar groups, reasons, captured target, palette reach | `contextual_actions::draft_actions_follow_the_papers_draft_and_conflict` |
| `ui-drafts.json` private, bounded, never through a link, separate from the session | `cm-daemon` `library_workbench::editing_drafts_are_private_bounded_and_never_follow_links` |

## In the running app (Linux, Xvfb)

Setup: Xvfb 1320 × 860, debug build of this branch (`citation-manager`, `papersd`, `papers`), a new
library seeded with 16 generated BibTeX records (`papers import`). The app was started first; the
CLI talked to the same `papersd`. Driven with xdotool; every row below was checked on its
screenshot, and library contents were checked with `papers show` where stated. No screenshot shows a
file path. A = "Sparse attention in long documents", B = "Bayesian models of reading time",
C = "Retrieval-augmented reading assistants", D = "Transformers for scientific summarisation",
E = "Contrastive learning of paper embeddings".

### Moving between papers keeps drafts

| Step | Result | Screenshot |
|---|---|---|
| Library before editing | — | [01](ISSUE_89/01-library.png) |
| Edit A's title: row badge "Draft", toolbar Save draft… / Discard draft, heading badge, "1 draft" | pass | [02](ISSUE_89/02-edit-a-draft-badge.png) |
| Select B: the move happens; status "Draft of … kept"; A keeps its badge | pass | [03](ISSUE_89/03-moved-to-b-a-kept.png) |
| Edit B's year, select A again: A's edited title is back ("Unsaved draft … restored"), "2 drafts" | pass | [04](ISSUE_89/04-back-to-a-restored.png) |
| Open (⌘↩ button) A in a Paper tab: the draft is in the tab | pass | [05](ISSUE_89/05-a-in-paper-tab.png) |
| Library tab, select C (clean), switch to A's tab: draft restored | pass | [06](ISSUE_89/06-tab-switch-a-restored.png) |
| ⌘[ (Back): the list with C; ⌘] (Forward): A's tab with its draft | pass | [07](ISSUE_89/07-back-to-list.png) [08](ISSUE_89/08-forward-a-restored.png) |

### Badge, Save (preview) and Discard in place

| Step | Result | Screenshot |
|---|---|---|
| Click B's "Draft" badge (C stays selected): Save draft (preview)… / Discard draft | pass | [09](ISSUE_89/09-badge-menu.png) |
| Save draft (preview)…: dialog "1 field will change" Year 2019 → 2020 | pass | [10](ISSUE_89/10-save-preview-dialog.png) |
| Esc: "Nothing saved; the draft is kept"; `papers show` B: year 2019 | pass | [11](ISSUE_89/11-esc-nothing-saved.png) |
| Again, then Save: toast "Saved locally", B's badge gone, "1 draft"; `papers show` B: year 2020 | pass | [12](ISSUE_89/12-saved-badge-gone.png) |
| Right-click A: the row menu has Save draft (preview)… / Discard draft | pass | [13](ISSUE_89/13-row-menu-draft-actions.png) |
| Discard draft: stored title back, toast "Draft discarded" with Undo | pass | [14](ISSUE_89/14-discard-toast-undo.png) |
| Undo: A's draft and badge are back | pass | [15](ISSUE_89/15-undo-restores-draft.png) |
| New (⌘N), type a title, select C: kept; the status-bar "2 drafts" list shows A (Open in Tab / Save / Discard) and "New paper (unsaved)…" | pass | [16](ISSUE_89/16-new-paper-form.png) [17](ISSUE_89/17-drafts-list-menu.png) |

### Restart

| Step | Result | Screenshot |
|---|---|---|
| Quit with A's draft and the new paper; start again: A's badge and form draft, "2 drafts" | pass | [18](ISSUE_89/18-restart-drafts-restored.png) |
| Start-up did not rewrite `ui-drafts.json` (`cmp` with a copy taken before: identical) and `papers show` A still has the stored title | pass | — |
| Type "99" in A's Volume and press Ctrl+Q at once (within the 400 ms save delay): after the quit, `ui-drafts.json` holds "99"; the restart in [18](ISSUE_89/18-restart-drafts-restored.png) shows it | pass | [18](ISSUE_89/18-restart-drafts-restored.png) |
| `ui-drafts.json` is 0600 in the 0700 settings directory | pass (`ls -l`) | — |

### Conflicts made through the CLI

The other client is `papers add file <pdf> --title … --doi <same DOI> --merge <paper> --merge-fields
title --yes`, which changes the paper's title (and attaches the PDF) while the app holds a draft.

| Step | Result | Screenshot |
|---|---|---|
| A has a draft (title + Volume 99). CLI changes A's title; Reload: row badge "Conflict", banner "changed elsewhere … Saving is paused", toolbar Resolve conflict… | pass | [20](ISSUE_89/20-conflict-badge-banner.png) |
| ⌘S in the form: no write; the diff dialog shows Title "Changed in both" (stored "Sparse attention for long documents" / draft) and Volume "Changed here". `papers show`: title still the CLI's, no volume | pass | [21](ISSUE_89/21-ctrl-s-opens-conflict-diff.png) |
| Keep my draft: badge back to "Draft", form keeps my title and 99; `papers show` unchanged | pass | [22](ISSUE_89/22-keep-my-draft-rebased.png) |
| Save draft (preview)…: 2 fields change; Save: "Saved locally"; `papers show --json`: my title, volume 99, given / family author names kept, the CLI's PDF still attached | pass | [23](ISSUE_89/23-save-preview-after-rebase.png) [24](ISSUE_89/24-saved-after-rebase.png) |
| D has a draft (title + journal), E a draft (year). CLI changes both titles; Reload: both "Conflict" | pass | [25](ISSUE_89/25-two-more-conflicts.png) |
| D's badge menu offers Resolve conflict… instead of Save; the dialog: Title in both, Journal here | pass | [26](ISSUE_89/26-conflict-badge-menu.png) [27](ISSUE_89/27-resolve-dialog-d.png) |
| Take stored: D's draft keeps my journal and takes the stored title ("summarization"); badge "Draft"; `papers show` D unchanged (CLI title, "Information Processing & Management") | pass | [28](ISSUE_89/28-take-stored-result.png) |
| Open E: banner; Resolve… shows Title "Changed elsewhere", Year "Changed here", "No field changed in both places" | pass | [29](ISSUE_89/29-e-open-conflict-banner.png) [30](ISSUE_89/30-e-resolve-dialog.png) |
| Discard draft: the stored version (CLI title, 2021) is shown, toast with Undo; `papers show` E: year 2021 | pass | [31](ISSUE_89/31-discard-shows-stored.png) |

Component Gallery, Feedback: the badge tones (captured before the group caption gained the word
"badge"): [40](ISSUE_89/40-gallery-badges.png).

## Not verified here

- macOS: not run. Dark theme and Compact density were not captured for the badge or the dialogs
  (they use tokens only; `check_architecture.py` passes).
- A conflict noticed without a Reload or a save attempt: the app learns of another client's change
  when the list is read again (Reload, navigation, any list query) or when a draft action reads the
  paper. There is no live notification from the daemon (unchanged design).
- A store that is full (100 drafts) or a draft over 64 KiB in the GUI: covered by
  `drafts::the_number_and_size_of_drafts_are_bounded` only; the GUI then keeps the old blocking
  message.
- A corrupt / future-version `ui-drafts.json` at start-up in the GUI: covered by the `drafts` tests
  and the daemon test only.
- Screen reader output for the badges and dialogs: roles and labels are set, no assistive
  technology was run.
- Two windows editing the same paper: not supported (one window per app).
