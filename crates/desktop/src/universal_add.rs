//! #92 (M6-9) Universal Add, without GPUI: what a paste or a drop is, which registration flow
//! it goes to, what the dialog offers for it, why a DOI lookup failed, and whether a preview
//! can be saved at once or needs the import review.
//!
//! Nothing here reads the clipboard, the network or the file system: the dialog hands in the
//! text the person pasted or typed and the paths they dropped or picked (with whether each is
//! a directory). Every flow ends in the existing #33 preview / commit; this module only
//! decides between "save the clean preview" and "open the existing import review".
use cm_protocol::{
    domain::ExternalId,
    exchange::{Format, MAX_PARSE_TEXT_BYTES, MetadataResolution, normalize_doi},
    import::{ImportAction, ImportCommit, ImportDecision, ImportPreview, PaperDraft},
    library::ServiceError,
};
use std::path::{Path, PathBuf};

/// Largest paste the dialog accepts (the daemon's limit for pasted BibTeX / RIS).
pub const MAX_PASTE_BYTES: usize = MAX_PARSE_TEXT_BYTES;
/// DOIs one paste may list; they are fetched one after another on one explicit Fetch.
pub const MAX_DOIS: usize = 20;
/// A paste with a line break, or longer than this, is kept as a block (shown as lines in the
/// dialog) instead of being typed into the one-line field.
pub const BLOCK_BYTES: usize = 300;
/// Longest text taken as a title (longer single-line text is not a title).
pub const MAX_TITLE_CHARS: usize = 500;
/// Lines a pasted title may span (titles copied from a PDF often wrap).
pub const MAX_TITLE_LINES: usize = 3;
/// The DataCite DOI prefix arXiv registers every paper under (`10.48550/arXiv.<id>`).
pub const ARXIV_DOI_PREFIX: &str = "10.48550/arxiv.";

/// Where a DOI in the input came from (shown in the dialog so the person can check it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DoiOrigin {
    /// `10.1234/abc`, `doi:10.1234/abc` or a doi.org link.
    Doi,
    /// Read from the path of a publisher's link (`…/doi/10.1145/…`).
    Link(String),
    /// An arXiv identifier or link, looked up through arXiv's DataCite DOI.
    Arxiv(String),
}

/// One DOI to look up: canonical (lower-case) form and its origin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoiItem {
    pub doi: String,
    pub origin: DoiOrigin,
}

impl DoiItem {
    /// The arXiv identifier to record with the fetched paper, if the input was one.
    pub fn arxiv(&self) -> Option<&str> {
        match &self.origin {
            DoiOrigin::Arxiv(id) => Some(id),
            _ => None,
        }
    }
}

/// What pasted or typed text is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    Empty,
    /// One or more DOIs (deduplicated, in input order).
    Dois(Vec<DoiItem>),
    /// A web link without a DOI the app can read. Web pages are never fetched.
    Link(String),
    /// BibTeX or RIS text; `entries` is the count the dialog shows (the parser decides).
    Bibliography {
        format: Format,
        entries: usize,
    },
    /// Text taken as the title of a new paper (whitespace collapsed).
    Title(String),
    /// Larger than [`MAX_PASTE_BYTES`].
    TooLarge {
        bytes: usize,
    },
    /// Not something the dialog can add; the reason says why.
    Unrecognized(String),
}

/// Classify pasted or typed text. Pure and bounded: text over [`MAX_PASTE_BYTES`] is not
/// inspected beyond its length.
pub fn classify(text: &str) -> Input {
    if text.len() > MAX_PASTE_BYTES {
        return Input::TooLarge { bytes: text.len() };
    }
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Input::Empty;
    }
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Input::Unrecognized(
            "The text contains control characters (binary data?). Paste a DOI, link, title, BibTeX or RIS."
                .into(),
        );
    }
    let bibtex = bibtex_entries(text);
    if bibtex > 0 {
        return Input::Bibliography {
            format: Format::Bibtex,
            entries: bibtex,
        };
    }
    let ris = ris_records(text);
    if ris > 0 {
        return Input::Bibliography {
            format: Format::Ris,
            entries: ris,
        };
    }
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    // A list of DOIs (or DOI / arXiv links), one per line or separated by spaces / commas.
    let split: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .filter(|t| !t.is_empty())
        .collect();
    // Several DOIs (`10.1/a,10.2/b`) win over one DOI whose suffix would swallow the
    // separators (DOI suffixes may contain `,` and `;`); `doi: 10.1/x` is one DOI even though
    // it has a space (`doi:` alone is no DOI, so the split fails for it).
    let listed = split.len() > 1 && split.iter().all(|t| doi_item(t).is_some());
    let tokens: Vec<&str> = if !listed && lines.len() == 1 && doi_item(lines[0]).is_some() {
        vec![lines[0]]
    } else {
        split
    };
    let items: Option<Vec<DoiItem>> = tokens.iter().map(|t| doi_item(t)).collect();
    if let Some(items) = items {
        // Stops at the first DOI past the limit, so a huge list costs no quadratic work.
        let mut unique: Vec<DoiItem> = Vec::new();
        for item in items {
            if !unique.iter().any(|u| u.doi == item.doi) {
                if unique.len() == MAX_DOIS {
                    return Input::Unrecognized(format!(
                        "More than {MAX_DOIS} DOIs: add at most {MAX_DOIS} at a time, or import a BibTeX / RIS file."
                    ));
                }
                unique.push(item);
            }
        }
        return Input::Dois(unique);
    }
    if lines.len() == 1 {
        let line = lines[0];
        if let Some(link) = web_link(line) {
            return Input::Link(link);
        }
        let scheme = line
            .split_once(':')
            .map(|(s, _)| s.to_ascii_lowercase())
            .unwrap_or_default();
        if !line.contains(char::is_whitespace)
            && (line.contains("://")
                || matches!(scheme.as_str(), "file" | "javascript" | "data" | "mailto"))
        {
            return Input::Unrecognized(
                "Only web links (http, https) can be pasted. Drop local files here instead.".into(),
            );
        }
    }
    title(&lines)
}

/// A title from up to [`MAX_TITLE_LINES`] lines of ordinary text, else the reason it is not.
fn title(lines: &[&str]) -> Input {
    if lines.len() > MAX_TITLE_LINES {
        return Input::Unrecognized(format!(
            "{} lines of text that are not BibTeX, RIS or DOIs. Paste one title, DOI or link, or a whole BibTeX / RIS record.",
            lines.len()
        ));
    }
    let joined = lines
        .iter()
        .flat_map(|l| l.split_whitespace())
        .collect::<Vec<_>>()
        .join(" ");
    let letters = joined.chars().filter(|c| c.is_alphabetic()).count();
    if letters < 2 {
        return Input::Unrecognized(
            "Not a DOI, link, title, BibTeX or RIS: a title needs words.".into(),
        );
    }
    if joined.chars().count() > MAX_TITLE_CHARS {
        return Input::Unrecognized(format!(
            "Too long for a title ({} characters, at most {MAX_TITLE_CHARS}). Paste a DOI, link or a BibTeX / RIS record.",
            joined.chars().count()
        ));
    }
    Input::Title(joined)
}

/// `@type{` / `@type(` entries, not counting `@comment`, `@string` and `@preamble`. An entry
/// starts a line (after indentation), as BibTeX files are written; one pass over the lines.
fn bibtex_entries(text: &str) -> usize {
    text.lines()
        .filter_map(|line| line.trim_start().strip_prefix('@'))
        .filter(|rest| {
            let kind_len = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
                .unwrap_or(rest.len());
            if kind_len == 0 || kind_len > 32 {
                return false;
            }
            let after = rest[kind_len..].trim_start();
            (after.starts_with('{') || after.starts_with('('))
                && !matches!(
                    rest[..kind_len].to_ascii_lowercase().as_str(),
                    "comment" | "string" | "preamble"
                )
        })
        .count()
}

/// RIS records: lines `TY  - …` (tag, two spaces, hyphen).
fn ris_records(text: &str) -> usize {
    text.lines()
        .filter(|l| {
            let l = l.trim_start_matches('\u{feff}').trim_start();
            l.starts_with("TY  -")
        })
        .count()
}

/// The longest token read as a DOI or link (longer ones are not identifiers).
const MAX_TOKEN_BYTES: usize = 4096;

/// A pasted token without what wraps or ends it in prose: trailing `.`, `,`, `;`, a pair of
/// brackets around the whole token, and an unmatched closing bracket. Brackets that belong
/// to the identifier (`10.12.34/A(B)`) stay.
fn unwrap_token(token: &str) -> &str {
    const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('<', '>')];
    let balanced =
        |t: &str, open: char, close: char| t.matches(open).count() == t.matches(close).count();
    let mut t = token.trim();
    loop {
        let before = t;
        t = t.trim_end_matches(['.', ',', ';']);
        for (open, close) in PAIRS {
            if t.len() >= 2
                && t.starts_with(open)
                && t.ends_with(close)
                && balanced(&t[1..t.len() - 1], open, close)
            {
                t = &t[1..t.len() - 1];
            } else if t.ends_with(close) && t.matches(close).count() > t.matches(open).count() {
                t = &t[..t.len() - 1];
            } else if t.starts_with(open) && t.matches(open).count() > t.matches(close).count() {
                t = &t[1..];
            }
        }
        if t == before {
            return t;
        }
    }
}

/// One token as a DOI to look up: a DOI in any accepted spelling, an arXiv identifier or
/// link, or a web link whose path holds a DOI.
pub fn doi_item(token: &str) -> Option<DoiItem> {
    // Bounded before unwrapping, which counts brackets per step.
    if token.len() > MAX_TOKEN_BYTES {
        return None;
    }
    let token = unwrap_token(token);
    if token.is_empty() {
        return None;
    }
    if let Some(id) = arxiv_id(token) {
        let doi = format!("{ARXIV_DOI_PREFIX}{}", id.to_ascii_lowercase());
        return normalize_doi(&doi).ok().map(|doi| DoiItem {
            doi,
            origin: DoiOrigin::Arxiv(id),
        });
    }
    if let Ok(doi) = normalize_doi(token) {
        return Some(DoiItem {
            doi,
            origin: DoiOrigin::Doi,
        });
    }
    let link = web_link(token)?;
    let doi = doi_in_link(&link)?;
    Some(DoiItem {
        doi,
        origin: DoiOrigin::Link(link),
    })
}

/// The arXiv identifier (without version) of `arXiv:…` or an arxiv.org abs / pdf link.
pub fn arxiv_id(token: &str) -> Option<String> {
    let lower = token.to_ascii_lowercase();
    let rest = if let Some(rest) = lower.strip_prefix("arxiv:") {
        rest.trim_start()
    } else {
        let host_path = lower
            .strip_prefix("https://")
            .or_else(|| lower.strip_prefix("http://"))
            .unwrap_or(&lower);
        let host_path = host_path.strip_prefix("www.").unwrap_or(host_path);
        let path = host_path
            .strip_prefix("arxiv.org/abs/")
            .or_else(|| host_path.strip_prefix("arxiv.org/pdf/"))?;
        path.split(['?', '#']).next().unwrap_or(path)
    };
    let rest = rest.trim_end_matches('/');
    let rest = rest.strip_suffix(".pdf").unwrap_or(rest);
    // Drop a version suffix (`v2`): the DOI names the paper, not a version.
    let id = match rest.rfind('v') {
        Some(v)
            if v > 0
                && rest[v + 1..].bytes().all(|b| b.is_ascii_digit())
                && !rest[v + 1..].is_empty()
                && rest.as_bytes()[v - 1].is_ascii_digit() =>
        {
            &rest[..v]
        }
        _ => rest,
    };
    let new_style = id.split_once('.').is_some_and(|(a, b)| {
        a.len() == 4
            && a.bytes().all(|c| c.is_ascii_digit())
            && (4..=5).contains(&b.len())
            && b.bytes().all(|c| c.is_ascii_digit())
    });
    // Old style: `hep-th/9901001`, `math.GT/0309136`.
    let old_style = id.split_once('/').is_some_and(|(archive, number)| {
        !archive.is_empty()
            && archive
                .bytes()
                .all(|c| c.is_ascii_alphabetic() || c == b'-' || c == b'.')
            && number.len() == 7
            && number.bytes().all(|c| c.is_ascii_digit())
    });
    (new_style || old_style).then(|| {
        // Keep the original case of an old-style archive (`math.GT`).
        let start = lower.find(id).unwrap_or(0);
        token[start..start + id.len()].to_owned()
    })
}

/// `token` as a web link (http / https, or a bare `www.` host), else None.
pub fn web_link(token: &str) -> Option<String> {
    let token = token.trim();
    if token.chars().any(char::is_whitespace) || token.len() > 4096 {
        return None;
    }
    let lower = token.to_ascii_lowercase();
    let rest = if let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    {
        rest
    } else if lower.starts_with("www.") {
        &lower
    } else {
        return None;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    (host.contains('.') && !host.starts_with('.') && !host.ends_with('.')).then(|| token.into())
}

/// A DOI in a link's path (`https://dl.acm.org/doi/10.1145/3290605.3300233`,
/// `https://link.springer.com/article/10.1007/s00253-020-10557-3`), percent-decoded, with a
/// trailing view segment (`/full`, `/abstract`, `/pdf`, `.pdf`) removed.
pub fn doi_in_link(link: &str) -> Option<String> {
    let without_scheme = link.split_once("://").map_or(link, |(_, rest)| rest);
    let path = without_scheme.split(['?', '#']).next()?;
    let start = path.find("/10.")? + 1;
    let mut doi = percent_decode(&path[start..])?;
    for suffix in [
        "/full",
        "/abstract",
        "/pdf",
        "/epdf",
        "/html",
        "/fulltext",
        "/meta",
        ".pdf",
    ] {
        if doi.to_ascii_lowercase().ends_with(suffix) {
            doi.truncate(doi.len() - suffix.len());
        }
    }
    let doi = doi.trim_end_matches('/');
    normalize_doi(doi).ok()
}

fn percent_decode(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = text.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Whether a paste is kept as a block (lines shown in the dialog) rather than typed into the
/// one-line field.
pub fn is_block(pasted: &str) -> bool {
    pasted.trim().contains(['\n', '\r']) || pasted.len() > BLOCK_BYTES
}

/// The first `max` lines of a block for the dialog, and how many lines were left out.
pub fn block_preview(block: &str, max: usize) -> (Vec<String>, usize) {
    let lines: Vec<&str> = block.trim().lines().collect();
    let shown = lines
        .iter()
        .take(max)
        .map(|l| {
            let l = l.trim_end();
            if l.chars().count() > 120 {
                format!("{}…", l.chars().take(119).collect::<String>())
            } else {
                l.to_owned()
            }
        })
        .collect();
    (shown, lines.len().saturating_sub(max))
}

/// A dropped or picked path and whether it is a directory (the host checks the file system).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedPath {
    pub path: PathBuf,
    pub is_dir: bool,
}

/// Which flow dropped / picked files go to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileRoute {
    /// PDFs registered as new papers (the existing PDF inspection and review).
    Pdfs(Vec<PathBuf>),
    /// One folder of PDFs (the existing folder inspection).
    Folder(PathBuf),
    /// One BibTeX or RIS file (the existing bibliography parse and batched preview).
    Bibliography { path: PathBuf, format: Format },
    /// Not added; the reason says why.
    Rejected(String),
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}

fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// Route dropped or picked paths. One kind per drop: PDFs, one folder, or one .bib / .ris.
pub fn route_files(paths: &[DroppedPath]) -> FileRoute {
    if paths.is_empty() {
        return FileRoute::Rejected("Nothing was dropped.".into());
    }
    let mut folders = vec![];
    let mut pdfs = vec![];
    let mut bibliographies = vec![];
    let mut others = vec![];
    for p in paths {
        if p.is_dir {
            folders.push(p.path.clone());
            continue;
        }
        match extension(&p.path).as_str() {
            "pdf" => pdfs.push(p.path.clone()),
            "bib" | "bibtex" => bibliographies.push((p.path.clone(), Format::Bibtex)),
            "ris" => bibliographies.push((p.path.clone(), Format::Ris)),
            _ => others.push(name(&p.path)),
        }
    }
    if !others.is_empty() {
        let shown = others
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let more = if others.len() > 3 {
            format!(" and {} more", others.len() - 3)
        } else {
            String::new()
        };
        return FileRoute::Rejected(format!(
            "{shown}{more}: only PDFs, folders and .bib / .ris files can be added."
        ));
    }
    let kinds = [
        !folders.is_empty(),
        !pdfs.is_empty(),
        !bibliographies.is_empty(),
    ]
    .iter()
    .filter(|k| **k)
    .count();
    if kinds > 1 {
        let mut parts = vec![];
        if !pdfs.is_empty() {
            parts.push(plural(pdfs.len(), "PDF", "PDFs"));
        }
        if !folders.is_empty() {
            parts.push(plural(folders.len(), "folder", "folders"));
        }
        if !bibliographies.is_empty() {
            parts.push(plural(
                bibliographies.len(),
                "bibliography file",
                "bibliography files",
            ));
        }
        return FileRoute::Rejected(format!(
            "Drop one kind at a time ({}): PDFs, one folder, or one .bib / .ris file.",
            parts.join(" and ")
        ));
    }
    if folders.len() > 1 {
        return FileRoute::Rejected("Drop one folder at a time.".into());
    }
    if let Some(folder) = folders.pop() {
        return FileRoute::Folder(folder);
    }
    if bibliographies.len() > 1 {
        return FileRoute::Rejected("Drop one .bib or .ris file at a time.".into());
    }
    if let Some((path, format)) = bibliographies.pop() {
        return FileRoute::Bibliography { path, format };
    }
    FileRoute::Pdfs(pdfs)
}

/// What the dialog's main button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Primary {
    /// Look the DOIs up (the only step that uses the network, and only on this press).
    Fetch,
    /// Preview the papers and save them when there is no duplicate or problem.
    Add,
    /// Hand the files to the PDF inspection (its own per-file review follows).
    Inspect,
}

/// The main button's kind and label for an input, or None when nothing can be added.
pub fn primary(input: &Input) -> Option<(Primary, String)> {
    match input {
        Input::Dois(items) if items.len() == 1 => Some((Primary::Fetch, "Fetch metadata".into())),
        Input::Dois(items) => Some((Primary::Fetch, format!("Fetch {} DOIs", items.len()))),
        Input::Bibliography { entries, .. } => Some((
            Primary::Add,
            if *entries == 1 {
                "Add paper".into()
            } else {
                format!("Add {entries} papers")
            },
        )),
        Input::Title(_) => Some((Primary::Add, "Add paper".into())),
        Input::Empty | Input::Link(_) | Input::TooLarge { .. } | Input::Unrecognized(_) => None,
    }
}

/// The main button for dropped / picked files.
pub fn file_primary(route: &FileRoute) -> Option<(Primary, String)> {
    match route {
        FileRoute::Pdfs(p) => Some((
            Primary::Inspect,
            format!("Add {}…", plural(p.len(), "PDF", "PDFs")),
        )),
        FileRoute::Folder(_) => Some((Primary::Inspect, "Add folder…".into())),
        FileRoute::Bibliography { .. } => Some((Primary::Add, "Add papers".into())),
        FileRoute::Rejected(_) => None,
    }
}

/// The line under the field that says what the input was recognised as.
pub fn describe(input: &Input) -> String {
    match input {
        Input::Empty => "Paste or type a DOI, link, title, BibTeX or RIS — or drop PDFs, a folder or a .bib / .ris file.".into(),
        Input::Dois(items) if items.len() == 1 => {
            let item = &items[0];
            let source = match &item.origin {
                DoiOrigin::Doi => String::new(),
                DoiOrigin::Link(_) => " (found in the link)".into(),
                DoiOrigin::Arxiv(id) => format!(" (arXiv {id})"),
            };
            format!(
                "DOI {}{source}. Nothing is fetched until you press Fetch metadata (Crossref, then DataCite).",
                item.doi
            )
        }
        Input::Dois(items) => format!(
            "{} DOIs. Nothing is fetched until you press Fetch (Crossref, then DataCite, one DOI at a time).",
            items.len()
        ),
        Input::Link(_) => "A web link without a DOI. Web pages are not fetched: paste the paper's DOI, or create the paper with this link and fill it in.".into(),
        Input::Bibliography { format, entries } => format!(
            "{} · {}. Read locally; nothing is fetched.",
            match format {
                Format::Bibtex => "BibTeX",
                Format::Ris => "RIS",
            },
            plural(*entries, "entry", "entries")
        ),
        Input::Title(_) => "A title. It is added as a new paper with this title; nothing is fetched. Add authors and year later in the Inspector.".into(),
        Input::TooLarge { bytes } => format!(
            "Too large to paste ({} KiB, at most {} KiB). Save it as a .bib or .ris file and drop the file here.",
            bytes.div_ceil(1024),
            MAX_PASTE_BYTES / 1024
        ),
        Input::Unrecognized(reason) => reason.clone(),
    }
}

/// What dropped / picked files will do.
pub fn describe_files(route: &FileRoute) -> String {
    match route {
        FileRoute::Pdfs(p) => format!(
            "{}: read locally. Each PDF's metadata is checked and reviewed before it is saved.",
            plural(p.len(), "PDF", "PDFs")
        ),
        FileRoute::Folder(_) => {
            "A folder: its PDFs are read locally and reviewed before they are saved.".into()
        }
        FileRoute::Bibliography { format, .. } => format!(
            "{} file: read locally; entries without duplicates are saved, others go to Import review.",
            match format {
                Format::Bibtex => "BibTeX",
                Format::Ris => "RIS",
            }
        ),
        FileRoute::Rejected(reason) => reason.clone(),
    }
}

/// Why a lookup found no usable metadata, from the providers' outcomes, or None when the
/// resolution has a title (it can be previewed).
pub fn fetch_problem(resolution: &MetadataResolution) -> Option<String> {
    use cm_protocol::exchange::ProviderStatus as S;
    if !resolution.manual_add && !resolution.draft.title.trim().is_empty() {
        return None;
    }
    let outcomes: Vec<_> = resolution
        .outcomes
        .iter()
        .filter(|o| o.status != S::NotNeeded)
        .collect();
    let offline = |s: &S| matches!(s, S::Network | S::Timeout | S::Unavailable);
    if !outcomes.is_empty() && outcomes.iter().all(|o| offline(&o.status)) {
        return Some(format!(
            "Could not reach Crossref or DataCite for {} ({}). You may be offline. Nothing was saved; retry when connected, or enter the details manually.",
            resolution.canonical_doi,
            outcomes
                .iter()
                .map(|o| format!("{}: {}", provider_name(o.provider), status_text(&o.status)))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if !outcomes.is_empty() && outcomes.iter().all(|o| o.status == S::NotFound) {
        return Some(format!(
            "No record for {} at Crossref or DataCite. Check the DOI, or enter the details manually.",
            resolution.canonical_doi
        ));
    }
    if let Some(wait) = outcomes
        .iter()
        .filter(|o| o.status == S::RateLimited)
        .find_map(|o| o.retry_after_seconds)
    {
        return Some(format!(
            "The metadata service asked to wait {wait} s before the next lookup for {}. Nothing was saved.",
            resolution.canonical_doi
        ));
    }
    if outcomes.iter().any(|o| o.status == S::Cancelled) {
        return Some("Lookup cancelled. Nothing was saved.".into());
    }
    Some(format!(
        "No usable metadata for {} ({}). Nothing was saved; enter the details manually.",
        resolution.canonical_doi,
        if outcomes.is_empty() {
            "no provider answered".to_owned()
        } else {
            outcomes
                .iter()
                .map(|o| format!("{}: {}", provider_name(o.provider), status_text(&o.status)))
                .collect::<Vec<_>>()
                .join(", ")
        }
    ))
}

fn provider_name(provider: cm_protocol::exchange::Provider) -> &'static str {
    match provider {
        cm_protocol::exchange::Provider::Crossref => "Crossref",
        cm_protocol::exchange::Provider::DataCite => "DataCite",
    }
}

fn status_text(status: &cm_protocol::exchange::ProviderStatus) -> String {
    use cm_protocol::exchange::ProviderStatus as S;
    match status {
        S::Found => "found".into(),
        S::NotFound => "not found".into(),
        S::RateLimited => "rate limited".into(),
        S::Timeout => "timed out".into(),
        S::Network => "network error".into(),
        S::Unavailable => "unavailable".into(),
        S::InvalidResponse => "invalid response".into(),
        S::TooLarge => "response too large".into(),
        S::IdentityMismatch => "answered for another DOI".into(),
        S::RedirectRejected => "redirect refused".into(),
        S::Http(code) => format!("HTTP {code}"),
        S::Cancelled => "cancelled".into(),
        S::NotNeeded => "not needed".into(),
    }
}

/// A lookup request that failed before any provider answered.
pub fn fetch_error(doi: &str, error: &ServiceError) -> String {
    match error {
        ServiceError::Unavailable => format!(
            "The lookup service is not running, so {doi} could not be fetched. Nothing was saved."
        ),
        ServiceError::InvalidInput(reason) => format!("{doi}: {reason}. Nothing was saved."),
        other => format!("Lookup of {doi} failed: {other}. Nothing was saved."),
    }
}

/// The DOIs of one Fetch, looked up one after another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoiFetch {
    items: Vec<DoiItem>,
    /// Index of the next DOI to look up (== `items.len()` when done).
    next: usize,
    fetched: Vec<PaperDraft>,
    failed: Vec<(String, String)>,
}

impl DoiFetch {
    pub fn new(items: Vec<DoiItem>) -> Self {
        Self {
            items,
            next: 0,
            fetched: vec![],
            failed: vec![],
        }
    }
    /// The DOI to look up now, if any.
    pub fn current(&self) -> Option<&DoiItem> {
        self.items.get(self.next)
    }
    pub fn total(&self) -> usize {
        self.items.len()
    }
    /// DOIs answered so far.
    pub fn done(&self) -> usize {
        self.next
    }
    pub fn finished(&self) -> bool {
        self.next >= self.items.len()
    }
    /// Record the reply for [`Self::current`] and move on. A resolution with a title becomes
    /// a draft (with the arXiv identifier the input named); anything else is a failure with
    /// its reason.
    pub fn record(&mut self, result: Result<MetadataResolution, ServiceError>) {
        let Some(item) = self.items.get(self.next).cloned() else {
            return;
        };
        self.next += 1;
        match result {
            Ok(resolution) => match fetch_problem(&resolution) {
                None => {
                    let mut draft = resolution.draft;
                    if let Some(id) = item.arxiv()
                        && !draft
                            .external_ids
                            .iter()
                            .any(|e| e.namespace.eq_ignore_ascii_case("arxiv"))
                    {
                        draft.external_ids.push(ExternalId {
                            namespace: "arxiv".into(),
                            value: id.to_owned(),
                        });
                    }
                    self.fetched.push(draft);
                }
                Some(reason) => self.failed.push((item.doi, reason)),
            },
            Err(error) => {
                let reason = fetch_error(&item.doi, &error);
                self.failed.push((item.doi, reason));
            }
        }
    }
    /// Drafts of the DOIs that had metadata, in input order.
    pub fn fetched(&self) -> &[PaperDraft] {
        &self.fetched
    }
    /// `(doi, reason)` of each DOI without usable metadata.
    pub fn failed(&self) -> &[(String, String)] {
        &self.failed
    }
    /// The single failure's reason, or a summary of several.
    pub fn problem(&self) -> Option<String> {
        match self.failed.as_slice() {
            [] => None,
            [(_, reason)] if self.items.len() == 1 => Some(reason.clone()),
            failed => Some(format!(
                "{} of {} DOIs could not be fetched: {}",
                failed.len(),
                self.items.len(),
                failed
                    .iter()
                    .map(|(doi, reason)| format!("{doi} — {reason}"))
                    .collect::<Vec<_>>()
                    .join(" · ")
            )),
        }
    }
}

/// Why a preview needs the import review instead of being saved at once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReviewReason {
    /// Rows matching a paper in the library by DOI or another identifier.
    pub duplicates: usize,
    /// Rows that may match one (same title, authors and year; similar title).
    pub possible: usize,
    /// Rows that repeat another row of the same paste / file.
    pub repeated: usize,
    /// Rows with an error the import refuses (Skip is the only choice).
    pub errors: usize,
    /// File-level errors (rejected records) the person should see.
    pub file_errors: usize,
    /// More rows than one preview batch holds.
    pub more_batches: bool,
}

impl ReviewReason {
    pub fn any(&self) -> bool {
        *self != Self::default()
    }
    /// One sentence for the import review's banner and the status bar.
    pub fn text(&self) -> String {
        let mut parts = vec![];
        if self.duplicates > 0 {
            parts.push(format!(
                "{} already in the library",
                plural(self.duplicates, "entry is", "entries are")
            ));
        }
        if self.possible > 0 {
            parts.push(format!(
                "{} may already be in the library",
                plural(self.possible, "entry", "entries")
            ));
        }
        if self.repeated > 0 {
            parts.push(format!(
                "{} repeated in what you added",
                plural(self.repeated, "entry is", "entries are")
            ));
        }
        if self.errors > 0 {
            parts.push(format!(
                "{} cannot be added as they are",
                plural(self.errors, "entry", "entries")
            ));
        }
        if self.file_errors > 0 {
            parts.push(format!(
                "{} could not be read",
                plural(self.file_errors, "record", "records")
            ));
        }
        if self.more_batches {
            parts.push("there are more entries than one review batch".into());
        }
        if parts.is_empty() {
            return "Nothing needs a decision.".into();
        }
        let mut text = parts.join("; ");
        if let Some(first) = text.get(..1) {
            text = first.to_uppercase() + &text[1..];
        }
        format!("{text}. Choose Create, Merge or Skip for each row, then Commit.")
    }
}

/// Save at once, or open the import review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settle {
    /// Every row is new and clean: Create all of them (the person pressed Add).
    Save(ImportCommit),
    Review(ReviewReason),
}

/// File-level facts that also send a preview to the review.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FileFacts {
    /// Errors in the parse (records the parser rejected).
    pub errors: usize,
    /// Rows in the whole parse.
    pub total: usize,
}

/// Decide what happens to a preview the dialog asked for. Any duplicate (exact or possible),
/// repeated row, row error, rejected record or further batch opens the review; otherwise the
/// rows are created. Warnings alone do not stop the save (they are listed in the report).
pub fn settle(preview: &ImportPreview, file: Option<FileFacts>) -> Settle {
    let mut reason = ReviewReason::default();
    for candidate in &preview.candidates {
        if candidate.diagnostics.iter().any(|d| d.error) {
            reason.errors += 1;
        } else if candidate.matches.iter().any(|m| m.kind.exact()) {
            reason.duplicates += 1;
        } else if !candidate.matches.is_empty() {
            reason.possible += 1;
        } else if !candidate.batch_matches.is_empty() {
            reason.repeated += 1;
        }
    }
    if let Some(file) = file {
        reason.file_errors = file.errors;
        reason.more_batches = file.total > preview.candidates.len();
    }
    if preview.candidates.is_empty() && !reason.any() {
        reason.file_errors = reason.file_errors.max(1);
    }
    if reason.any() {
        return Settle::Review(reason);
    }
    Settle::Save(ImportCommit {
        preview_id: preview.id.clone(),
        decisions: (0..preview.candidates.len())
            .map(|candidate_index| ImportDecision {
                candidate_index,
                action: ImportAction::Create,
            })
            .collect(),
    })
}

/// The draft a title adds (the same shape the New paper form previews).
pub fn title_draft(title: &str) -> PaperDraft {
    PaperDraft::titled(title)
}

/// The draft "Create with this link…" starts the New paper form from.
pub fn link_draft(link: &str) -> PaperDraft {
    let mut draft = PaperDraft::default();
    draft.bibliography.url = Some(link.to_owned());
    draft
}

/// The toast after a save: what was added and where.
pub fn saved_text(created: usize, title: Option<&str>, collection: Option<&str>) -> String {
    let what = match (created, title) {
        (1, Some(title)) => {
            let short: String = title.chars().take(60).collect();
            if short.len() < title.len() {
                format!("“{short}…”")
            } else {
                format!("“{short}”")
            }
        }
        (n, _) => plural(n, "paper", "papers"),
    };
    match collection {
        Some(name) => format!("Added {what} to {name}"),
        None => format!("Added {what}"),
    }
}

/// The collections the dialog's Collection list offers, parents before their children (by
/// sort order, then name), each with its path (`Reading list › Transformers`) and depth.
pub fn collection_choices(
    collections: &[cm_protocol::domain::Collection],
) -> Vec<(cm_protocol::domain::CollectionId, String, usize)> {
    fn walk(
        all: &[cm_protocol::domain::Collection],
        parent: Option<cm_protocol::domain::CollectionId>,
        path: &str,
        depth: usize,
        out: &mut Vec<(cm_protocol::domain::CollectionId, String, usize)>,
    ) {
        // A cycle or absurd nesting in stored data must not loop forever.
        if depth > 32 {
            return;
        }
        let mut children: Vec<_> = all.iter().filter(|c| c.parent == parent).collect();
        children.sort_by(|a, b| {
            a.sort_order
                .cmp(&b.sort_order)
                .then_with(|| a.name.cmp(&b.name))
        });
        for c in children {
            let full = if path.is_empty() {
                c.name.clone()
            } else {
                format!("{path} › {}", c.name)
            };
            out.push((c.id, full.clone(), depth));
            walk(all, Some(c.id), &full, depth + 1, out);
        }
    }
    let mut out = vec![];
    walk(collections, None, "", 0, &mut out);
    out
}
