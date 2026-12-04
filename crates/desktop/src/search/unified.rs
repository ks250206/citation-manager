//! #90 (M6-7) the unified search component, without GPUI: one query (text, target and
//! filter chips) for one scope, how it is executed, when an incremental search runs, which
//! replies are still current, how hits are grouped and walked with the keyboard, the local
//! search history and the view state a Search tab restores.
//!
//! The text is the #46 DSL as typed (advanced users write `tag:`, `year:`, `doi:`,
//! `collection:` and `has:pdf` themselves). Chips are added on top: those the DSL can say are
//! appended as DSL clauses; Type, Author and "No PDF", which the DSL cannot say, narrow the
//! search to the papers a library query finds first (at most [`MAX_PREFILTER`]).
use crate::shell::Scope;
use cm_protocol::{
    domain::{AttachmentId, CollectionId, PaperId, TagId},
    library_query::{LibraryFilter, PaperVisibility, TagMatch},
    search::{
        DocumentSource, MAX_SCOPE_PAPERS, SearchHit, SearchRequest, ShortTermScope, SourceSet,
        TRIGRAM_MIN_SCALARS,
        query::{self, ClauseKind},
    },
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Quiet time after the last keystroke before an incremental search is sent.
pub const DEBOUNCE_MS: u64 = 200;
/// Papers a prefilter (Type / Author / No PDF chips) may hand to the full-text search: the
/// service's `papers` scope limit.
pub const MAX_PREFILTER: u32 = MAX_SCOPE_PAPERS as u32;
/// Searches the local history keeps (newest first).
pub const MAX_HISTORY: usize = 20;
/// Chips one query can carry.
pub const MAX_CHIPS: usize = 16;
/// Longest text kept in the history or a saved view (the DSL's own input limit).
pub const MAX_TEXT_BYTES: usize = query::MAX_INPUT_BYTES;
/// Pages a collapsed "PDF text" group shows before "N more pages".
pub const PREVIEW_PAGES: usize = 2;

/// What the search looks in ("すべて / 文献 / PDF 本文 / ノート").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Target {
    #[default]
    All,
    /// Bibliographic records: title, authors, abstract, journal, tags, identifiers.
    Papers,
    /// Extracted PDF pages.
    PdfText,
    /// Annotations: highlight quotes, comments and notes.
    Notes,
}

impl Target {
    pub const ALL: [Target; 4] = [Target::All, Target::Papers, Target::PdfText, Target::Notes];
    pub fn label(self) -> &'static str {
        match self {
            Target::All => "All",
            Target::Papers => "Papers",
            Target::PdfText => "PDF text",
            Target::Notes => "Notes",
        }
    }
    /// The documents the service searches for this target.
    pub fn sources(self) -> SourceSet {
        let only = |bibliographic, pages, annotations| SourceSet {
            bibliographic,
            annotations,
            pages,
        };
        match self {
            Target::All => SourceSet::default(),
            Target::Papers => only(true, false, false),
            Target::PdfText => only(false, true, false),
            Target::Notes => only(false, false, true),
        }
    }
}

/// The kind of a filter chip. A query has at most one chip of each kind, except tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChipKind {
    Year,
    Pdf,
    Type,
    Author,
    Tag,
    Collection,
}

impl ChipKind {
    /// The "+ Filter" menu order.
    pub const ALL: [ChipKind; 6] = [
        ChipKind::Year,
        ChipKind::Pdf,
        ChipKind::Type,
        ChipKind::Author,
        ChipKind::Collection,
        ChipKind::Tag,
    ];
    pub fn label(self) -> &'static str {
        match self {
            ChipKind::Year => "Year",
            ChipKind::Pdf => "PDF",
            ChipKind::Type => "Type",
            ChipKind::Author => "Author",
            ChipKind::Tag => "Tag",
            ChipKind::Collection => "Collection",
        }
    }
    /// Chips whose value is typed (the others are picked from a list).
    pub fn typed(self) -> bool {
        matches!(self, ChipKind::Year | ChipKind::Type | ChipKind::Author)
    }
}

/// One filter chip. Names are kept for display; IDs decide what is searched.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Chip {
    /// Inclusive publication years; an open end is `None`.
    Year {
        from: Option<i32>,
        to: Option<i32>,
    },
    /// Has a PDF attachment (`true`) or none (`false`).
    HasPdf(bool),
    /// Exact persisted type, as the library filter compares it.
    Type(String),
    /// Literal part of an author's name, as the library filter compares it.
    Author(String),
    Tag {
        id: TagId,
        name: String,
    },
    Collection {
        id: CollectionId,
        name: String,
    },
}

impl Chip {
    /// The DSL cannot express this chip: the search is narrowed by a library query first.
    pub fn needs_prefilter(&self) -> bool {
        matches!(self, Chip::Type(_) | Chip::Author(_) | Chip::HasPdf(false))
    }
    pub fn kind(&self) -> ChipKind {
        match self {
            Chip::Year { .. } => ChipKind::Year,
            Chip::HasPdf(_) => ChipKind::Pdf,
            Chip::Type(_) => ChipKind::Type,
            Chip::Author(_) => ChipKind::Author,
            Chip::Tag { .. } => ChipKind::Tag,
            Chip::Collection { .. } => ChipKind::Collection,
        }
    }
    /// The text on the chip.
    pub fn label(&self) -> String {
        match self {
            Chip::Year {
                from: Some(a),
                to: Some(b),
            } if a == b => a.to_string(),
            Chip::Year {
                from: Some(a),
                to: Some(b),
            } => format!("{a}–{b}"),
            Chip::Year {
                from: Some(a),
                to: None,
            } => format!("{a} or later"),
            Chip::Year {
                from: None,
                to: Some(b),
            } => format!("Up to {b}"),
            Chip::Year { .. } => "Any year".into(),
            Chip::HasPdf(true) => "Has PDF".into(),
            Chip::HasPdf(false) => "No PDF".into(),
            Chip::Type(t) => format!("Type: {t}"),
            Chip::Author(a) => format!("Author: {a}"),
            Chip::Tag { name, .. } => format!("#{name}"),
            Chip::Collection { name, .. } => format!("Collection: {name}"),
        }
    }
    /// The value a chip editor starts with (typed chips).
    pub fn edit_text(&self) -> String {
        match self {
            Chip::Year { from, to } => match (from, to) {
                (Some(a), Some(b)) if a == b => a.to_string(),
                (a, b) => format!(
                    "{}..{}",
                    a.map(|y| y.to_string()).unwrap_or_default(),
                    b.map(|y| y.to_string()).unwrap_or_default()
                ),
            },
            Chip::Type(t) | Chip::Author(t) => t.clone(),
            other => other.label(),
        }
    }
    /// A typed chip from the editor's text, or why the text is not a value.
    pub fn parse(kind: ChipKind, text: &str) -> Result<Chip, &'static str> {
        let text = text.trim();
        match kind {
            ChipKind::Year => parse_years(text),
            ChipKind::Type | ChipKind::Author if text.is_empty() => Err("Type a value"),
            ChipKind::Type | ChipKind::Author if text.len() > 1024 || text.contains('\0') => {
                Err("The value is too long")
            }
            ChipKind::Type => Ok(Chip::Type(text.to_owned())),
            ChipKind::Author => Ok(Chip::Author(text.to_owned())),
            _ => Err("Pick a value from the list"),
        }
    }
}

/// `2018`, `2018..2024` (also `-` or `–`), `2018..` or `..2024`; years 1–9999, from ≤ to.
pub fn parse_years(text: &str) -> Result<Chip, &'static str> {
    const ERROR: &str = "Use a year (2020) or a range (2018..2024, 2018.., ..2024)";
    let year = |s: &str| -> Result<Option<i32>, &'static str> {
        let s = s.trim();
        if s.is_empty() {
            return Ok(None);
        }
        if !(1..=4).contains(&s.len()) || !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(ERROR);
        }
        match s.parse::<i32>() {
            Ok(y) if (1..=9999).contains(&y) => Ok(Some(y)),
            _ => Err(ERROR),
        }
    };
    let (from, to) = match ["..", "–", "-"].iter().find_map(|sep| text.split_once(sep)) {
        Some((a, b)) => (year(a)?, year(b)?),
        None => {
            let y = year(text)?;
            (y, y)
        }
    };
    match (from, to) {
        (None, None) => Err(ERROR),
        (Some(a), Some(b)) if a > b => Err("The first year must not be after the second"),
        _ => Ok(Chip::Year { from, to }),
    }
}

/// What one search asks: the text as typed, the target and the chips.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchSpec {
    pub text: String,
    #[serde(default)]
    pub target: Target,
    #[serde(default)]
    pub chips: Vec<Chip>,
}

impl SearchSpec {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Default::default()
        }
    }
    /// Nothing typed: the Search tab lists the scope's papers (matching the chips).
    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }
    /// No text and no chips: nothing worth remembering.
    pub fn is_empty(&self) -> bool {
        self.is_blank() && self.chips.is_empty()
    }
    /// Add a chip. A chip of a kind already present replaces it (one year range, one type, …);
    /// tags and collections are kept once per ID. Returns false when the query is full.
    pub fn set_chip(&mut self, chip: Chip) -> bool {
        let same = |c: &Chip| match (c, &chip) {
            (Chip::Tag { id: a, .. }, Chip::Tag { id: b, .. }) => a == b,
            (Chip::Collection { .. }, Chip::Collection { .. }) => true,
            (a, b) => a.kind() == b.kind(),
        };
        if let Some(existing) = self.chips.iter_mut().find(|c| same(c)) {
            *existing = chip;
            return true;
        }
        if self.chips.len() >= MAX_CHIPS {
            return false;
        }
        self.chips.push(chip);
        true
    }
    /// Remove the chip at `index` (its `×`).
    pub fn remove_chip(&mut self, index: usize) -> Option<Chip> {
        (index < self.chips.len()).then(|| self.chips.remove(index))
    }
    /// Add or remove a tag chip (the tag list in the navigation).
    pub fn toggle_tag(&mut self, id: TagId, name: &str) {
        match self
            .chips
            .iter()
            .position(|c| matches!(c, Chip::Tag { id: t, .. } if *t == id))
        {
            Some(i) => {
                self.chips.remove(i);
            }
            None => {
                self.set_chip(Chip::Tag {
                    id,
                    name: name.to_owned(),
                });
            }
        }
    }
    pub fn chip(&self, kind: ChipKind) -> Option<&Chip> {
        self.chips.iter().find(|c| c.kind() == kind)
    }
    /// Within the stored bounds (history and saved views).
    fn bounded(mut self) -> Option<Self> {
        if self.text.len() > MAX_TEXT_BYTES {
            return None;
        }
        self.chips.truncate(MAX_CHIPS);
        Some(self)
    }
}

/// How a query is executed, or why it is not sent yet.
#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    /// No text: the scope's papers that match the chips, as the paper table (library query).
    List(LibraryFilter),
    /// Text (or a condition only the DSL can say): one full-text search.
    Search(Box<Prepared>),
    /// Incremental only: a term has 1–2 characters, which the service answers with a bounded
    /// literal scan. It runs on ↩ only.
    WaitForEnter { short_terms: Vec<String> },
    /// Incremental only: the text does not parse yet (an open quote, `tag:` without a value).
    /// ↩ sends it, so the service's diagnostics and corrections are shown.
    Incomplete,
}

/// A full-text request and, when chips the DSL cannot say are on, the library filter whose
/// papers (at most [`MAX_PREFILTER`]) the request is limited to.
#[derive(Debug, Clone, PartialEq)]
pub struct Prepared {
    pub request: SearchRequest,
    pub prefilter: Option<LibraryFilter>,
}

/// Plan `spec` in `scope`. `explicit` is ↩ (or a chip / target / scope change); typing is
/// not, and then short terms and unfinished DSL wait.
pub fn plan(spec: &SearchSpec, scope: Scope, explicit: bool) -> Plan {
    let text = spec.text.trim();
    let collection_clash = scope_collection(scope).is_some_and(|scoped| {
        spec.chips
            .iter()
            .any(|c| matches!(c, Chip::Collection { id, .. } if *id != scoped))
    });
    if text.is_empty() && !collection_clash {
        return Plan::List(list_filter(spec, scope));
    }
    if !explicit && !text.is_empty() {
        match query::parse(text) {
            Err(_) => return Plan::Incomplete,
            Ok(parsed) => {
                let short_terms = short_terms(&parsed);
                if !short_terms.is_empty() {
                    return Plan::WaitForEnter { short_terms };
                }
            }
        }
    }
    let mut dsl = text.to_owned();
    let mut collection = scope_collection(scope);
    for chip in &spec.chips {
        let clause = match chip {
            Chip::Year { from, to } => Some(format!(
                "year:{:04}..{:04}",
                from.unwrap_or(1),
                to.unwrap_or(9999)
            )),
            Chip::HasPdf(true) => Some("has:pdf".into()),
            Chip::Tag { name, .. } => Some(format!("tag:{}", quote(name))),
            Chip::Collection { id, .. } if collection.is_none() => {
                collection = Some(*id);
                None
            }
            Chip::Collection { id, .. } if collection == Some(*id) => None,
            // A second collection (the scope is another one): by name, which the service
            // resolves (an ambiguous name is reported, never guessed).
            Chip::Collection { name, .. } => Some(format!("collection:{}", quote(name))),
            Chip::HasPdf(false) | Chip::Type(_) | Chip::Author(_) => None,
        };
        if let Some(clause) = clause {
            if !dsl.is_empty() {
                dsl.push(' ');
            }
            dsl.push_str(&clause);
        }
    }
    let mut request = super::request(&dsl, collection, scope == Scope::Trash, false);
    request.sources = spec.target.sources();
    request.limit = super::PAGE_SIZE;
    request.short_term_scope = ShortTermScope::Bounded;
    let prefilter = spec
        .chips
        .iter()
        .any(Chip::needs_prefilter)
        .then(|| list_filter(spec, scope));
    Plan::Search(Box::new(Prepared { request, prefilter }))
}

fn scope_collection(scope: Scope) -> Option<CollectionId> {
    match scope {
        Scope::Collection(c) => Some(c),
        _ => None,
    }
}

/// The library filter for the scope and every chip it can express (a chip collection only
/// where the scope names none).
pub fn list_filter(spec: &SearchSpec, scope: Scope) -> LibraryFilter {
    let mut filter = LibraryFilter::default();
    scope.apply(&mut filter);
    filter.tag_match = TagMatch::All;
    for chip in &spec.chips {
        match chip {
            Chip::Year { from, to } => {
                filter.year_from = *from;
                filter.year_to = *to;
            }
            Chip::HasPdf(has) => filter.has_pdf = Some(*has),
            Chip::Type(t) => filter.paper_type = Some(t.clone()),
            Chip::Author(a) => filter.author = Some(a.clone()),
            Chip::Tag { id, .. } => {
                if !filter.tags.contains(id) {
                    filter.tags.push(*id)
                }
            }
            Chip::Collection { id, .. } => {
                if filter.collection.is_none() {
                    filter.collection = Some(*id);
                }
            }
        }
    }
    filter
}

/// Quote a name as one DSL value (`"` and `\` escaped).
pub fn quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        if matches!(c, '"' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// Terms and phrases shorter than the trigram index can serve (the service's own rule).
fn short_terms(parsed: &query::Query) -> Vec<String> {
    parsed
        .clauses
        .iter()
        .filter_map(|c| match &c.kind {
            ClauseKind::Term(t) | ClauseKind::Phrase(t)
                if t.chars().count() < TRIGRAM_MIN_SCALARS =>
            {
                Some(t.clone())
            }
            _ => None,
        })
        .collect()
}

/// What a prefilter's library page means for the search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Narrowed {
    /// No paper matches the chips: there is nothing to search (never "the whole library").
    Nothing,
    /// Search these papers; `truncated` when more matched than the service accepts.
    Papers {
        papers: Vec<PaperId>,
        truncated: bool,
    },
}

pub fn narrow(papers: Vec<PaperId>, more: bool) -> Narrowed {
    if papers.is_empty() {
        return Narrowed::Nothing;
    }
    let truncated = more || papers.len() > MAX_SCOPE_PAPERS;
    let mut papers = papers;
    papers.truncate(MAX_SCOPE_PAPERS);
    Narrowed::Papers { papers, truncated }
}

/// The visibility a scope searches.
pub fn visibility(scope: Scope) -> PaperVisibility {
    if scope == Scope::Trash {
        PaperVisibility::Deleted
    } else {
        PaperVisibility::Active
    }
}

// ---- the scope chip ------------------------------------------------------------------------

/// The scope chip left of the search box (ADR §5): the place being browsed (`local`: the
/// active list or search tab's scope, the whole library elsewhere) and whether the box is
/// switched to the whole library instead (⇧⌘F, or a click on the chip). Switching back
/// returns to `local`, so the collection is never lost while its results are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScopeChip {
    pub local: Scope,
    pub all: bool,
}

impl Default for ScopeChip {
    fn default() -> Self {
        Self {
            local: Scope::Library,
            all: false,
        }
    }
}

impl ScopeChip {
    /// What the box searches now.
    pub fn scope(self) -> Scope {
        if self.all { Scope::Library } else { self.local }
    }
    /// Whether the chip can switch (there is a narrower place to return to).
    pub fn switchable(self) -> bool {
        self.local != Scope::Library
    }
    /// ⇧⌘F / a click: the whole library, or back to the place being browsed.
    pub fn toggle(&mut self) {
        self.all = self.switchable() && !self.all;
    }
    /// ⌘F: the place being browsed.
    pub fn reset(&mut self) {
        self.all = false;
    }
    /// The active tab changed. The whole-library search a scoped place switched to keeps
    /// that place; every other tab is its own place (a list or search its scope, anything
    /// else the whole library).
    pub fn follow(&mut self, active: &crate::shell::ObjectRef) {
        use crate::shell::ObjectRef;
        match active {
            ObjectRef::Search(Scope::Library) if self.all => {}
            // #96 a smart collection is a search itself: the box searches the library.
            ObjectRef::List(scope) | ObjectRef::Search(scope) => {
                self.local = scope.searchable();
                self.all = false;
            }
            _ => *self = Self::default(),
        }
    }
}

// ---- incremental search: debounce and staleness ---------------------------------------

/// Generations of the query being edited. Every change (a keystroke, a chip, the target, the
/// scope, the tab) starts a new generation; a reply is applied only if it answers the current
/// one, so what is shown always belongs to the latest query in the latest scope. Typing waits
/// [`DEBOUNCE_MS`] after the last keystroke; discrete changes run at once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Incremental {
    generation: u64,
    due: Option<u64>,
}

impl Incremental {
    /// A keystroke at `now_ms`: the previous generation is superseded (its reply will be
    /// dropped) and the new one is due after the quiet time.
    pub fn typed(&mut self, now_ms: u64) -> u64 {
        self.generation += 1;
        self.due = Some(now_ms + DEBOUNCE_MS);
        self.generation
    }
    /// ↩, a chip, the target or the scope: supersede and run now.
    pub fn now(&mut self) -> u64 {
        self.generation += 1;
        self.due = None;
        self.generation
    }
    /// Forget the query (another tab, the box cleared): replies on their way are dropped.
    pub fn cancel(&mut self) {
        self.generation += 1;
        self.due = None;
    }
    /// Keep the results already shown (a tab comes back to its finished search): earlier
    /// replies are still dropped, and the returned generation is the one that "load more"
    /// must answer for its pages to be accepted.
    pub fn retain(&mut self) -> u64 {
        self.cancel();
        self.generation
    }
    /// The generation to send once its quiet time has passed (once).
    pub fn poll(&mut self, now_ms: u64) -> Option<u64> {
        match self.due {
            Some(due) if now_ms >= due => {
                self.due = None;
                Some(self.generation)
            }
            _ => None,
        }
    }
    pub fn pending(&self) -> bool {
        self.due.is_some()
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    /// Whether a reply sent for `generation` may be shown.
    pub fn is_current(&self, generation: u64) -> bool {
        generation == self.generation && self.due.is_none()
    }
}

// ---- grouping ---------------------------------------------------------------------------

/// The result sections, in the order they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Papers,
    PdfText,
    Notes,
}

impl Section {
    pub fn label(self) -> &'static str {
        match self {
            Section::Papers => "Papers",
            Section::PdfText => "PDF text",
            Section::Notes => "Notes",
        }
    }
}

/// The page hits of one paper, as one result (indices into the hits, by page).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageGroup {
    pub paper: PaperId,
    /// Hit indices ordered by page (then PDF).
    pub pages: Vec<usize>,
    /// The best-ranked page hit (what ↩ on the group opens).
    pub best: usize,
}

/// Hits by kind: metadata, PDF pages (one group per paper), notes. Each list is in rank order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Grouped {
    pub papers: Vec<usize>,
    pub pages: Vec<PageGroup>,
    pub notes: Vec<usize>,
}

impl Grouped {
    pub fn group(hits: &[SearchHit]) -> Self {
        let mut grouped = Grouped::default();
        for (i, hit) in hits.iter().enumerate() {
            match hit.source {
                DocumentSource::Paper => grouped.papers.push(i),
                DocumentSource::Annotation => grouped.notes.push(i),
                DocumentSource::Page => {
                    match grouped.pages.iter_mut().find(|g| g.paper == hit.paper_id) {
                        Some(group) => group.pages.push(i),
                        None => grouped.pages.push(PageGroup {
                            paper: hit.paper_id,
                            pages: vec![i],
                            best: i,
                        }),
                    }
                }
            }
        }
        for group in &mut grouped.pages {
            group.pages.sort_by_key(|&i| {
                let h = &hits[i];
                (
                    h.page_index.unwrap_or(u32::MAX),
                    h.attachment_id.map(|a| a.0),
                )
            });
        }
        grouped
    }
    /// Distinct papers with at least one hit.
    pub fn paper_count(hits: &[SearchHit]) -> usize {
        hits.iter()
            .map(|h| h.paper_id)
            .collect::<HashSet<_>>()
            .len()
    }
}

/// A result row's identity, kept across "load more" and tab switches (not a row number).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RowKey {
    Paper(PaperId),
    PageGroup(PaperId),
    Page {
        paper: PaperId,
        attachment: Option<AttachmentId>,
        page: u32,
    },
    /// "N more pages" / "Show fewer pages" of a group.
    More(PaperId),
    Note {
        paper: PaperId,
        annotation: String,
    },
}

/// One drawn row of the results.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// A section title with its hit count (not focusable).
    Header(Section, usize),
    Paper(usize),
    /// The paper of a page group (index into `Grouped::pages`).
    PageGroup(usize),
    /// One page hit of a group: (group, hit).
    Page(usize, usize),
    /// Expand / collapse a group: (group, pages hidden while collapsed).
    More(usize, usize),
    Note(usize),
}

pub fn key(row: Row, grouped: &Grouped, hits: &[SearchHit]) -> Option<RowKey> {
    Some(match row {
        Row::Header(..) => return None,
        Row::Paper(i) => RowKey::Paper(hits[i].paper_id),
        Row::PageGroup(g) => RowKey::PageGroup(grouped.pages[g].paper),
        Row::Page(_, i) => RowKey::Page {
            paper: hits[i].paper_id,
            attachment: hits[i].attachment_id,
            page: hits[i].page_index.unwrap_or(0),
        },
        Row::More(g, _) => RowKey::More(grouped.pages[g].paper),
        Row::Note(i) => RowKey::Note {
            paper: hits[i].paper_id,
            annotation: hits[i].annotation_id.clone().unwrap_or_default(),
        },
    })
}

/// The rows to draw: sections in order, page groups collapsed to [`PREVIEW_PAGES`] unless
/// their paper is in `expanded`.
pub fn rows(grouped: &Grouped, expanded: &HashSet<PaperId>) -> Vec<Row> {
    let mut rows = Vec::new();
    if !grouped.papers.is_empty() {
        rows.push(Row::Header(Section::Papers, grouped.papers.len()));
        rows.extend(grouped.papers.iter().map(|&i| Row::Paper(i)));
    }
    if !grouped.pages.is_empty() {
        let total = grouped.pages.iter().map(|g| g.pages.len()).sum();
        rows.push(Row::Header(Section::PdfText, total));
        for (g, group) in grouped.pages.iter().enumerate() {
            rows.push(Row::PageGroup(g));
            let open = expanded.contains(&group.paper);
            let shown = if open {
                group.pages.len()
            } else {
                group.pages.len().min(PREVIEW_PAGES)
            };
            rows.extend(group.pages[..shown].iter().map(|&i| Row::Page(g, i)));
            if group.pages.len() > PREVIEW_PAGES {
                rows.push(Row::More(g, group.pages.len() - PREVIEW_PAGES));
            }
        }
    }
    if !grouped.notes.is_empty() {
        rows.push(Row::Header(Section::Notes, grouped.notes.len()));
        rows.extend(grouped.notes.iter().map(|&i| Row::Note(i)));
    }
    rows
}

/// The row the cursor moves to with ↓ (`forward`) or ↑: the next focusable row, staying on
/// the last / first. Without a cursor (or one no longer shown) ↓ starts at the first row.
pub fn step(
    rows: &[Row],
    grouped: &Grouped,
    hits: &[SearchHit],
    cursor: Option<&RowKey>,
    forward: bool,
) -> Option<RowKey> {
    let keys: Vec<RowKey> = rows.iter().filter_map(|&r| key(r, grouped, hits)).collect();
    let at = cursor.and_then(|c| keys.iter().position(|k| k == c));
    let next = match (at, forward) {
        (None, true) => 0,
        (None, false) => keys.len().checked_sub(1)?,
        (Some(i), true) => (i + 1).min(keys.len() - 1),
        (Some(i), false) => i.saturating_sub(1),
    };
    keys.get(next).cloned()
}

/// What ↩ (or a click) on a row does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activate {
    /// Open this hit (metadata → the paper, page → the PDF at that page, note → the note).
    Open(usize),
    /// Expand or collapse this group's pages.
    Toggle(PaperId),
}

pub fn activate(row: &RowKey, grouped: &Grouped, hits: &[SearchHit]) -> Option<Activate> {
    let find = |pred: &dyn Fn(&SearchHit) -> bool| hits.iter().position(pred);
    match row {
        RowKey::Paper(p) => {
            find(&|h| h.source == DocumentSource::Paper && h.paper_id == *p).map(Activate::Open)
        }
        RowKey::PageGroup(p) => grouped
            .pages
            .iter()
            .find(|g| g.paper == *p)
            .map(|g| Activate::Open(g.best)),
        RowKey::Page {
            paper,
            attachment,
            page,
        } => find(&|h| {
            h.source == DocumentSource::Page
                && h.paper_id == *paper
                && h.attachment_id == *attachment
                && h.page_index == Some(*page)
        })
        .map(Activate::Open),
        RowKey::More(p) => Some(Activate::Toggle(*p)),
        RowKey::Note { paper, annotation } => find(&|h| {
            h.source == DocumentSource::Annotation
                && h.paper_id == *paper
                && h.annotation_id.as_deref() == Some(annotation.as_str())
        })
        .map(Activate::Open),
    }
}

/// → expands (and ← collapses) the group the cursor is in; ← on a page moves to its group.
/// Returns the new cursor and the papers expanded.
pub fn expand(cursor: &RowKey, open: bool, expanded: &mut HashSet<PaperId>) -> RowKey {
    let paper = match cursor {
        RowKey::PageGroup(p) | RowKey::More(p) => *p,
        RowKey::Page { paper, .. } => *paper,
        other => return other.clone(),
    };
    if open {
        expanded.insert(paper);
        cursor.clone()
    } else {
        expanded.remove(&paper);
        RowKey::PageGroup(paper)
    }
}

// ---- history and the Search tab's view state ---------------------------------------------

/// Searches run on this computer, newest first. Kept only in the private UI session file and
/// cleared on request; never sent anywhere.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SearchHistory(Vec<SearchSpec>);

impl SearchHistory {
    /// Remember a search that was run (↩ or a hit opened). Blank queries are not kept; a
    /// repeated one moves to the front.
    pub fn record(&mut self, spec: &SearchSpec) {
        if spec.is_blank() {
            return;
        }
        let Some(spec) = SearchSpec {
            text: spec.text.trim().to_owned(),
            ..spec.clone()
        }
        .bounded() else {
            return;
        };
        self.0.retain(|s| *s != spec);
        self.0.insert(0, spec);
        self.0.truncate(MAX_HISTORY);
    }
    pub fn entries(&self) -> &[SearchSpec] {
        &self.0
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// A history read from disk, within bounds (oversized entries dropped, list cut).
    pub fn sanitized(self) -> Self {
        let mut out = SearchHistory::default();
        for spec in self.0.into_iter().rev() {
            out.record(&spec);
        }
        out
    }
}

/// A Search tab's view state: what is searched, where the keyboard cursor is, which page
/// groups are open and how far the results are scrolled. The shell keeps it per Search object
/// (tab switches, Back / Forward); M6-11 stores it in the saved tab. Results are not part of
/// it: they are searched again when the tab is shown.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchViewState {
    pub spec: SearchSpec,
    #[serde(default)]
    pub cursor: Option<RowKey>,
    #[serde(default)]
    pub expanded: Vec<PaperId>,
    /// Scroll offset of the results, in logical pixels from the top.
    #[serde(default)]
    pub scroll: f32,
}

impl SearchViewState {
    pub fn expanded_set(&self) -> HashSet<PaperId> {
        self.expanded.iter().copied().collect()
    }
    /// A state read back (from a saved tab): text within bounds, a usable scroll offset.
    pub fn sanitized(self) -> Option<Self> {
        let spec = self.spec.bounded()?;
        Some(Self {
            spec,
            scroll: if self.scroll.is_finite() {
                self.scroll.max(0.0)
            } else {
                0.0
            },
            ..self
        })
    }
}

/// A one-line description of what is being searched, for the status line and history menu.
pub fn describe(spec: &SearchSpec) -> String {
    let mut parts = Vec::new();
    if !spec.is_blank() {
        parts.push(format!("“{}”", spec.text.trim()));
    }
    if spec.target != Target::All {
        parts.push(format!("in {}", spec.target.label()));
    }
    parts.extend(spec.chips.iter().map(Chip::label));
    if parts.is_empty() {
        "Everything".into()
    } else {
        parts.join(" · ")
    }
}
