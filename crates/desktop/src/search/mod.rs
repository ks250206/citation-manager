//! Framework-free cross search (#21): request building from the current library scope,
//! result presentation (snippets, sources, coverage notices) and in-PDF find over the
//! viewer's character layer.
pub mod unified;

use cm_protocol::{
    attachments::PageChar,
    domain::CollectionId,
    library_query::PaperVisibility,
    search::{
        DocumentSource, ScanStatus, SearchCoverage, SearchHit, SearchRequest, ShortTermScope,
        SnippetRange, Unresolved, UnsearchedScope, normalize,
    },
};

/// Results per request in the GUI (the service allows up to 100).
pub const PAGE_SIZE: u32 = 50;
/// Characters of context around each hit.
pub const SNIPPET_CHARS: u32 = 160;
/// In-PDF matches kept per page (find never scans unbounded).
pub const MAX_MATCHES_PER_PAGE: usize = 200;
/// Normalized text (UTF-8 bytes, before whitespace folding) one page contributes to find:
/// the largest page text the extractor accepts (100,000 characters of at most 4 bytes), as
/// the search indexes keep. NFKC can expand one character many times over (U+FDFA into 18),
/// so normalization stops there; matches past it are not found. `find_in_page` and
/// `count_in_text` cut at the same byte, so the counts and the highlights agree.
pub const MAX_FIND_TEXT: usize = 400_000;

/// Search within the current sidebar scope (collection, Trash) so filters are kept.
pub fn request(
    query: &str,
    collection: Option<CollectionId>,
    trash: bool,
    all_pages_for_short_terms: bool,
) -> SearchRequest {
    let mut request = SearchRequest::new(query.trim());
    request.collection = collection;
    request.visibility = if trash {
        PaperVisibility::Deleted
    } else {
        PaperVisibility::Active
    };
    request.limit = PAGE_SIZE;
    request.snippet_chars = SNIPPET_CHARS;
    request.short_term_scope = if all_pages_for_short_terms {
        ShortTermScope::AllPages
    } else {
        ShortTermScope::Bounded
    };
    request
}

/// A full-text search as a view remembers it: the first page of the request last sent
/// (the "load more" cursor is pagination, not the search).
pub fn first_page(request: &SearchRequest) -> SearchRequest {
    SearchRequest {
        cursor: None,
        ..request.clone()
    }
}

/// What the shared full-text results must do when a list / search view becomes active.
#[derive(Debug, Clone, PartialEq)]
pub enum Activation {
    /// The results shown are this view's (or the view does not show full-text results).
    Keep,
    /// The results belong to another view: send this view's search again from page one.
    Rerun(SearchRequest),
    /// This view shows full-text results but has run no search: show none, not another
    /// view's.
    Clear,
}

/// Full-text hits, request and pagination are shared by every Search tab, so activating a
/// view whose full-text search (`view`, as [`first_page`]) differs from the one that
/// produced the shown results (`shown`) must rerun it, even when the list filter is the
/// same and nothing else reloads.
pub fn on_activate(
    fulltext: bool,
    view: Option<&SearchRequest>,
    shown: Option<&SearchRequest>,
) -> Activation {
    if !fulltext {
        return Activation::Keep;
    }
    match (view, shown.map(first_page)) {
        (Some(view), Some(shown)) if *view == shown => Activation::Keep,
        (Some(view), _) => Activation::Rerun(view.clone()),
        (None, None) => Activation::Keep,
        (None, Some(_)) => Activation::Clear,
    }
}

pub fn source_label(hit: &SearchHit) -> String {
    match hit.source {
        DocumentSource::Paper => "Metadata".into(),
        DocumentSource::Annotation => "Annotation".into(),
        DocumentSource::Page => match (&hit.page_label, hit.page_index) {
            (Some(label), Some(index)) if label != &(index + 1).to_string() => {
                format!("p. {} (label {label})", index + 1)
            }
            (_, Some(index)) => format!("p. {}", index + 1),
            _ => "PDF".into(),
        },
    }
}

/// Snippet split into (text, highlighted) runs. Ranges are half-open UTF-8 byte offsets
/// (as the search service returns them); a character is highlighted when its first byte
/// falls inside a range, so malformed or mid-character ranges never panic.
pub fn snippet_runs(snippet: &str, highlights: &[SnippetRange]) -> Vec<(String, bool)> {
    let mut runs: Vec<(String, bool)> = Vec::new();
    for (offset, c) in snippet.char_indices() {
        let marked = highlights
            .iter()
            .any(|r| offset >= r.start && offset < r.end);
        match runs.last_mut() {
            Some((text, last)) if *last == marked => text.push(c),
            _ => runs.push((c.to_string(), marked)),
        }
    }
    runs
}

/// Human-readable notes on what was not searched; never "0 results" for unsearched areas.
pub fn coverage_notes(coverage: &SearchCoverage) -> Vec<String> {
    let mut notes = Vec::new();
    if !coverage.short_terms.is_empty() {
        notes.push(format!(
            "Short terms ({}) were matched literally{}",
            coverage.short_terms.join(", "),
            match coverage.scan {
                ScanStatus::Partial => format!(
                    "; scanned {} documents so far — load more to continue",
                    coverage.scanned_documents
                ),
                _ => String::new(),
            }
        ));
    }
    for scope in &coverage.unsearched {
        notes.push(match scope {
            UnsearchedScope::PdfPagesForShortTerms => {
                "PDF text was not searched for the short terms; narrow by collection/tag/year or search all pages".into()
            }
            UnsearchedScope::DocumentsAfterWindow => {
                "Later documents were not examined yet; load more to continue".into()
            }
            UnsearchedScope::PendingExtraction { attachments } => {
                format!("{attachments} PDF(s) are still being indexed")
            }
            UnsearchedScope::NoExtractableText { attachments } => format!(
                "{attachments} PDF(s) have no searchable text (image-only, encrypted or damaged)"
            ),
        });
    }
    for unresolved in &coverage.unresolved {
        notes.push(match unresolved {
            Unresolved::Tag(t) => format!("No tag named “{t}”"),
            Unresolved::Collection(c) => format!("No collection named “{c}”"),
        });
    }
    if coverage.fts_truncated {
        notes.push("Very common terms: only the best-ranked matches are shown".into());
    }
    if coverage.timed_out {
        notes.push("The search time limit was reached; results may be incomplete".into());
    }
    notes
}

/// Case-insensitive find of `needle` in a page's character layer. Returns inclusive index
/// ranges into `chars`. Whitespace runs (incl. PDF line breaks) match any whitespace run.
/// Text and needle are compared after the #91 search normalization (NFKC, sub/superscript
/// digits, dashes), so `Li6` finds `Li₆` and `Li-Mg` finds `Li–Mg`; a match covers every
/// character its normalized text came from.
pub fn find_in_page(chars: &[PageChar], needle: &str) -> Vec<(usize, usize)> {
    let pattern = folded_needle(needle);
    if pattern.is_empty() {
        return vec![];
    }
    let text: String = chars
        .iter()
        .map(|c| c.unicode.unwrap_or('\u{fffd}'))
        .collect();
    let char_at: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
    let index = |byte: usize| char_at.partition_point(|at| *at < byte);
    // Folded text with, per folded character, the first and last original char index.
    let mut folded: Vec<char> = Vec::with_capacity(chars.len());
    let mut origin: Vec<(usize, usize)> = Vec::with_capacity(chars.len());
    let mut last_space = true;
    let mut bytes = 0;
    normalize::segments_while(&text, |range, piece| {
        let span = (index(range.start), index(range.end) - 1);
        for ch in piece.chars() {
            // The same cut as `normalize_bounded` (whole characters within the bound).
            if bytes + ch.len_utf8() > MAX_FIND_TEXT {
                return false;
            }
            bytes += ch.len_utf8();
            if ch.is_whitespace() {
                if !last_space {
                    folded.push(' ');
                    origin.push(span);
                }
                last_space = true;
            } else {
                folded.push(fold(ch));
                origin.push(span);
                last_space = false;
            }
        }
        bytes < MAX_FIND_TEXT
    });
    let mut found = Vec::new();
    let mut start = 0;
    while start + pattern.len() <= folded.len() && found.len() < MAX_MATCHES_PER_PAGE {
        if folded[start..start + pattern.len()] == pattern[..] {
            found.push((origin[start].0, origin[start + pattern.len() - 1].1));
            start += pattern.len();
        } else {
            start += 1;
        }
    }
    found
}

fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn folded_needle(needle: &str) -> Vec<char> {
    collapse(normalize::normalize(needle).chars())
        .into_iter()
        .map(fold)
        .collect()
}

fn collapse(input: impl Iterator<Item = char>) -> Vec<char> {
    let mut out = Vec::new();
    let mut last_space = true;
    for c in input {
        if c.is_whitespace() {
            if !last_space {
                out.push(' ');
            }
            last_space = true;
        } else {
            out.push(c);
            last_space = false;
        }
    }
    if out.last() == Some(&' ') {
        out.pop();
    }
    out
}

/// Text to look for on the page when opening a hit: the highlighted part of the snippet
/// (first run), so the viewer can mark the exact characters.
pub fn focus_text(hit: &SearchHit) -> Option<String> {
    snippet_runs(&hit.snippet, &hit.highlights)
        .into_iter()
        .find(|(_, marked)| *marked)
        .map(|(text, _)| text.trim().to_owned())
        .filter(|t| !t.is_empty())
}

/// Occurrences of `needle` in stored page text with the same rules as `find_in_page`
/// (#91 normalization, case-insensitive, any whitespace run matches any whitespace run).
pub fn count_in_text(text: &str, needle: &str) -> usize {
    let pattern = folded_needle(needle);
    if pattern.is_empty() {
        return 0;
    }
    let hay: Vec<char> = collapse(normalize::normalize_bounded(text, MAX_FIND_TEXT).chars())
        .into_iter()
        .map(fold)
        .collect();
    let mut count = 0;
    let mut start = 0;
    while start + pattern.len() <= hay.len() && count < MAX_MATCHES_PER_PAGE {
        if hay[start..start + pattern.len()] == pattern[..] {
            count += 1;
            start += pattern.len();
        } else {
            start += 1;
        }
    }
    count
}

/// Where the find cursor starts once the stored-text matches are known: `(index into
/// pages, page to jump to)`. `pages` lists pages with matches in ascending order.
///
/// A find started by opening a hit keeps the hit's page (`anchor`): the cursor starts at
/// the first match on or after that page (wrapping to the first match when every match is
/// earlier) and nothing jumps, so an earlier occurrence of the same text never overrides
/// the page that was clicked. A plain find jumps to the first match.
pub fn find_start(pages: &[(u32, usize)], anchor: Option<u32>) -> Option<(usize, Option<u32>)> {
    let (first, _) = *pages.first()?;
    Some(match anchor {
        None => (0, Some(first)),
        Some(page) => (
            pages.iter().position(|(p, _)| *p >= page).unwrap_or(0),
            None,
        ),
    })
}
