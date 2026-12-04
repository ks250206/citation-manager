//! The plain-text fields a citation needs that the domain has no column for (#97).
//!
//! An import keeps them in `extra_json`: BibTeX as raw `[field, value]` pairs (TeX escapes
//! and protection braces included, so a re-export stays exact), RIS as `[tag, value]`
//! pairs that are already plain text. The formatter in `cm_core::citation` prints plain
//! text, so the BibTeX values are decoded here, on read, with the importer's own decoder;
//! what is stored never changes.
use crate::bibtex::decode;
use cm_core::citation::CitationExtras;
use cm_domain::Paper;

/// What `cm_core::citation` needs beyond the paper's fields, as plain text. A BibTeX value
/// wins over the RIS one; neither is invented.
pub fn citation_extras(paper: &Paper) -> CitationExtras {
    CitationExtras {
        book_title: bibtex(paper, &["booktitle"]),
        publisher: bibtex(paper, &["publisher"]).or_else(|| ris(paper, "PB")),
        edition: bibtex(paper, &["edition"]).or_else(|| ris(paper, "ET")),
        school: bibtex(paper, &["school", "institution"]),
    }
}

/// The first pair named one of `names` (the importer's markers `raw:`, `protection:` and
/// `expression:` never match), decoded like an imported title: escapes such as `\&` and
/// `{\"o}` become characters and protection braces go. An unknown command stays literal.
/// A value that is blank once decoded is skipped, so a later source can still give it.
fn bibtex(paper: &Paper, names: &[&str]) -> Option<String> {
    pairs(paper, "bibtex")
        .filter(|(key, _)| names.iter().any(|n| key.eq_ignore_ascii_case(n)))
        .map(|(_, value)| decode(value).0)
        .find(|value| !value.trim().is_empty())
}

/// An RIS value as stored: the RIS reader keeps the text it read.
fn ris(paper: &Paper, tag: &str) -> Option<String> {
    pairs(paper, "ris")
        .find(|(key, value)| *key == tag && !value.trim().is_empty())
        .map(|(_, value)| value.to_owned())
}

fn pairs<'a>(paper: &'a Paper, source: &str) -> impl Iterator<Item = (&'a str, &'a str)> {
    paper
        .bibliography
        .extra_json
        .as_ref()
        .and_then(|e| e.get(source))
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|pair| Some((pair.get(0)?.as_str()?, pair.get(1)?.as_str()?)))
}
