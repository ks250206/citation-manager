//! #89 (M6-6) Per-paper editing drafts: the one owner of unsaved metadata edits (ADR
//! `application-shell.md` §4). The details form shows one paper at a time; when the person
//! moves to another paper (selection, tab switch, Back) the edited values stay here, keyed
//! by paper, and come back when that paper is shown again. Nothing here writes the library:
//! a draft is saved only through the existing preview / commit path, by the person.
//!
//! A draft remembers the stored values it started from and that version's `updated_at`
//! (the store's fixed-width UTC text, compared as text like #84's [`crate::library::is_newer`]).
//! When the stored paper is newer than that base, another client changed it: the draft is a
//! **conflict**, shown field by field ([`Draft::conflict_diff`]) and resolved explicitly
//! ([`Draft::rebase`] keeps it on the new base, or the person drops it). It is never written
//! over the newer version silently.
//!
//! The store is saved privately beside `ui-settings.json` (`ui-drafts.json`, written by the
//! worker under the settings' private-file rules) so drafts survive a restart. Reading the
//! file never writes the library. Framework-free; the GPUI host keeps one [`DraftStore`].
use crate::details;
use cm_protocol::{
    domain::{Paper, PaperId},
    import::PaperDraft,
    library::ServiceError,
};
use serde::{Deserialize, Serialize};

/// Version of the saved drafts file; another version is not read (see [`DraftsError`]).
pub const DRAFTS_VERSION: u8 = 1;
/// Same bound as the worker's (`cm_protocol::settings::MAX_DRAFTS_BYTES`).
pub const MAX_DRAFTS_BYTES: usize = cm_protocol::settings::MAX_DRAFTS_BYTES;
/// Papers with a draft at once. Moving away from one more edited paper is refused (the
/// form keeps its edits) until a draft is saved or discarded.
pub const MAX_DRAFTS: usize = 100;
/// Largest saved size of one draft (its base and edited values).
pub const MAX_DRAFT_BYTES: usize = 64 * 1024;

/// The form values of a stored paper, in [`details::FIELDS`] order.
pub fn form_values(paper: &Paper) -> Vec<String> {
    details::values(&details::paper_draft(paper))
}

/// The paper an Update would send for `values` edited on top of `stored`: only fields whose
/// value differs from `stored`'s are changed, so unedited data (roles, identifiers, extra
/// metadata) is kept exactly as stored ([`details::apply`]).
pub fn saved_paper(stored: &Paper, values: &[String]) -> Result<Paper, ServiceError> {
    let draft = details::apply(&details::paper_draft(stored), values)?;
    Ok(Paper {
        title: draft.title,
        external_ids: draft.external_ids,
        bibliography: draft.bibliography,
        ..stored.clone()
    })
}

/// Unsaved edits of one stored paper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub paper: PaperId,
    /// `updated_at` of the stored version the edits are based on.
    pub base_updated_at: Option<String>,
    /// That version's form values ([`details::FIELDS`] order).
    pub base: Vec<String>,
    /// The edited form values.
    pub values: Vec<String>,
}

/// Which side a field changed on, against the draft's base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Edited in this draft only.
    Draft,
    /// Changed in the stored paper only (another client).
    Stored,
    /// Changed on both sides to different values.
    Both,
    /// Changed on both sides to the same value.
    Agree,
}

/// One row of a conflict's field-level diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldDiff {
    pub index: usize,
    pub field: &'static str,
    pub base: String,
    pub stored: String,
    pub draft: String,
    pub side: Side,
}

/// One field a save would change (stored → draft), for the save preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldChange {
    pub index: usize,
    pub field: &'static str,
    pub stored: String,
    pub draft: String,
}

/// How [`Draft::rebase`] settles fields changed on both sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prefer {
    /// "Keep my draft": the draft's value.
    Draft,
    /// "Take stored": the stored value.
    Stored,
}

impl Draft {
    /// Whether `stored` is a newer version than the one the edits are based on: another
    /// client changed the paper, and saving would overwrite that change.
    pub fn conflicts_with(&self, stored: &Paper) -> bool {
        stored.id == self.paper
            && crate::library::is_newer(&stored.updated_at, &self.base_updated_at)
    }
    /// The draft's title as lists show it (the edited title, else the base's).
    pub fn title(&self) -> &str {
        match self.values.first().map(|t| t.trim()) {
            Some(t) if !t.is_empty() => t,
            _ => self.base.first().map_or("", |t| t.trim()),
        }
    }
    /// The fields a save would change in `stored`.
    pub fn changes(&self, stored: &Paper) -> Vec<FieldChange> {
        let current = form_values(stored);
        details::FIELDS
            .iter()
            .enumerate()
            .filter(|(i, _)| current[*i] != self.values[*i])
            .map(|(index, field)| FieldChange {
                index,
                field,
                stored: current[index].clone(),
                draft: self.values[index].clone(),
            })
            .collect()
    }
    /// Field-level diff of the draft against the newer `stored` version: every field that
    /// differs between the base, the stored paper and the draft, with the side it changed on.
    pub fn conflict_diff(&self, stored: &Paper) -> Vec<FieldDiff> {
        let current = form_values(stored);
        details::FIELDS
            .iter()
            .enumerate()
            .filter_map(|(index, field)| {
                let (base, stored, draft) =
                    (&self.base[index], &current[index], &self.values[index]);
                let side = match (draft != base, stored != base) {
                    (false, false) => return None,
                    (true, false) => Side::Draft,
                    (false, true) => Side::Stored,
                    (true, true) if draft == stored => Side::Agree,
                    (true, true) => Side::Both,
                };
                Some(FieldDiff {
                    index,
                    field,
                    base: base.clone(),
                    stored: stored.clone(),
                    draft: draft.clone(),
                    side,
                })
            })
            .collect()
    }
    /// Move the draft onto the newer `stored` version (three-way, per field): fields only
    /// the draft changed keep the draft's value, fields only the stored paper changed take
    /// the stored value, and fields changed on both sides follow `prefer`. The result is
    /// based on `stored` (no longer a conflict); `None` when nothing differs from `stored`
    /// any more. Nothing is saved.
    pub fn rebase(&self, stored: &Paper, prefer: Prefer) -> Option<Draft> {
        let current = form_values(stored);
        let values: Vec<String> = (0..details::FIELDS.len())
            .map(|i| {
                let (base, stored, draft) = (&self.base[i], &current[i], &self.values[i]);
                match (draft != base, stored != base, prefer) {
                    (true, true, Prefer::Draft) | (true, false, _) => draft.clone(),
                    _ => stored.clone(),
                }
            })
            .collect();
        (values != current).then(|| Draft {
            paper: self.paper,
            base_updated_at: stored.updated_at.clone(),
            base: current,
            values,
        })
    }
    fn well_formed(&self) -> bool {
        self.base.len() == details::FIELDS.len() && self.values.len() == details::FIELDS.len()
    }
    fn size(&self) -> usize {
        serde_json::to_string(self).map_or(usize::MAX, |t| t.len())
    }
}

/// Which draft action read the stored paper (#89; #115 review).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveIntent {
    /// Save (preview): show what would change; write only after Save is pressed.
    Preview,
    /// ⌘S in the form: write at once unless the paper changed elsewhere.
    Save,
    /// Resolve conflict: show the field diff.
    Resolve,
    /// Save pressed in a preview that was made against the stored version with this
    /// `updated_at`: the paper was read again, and a newer version is not written over.
    Confirm(Option<String>),
}

/// What a draft action does once the stored paper has been read ([`save_step`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveStep {
    /// Write the target's values on top of the stored paper.
    Commit,
    /// Show the save preview; write nothing until Save is pressed.
    Preview,
    /// The paper changed elsewhere: show the field diff, write nothing.
    Conflict,
    /// The paper changed elsewhere, but the values to save are not the kept draft (the
    /// form's latest edits could not be kept, [`DraftError`]): the diff and its choices
    /// work on the kept draft and would replace the form, so nothing is shown or written
    /// and the form keeps its values.
    Refused,
    /// Nothing differs from the stored paper; nothing to write.
    Unchanged,
    /// Resolve asked, but the paper did not change elsewhere.
    NoConflict,
}

/// The rule after the stored paper was read for a draft action. `target` is what would be
/// saved: the values the form shows for the open paper ([`DraftStore::form_draft`]), else
/// the kept draft; `kept` says whether the store holds exactly that ([`DraftStore::holds`]).
///
/// #115 review: a save never sends anything but `target` (an older kept draft is never
/// saved in place of the form), and a confirmed preview whose paper was saved elsewhere
/// while the preview was open opens the field diff instead of writing over that version.
pub fn save_step(target: &Draft, kept: bool, stored: &Paper, intent: &SaveIntent) -> SaveStep {
    let moved = match intent {
        SaveIntent::Confirm(seen) => crate::library::is_newer(&stored.updated_at, seen),
        _ => false,
    };
    if moved || target.conflicts_with(stored) {
        return if kept {
            SaveStep::Conflict
        } else {
            SaveStep::Refused
        };
    }
    match intent {
        SaveIntent::Resolve => SaveStep::NoConflict,
        _ if target.changes(stored).is_empty() => SaveStep::Unchanged,
        SaveIntent::Preview => SaveStep::Preview,
        SaveIntent::Save | SaveIntent::Confirm(_) => SaveStep::Commit,
    }
}

/// What [`DraftStore::record`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recorded {
    /// The values are kept as the paper's draft.
    Kept,
    /// The values equal the stored ones: there is no draft (any earlier one is gone).
    Clean,
}

/// Why edits could not be kept as a draft (the form keeps them; moving away is refused).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftError {
    /// [`MAX_DRAFTS`] papers already have drafts.
    Full,
    /// This draft, or all drafts together, would exceed the size bounds.
    TooLarge,
    /// The values do not match the form's fields.
    Invalid,
}

impl std::fmt::Display for DraftError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            DraftError::Full => "too many papers have drafts; save or discard one first",
            DraftError::TooLarge => "these edits are too large to keep as a draft",
            DraftError::Invalid => "the form does not match the draft fields",
        })
    }
}

/// Why a saved drafts file could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftsError {
    TooLarge,
    /// Not JSON of this shape (corrupt or hand-edited).
    Invalid,
    UnsupportedVersion(u8),
}

impl DraftsError {
    /// Whether the file must be left alone: it may hold drafts a newer build can read, or
    /// more than this build can load. Otherwise (corrupt, older version) nothing in it can
    /// be used and the next change replaces it.
    pub fn keep_file(&self) -> bool {
        match self {
            DraftsError::TooLarge => true,
            DraftsError::UnsupportedVersion(v) => *v > DRAFTS_VERSION,
            DraftsError::Invalid => false,
        }
    }
}

impl std::fmt::Display for DraftsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DraftsError::TooLarge => f.write_str("the saved drafts are too large"),
            DraftsError::Invalid => f.write_str("the saved drafts are unreadable"),
            DraftsError::UnsupportedVersion(v) => {
                write!(f, "the saved drafts have unsupported version {v}")
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftFile {
    version: u8,
    #[serde(default)]
    papers: Vec<Draft>,
    /// The values of a new, never-saved paper form (no base: it starts empty).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    new: Option<Vec<String>>,
}

/// A read drafts file and how many entries in it could not be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedDrafts {
    pub store: DraftStore,
    /// Malformed, duplicate or over-the-bound entries left out.
    pub dropped: usize,
}

/// Every unsaved draft: one per paper (oldest first) and the new-paper form's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftStore {
    papers: Vec<Draft>,
    new: Option<Vec<String>>,
}

impl DraftStore {
    pub fn is_empty(&self) -> bool {
        self.papers.is_empty() && self.new.is_none()
    }
    /// Drafts of stored papers.
    pub fn len(&self) -> usize {
        self.papers.len()
    }
    pub fn drafts(&self) -> &[Draft] {
        &self.papers
    }
    pub fn get(&self, paper: PaperId) -> Option<&Draft> {
        self.papers.iter().find(|d| d.paper == paper)
    }
    pub fn contains(&self, paper: PaperId) -> bool {
        self.get(paper).is_some()
    }
    /// Whether `stored` has a draft based on an older version (a conflict).
    pub fn conflicts(&self, stored: &Paper) -> bool {
        self.get(stored.id)
            .is_some_and(|d| d.conflicts_with(stored))
    }
    /// The new-paper form's values, if it was left with edits.
    pub fn new_paper(&self) -> Option<&[String]> {
        self.new.as_deref()
    }
    /// Keep `values` as the draft of `stored` (the version the form shows). A draft that
    /// already exists keeps its base, so a conflict stays a conflict while it is edited.
    /// Values equal to `stored`'s remove the draft.
    pub fn record(&mut self, stored: &Paper, values: Vec<String>) -> Result<Recorded, DraftError> {
        if values.len() != details::FIELDS.len() {
            return Err(DraftError::Invalid);
        }
        let current = form_values(stored);
        if values == current {
            self.remove(stored.id);
            return Ok(Recorded::Clean);
        }
        let draft = self.form_draft(stored, values);
        self.insert(draft).map(|()| Recorded::Kept)
    }
    /// The draft of the open form's `values` on `shown` (the version the form shows): the
    /// paper's kept draft's base when it has one (so a conflict stays one), else `shown`.
    /// It is what a save of the form sends even when [`DraftStore::record`] could not keep
    /// these values (#115 review): the older kept draft is never saved in their place.
    pub fn form_draft(&self, shown: &Paper, values: Vec<String>) -> Draft {
        match self.get(shown.id) {
            Some(existing) => Draft {
                values,
                ..existing.clone()
            },
            None => Draft {
                paper: shown.id,
                base_updated_at: shown.updated_at.clone(),
                base: form_values(shown),
                values,
            },
        }
    }
    /// #108 whether the store keeps `values` (the form's) as `paper`'s draft. False when an
    /// edit could not be recorded (too large, too many drafts) and the store still holds an
    /// older draft of the paper: only that older draft would survive a restart.
    pub fn keeps_form(&self, paper: PaperId, values: &[String]) -> bool {
        self.get(paper).is_some_and(|d| d.values == values)
    }
    /// Whether the store holds exactly `draft` (the values to save are the kept ones).
    pub fn holds(&self, draft: &Draft) -> bool {
        self.get(draft.paper) == Some(draft)
    }
    /// `sent` values of `paper` were saved: drop its draft when it still holds them, or
    /// still holds `held` (what it held when the save was sent: an older draft that the
    /// form's values replaced). A draft edited after the save was sent stays. Returns
    /// whether a draft was dropped.
    pub fn settle_saved(
        &mut self,
        paper: PaperId,
        sent: &[String],
        held: Option<&[String]>,
    ) -> bool {
        let settled = self
            .get(paper)
            .is_some_and(|d| d.values == sent || Some(d.values.as_slice()) == held);
        if settled {
            self.remove(paper);
        }
        settled
    }
    /// Whether an undone discard may put a draft back: only while the paper (`None`: the
    /// new-paper form) has no newer draft. Restoring over one would replace edits made
    /// after the discard with the older snapshot (#115 review).
    pub fn can_restore(&self, paper: Option<PaperId>) -> bool {
        match paper {
            Some(paper) => !self.contains(paper),
            None => self.new_paper().is_none(),
        }
    }
    /// Add or replace a whole draft (a rebased draft, an undone discard).
    pub fn insert(&mut self, draft: Draft) -> Result<(), DraftError> {
        if !draft.well_formed() {
            return Err(DraftError::Invalid);
        }
        if draft.size() > MAX_DRAFT_BYTES {
            return Err(DraftError::TooLarge);
        }
        let mut next = self.clone();
        match next.papers.iter().position(|d| d.paper == draft.paper) {
            Some(index) => next.papers[index] = draft,
            None if next.papers.len() >= MAX_DRAFTS => return Err(DraftError::Full),
            None => next.papers.push(draft),
        }
        if next.to_text().len() > MAX_DRAFTS_BYTES {
            return Err(DraftError::TooLarge);
        }
        *self = next;
        Ok(())
    }
    /// Keep the new-paper form's values (all empty: no draft).
    pub fn record_new(&mut self, values: Vec<String>) -> Result<Recorded, DraftError> {
        if values.len() != details::FIELDS.len() {
            return Err(DraftError::Invalid);
        }
        if values.iter().all(|v| v.is_empty()) {
            self.new = None;
            return Ok(Recorded::Clean);
        }
        let mut next = self.clone();
        next.new = Some(values);
        let size = serde_json::to_string(&next.new).map_or(usize::MAX, |t| t.len());
        if size > MAX_DRAFT_BYTES || next.to_text().len() > MAX_DRAFTS_BYTES {
            return Err(DraftError::TooLarge);
        }
        *self = next;
        Ok(Recorded::Kept)
    }
    pub fn clear_new(&mut self) -> Option<Vec<String>> {
        self.new.take()
    }
    /// Drop a paper's draft (saved, discarded or settled); returns it.
    pub fn remove(&mut self, paper: PaperId) -> Option<Draft> {
        let index = self.papers.iter().position(|d| d.paper == paper)?;
        Some(self.papers.remove(index))
    }
    /// Add the drafts of `loaded` that this store does not have yet (edits made before the
    /// file was read win). Returns how many did not fit.
    pub fn merge(&mut self, loaded: DraftStore) -> usize {
        let mut skipped = 0;
        for draft in loaded.papers {
            if !self.contains(draft.paper) && self.insert(draft).is_err() {
                skipped += 1;
            }
        }
        if self.new.is_none()
            && let Some(values) = loaded.new
            && self.record_new(values).is_err()
        {
            skipped += 1;
        }
        skipped
    }
    /// The text the worker stores.
    pub fn to_text(&self) -> String {
        serde_json::to_string(&DraftFile {
            version: DRAFTS_VERSION,
            papers: self.papers.clone(),
            new: self.new.clone(),
        })
        .expect("drafts of strings always serialize")
    }
    /// Read a saved drafts file. Entries that do not match the form (wrong field count,
    /// duplicates, beyond the bounds) are left out and counted; a file that is not this
    /// shape at all is an error.
    pub fn parse(text: &str) -> Result<LoadedDrafts, DraftsError> {
        if text.len() > MAX_DRAFTS_BYTES {
            return Err(DraftsError::TooLarge);
        }
        #[derive(Deserialize)]
        struct Version {
            version: u8,
        }
        let version = serde_json::from_str::<Version>(text)
            .map_err(|_| DraftsError::Invalid)?
            .version;
        if version != DRAFTS_VERSION {
            return Err(DraftsError::UnsupportedVersion(version));
        }
        let file: DraftFile = serde_json::from_str(text).map_err(|_| DraftsError::Invalid)?;
        let mut store = DraftStore::default();
        let mut dropped = 0;
        for draft in file.papers {
            if store.contains(draft.paper) || store.insert(draft).is_err() {
                dropped += 1;
            }
        }
        if let Some(values) = file.new
            && store.record_new(values).is_err()
        {
            dropped += 1;
        }
        Ok(LoadedDrafts { store, dropped })
    }
}

/// The empty form of a new paper (what [`DraftStore::record_new`] compares against).
pub fn new_paper_base() -> PaperDraft {
    PaperDraft::default()
}
