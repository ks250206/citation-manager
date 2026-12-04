//! #97 (M6-14) quick copy of citations: the formats a copy can use, the request/reply the
//! daemon answers, and the five plain-text citation styles (ACS, RSC, Nature, IEEE, APA).
//!
//! Pure and in-house (no CSL processor, no bundled CSL style files; see the
//! `citation-copy` ADR for the decision and the exact rules). BibTeX and RIS are not
//! formatted here: the daemon reuses the #13 serializers of `cm-metadata` for them.
//!
//! The fields the domain has no place for (book title, publisher, edition, university)
//! come in as [`CitationExtras`], already plain text: this module never reads
//! `extra_json`, whose BibTeX pairs are raw TeX (decoded by
//! `cm_metadata::citation::citation_extras`).
//!
//! The output is plain text (the clipboard carries no rich text), one reference per line,
//! in the order the caller gives. With more than one paper the numeric styles put their
//! list marker in front ("(1) " ACS, "1 " RSC, "1. " Nature, "[1] " IEEE); APA has none.
use crate::{ServiceError, import::normalize::invalid};
use cm_domain::{Contributor, Paper, PaperId};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Papers one copy may cite. A larger selection is refused before anything is read.
pub const MAX_CITE_PAPERS: usize = 5_000;
/// Text one copy may return (BibTeX with abstracts is the large case).
pub const MAX_CITE_BYTES: usize = 16 * 1024 * 1024;

/// What a copy puts on the clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CitationFormat {
    #[default]
    Acs,
    Rsc,
    Nature,
    Ieee,
    Apa,
    Bibtex,
    Ris,
}

impl CitationFormat {
    /// In the order menus and the palette list them.
    pub const ALL: [CitationFormat; 7] = [
        CitationFormat::Acs,
        CitationFormat::Rsc,
        CitationFormat::Nature,
        CitationFormat::Ieee,
        CitationFormat::Apa,
        CitationFormat::Bibtex,
        CitationFormat::Ris,
    ];
    pub fn label(self) -> &'static str {
        match self {
            CitationFormat::Acs => "ACS",
            CitationFormat::Rsc => "RSC",
            CitationFormat::Nature => "Nature",
            CitationFormat::Ieee => "IEEE",
            CitationFormat::Apa => "APA",
            CitationFormat::Bibtex => "BibTeX",
            CitationFormat::Ris => "RIS",
        }
    }
    /// The citation style, or `None` for the data formats (BibTeX, RIS).
    pub fn style(self) -> Option<CitationStyle> {
        match self {
            CitationFormat::Acs => Some(CitationStyle::Acs),
            CitationFormat::Rsc => Some(CitationStyle::Rsc),
            CitationFormat::Nature => Some(CitationStyle::Nature),
            CitationFormat::Ieee => Some(CitationStyle::Ieee),
            CitationFormat::Apa => Some(CitationStyle::Apa),
            CitationFormat::Bibtex | CitationFormat::Ris => None,
        }
    }
    pub fn is_default(&self) -> bool {
        *self == CitationFormat::default()
    }
}

/// The citation styles this module formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CitationStyle {
    Acs,
    Rsc,
    Nature,
    Ieee,
    Apa,
}

/// Cite exactly these papers, in this order, in `format`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CiteRequest {
    pub papers: Vec<PaperId>,
    pub format: CitationFormat,
}

impl CiteRequest {
    /// 1..=[`MAX_CITE_PAPERS`] unique, non-nil IDs.
    pub fn validate(&self) -> Result<(), ServiceError> {
        if self.papers.is_empty() {
            return Err(invalid("select at least one paper to cite"));
        }
        if self.papers.len() > MAX_CITE_PAPERS {
            return Err(invalid(&format!(
                "cite at most {MAX_CITE_PAPERS} papers at a time"
            )));
        }
        let unique: HashSet<_> = self.papers.iter().collect();
        if unique.len() != self.papers.len() || self.papers.iter().any(|p| p.0.is_nil()) {
            return Err(invalid("cite requires unique non-nil paper IDs"));
        }
        Ok(())
    }
}

/// The copied text and how many papers it cites (in the request's order).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Citations {
    pub format: CitationFormat,
    pub count: usize,
    pub text: String,
}

/// What a citation needs beyond the paper's own fields, as plain text (no TeX escapes or
/// protection braces). The caller reads them from what the import kept.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CitationExtras {
    /// The book or proceedings a chapter or conference paper is in (when `journal` is empty).
    pub book_title: Option<String>,
    pub publisher: Option<String>,
    /// A book's edition as stored ("11", "2nd", "Revised edition"); a first edition is
    /// not cited.
    pub edition: Option<String>,
    /// The university of a thesis.
    pub school: Option<String>,
}

/// The reference list for `papers`, in that order: one line per paper, numbered by the
/// style's list marker when there is more than one.
pub fn bibliography(style: CitationStyle, papers: &[(Paper, CitationExtras)]) -> String {
    let numbered = papers.len() > 1;
    papers
        .iter()
        .enumerate()
        .map(|(i, (p, extras))| {
            let entry = reference(style, p, extras);
            if numbered {
                format!("{}{entry}", marker(style, i + 1))
            } else {
                entry
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The list marker of entry `n` (1-based) when several references are copied.
pub fn marker(style: CitationStyle, n: usize) -> String {
    match style {
        CitationStyle::Acs => format!("({n}) "),
        CitationStyle::Rsc => format!("{n} "),
        CitationStyle::Nature => format!("{n}. "),
        CitationStyle::Ieee => format!("[{n}] "),
        CitationStyle::Apa => String::new(),
    }
}

/// One reference in `style`, without a list marker. Missing fields are left out; a paper
/// with only a title still gives its title.
pub fn reference(style: CitationStyle, paper: &Paper, extras: &CitationExtras) -> String {
    let r = Ref::new(paper, extras);
    match style {
        CitationStyle::Acs => acs(&r),
        CitationStyle::Rsc => rsc(&r),
        CitationStyle::Nature => nature(&r),
        CitationStyle::Ieee => ieee(&r),
        CitationStyle::Apa => apa(&r),
    }
}

// ---- the paper, read once --------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Article,
    Book,
    /// A chapter in a book, or a paper in conference proceedings (`proceedings`).
    Chapter {
        proceedings: bool,
    },
    Thesis {
        masters: bool,
    },
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Name {
    Person {
        family: String,
        given: String,
        /// Latin, Greek or Cyrillic script: inverted and initialized. Other scripts (CJK,
        /// …) are written family name first without a space and never abbreviated.
        romanesque: bool,
    },
    /// A corporate or literal name: never inverted or abbreviated.
    Literal(String),
}

struct Ref {
    kind: Kind,
    title: String,
    authors: Vec<Name>,
    editors: Vec<Name>,
    year: Option<i32>,
    container: Option<String>,
    volume: Option<String>,
    issue: Option<String>,
    pages: Option<String>,
    publisher: Option<String>,
    /// A book's edition as stored ("11", "2nd", "Revised"); a first edition is not cited.
    edition: Option<String>,
    school: Option<String>,
    doi: Option<String>,
    url: Option<String>,
}

fn clean(value: &str) -> Option<String> {
    let text = value.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

fn field(value: &Option<String>) -> Option<String> {
    value.as_deref().and_then(clean)
}

fn kind(paper_type: Option<&str>, has_container: bool) -> Kind {
    let t = paper_type.unwrap_or("").trim().to_ascii_lowercase();
    match t.as_str() {
        "article" | "journal-article" | "article-journal" | "journalarticle" | "jour" => {
            Kind::Article
        }
        "book" | "monograph" | "edited-book" | "reference-book" => Kind::Book,
        "incollection" | "inbook" | "book-chapter" | "chapter" | "book-section" | "book-part"
        | "chap" => Kind::Chapter { proceedings: false },
        "inproceedings"
        | "conference"
        | "proceedings-article"
        | "paper-conference"
        | "conferencepaper"
        | "conf"
        | "cpaper" => Kind::Chapter { proceedings: true },
        "phdthesis" | "thesis" | "dissertation" | "thes" => Kind::Thesis { masters: false },
        "mastersthesis" => Kind::Thesis { masters: true },
        "" if has_container => Kind::Article,
        _ => Kind::Other,
    }
}

fn romanesque(text: &str) -> bool {
    text.chars().all(|c| {
        !c.is_alphabetic()
            || (c as u32) < 0x0530 // Latin, IPA, Greek, Cyrillic
            || (0x1D00..=0x1FFF).contains(&(c as u32)) // phonetic, Latin/Greek extended
            || (0x2C60..=0x2C7F).contains(&(c as u32))
            || (0xA720..=0xA7FF).contains(&(c as u32))
    })
}

fn name(c: &Contributor) -> Option<Name> {
    if let Some(literal) = c.literal_name.as_deref().and_then(clean) {
        return Some(Name::Literal(literal));
    }
    let family = c.family_name.as_deref().and_then(clean);
    let given = c.given_name.as_deref().and_then(clean);
    let (family, given) = match (family, given) {
        (Some(f), g) => (f, g.unwrap_or_default()),
        // A single name (mononym) stored as the given name.
        (None, Some(g)) => (g, String::new()),
        (None, None) => return None,
    };
    let romanesque = romanesque(&family) && romanesque(&given);
    Some(Name::Person {
        family,
        given,
        romanesque,
    })
}

impl Ref {
    fn new(p: &Paper, x: &CitationExtras) -> Self {
        let b = &p.bibliography;
        let people = |role: &str| -> Vec<Name> {
            b.authors
                .iter()
                .filter(|a| {
                    let r = a.role.trim();
                    if role == "author" {
                        r.is_empty() || r.eq_ignore_ascii_case("author")
                    } else {
                        r.eq_ignore_ascii_case(role)
                    }
                })
                .filter_map(name)
                .collect()
        };
        let container = field(&b.journal).or_else(|| field(&x.book_title));
        let doi = field(&b.doi).map(|d| {
            let lower = d.to_ascii_lowercase();
            [
                "https://doi.org/",
                "http://doi.org/",
                "https://dx.doi.org/",
                "doi:",
            ]
            .iter()
            .find(|prefix| lower.starts_with(*prefix))
            .map_or(d.clone(), |prefix| d[prefix.len()..].trim().to_owned())
        });
        Ref {
            kind: kind(b.paper_type.as_deref(), container.is_some()),
            title: clean(&p.title).unwrap_or_default(),
            authors: people("author"),
            editors: people("editor"),
            year: b.year,
            container,
            volume: field(&b.volume),
            issue: field(&b.issue),
            pages: field(&b.pages).map(|p| page_range(&p)),
            publisher: field(&x.publisher),
            edition: field(&x.edition)
                .filter(|e| !matches!(e.to_ascii_lowercase().as_str(), "1" | "1st" | "first")),
            school: field(&x.school),
            doi: doi.filter(|d| !d.is_empty()),
            url: field(&b.url),
        }
    }
    fn doi_url(&self) -> Option<String> {
        self.doi.as_ref().map(|d| format!("https://doi.org/{d}"))
    }
    fn year(&self) -> Option<String> {
        self.year.map(|y| y.to_string())
    }
}

/// `12-15`, `12--15` and `12 - 15` become `12–15` (en dash); other text is kept.
fn page_range(pages: &str) -> String {
    let p = pages.replace("--", "–").replace('—', "–");
    let p = if !p.contains('–') && p.matches('-').count() == 1 {
        let (a, b) = p.split_once('-').expect("one hyphen");
        if !a.trim().is_empty() && !b.trim().is_empty() {
            format!("{}–{}", a.trim(), b.trim())
        } else {
            p
        }
    } else {
        p
    };
    match p.split_once('–') {
        Some((a, b)) => format!("{}–{}", a.trim(), b.trim()),
        None => p,
    }
}

fn is_range(pages: &str) -> bool {
    pages.contains('–') || pages.contains(',')
}

// ---- small text helpers ----------------------------------------------------------------

/// `text` followed by a period unless it already ends a sentence.
fn end(text: &str) -> String {
    // An IEEE title closes its own sentence inside the quotes: “Title.” / “Why?”
    let inner = text.strip_suffix('”').unwrap_or(text);
    if inner.ends_with(['.', '?', '!']) {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

/// `text` without a final period (a title that goes inside other punctuation).
fn bare(text: &str) -> &str {
    text.strip_suffix('.').unwrap_or(text)
}

/// A book's edition with the style's word: "11" → "11th ed." / "11th edn"; a stored ordinal
/// ("2nd") gets the word too; any other text ("Revised edition") is cited as stored.
fn edition(r: &Ref, word: &str) -> Option<String> {
    let e = r.edition.as_deref()?;
    let ordinal = |n: u32| {
        let suffix = match (n % 10, n % 100) {
            (_, 11..=13) => "th",
            (1, _) => "st",
            (2, _) => "nd",
            (3, _) => "rd",
            _ => "th",
        };
        format!("{n}{suffix}")
    };
    if let Ok(n) = e.parse::<u32>() {
        return Some(format!("{} {word}", ordinal(n)));
    }
    let digits: String = e.chars().take_while(char::is_ascii_digit).collect();
    let rest = e[digits.len()..].to_ascii_lowercase();
    if !digits.is_empty() && matches!(rest.as_str(), "st" | "nd" | "rd" | "th") {
        return Some(format!("{e} {word}"));
    }
    Some(e.to_owned())
}

/// "J. R. R." from "John Ronald Reuel", "J.-P." from "Jean-Paul", "J. R." from "J.R.".
fn initials(given: &str) -> String {
    given
        .split(|c: char| c.is_whitespace() || c == '.')
        .filter(|part| !part.is_empty())
        .map(|part| {
            part.split('-')
                .filter_map(|piece| piece.chars().next())
                .map(|c| format!("{c}."))
                .collect::<Vec<_>>()
                .join("-")
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// "Family, I. I." (ACS, Nature, APA).
fn inverted(n: &Name) -> String {
    match n {
        Name::Literal(s) => s.clone(),
        Name::Person {
            family,
            given,
            romanesque: false,
        } => format!("{family}{given}"),
        Name::Person { family, given, .. } if given.is_empty() => family.clone(),
        Name::Person { family, given, .. } => format!("{family}, {}", initials(given)),
    }
}

/// "I. I. Family" (RSC, IEEE, APA editors).
fn direct(n: &Name) -> String {
    match n {
        Name::Literal(s) => s.clone(),
        Name::Person {
            family,
            given,
            romanesque: false,
        } => format!("{family}{given}"),
        Name::Person { family, given, .. } if given.is_empty() => family.clone(),
        Name::Person { family, given, .. } => format!("{} {family}", initials(given)),
    }
}

/// `a, b, c` with `last` before the final item (`" and "`, `" & "`, `", and "`).
fn series(names: &[String], separator: &str, last: &str) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., final_name] => format!("{}{last}{final_name}", rest.join(separator)),
    }
}

/// Non-empty parts joined by `separator`.
fn join(parts: impl IntoIterator<Item = Option<String>>, separator: &str) -> String {
    parts
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(separator)
}

/// A sentence that may end with a URL: URLs get no final period (it would break the link).
fn finish(text: String) -> String {
    let last = text.rsplit(' ').next().unwrap_or("");
    if last.starts_with("http://") || last.starts_with("https://") {
        text
    } else {
        end(&text)
    }
}

// ---- ACS (ACS Guide to Scholarly Communication) ------------------------------------------

fn acs(r: &Ref) -> String {
    let mut out = String::new();
    if !r.authors.is_empty() {
        let names: Vec<String> = r.authors.iter().map(inverted).collect();
        out.push_str(&end(&names.join("; ")));
        out.push(' ');
    }
    let year = r.year();
    match r.kind {
        Kind::Book => {
            let mut s = bare(&r.title).to_owned();
            if let Some(e) = edition(r, "ed.") {
                s.push_str(", ");
                s.push_str(&e);
            }
            if let Some(p) = &r.publisher {
                s.push_str("; ");
                s.push_str(p);
            }
            if let Some(y) = &year {
                s.push_str(", ");
                s.push_str(y);
            }
            out.push_str(&end(&s));
        }
        Kind::Chapter { .. } => {
            out.push_str(&end(&r.title));
            let editors = (!r.editors.is_empty()).then(|| {
                let names: Vec<String> = r.editors.iter().map(inverted).collect();
                let label = if names.len() == 1 { "Ed." } else { "Eds." };
                format!("{}, {label}", names.join("; "))
            });
            let source = join(
                [
                    r.container.as_ref().map(|c| format!("In {c}")),
                    editors,
                    Some(join([r.publisher.clone(), year], ", ")),
                    r.pages.as_ref().map(|p| format!("pp {p}")),
                ],
                "; ",
            );
            if !source.is_empty() {
                out.push(' ');
                out.push_str(&end(&source));
            }
        }
        Kind::Thesis { masters } => {
            out.push_str(&end(&r.title));
            out.push(' ');
            let label = if masters {
                "M.S. Thesis"
            } else {
                "Ph.D. Dissertation"
            };
            out.push_str(&end(&join(
                [Some(label.to_owned()), r.school.clone(), year],
                ", ",
            )));
        }
        Kind::Article | Kind::Other => {
            out.push_str(&end(&r.title));
            let head = join([r.container.clone(), year], " ");
            let volume = match (&r.volume, &r.issue) {
                (Some(v), Some(i)) => Some(format!("{v} ({i})")),
                (Some(v), None) => Some(v.clone()),
                (None, Some(i)) => Some(format!("({i})")),
                (None, None) => None,
            };
            let source = join([Some(head), volume, r.pages.clone()], ", ");
            if !source.is_empty() {
                out.push(' ');
                out.push_str(&end(&source));
            }
        }
    }
    if let Some(doi) = &r.doi {
        out.push_str(&format!(" DOI: {doi}."));
    } else if let Some(url) = &r.url {
        out.push_str(&format!(" {url}"));
    }
    out.trim().to_owned()
}

// ---- RSC (Royal Society of Chemistry author guidelines) ----------------------------------

fn rsc(r: &Ref) -> String {
    let names: Vec<String> = r.authors.iter().map(direct).collect();
    let authors = (!names.is_empty()).then(|| series(&names, ", ", " and "));
    let title = Some(bare(&r.title).to_owned());
    let year = r.year();
    let pages = r.pages.as_ref().map(|p| {
        if is_range(p) {
            format!("pp. {p}")
        } else {
            format!("p. {p}")
        }
    });
    let mut parts: Vec<Option<String>> = match r.kind {
        // A journal article is cited without its title (the RSC journal form) …
        Kind::Article if r.container.is_some() => vec![
            authors.clone().or(title),
            r.container.clone(),
            year,
            r.volume.clone(),
            r.pages.clone(),
        ],
        Kind::Book => vec![authors, title, r.publisher.clone(), edition(r, "edn"), year],
        Kind::Chapter { .. } => {
            let editors: Vec<String> = r.editors.iter().map(direct).collect();
            let editors = (!editors.is_empty()).then(|| {
                let label = if editors.len() == 1 { "ed." } else { "eds." };
                format!("{label} {}", series(&editors, ", ", " and "))
            });
            vec![
                authors.or(title),
                r.container.as_ref().map(|c| format!("in {c}")),
                editors,
                r.publisher.clone(),
                year,
                pages,
            ]
        }
        Kind::Thesis { masters } => vec![
            authors.or(title),
            Some(if masters { "MSc thesis" } else { "PhD thesis" }.to_owned()),
            r.school.clone(),
            year,
        ],
        // … anything else keeps it.
        Kind::Article | Kind::Other => vec![
            authors,
            title,
            r.container.clone(),
            year,
            r.volume.clone(),
            r.pages.clone(),
        ],
    };
    // DOI (or URL) only for work without page numbers (the RSC form for advance articles).
    if r.pages.is_none() {
        if let Some(doi) = &r.doi {
            parts.push(Some(format!("DOI: {doi}")));
        } else {
            parts.push(r.url.clone());
        }
    }
    finish(join(parts, ", "))
}

// ---- Nature (Nature referencing guidelines) ----------------------------------------------

fn nature(r: &Ref) -> String {
    let mut out = String::new();
    if !r.authors.is_empty() {
        let names: Vec<String> = r.authors.iter().map(inverted).collect();
        let list = if names.len() > 5 {
            format!("{} et al.", names[0])
        } else {
            series(&names, ", ", " & ")
        };
        out.push_str(&end(&list));
        out.push(' ');
    }
    let year = r.year();
    // DOI (or URL) only for work without page numbers, before the year (online-only form).
    let link = if r.pages.is_none() {
        r.doi_url().or_else(|| r.url.clone())
    } else {
        None
    };
    let in_parens = |parts: Vec<Option<String>>| {
        let inner = join(parts, ", ");
        (!inner.is_empty()).then(|| format!("({inner})"))
    };
    match r.kind {
        Kind::Book => {
            let tail = join([link, in_parens(vec![r.publisher.clone(), year])], " ");
            out.push_str(&end(&join(
                [
                    Some(bare(&r.title).to_owned()),
                    edition(r, "edn"),
                    Some(tail),
                ],
                " ",
            )));
        }
        Kind::Chapter { proceedings } if r.container.is_some() => {
            let editors: Vec<String> = r.editors.iter().map(inverted).collect();
            let editors = (!editors.is_empty()).then(|| {
                let label = if editors.len() == 1 { "ed." } else { "eds" };
                format!("({label} {})", series(&editors, ", ", " & "))
            });
            // Nature names a book chapter by its book only ("in Book (eds …)"); a conference
            // paper keeps its title, and "In" then starts a sentence ("Title. In Proc. …").
            let title = proceedings.then(|| format!("{} ", end(bare(&r.title))));
            out.push_str(&title.unwrap_or_default());
            let word = if proceedings { "In" } else { "in" };
            out.push_str(&end(&join(
                [
                    r.container.as_ref().map(|c| format!("{word} {c}")),
                    editors,
                    r.pages.clone(),
                    link,
                    in_parens(vec![r.publisher.clone(), year]),
                ],
                " ",
            )));
        }
        Kind::Thesis { masters } => {
            out.push_str(&end(&r.title));
            out.push(' ');
            let label = if masters { "MSc thesis" } else { "PhD thesis" };
            out.push_str(&end(&join(
                [
                    Some(join([Some(label.to_owned()), r.school.clone()], ", ")),
                    link,
                    in_parens(vec![year]),
                ],
                " ",
            )));
        }
        Kind::Article | Kind::Chapter { .. } | Kind::Other => {
            out.push_str(&end(&r.title));
            let source = join([r.container.clone(), r.volume.clone()], " ");
            let source = match &r.pages {
                Some(p) if source.is_empty() => p.clone(),
                Some(p) => format!("{source}, {p}"),
                None => source,
            };
            let tail = join([Some(source), link, in_parens(vec![year])], " ");
            if !tail.is_empty() {
                out.push(' ');
                out.push_str(&end(&tail));
            }
        }
    }
    out.trim().to_owned()
}

// ---- IEEE (IEEE Reference Guide) ---------------------------------------------------------

fn ieee_names(names: &[Name]) -> String {
    let names: Vec<String> = names.iter().map(direct).collect();
    match names.len() {
        0 => String::new(),
        1 | 2 => series(&names, ", ", " and "),
        3..=6 => series(&names, ", ", ", and "),
        _ => format!("{} et al.", names[0]),
    }
}

/// “Title,” (the comma goes inside the quotes) or “Title?” when it ends with ? or !.
fn ieee_title(title: &str, more: bool) -> String {
    let title = bare(title);
    if title.ends_with(['?', '!']) {
        format!("“{title}”")
    } else if more {
        format!("“{title},”")
    } else {
        format!("“{title}.”")
    }
}

fn ieee(r: &Ref) -> String {
    let authors = ieee_names(&r.authors);
    let year = r.year();
    let pages = r.pages.as_ref().map(|p| {
        if is_range(p) {
            format!("pp. {p}")
        } else {
            format!("p. {p}")
        }
    });
    let doi = r.doi.as_ref().map(|d| format!("doi: {d}"));
    let body = match r.kind {
        Kind::Book => {
            let head = join(
                [
                    Some(authors),
                    Some(bare(&r.title).to_owned()),
                    edition(r, "ed."),
                ],
                ", ",
            );
            let tail = join([r.publisher.clone(), year, doi], ", ");
            if tail.is_empty() {
                head
            } else {
                // `end`: an edition already closes with "ed.".
                format!("{} {tail}", end(&head))
            }
        }
        Kind::Chapter { .. } => {
            let editors = (!r.editors.is_empty()).then(|| {
                let label = if r.editors.len() == 1 { "Ed." } else { "Eds." };
                format!("{}, {label}", ieee_names(&r.editors))
            });
            let tail = join([r.publisher.clone(), year, pages, doi], ", ");
            let mut source = join(
                [
                    r.container.as_ref().map(|c| format!("in {c}")),
                    editors.clone(),
                ],
                ", ",
            );
            if !tail.is_empty() {
                source = if source.is_empty() {
                    tail
                } else if editors.is_some() {
                    // "J. Doe, Ed." already ends with a period.
                    format!("{source} {tail}")
                } else {
                    format!("{source}, {tail}")
                };
            }
            let title = ieee_title(&r.title, !source.is_empty());
            join([Some(authors), Some(format!("{title} {source}"))], ", ")
        }
        Kind::Thesis { masters } => {
            let label = if masters {
                "M.S. thesis"
            } else {
                "Ph.D. dissertation"
            };
            let source = join([Some(label.to_owned()), r.school.clone(), year, doi], ", ");
            join(
                [
                    Some(authors),
                    Some(format!("{} {source}", ieee_title(&r.title, true))),
                ],
                ", ",
            )
        }
        Kind::Article | Kind::Other => {
            let source = join(
                [
                    r.container.clone(),
                    r.volume.as_ref().map(|v| format!("vol. {v}")),
                    r.issue.as_ref().map(|i| format!("no. {i}")),
                    pages,
                    year,
                    doi,
                ],
                ", ",
            );
            let title = ieee_title(&r.title, !source.is_empty());
            join(
                [Some(authors), Some(join([Some(title), Some(source)], " "))],
                ", ",
            )
        }
    };
    let mut out = end(body.trim());
    if r.doi.is_none()
        && let Some(url) = &r.url
    {
        out.push_str(&format!(" [Online]. Available: {url}"));
    }
    out
}

// ---- APA (APA Publication Manual, 7th edition) -------------------------------------------

fn apa_authors(names: &[Name]) -> String {
    let names: Vec<String> = names.iter().map(inverted).collect();
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        2..=20 => series(&names, ", ", ", & "),
        _ => format!(
            "{}, . . . {}",
            names[..19].join(", "),
            names[names.len() - 1]
        ),
    }
}

fn apa(r: &Ref) -> String {
    let year = format!("({})", r.year().unwrap_or_else(|| "n.d.".to_owned()));
    let title = bare(&r.title).to_owned();
    let mut out = if r.authors.is_empty() {
        // No author: the title moves to the author position.
        format!("{} {}.", end(&title), year)
    } else {
        format!("{} {}.", end(&apa_authors(&r.authors)), year)
    };
    let own_title = |extra: Option<String>| -> String {
        let t = match extra {
            Some(e) => format!("{title} [{e}]"),
            None => title.clone(),
        };
        if r.authors.is_empty() {
            String::new()
        } else {
            end(&t)
        }
    };
    let rest = match r.kind {
        Kind::Book => {
            let title = if r.authors.is_empty() {
                String::new()
            } else {
                match edition(r, "ed.") {
                    Some(e) => end(&format!("{title} ({e})")),
                    None => own_title(None),
                }
            };
            join([Some(title), r.publisher.as_ref().map(|p| end(p))], " ")
        }
        Kind::Chapter { .. } => {
            let editors: Vec<String> = r.editors.iter().map(direct).collect();
            let editors = (!editors.is_empty()).then(|| {
                let label = if editors.len() == 1 { "Ed." } else { "Eds." };
                let list = if editors.len() == 2 {
                    editors.join(" & ")
                } else {
                    series(&editors, ", ", ", & ")
                };
                format!("{list} ({label})")
            });
            let book = join(
                [
                    r.container.clone(),
                    r.pages.as_ref().map(|p| format!("(pp. {p})")),
                ],
                " ",
            );
            let source = match (editors, book.is_empty()) {
                (Some(e), false) => Some(end(&format!("In {e}, {book}"))),
                (Some(e), true) => Some(end(&format!("In {e}"))),
                (None, false) => Some(end(&format!("In {book}"))),
                (None, true) => None,
            };
            join(
                [
                    Some(own_title(None)),
                    source,
                    r.publisher.as_ref().map(|p| end(p)),
                ],
                " ",
            )
        }
        Kind::Thesis { masters } => {
            let label = if masters {
                "Master's thesis"
            } else {
                "Doctoral dissertation"
            };
            let label = join([Some(label.to_owned()), r.school.clone()], ", ");
            if r.authors.is_empty() {
                // Title already leads; the description follows the date.
                format!("[{label}].")
            } else {
                own_title(Some(label))
            }
        }
        Kind::Article | Kind::Other => {
            let volume = match (&r.volume, &r.issue) {
                (Some(v), Some(i)) => Some(format!("{v}({i})")),
                (Some(v), None) => Some(v.clone()),
                (None, Some(i)) => Some(format!("({i})")),
                (None, None) => None,
            };
            let source = join([r.container.clone(), volume, r.pages.clone()], ", ");
            join(
                [
                    Some(own_title(None)),
                    (!source.is_empty()).then(|| end(&source)),
                ],
                " ",
            )
        }
    };
    if !rest.is_empty() {
        out.push(' ');
        out.push_str(&rest);
    }
    if let Some(link) = r.doi_url().or_else(|| r.url.clone()) {
        out.push(' ');
        out.push_str(&link);
    }
    out
}

#[cfg(test)]
mod tests;
