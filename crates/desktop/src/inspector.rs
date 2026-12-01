//! #108 (M6-18) the Inspector: a read-first view of the selected paper with collapsible
//! sections, inline editing and a summary of a multiple selection (application-shell §21).
//!
//! GPUI-free so the default lane tests it (`crates/desktop/tests/inspector.rs`). The native
//! host (`native/inspector_ui.rs`) draws it; editing still goes through the details form's
//! fields, the per-paper drafts (#89) and the existing preview / save.
use crate::details::FIELDS;
use cm_protocol::domain::{Paper, PaperId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};

/// One collapsible section of the single-paper Inspector, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    Metadata,
    Abstract,
    Attachments,
    Collections,
    Tags,
    Notes,
    Related,
}

impl Section {
    pub const ALL: [Section; 7] = [
        Section::Metadata,
        Section::Abstract,
        Section::Attachments,
        Section::Collections,
        Section::Tags,
        Section::Notes,
        Section::Related,
    ];
    /// The heading shown in the Inspector and the jump menu.
    pub fn title(self) -> &'static str {
        match self {
            Section::Metadata => "Metadata",
            Section::Abstract => "Abstract",
            Section::Attachments => "Attachments",
            Section::Collections => "Collections",
            Section::Tags => "Tags",
            Section::Notes => "Notes & annotations",
            Section::Related => "Related papers",
        }
    }
    /// The stable name saved in `ui-session.json`.
    pub fn key(self) -> &'static str {
        match self {
            Section::Metadata => "metadata",
            Section::Abstract => "abstract",
            Section::Attachments => "attachments",
            Section::Collections => "collections",
            Section::Tags => "tags",
            Section::Notes => "notes",
            Section::Related => "related",
        }
    }
    pub fn from_key(key: &str) -> Option<Section> {
        Section::ALL.into_iter().find(|s| s.key() == key)
    }
    /// The command that shows (expands and scrolls to) this section.
    pub fn command(self) -> &'static str {
        use crate::commands::inspector_ids as ids;
        match self {
            Section::Metadata => ids::METADATA,
            Section::Abstract => ids::ABSTRACT,
            Section::Attachments => ids::ATTACHMENTS,
            Section::Collections => ids::COLLECTIONS,
            Section::Tags => ids::TAGS,
            Section::Notes => ids::NOTES,
            Section::Related => ids::RELATED,
        }
    }
    pub fn for_command(id: &str) -> Option<Section> {
        Section::ALL.into_iter().find(|s| s.command() == id)
    }
}

/// Which sections are collapsed. Saved in `ui-session.json` (`inspector`) as the keys of
/// the collapsed sections; unknown keys (a newer build's sections) are ignored on load, so a
/// file written by another build never makes the whole session unreadable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SavedSections", into = "SavedSections")]
pub struct Sections {
    collapsed: BTreeSet<Section>,
}

/// The default: Abstract and Notes start collapsed (the wireframe `inspector.svg`), so the
/// header, metadata and attachments are visible without scrolling at 320 px.
pub const COLLAPSED_BY_DEFAULT: [Section; 2] = [Section::Abstract, Section::Notes];

impl Default for Sections {
    fn default() -> Self {
        Self {
            collapsed: COLLAPSED_BY_DEFAULT.into_iter().collect(),
        }
    }
}

impl Sections {
    pub fn is_open(&self, section: Section) -> bool {
        !self.collapsed.contains(&section)
    }
    /// Expand or collapse one section; returns whether it is open now.
    pub fn toggle(&mut self, section: Section) -> bool {
        if !self.collapsed.remove(&section) {
            self.collapsed.insert(section);
        }
        self.is_open(section)
    }
    /// Expand `section` (jumping to it). Returns whether anything changed.
    pub fn open(&mut self, section: Section) -> bool {
        self.collapsed.remove(&section)
    }
    pub fn set_all(&mut self, open: bool) {
        self.collapsed = if open {
            BTreeSet::new()
        } else {
            Section::ALL.into_iter().collect()
        };
    }
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedSections {
    collapsed: Vec<String>,
}

impl From<SavedSections> for Sections {
    fn from(saved: SavedSections) -> Self {
        Self {
            collapsed: saved
                .collapsed
                .iter()
                .filter_map(|k| Section::from_key(k))
                .collect(),
        }
    }
}

impl From<Sections> for SavedSections {
    fn from(sections: Sections) -> Self {
        Self {
            collapsed: sections
                .collapsed
                .iter()
                .map(|s| s.key().to_owned())
                .collect(),
        }
    }
}

/// A value of the details form (an index into [`FIELDS`] and the form's values).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    Title,
    Abstract,
    Doi,
    Year,
    Type,
    Journal,
    Authors,
    Date,
    Volume,
    Issue,
    Pages,
    Url,
    Language,
    CitationKey,
}

impl Field {
    /// Same order as [`FIELDS`] and `details::values`.
    pub const ALL: [Field; 14] = [
        Field::Title,
        Field::Abstract,
        Field::Doi,
        Field::Year,
        Field::Type,
        Field::Journal,
        Field::Authors,
        Field::Date,
        Field::Volume,
        Field::Issue,
        Field::Pages,
        Field::Url,
        Field::Language,
        Field::CitationKey,
    ];
    /// The form field this value is edited in.
    pub fn index(self) -> usize {
        Field::ALL.iter().position(|f| *f == self).expect("listed")
    }
    pub fn from_index(index: usize) -> Option<Field> {
        Field::ALL.get(index).copied()
    }
    /// The short label of the value in the Inspector.
    pub fn label(self) -> &'static str {
        match self {
            Field::Title => "Title",
            Field::Abstract => "Abstract",
            Field::Doi => "DOI",
            Field::Year => "Year",
            Field::Type => "Type",
            Field::Journal => "Journal",
            Field::Authors => "Authors",
            Field::Date => "Date",
            Field::Volume => "Volume",
            Field::Issue => "Issue",
            Field::Pages => "Pages",
            Field::Url => "URL",
            Field::Language => "Language",
            Field::CitationKey => "Citation key",
        }
    }
    /// The form's label (with its input hint, e.g. authors separated by `;`).
    pub fn form_label(self) -> &'static str {
        FIELDS[self.index()]
    }
    /// Where the value is shown: the header (title, authors, year, journal), the Metadata
    /// section or the Abstract section.
    pub fn section(self) -> Option<Section> {
        match self {
            Field::Title | Field::Authors | Field::Year | Field::Journal => None,
            Field::Abstract => Some(Section::Abstract),
            _ => Some(Section::Metadata),
        }
    }
}

/// The header's values, then the Metadata section's, then the abstract: the order the
/// Inspector shows them and Tab / ⇧Tab move through while editing inline.
pub const EDIT_ORDER: [Field; 14] = [
    Field::Title,
    Field::Authors,
    Field::Year,
    Field::Journal,
    Field::Type,
    Field::Doi,
    Field::Date,
    Field::Volume,
    Field::Issue,
    Field::Pages,
    Field::Url,
    Field::Language,
    Field::CitationKey,
    Field::Abstract,
];

/// The Metadata section's editable values, in order.
pub fn metadata_fields() -> impl Iterator<Item = Field> {
    EDIT_ORDER
        .into_iter()
        .filter(|f| f.section() == Some(Section::Metadata))
}

/// The value after (or before, `back`) `field` in [`EDIT_ORDER`], wrapping around.
pub fn next_field(field: Field, back: bool) -> Field {
    let i = EDIT_ORDER.iter().position(|f| *f == field).expect("listed");
    let n = EDIT_ORDER.len();
    EDIT_ORDER[if back { (i + n - 1) % n } else { (i + 1) % n }]
}

/// An inline edit in progress: the paper it was started on (captured when the value was
/// chosen), the value and what it held before, so Esc puts that back. Every keystroke goes
/// into the form and the paper's draft (#89) as before; nothing is saved here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineEdit {
    pub paper: PaperId,
    pub field: Field,
    pub before: String,
}

/// Why an inline edit cannot start (or continue).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditRefusal {
    /// The Inspector shows another paper than the value was chosen on (or none): nothing
    /// is edited (application-shell §4 / §16, `TargetChanged`).
    TargetChanged,
    /// Several papers are selected: single-paper editing is not offered.
    SeveralSelected,
    /// A request is running; the fields are locked until it ends.
    Busy,
}

impl EditRefusal {
    pub fn text(self) -> &'static str {
        match self {
            EditRefusal::TargetChanged => "The selection changed; nothing was edited",
            EditRefusal::SeveralSelected => "Select only one paper to edit its fields",
            EditRefusal::Busy => "Wait for the current operation",
        }
    }
}

/// What the Inspector shows when an inline edit is asked for `field` of `captured` (the
/// paper the value belonged to when it was clicked or chosen with the keyboard).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditCheck {
    /// The paper the Inspector shows now.
    pub open: Option<PaperId>,
    /// Papers selected in the list (0 or 1 for single-paper editing).
    pub selected: usize,
    pub busy: bool,
}

/// Start an inline edit, or say why not. The captured paper must still be the one shown:
/// a click on a value drawn for one paper never edits another.
pub fn begin_edit(
    captured: PaperId,
    field: Field,
    before: String,
    check: EditCheck,
) -> Result<InlineEdit, EditRefusal> {
    if check.open != Some(captured) {
        return Err(EditRefusal::TargetChanged);
    }
    if check.selected > 1 {
        return Err(EditRefusal::SeveralSelected);
    }
    if check.busy {
        return Err(EditRefusal::Busy);
    }
    Ok(InlineEdit {
        paper: captured,
        field,
        before,
    })
}

impl InlineEdit {
    /// The edit still belongs to what the Inspector shows; otherwise it ends without
    /// touching any form (the other paper's edits are already its draft).
    pub fn still_valid(&self, open: Option<PaperId>) -> bool {
        open == Some(self.paper)
    }
}

/// What the Inspector body shows (application-shell §2 ⑧, wireframe `inspector.svg`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Nothing selected and no paper open.
    Empty,
    /// One paper: header, actions and sections.
    One(PaperId),
    /// Several papers selected: count, what they share and bulk actions; no editor.
    Several(usize),
    /// The New paper form (not saved yet): every field as an input, then Preview.
    NewPaper,
    /// A paper is being loaded (selection changed, the reply is on its way).
    Loading,
}

/// Decide the Inspector's mode from the selection and the open paper. `new_form`: the form
/// is the New paper form (⌘N, a DOI lookup's manual form), asked for explicitly; it is shown
/// whatever rows are still selected, until a stored paper is shown again.
pub fn mode(selected: &[PaperId], open: Option<PaperId>, new_form: bool) -> Mode {
    if new_form && open.is_none() {
        return Mode::NewPaper;
    }
    match selected {
        [_, _, ..] => Mode::Several(selected.len()),
        [one] if open == Some(*one) => Mode::One(*one),
        [_] => Mode::Loading,
        [] => match open {
            Some(p) => Mode::One(p),
            None => Mode::Empty,
        },
    }
}

/// What the Details view of the active tab shows. A Paper tab (`paper_tab`) always shows its
/// paper (loading until it is in the form). Any other Details view, including the
/// full-width reading layout (Expand) of a List or Search tab, is that tab's Inspector and
/// follows [`mode`]: the width of the view never turns it into a stored-paper view.
///
/// `held`: the form has unsaved edits that could not be kept as a draft (#89: moving to
/// another paper refused to replace them). Then the Inspector keeps showing the paper those
/// edits belong to, whatever the list selection became (a tab switch restores another
/// paper's selection), so its fields and Save / Discard stay reachable instead of a
/// "Loading paper…" that nothing would resolve.
pub fn shown(
    paper_tab: bool,
    selected: &[PaperId],
    open: Option<PaperId>,
    new_form: bool,
    held: bool,
) -> Mode {
    if paper_tab {
        return open.map_or(Mode::Loading, Mode::One);
    }
    // Only a selection that left the open paper out means its edits were held: a kept
    // draft applied to the form is dirty too, and a selection that includes the open paper
    // (one paper, or several with ⌘-click) keeps its own state.
    if held
        && let Some(paper) = open
        && !selected.contains(&paper)
    {
        return Mode::One(paper);
    }
    mode(selected, open, new_form)
}

/// A value several papers share, or how many different ones they have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Common {
    /// Every paper has this value.
    Same(String),
    /// They differ: this many distinct values (papers without one not counted).
    Mixed(usize),
    /// None of them has a value.
    Missing,
}

impl Common {
    fn of<'a>(values: impl Iterator<Item = Option<&'a str>>) -> Common {
        let mut seen: Vec<&str> = Vec::new();
        let mut missing = false;
        for v in values {
            match v.map(str::trim).filter(|v| !v.is_empty()) {
                Some(v) if !seen.contains(&v) => seen.push(v),
                Some(_) => {}
                None => missing = true,
            }
        }
        match (seen.as_slice(), missing) {
            ([], _) => Common::Missing,
            ([one], false) => Common::Same((*one).to_owned()),
            (many, _) => Common::Mixed(many.len().max(2)),
        }
    }
    /// "Journal article", "3 different", "—" (`what` names the plural, e.g. "journals").
    pub fn text(&self, what: &str) -> String {
        match self {
            Common::Same(v) => v.clone(),
            Common::Mixed(n) => format!("{n} different {what}"),
            Common::Missing => "—".into(),
        }
    }
}

/// What a multiple selection shares, computed from the loaded rows only (nothing is
/// fetched for it). Collections and tags are not compared: the list rows do not carry them
/// and reading every paper's memberships would be one request per paper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub count: usize,
    /// Earliest and latest year among those that have one.
    pub years: Option<(i32, i32)>,
    pub without_year: usize,
    pub types: Common,
    pub journals: Common,
    pub with_pdf: usize,
    pub drafts: usize,
    /// Selected papers that are not loaded any more (a reload removed them).
    pub missing: usize,
}

pub fn summary(
    selected: &[PaperId],
    rows: &[Paper],
    with_pdf: &HashSet<PaperId>,
    drafts: &HashSet<PaperId>,
) -> Summary {
    let papers: Vec<&Paper> = selected
        .iter()
        .filter_map(|id| rows.iter().find(|p| p.id == *id))
        .collect();
    let years: Vec<i32> = papers.iter().filter_map(|p| p.bibliography.year).collect();
    Summary {
        count: selected.len(),
        years: years.iter().min().copied().zip(years.iter().max().copied()),
        without_year: papers.len() - years.len(),
        types: Common::of(papers.iter().map(|p| p.bibliography.paper_type.as_deref())),
        journals: Common::of(papers.iter().map(|p| p.bibliography.journal.as_deref())),
        with_pdf: selected.iter().filter(|id| with_pdf.contains(id)).count(),
        drafts: selected.iter().filter(|id| drafts.contains(id)).count(),
        missing: selected.len() - papers.len(),
    }
}

impl Summary {
    /// "2018–2024", "2024", "—", with " (1 without)" when some have none.
    pub fn years_text(&self) -> String {
        let range = match self.years {
            None => "—".to_string(),
            Some((a, b)) if a == b => a.to_string(),
            Some((a, b)) => format!("{a}–{b}"),
        };
        if self.without_year > 0 && self.years.is_some() {
            format!("{range} ({} without)", self.without_year)
        } else {
            range
        }
    }
}

/// The header line under the authors: "2024 · Electrochimica Acta", "2024", "No year".
pub fn year_journal(year: &str, journal: &str) -> String {
    match (year.trim(), journal.trim()) {
        ("", "") => "No year or journal".into(),
        (y, "") => y.into(),
        ("", j) => j.into(),
        (y, j) => format!("{y} · {j}"),
    }
}

/// The form's authors value ("A; B; C") as the header shows it: up to `max` names, then
/// "et al.". Empty: "No authors".
pub fn authors_line(authors: &str, max: usize) -> String {
    let names: Vec<&str> = authors
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    match names.len() {
        0 => "No authors".into(),
        n if n <= max => names.join(", "),
        _ => format!("{} et al.", names[..max].join(", ")),
    }
}

/// A collection's path for the Collections section ("Thesis › Chapter 2"); stops at a
/// cycle or a missing parent instead of looping.
pub fn collection_path(
    id: cm_protocol::domain::CollectionId,
    collections: &[cm_protocol::domain::Collection],
) -> String {
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    let mut next = Some(id);
    while let Some(current) = next {
        if !seen.insert(current) {
            break;
        }
        match collections.iter().find(|c| c.id == current) {
            Some(c) => {
                names.push(c.name.clone());
                next = c.parent;
            }
            None => break,
        }
    }
    names.reverse();
    names.join(" › ")
}
