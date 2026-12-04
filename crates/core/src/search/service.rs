//! Search orchestration (#18): DSL compilation, candidate merging across the unicode61 and
//! trigram indexes plus the bounded short-term literal scan, paper-level AND, weighted
//! ranking, pagination and snippets. All SQL lives behind the `SearchIndex` port (storage).
//!
//! Semantics:
//! - Every text clause (term or phrase) must match somewhere in the same paper: in its
//!   bibliographic record, one of its annotations or one of its extracted PDF pages
//!   (paper-level AND). Returned hits are the matching documents of those papers.
//! - A clause with >= 3 Unicode scalars is looked up in both FTS indexes: trigram
//!   (substring, case-insensitive) and unicode61 (token, diacritics folded). Candidates are
//!   merged per document; the clause score is the better weighted bm25 of the two.
//! - A shorter clause is looked up as a unicode61 token plus a bounded literal substring
//!   scan (ASCII case-insensitive, other text exact) over one window of documents. The
//!   window has two lanes in id order sharing its budget, bibliographic/annotation
//!   documents and (when scanned) PDF pages, so neither kind can use up the window alone.
//!   Within a scan window only documents in that window are returned, so successive
//!   continuation windows never repeat a hit. The paper-level AND still spans windows: a
//!   paper with a document in the window is also checked for the short clauses in all of
//!   its other documents (same sources, same deadline).
//! - #91 normalization: when the index reports `normalize::VERSION`, every clause is
//!   normalized like the indexed text (NFKC, sub/superscript digits, dashes) and expanded
//!   into its Greek letter/name variants (`normalize::variants`); a clause matches when any
//!   variant matches. The short/long split uses the normalized variant's length. An index
//!   still at version 0 (built before #91, rebuild job pending) is queried exactly as
//!   before: raw text, no width/NFC/kana folding (docs/validation/ISSUE_53.md).
//! - `SearchRequest::timeout_ms` bounds the whole request: the port enforces it inside the
//!   database (`SearchIndex::set_deadline`). An interrupted index lookup yields an explicit
//!   timed-out page; the short-term scan stops at its window with a continuation.
use super::{
    fold::{Folded, MAX_FOLDED_BYTES, fold, fold_needle},
    normalize::{self, Variant},
    query::{self, ClauseKind, Span},
    types::*,
};
use crate::{ServiceError, papers::PaperVisibility};
use cm_domain::{AttachmentId, CollectionId, PaperId, TagId, TagKey};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

/// Typed, resolved paper filter. Every list entry is a required (AND) condition.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResolvedFilter {
    pub visibility: PaperVisibility,
    pub dois: Vec<String>,
    pub tags: Vec<TagId>,
    /// Direct membership in each listed collection.
    pub collections: Vec<CollectionId>,
    /// Inclusive year ranges.
    pub years: Vec<(u16, u16)>,
    pub has_pdf: bool,
    /// Empty = no paper scope.
    pub papers: Vec<PaperId>,
}
impl ResolvedFilter {
    /// An explicit narrowing filter bounds the PDF candidate set for short terms.
    pub fn narrows(&self) -> bool {
        !(self.dois.is_empty()
            && self.tags.is_empty()
            && self.collections.is_empty()
            && self.years.is_empty()
            && self.papers.is_empty())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tokenizer {
    /// `unicode61 remove_diacritics 1`, all fields.
    Words,
    /// `trigram`, all fields except identifiers. Needs >= 3 scalars.
    Trigram,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candidate {
    pub id: i64,
    pub paper_id: PaperId,
    pub source: DocumentSource,
    /// Weighted bm25, negated so that higher is better (>= 0 for weights >= 0).
    pub score: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanRow {
    pub id: i64,
    pub paper_id: PaperId,
    pub source: DocumentSource,
    /// Per needle: bit set of `SearchField::bit` where the needle occurs.
    pub masks: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScanWindow {
    /// Rows with at least one needle match.
    pub rows: Vec<ScanRow>,
    pub examined: u32,
    /// Last document id examined (continuation point).
    pub last_id: Option<i64>,
    /// No further document in scope after `last_id`.
    pub exhausted: bool,
    pub timed_out: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedDocument {
    pub id: i64,
    pub source: DocumentSource,
    pub source_key: String,
    pub paper_id: PaperId,
    pub attachment_id: Option<AttachmentId>,
    pub page_index: Option<u32>,
    pub page_label: Option<String>,
    pub paper_title: String,
    pub doi: Option<String>,
    pub deleted: bool,
    /// Indexed by `SearchField::index`.
    pub fields: [Option<String>; 8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExtractionGaps {
    pub pending: u32,
    pub without_text: u32,
}

/// Storage port. Implementations bind every value as a parameter and quote FTS input as
/// a single phrase; AST text is never executable syntax.
pub trait SearchIndex {
    fn resolve_tag(&self, key: &TagKey) -> Result<Option<TagId>, ServiceError>;
    /// Exact (case-preserving) collection name; several IDs mean the name is ambiguous.
    fn resolve_collection(&self, name: &str) -> Result<Vec<CollectionId>, ServiceError>;
    /// Up to `max` best documents matching `text` as one phrase. Returning more than
    /// `max` rows is not allowed; returning exactly `max` means "possibly truncated".
    fn fts(
        &self,
        tokenizer: Tokenizer,
        text: &str,
        filter: &ResolvedFilter,
        sources: &[DocumentSource],
        weights: &Weights,
        max: u32,
    ) -> Result<Vec<Candidate>, ServiceError>;
    /// #96 every active paper with a document of `sources` matching `text` as one phrase
    /// (the rows `fts` would return without a cap), unranked and without duplicates, for
    /// `matching_papers`. The default asks `fts` for every row; an index can skip ranking.
    fn fts_papers(
        &self,
        tokenizer: Tokenizer,
        text: &str,
        filter: &ResolvedFilter,
        sources: &[DocumentSource],
    ) -> Result<Vec<PaperId>, ServiceError> {
        let papers: HashSet<PaperId> = self
            .fts(
                tokenizer,
                text,
                filter,
                sources,
                &Weights::default(),
                u32::MAX,
            )?
            .into_iter()
            .map(|c| c.paper_id)
            .collect();
        Ok(papers.into_iter().collect())
    }
    /// Bibliographic documents of papers matching `filter` (filter-only queries).
    fn filtered(&self, filter: &ResolvedFilter, max: u32) -> Result<Vec<Candidate>, ServiceError>;
    /// Examines documents in id order after `after`, at most `max_rows`, stopping early at
    /// `deadline`. Literal substring per needle and field, ASCII case-insensitive.
    fn scan(
        &self,
        needles: &[String],
        filter: &ResolvedFilter,
        sources: &[DocumentSource],
        after: i64,
        max_rows: u32,
        deadline: Instant,
    ) -> Result<ScanWindow, ServiceError>;
    fn documents(&self, ids: &[i64]) -> Result<Vec<IndexedDocument>, ServiceError>;
    /// PDF attachments of papers in `filter` whose page text is not (yet) searchable.
    fn extraction_gaps(&self, filter: &ResolvedFilter) -> Result<ExtractionGaps, ServiceError>;
    /// Hard deadline for the following calls (`None` clears it). An implementation that can
    /// interrupt running statements stops them when it passes and then reports
    /// `interrupted()`; `scan` instead ends its window early with `timed_out`.
    fn set_deadline(&self, _deadline: Option<Instant>) {}
    /// The last failing call was stopped by the `set_deadline` deadline.
    fn interrupted(&self) -> bool {
        false
    }
    /// Normalization version of the indexed text (#91): `normalize::VERSION` once the index
    /// was built with it, 0 for an index built before (queried with raw text).
    /// Implementations apply the same version to `fts` input and `scan` comparisons.
    fn normalization(&self) -> Result<u32, ServiceError> {
        Ok(normalize::VERSION)
    }
}

/// How each clause is searched under the index's normalization `version`.
fn clause_variants(text: &str, version: u32) -> Vec<Variant> {
    if version == normalize::VERSION {
        normalize::variants(text)
    } else {
        vec![Variant {
            text: text.to_string(),
            words_only: false,
        }]
    }
}
fn is_short(variant: &Variant) -> bool {
    !variant.words_only && variant.text.chars().count() < TRIGRAM_MIN_SCALARS
}

/// Extra time after the request budget for fetching the hit documents (at most `MAX_LIMIT`,
/// by primary key) and the extraction coverage counts, so a scan that used up the budget
/// still returns its partial window.
pub const RESULT_GRACE: Duration = Duration::from_millis(500);

/// Reply for a request whose deadline interrupted an index lookup before any result could
/// be ranked: no hits, `timed_out`, not complete. Nothing is claimed as matched or unmatched.
fn timed_out_reply() -> SearchReply {
    SearchReply::Results(Box::new(SearchPage {
        hits: Vec::new(),
        next_page: None,
        total_hits: 0,
        coverage: SearchCoverage {
            complete: false,
            fts_truncated: false,
            timed_out: true,
            short_terms: Vec::new(),
            scan: ScanStatus::NotNeeded,
            scanned_documents: 0,
            unsearched: Vec::new(),
            continuation: None,
            unresolved: Vec::new(),
        },
    }))
}

struct Plan {
    texts: Vec<String>,
    filter: ResolvedFilter,
    unresolved: Vec<Unresolved>,
}

fn invalid_reply(errors: query::ParseErrors) -> SearchReply {
    SearchReply::Invalid(QueryErrors {
        diagnostics: errors
            .diagnostics
            .into_iter()
            .map(|d| QueryDiagnostic {
                code: format!("{:?}", d.code),
                message: d.code.message().into(),
                start: d.span.start,
                end: d.span.end,
                corrections: d
                    .corrections
                    .into_iter()
                    .map(|c| QueryCorrection {
                        start: c.span.start,
                        end: c.span.end,
                        replacement: c.replacement.into(),
                    })
                    .collect(),
            })
            .collect(),
        truncated: errors.truncated,
    })
}

fn ambiguous(span: Span) -> QueryDiagnostic {
    QueryDiagnostic {
        code: "AmbiguousCollection".into(),
        message: "several collections have this name; filter by collection ID instead".into(),
        start: span.start,
        end: span.end,
        corrections: Vec::new(),
    }
}

fn plan(
    index: &dyn SearchIndex,
    request: &SearchRequest,
) -> Result<Result<Plan, SearchReply>, ServiceError> {
    // An explicit ID scope (collection or papers) is itself a bounded condition: with a
    // blank DSL it lists that scope's papers. A blank DSL without a scope still fails
    // (EmptyInput) rather than selecting every record.
    let scoped = request.collection.is_some() || !request.papers.is_empty();
    let parsed = if scoped
        && request.query.len() <= query::MAX_INPUT_BYTES
        && request.query.trim().is_empty()
    {
        query::Query {
            clauses: Vec::new(),
        }
    } else {
        match query::parse(&request.query) {
            Ok(q) => q,
            Err(e) => return Ok(Err(invalid_reply(e))),
        }
    };
    let mut plan = Plan {
        texts: Vec::new(),
        filter: ResolvedFilter {
            visibility: request.visibility,
            papers: request.papers.clone(),
            collections: request.collection.into_iter().collect(),
            ..Default::default()
        },
        unresolved: Vec::new(),
    };
    let mut diagnostics = Vec::new();
    for clause in parsed.clauses {
        match clause.kind {
            ClauseKind::Term(t) | ClauseKind::Phrase(t) => {
                // Duplicate clauses are redundant AND conditions; execute each text once.
                if !plan.texts.contains(&t) {
                    plan.texts.push(t)
                }
            }
            ClauseKind::Doi(doi) => plan.filter.dois.push(doi),
            ClauseKind::Tag(key) => match index.resolve_tag(&key)? {
                Some(id) => plan.filter.tags.push(id),
                None => plan.unresolved.push(Unresolved::Tag(key.as_str().into())),
            },
            ClauseKind::YearRange { from, to } => plan.filter.years.push((from, to)),
            ClauseKind::Collection(name) => match index.resolve_collection(&name)?.as_slice() {
                [] => plan.unresolved.push(Unresolved::Collection(name)),
                [id] => plan.filter.collections.push(*id),
                _ => diagnostics.push(ambiguous(clause.span)),
            },
            ClauseKind::HasPdf => plan.filter.has_pdf = true,
        }
    }
    if !diagnostics.is_empty() {
        return Ok(Err(SearchReply::Invalid(QueryErrors {
            diagnostics,
            truncated: false,
        })));
    }
    Ok(Ok(plan))
}

#[derive(Clone, Copy)]
struct Meta {
    paper_id: PaperId,
    source: DocumentSource,
}

/// Hits of a short-term window are limited to `(after, end]` of their lane (`end: None`:
/// the lane was exhausted). Page documents follow the page lane when the scan examines
/// pages, otherwise the bibliographic/annotation lane like every other document.
#[derive(Debug, Clone, Copy)]
struct Window {
    records: (i64, Option<i64>),
    pages: Option<(i64, Option<i64>)>,
}
impl Window {
    fn contains(&self, id: i64, source: DocumentSource) -> bool {
        let (after, end) = match (source, self.pages) {
            (DocumentSource::Page, Some(pages)) => pages,
            _ => self.records,
        };
        id > after && end.is_none_or(|end| id <= end)
    }
}

/// One window of the short-term scan over independent lanes (`(sources, after)`; a lane
/// without sources is exhausted). The budget is shared: each lane first gets an equal part
/// of what is left (a lane that ends early leaves the rest to the lanes after it), then any
/// remainder goes to lanes that are still open, in order. The total number of examined rows
/// never exceeds `budget`. A timed-out scan ends the window; later lanes keep their position.
fn scan_lanes(
    index: &dyn SearchIndex,
    needles: &[String],
    filter: &ResolvedFilter,
    lanes: &[(&[DocumentSource], i64)],
    budget: u32,
    deadline: Instant,
) -> Result<Vec<ScanWindow>, ServiceError> {
    let mut windows: Vec<ScanWindow> = lanes
        .iter()
        .map(|(sources, _)| ScanWindow {
            exhausted: sources.is_empty(),
            ..Default::default()
        })
        .collect();
    let mut remaining = budget;
    for equal_share in [true, false] {
        for (i, (sources, after)) in lanes.iter().enumerate() {
            if windows[i].exhausted || remaining == 0 {
                continue;
            }
            let share = if equal_share {
                let open = windows[i..].iter().filter(|w| !w.exhausted).count() as u32;
                remaining.div_ceil(open)
            } else {
                remaining
            };
            let window = &mut windows[i];
            let found = index.scan(
                needles,
                filter,
                sources,
                window.last_id.unwrap_or(*after),
                share,
                deadline,
            )?;
            remaining = remaining.saturating_sub(found.examined);
            window.rows.extend(found.rows);
            window.examined += found.examined;
            window.last_id = found.last_id.or(window.last_id);
            window.exhausted = found.exhausted;
            window.timed_out = found.timed_out;
            if found.timed_out {
                return Ok(windows);
            }
        }
    }
    Ok(windows)
}

/// Executes one search request within `request.timeout_ms` (plus `RESULT_GRACE` for the
/// final document fetch).
pub fn search(
    index: &dyn SearchIndex,
    request: &SearchRequest,
) -> Result<SearchReply, ServiceError> {
    let started = Instant::now();
    let weights = request.validate()?;
    let deadline = started + Duration::from_millis(u64::from(request.timeout_ms));
    index.set_deadline(Some(deadline));
    let result = execute(index, request, weights, deadline);
    index.set_deadline(None);
    match result {
        Err(_) if index.interrupted() => Ok(timed_out_reply()),
        other => other,
    }
}

fn execute(
    index: &dyn SearchIndex,
    request: &SearchRequest,
    weights: Weights,
    deadline: Instant,
) -> Result<SearchReply, ServiceError> {
    let plan = match plan(index, request)? {
        Ok(plan) => plan,
        Err(reply) => return Ok(reply),
    };
    let cursor = request.cursor.unwrap_or_default();
    let mut coverage = SearchCoverage {
        complete: true,
        fts_truncated: false,
        timed_out: false,
        short_terms: Vec::new(),
        scan: ScanStatus::NotNeeded,
        scanned_documents: 0,
        unsearched: Vec::new(),
        continuation: None,
        unresolved: plan.unresolved.clone(),
    };
    if !plan.unresolved.is_empty() {
        // An unknown tag/collection is an unsatisfiable conjunction, reported explicitly.
        return Ok(SearchReply::Results(Box::new(SearchPage {
            hits: Vec::new(),
            next_page: None,
            total_hits: 0,
            coverage,
        })));
    }
    let sources = request.sources.sources();
    let filter = &plan.filter;
    let version = index.normalization()?;
    let normalized = version == normalize::VERSION;
    let variants: Vec<Vec<Variant>> = plan
        .texts
        .iter()
        .map(|t| clause_variants(t, version))
        .collect();
    // A clause is short when one of its substring variants is (it then needs the scan).
    let short_clause: Vec<bool> = variants.iter().map(|v| v.iter().any(is_short)).collect();
    coverage.short_terms = plan
        .texts
        .iter()
        .zip(&short_clause)
        .filter(|(_, short)| **short)
        .map(|(t, _)| t.clone())
        .collect();
    // Scan needles (short substring variants) and the clauses each one belongs to.
    let mut needles: Vec<String> = Vec::new();
    let mut needle_clauses: Vec<Vec<usize>> = Vec::new();
    for (i, clause) in variants.iter().enumerate() {
        for variant in clause.iter().filter(|v| is_short(v)) {
            match needles.iter().position(|n| *n == variant.text) {
                Some(at) if !needle_clauses[at].contains(&i) => needle_clauses[at].push(i),
                Some(_) => {}
                None => {
                    needles.push(variant.text.clone());
                    needle_clauses.push(vec![i]);
                }
            }
        }
    }

    let mut meta: HashMap<i64, Meta> = HashMap::new();
    // Per clause (plan.texts order): document id -> score.
    let mut clauses: Vec<HashMap<i64, f64>> = vec![HashMap::new(); plan.texts.len()];
    fn add(
        meta: &mut HashMap<i64, Meta>,
        clause: &mut HashMap<i64, f64>,
        id: i64,
        paper_id: PaperId,
        source: DocumentSource,
        score: f64,
    ) {
        meta.entry(id).or_insert(Meta { paper_id, source });
        let entry = clause.entry(id).or_insert(score);
        *entry = entry.max(score);
    }
    for (i, variant) in variants
        .iter()
        .enumerate()
        .flat_map(|(i, v)| v.iter().map(move |v| (i, v)))
    {
        let tokenizers: &[Tokenizer] = if variant.words_only || is_short(variant) {
            &[Tokenizer::Words]
        } else {
            &[Tokenizer::Words, Tokenizer::Trigram]
        };
        for tokenizer in tokenizers {
            let found = index.fts(
                *tokenizer,
                &variant.text,
                filter,
                &sources,
                &weights,
                MAX_FTS_CANDIDATES,
            )?;
            coverage.fts_truncated |= found.len() as u32 >= MAX_FTS_CANDIDATES;
            for c in found {
                add(
                    &mut meta,
                    &mut clauses[i],
                    c.id,
                    c.paper_id,
                    c.source,
                    c.score.max(0.0),
                );
            }
        }
    }

    // Window bounds for short-term queries: hits are limited to their lane's (after, end].
    let mut window: Option<Window> = None;
    if !needles.is_empty() {
        let pages_allowed =
            request.short_term_scope == ShortTermScope::AllPages || filter.narrows();
        let scan_sources: Vec<DocumentSource> = sources
            .iter()
            .copied()
            .filter(|s| *s != DocumentSource::Page || pages_allowed)
            .collect();
        if request.sources.pages && !pages_allowed {
            coverage
                .unsearched
                .push(UnsearchedScope::PdfPagesForShortTerms);
        }
        // Two lanes, so that one kind of document cannot use up the window: bibliographic
        // and annotation documents (a few per paper), and PDF pages (up to thousands per
        // paper, usually extracted after the papers were added and so with higher ids).
        let record_sources: Vec<DocumentSource> = scan_sources
            .iter()
            .copied()
            .filter(|s| *s != DocumentSource::Page)
            .collect();
        let scan_pages = scan_sources.contains(&DocumentSource::Page);
        let page_sources: &[DocumentSource] = if scan_pages {
            &[DocumentSource::Page]
        } else {
            &[]
        };
        let lanes = [
            (record_sources.as_slice(), cursor.scan_after),
            (page_sources, cursor.pages_after),
        ];
        let scans = scan_lanes(
            index,
            &needles,
            filter,
            &lanes,
            request.candidate_limit,
            deadline,
        )?;
        coverage.scanned_documents = scans.iter().map(|w| w.examined).sum();
        coverage.timed_out = scans.iter().any(|w| w.timed_out);
        let record =
            |meta: &mut HashMap<i64, Meta>, clauses: &mut [HashMap<i64, f64>], rows: &[ScanRow]| {
                for row in rows {
                    for (n, mask) in row.masks.iter().enumerate() {
                        if *mask == 0 {
                            continue;
                        }
                        for i in &needle_clauses[n] {
                            add(
                                meta,
                                &mut clauses[*i],
                                row.id,
                                row.paper_id,
                                row.source,
                                weights.best(*mask),
                            );
                        }
                    }
                }
            };
        for scan in &scans {
            record(&mut meta, &mut clauses, &scan.rows);
        }
        let done = !coverage.timed_out && scans.iter().all(|w| w.exhausted);
        let full = done && lanes.iter().all(|(_, after)| *after == 0);
        // Per lane: an exhausted lane covers everything after its start; otherwise the
        // window ends at the last examined document (or is empty when the lane was not
        // reached before the deadline) and the continuation resumes there.
        let bounds: Vec<(i64, Option<i64>)> = lanes
            .iter()
            .zip(&scans)
            .map(|((_, after), scan)| {
                if scan.exhausted && !scan.timed_out {
                    (*after, None)
                } else {
                    (*after, Some(scan.last_id.unwrap_or(*after)))
                }
            })
            .collect();
        let next = |i: usize| scans[i].last_id.unwrap_or(lanes[i].1);
        let current = Window {
            records: bounds[0],
            pages: scan_pages.then_some(bounds[1]),
        };
        window = Some(current);
        if done {
            coverage.scan = ScanStatus::Complete;
        } else {
            coverage.scan = ScanStatus::Partial;
            coverage
                .unsearched
                .push(UnsearchedScope::DocumentsAfterWindow);
            coverage.continuation = Some(SearchCursor {
                scan_after: next(0),
                offset: 0,
                pages_after: if scan_pages {
                    next(1)
                } else {
                    cursor.pages_after
                },
            });
        }
        // Paper-level AND across windows: when this window did not cover every document, a
        // paper with a document in it may match a short clause only in a document of another
        // window. Those clauses are looked up in all documents of such papers, so the paper's
        // in-window documents are still returned here (and only here).
        if !full && !scan_sources.is_empty() {
            let short = &short_clause;
            let clause_papers: Vec<HashSet<PaperId>> = clauses
                .iter()
                .map(|c| c.keys().map(|id| meta[id].paper_id).collect())
                .collect();
            let mut candidates: Vec<PaperId> = clauses
                .iter()
                .flat_map(|c| c.keys())
                .filter(|id| current.contains(**id, meta[*id].source))
                .map(|id| meta[id].paper_id)
                .collect::<HashSet<_>>()
                .into_iter()
                .filter(|p| {
                    let has = |i: usize| clause_papers[i].contains(p);
                    (0..short.len()).all(|i| short[i] || has(i))
                        && (0..short.len()).any(|i| short[i] && !has(i))
                })
                .collect();
            candidates.sort_unstable_by_key(|p| p.0);
            'papers: for chunk in candidates.chunks(MAX_SCOPE_PAPERS) {
                let scoped = ResolvedFilter {
                    papers: chunk.to_vec(),
                    ..filter.clone()
                };
                let mut from = 0;
                loop {
                    let found = index.scan(
                        &needles,
                        &scoped,
                        &scan_sources,
                        from,
                        MAX_CANDIDATE_LIMIT,
                        deadline,
                    )?;
                    record(&mut meta, &mut clauses, &found.rows);
                    if found.timed_out {
                        // Papers not checked in time are not returned; the page says so.
                        coverage.timed_out = true;
                        break 'papers;
                    }
                    match found.last_id {
                        Some(last) if !found.exhausted => from = last,
                        _ => break,
                    }
                }
            }
        }
    }

    // Filter-only query: bibliographic documents of matching papers.
    let mut ranked: Vec<(i64, f64)> = if plan.texts.is_empty() {
        let found = index.filtered(filter, MAX_FTS_CANDIDATES)?;
        coverage.fts_truncated |= found.len() as u32 >= MAX_FTS_CANDIDATES;
        found.into_iter().map(|c| (c.id, 0.0)).collect()
    } else {
        let mut papers: Option<HashSet<PaperId>> = None;
        for clause in &clauses {
            let set: HashSet<PaperId> = clause.keys().map(|id| meta[id].paper_id).collect();
            papers = Some(match papers {
                None => set,
                Some(p) => p.intersection(&set).copied().collect(),
            });
        }
        let papers = papers.unwrap_or_default();
        let mut docs: HashMap<i64, f64> = HashMap::new();
        for clause in &clauses {
            for (id, score) in clause {
                if papers.contains(&meta[id].paper_id) {
                    *docs.entry(*id).or_insert(0.0) += *score;
                }
            }
        }
        docs.into_iter().collect()
    };
    if let Some(window) = window {
        ranked.retain(|(id, _)| window.contains(*id, meta[id].source));
    }
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let total = ranked.len();
    let offset = cursor.offset as usize;
    let page: Vec<(i64, f64)> = ranked
        .iter()
        .skip(offset)
        .take(request.limit as usize)
        .copied()
        .collect();
    let next_page = (offset + page.len() < total).then_some(SearchCursor {
        offset: (offset + page.len()) as u32,
        ..cursor
    });

    let ids: Vec<i64> = page.iter().map(|(id, _)| *id).collect();
    index.set_deadline(Some(Instant::now().max(deadline) + RESULT_GRACE));
    let documents: HashMap<i64, IndexedDocument> = index
        .documents(&ids)?
        .into_iter()
        .map(|d| (d.id, d))
        .collect();
    // Snippets and highlights look for every variant (Greek names included).
    // A spelled-out Greek name keeps its whole-token match (`words`).
    let mut needles: Vec<(String, bool)> = Vec::new();
    for variant in variants.iter().flatten() {
        let needle = (variant.locate_text().into_owned(), variant.words_only);
        if !needle.0.is_empty() && !needles.contains(&needle) {
            needles.push(needle);
        }
    }
    let mut hits = Vec::with_capacity(page.len());
    for (id, score) in page {
        // Past the deadline and its grace, the remaining hits of the page are still returned
        // (ranked, with their excerpt's start) but no longer located or highlighted, so a page
        // of huge matching fields cannot hold a reader for long.
        let late = Instant::now() >= deadline + RESULT_GRACE;
        // A document deleted between the two reads is skipped rather than invented.
        if let Some(doc) = documents.get(&id) {
            hits.push(hit(
                doc,
                score,
                if late { &[] } else { &needles },
                &weights,
                request.snippet_chars as usize,
                normalized,
            ));
        }
    }

    if request.sources.pages {
        let gaps = index.extraction_gaps(filter)?;
        if gaps.pending > 0 {
            coverage
                .unsearched
                .push(UnsearchedScope::PendingExtraction {
                    attachments: gaps.pending,
                });
        }
        if gaps.without_text > 0 {
            coverage
                .unsearched
                .push(UnsearchedScope::NoExtractableText {
                    attachments: gaps.without_text,
                });
        }
    }
    coverage.complete = !coverage.fts_truncated
        && !coverage.timed_out
        && coverage.scan != ScanStatus::Partial
        && !coverage.unsearched.iter().any(|u| {
            matches!(
                u,
                UnsearchedScope::PdfPagesForShortTerms
                    | UnsearchedScope::DocumentsAfterWindow
                    | UnsearchedScope::PendingExtraction { .. }
            )
        });
    Ok(SearchReply::Results(Box::new(SearchPage {
        hits,
        next_page,
        total_hits: total as u32,
        coverage,
    })))
}

fn hit(
    doc: &IndexedDocument,
    score: f64,
    needles: &[(String, bool)],
    weights: &Weights,
    snippet_chars: usize,
    normalized: bool,
) -> SearchHit {
    // Whole-token needles never take the substring fast path.
    let lowered: Vec<String> = needles
        .iter()
        .filter(|(_, words)| !words)
        .map(|(n, _)| n.to_ascii_lowercase())
        .collect();
    let folded: Vec<(String, bool)> = needles
        .iter()
        .map(|(n, words)| (fold_needle(n, normalized), *words))
        .collect();
    let folded: Vec<(&str, bool)> = folded.iter().map(|(n, w)| (n.as_str(), *w)).collect();
    // Each field is folded at most once (for `matched_fields` and again for the excerpt).
    let mut folds: HashMap<usize, Folded> = HashMap::new();
    let matched: Vec<SearchField> = SearchField::ALL
        .into_iter()
        .filter(|f| {
            !needles.is_empty()
                && doc.fields[f.index()].as_deref().is_some_and(|text| {
                    // Fast literal check first; then the unicode61-like folded comparison
                    // (phrases across line breaks, case and Latin diacritics). The fast path
                    // only for fields short enough that their whole normalization fits the
                    // indexed prefix (NFKC grows text at most 11x): a literal past that
                    // prefix is neither indexed nor folded, so it must not count either.
                    let whole = text.len().saturating_mul(11) <= MAX_FOLDED_BYTES;
                    (whole && {
                        let ascii = text.to_ascii_lowercase();
                        lowered.iter().any(|n| ascii.contains(n.as_str()))
                    }) || folds
                        .entry(f.index())
                        .or_insert_with(|| fold(text, normalized))
                        .contains(&folded)
                })
        })
        .collect();
    let fallback = match doc.source {
        DocumentSource::Paper => SearchField::Title,
        DocumentSource::Annotation => SearchField::Notes,
        DocumentSource::Page => SearchField::Body,
    };
    let field = matched
        .iter()
        .copied()
        .max_by(|a, b| {
            weights
                .get(*a)
                .total_cmp(&weights.get(*b))
                .then(b.index().cmp(&a.index()))
        })
        .unwrap_or(fallback);
    let text = doc.fields[field.index()].as_deref().unwrap_or("");
    let (snippet, highlights, truncated) = if needles.is_empty() {
        excerpt_folded(text, None, needles, snippet_chars, normalized)
    } else {
        let folded = folds
            .remove(&field.index())
            .unwrap_or_else(|| fold(text, normalized));
        excerpt_folded(text, Some(&folded), needles, snippet_chars, normalized)
    };
    SearchHit {
        paper_id: doc.paper_id,
        paper_title: doc.paper_title.clone(),
        doi: doc.doi.clone(),
        deleted: doc.deleted,
        source: doc.source,
        attachment_id: doc.attachment_id,
        annotation_id: (doc.source == DocumentSource::Annotation).then(|| doc.source_key.clone()),
        page_index: doc.page_index,
        page_label: doc.page_label.clone(),
        matched_fields: matched,
        snippet_field: (!text.is_empty()).then_some(field),
        snippet,
        highlights,
        snippet_truncated: truncated,
        score,
    }
}

const MAX_HIGHLIGHTS: usize = 32;
const ELLIPSIS: char = '\u{2026}';

/// Bounded excerpt around the first occurrence of any needle (query term or phrase),
/// located like `matched_fields`: case-insensitive, Latin diacritics folded and any run of
/// whitespace/line breaks matching one space. Control characters become spaces. Highlights
/// are byte ranges in the result covering the original matched text. Text and needles
/// are compared after the current #91 normalization (`normalize::VERSION`).
pub fn snippet(
    text: &str,
    needles: &[String],
    max_chars: usize,
) -> (String, Vec<SnippetRange>, bool) {
    let needles: Vec<(String, bool)> = needles.iter().map(|n| (n.clone(), false)).collect();
    excerpt(text, &needles, max_chars, true)
}

/// `snippet` with or without the #91 normalization (an index still at version 0).
fn excerpt(
    text: &str,
    needles: &[(String, bool)],
    max_chars: usize,
    normalized: bool,
) -> (String, Vec<SnippetRange>, bool) {
    let folded = (!needles.is_empty()).then(|| fold(text, normalized));
    excerpt_folded(text, folded.as_ref(), needles, max_chars, normalized)
}

/// `excerpt` over `text` already folded (`None`: nothing to locate, the excerpt starts the
/// text).
fn excerpt_folded(
    text: &str,
    folded_text: Option<&Folded>,
    needles: &[(String, bool)],
    max_chars: usize,
    normalized: bool,
) -> (String, Vec<SnippetRange>, bool) {
    let folded: Vec<(String, bool)> = needles
        .iter()
        .map(|(n, words)| (fold_needle(n, normalized), *words))
        .collect();
    let folded: Vec<(&str, bool)> = folded.iter().map(|(n, w)| (n.as_str(), *w)).collect();
    let mut matches = folded_text
        .map(|f| f.find_bounded(&folded, 4 * MAX_HIGHLIGHTS))
        .unwrap_or_default();
    matches.sort_unstable();
    let first = matches.first().map_or(0, |m| m.0);
    let char_starts: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    let total = char_starts.len();
    let first_char = char_starts.partition_point(|b| *b < first);
    let start_char = if total <= max_chars {
        0
    } else {
        first_char
            .saturating_sub(max_chars / 3)
            .min(total - max_chars)
    };
    let end_char = (start_char + max_chars).min(total);
    let byte = |c: usize| char_starts.get(c).copied().unwrap_or(text.len());
    let (from, to) = (byte(start_char), byte(end_char));
    let mut out = String::new();
    if start_char > 0 {
        out.push(ELLIPSIS);
    }
    // (original byte offset, output byte offset) of every excerpt character, plus its end.
    let mut positions: Vec<(usize, usize)> = Vec::with_capacity(end_char - start_char + 1);
    for (at, c) in text[from..to].char_indices() {
        positions.push((from + at, out.len()));
        out.push(if c.is_control() { ' ' } else { c });
    }
    positions.push((to, out.len()));
    if end_char < total {
        out.push(ELLIPSIS);
    }
    let to_out = |original: usize| {
        let i = positions.partition_point(|p| p.0 < original);
        positions[i.min(positions.len() - 1)].1
    };
    let mut ranges: Vec<SnippetRange> = matches
        .iter()
        .filter(|(start, end)| *end > from && *start < to)
        .map(|(start, end)| SnippetRange {
            start: to_out((*start).max(from)),
            end: to_out((*end).min(to)),
        })
        .filter(|r| r.start < r.end)
        .collect();
    ranges.sort_by_key(|r| (r.start, r.end));
    let mut merged: Vec<SnippetRange> = Vec::new();
    for r in ranges {
        match merged.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => merged.push(r),
        }
    }
    merged.truncate(MAX_HIGHLIGHTS);
    (out, merged, start_char > 0 || end_char < total)
}

/// Extra conditions of a #96 smart collection, by ID, added to the parsed query's filter so
/// they narrow the search exactly like the Search tab's chips (and its scope collection) do.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MatchScope {
    pub tags: Vec<TagId>,
    pub collections: Vec<CollectionId>,
    pub years: Option<(u16, u16)>,
    pub has_pdf: bool,
    /// The papers the chips the DSL cannot say (Type, Author, no PDF) allow, found by the
    /// library's own predicates: the paper scope the Search tab's prefilter gives its request
    /// (`SearchRequest::papers`), so it narrows the search, PDF pages for short terms included,
    /// exactly as there. `None`: no such chip. Empty: nothing matches.
    pub papers: Option<Vec<PaperId>>,
}

/// #96: every active paper that matches the (nonblank) DSL `query` over `sources`, within
/// `scope`. Same compilation (`plan`), indexes, normalization variants, short-term rule and
/// paper-level AND as `search`, but exhaustive instead of paged and ranked: no FTS candidate
/// cap, and the short-term literal scan continues window after window to the end. Short
/// terms follow `ShortTermScope::Bounded` (PDF pages only under a narrowing condition), the
/// Search tab's rule. The answer is exact or an error: an invalid query is `InvalidInput`
/// with the parser's message, and passing `deadline` is `InvalidInput` too (never a partial
/// set). An unknown tag or collection name matches nothing, as in `search`.
pub fn matching_papers(
    index: &dyn SearchIndex,
    query: &str,
    sources: SourceSet,
    scope: &MatchScope,
    deadline: Instant,
) -> Result<HashSet<PaperId>, ServiceError> {
    index.set_deadline(Some(deadline));
    let result = match_all(index, query, sources, scope, deadline);
    index.set_deadline(None);
    match result {
        Err(_) if index.interrupted() => Err(match_timeout()),
        // Every path ends at the deadline: an answer that came after it is a timeout too,
        // never a success that held the caller longer than the budget.
        Ok(_) if Instant::now() >= deadline => Err(match_timeout()),
        other => other,
    }
}

/// The error a smart collection evaluation that reached its deadline reports.
pub fn match_timeout() -> ServiceError {
    ServiceError::InvalidInput(
        "the smart collection query took too long to evaluate; narrow it".into(),
    )
}

fn match_all(
    index: &dyn SearchIndex,
    query: &str,
    sources: SourceSet,
    scope: &MatchScope,
    deadline: Instant,
) -> Result<HashSet<PaperId>, ServiceError> {
    let request = SearchRequest {
        visibility: PaperVisibility::Active,
        sources,
        ..SearchRequest::new(query)
    };
    let mut plan = match plan(index, &request)? {
        Ok(plan) => plan,
        Err(SearchReply::Invalid(errors)) => {
            let reason = errors
                .diagnostics
                .first()
                .map(|d| d.message.clone())
                .unwrap_or_else(|| "invalid query".into());
            return Err(ServiceError::InvalidInput(reason));
        }
        Err(_) => return Err(ServiceError::InvalidInput("invalid query".into())),
    };
    if !plan.unresolved.is_empty() {
        return Ok(HashSet::new());
    }
    let filter = &mut plan.filter;
    filter.tags.extend(scope.tags.iter().copied());
    filter.collections.extend(scope.collections.iter().copied());
    filter.years.extend(scope.years);
    filter.has_pdf |= scope.has_pdf;
    if let Some(papers) = &scope.papers {
        // The Search tab's prefilter: no paper allowed is nothing to search, never everything.
        if papers.is_empty() {
            return Ok(HashSet::new());
        }
        filter.papers = papers.clone();
    }
    let filter = &plan.filter;
    if plan.texts.is_empty() {
        let found = index.filtered(filter, u32::MAX)?;
        return Ok(found.into_iter().map(|c| c.paper_id).collect());
    }
    let sources_list = sources.sources();
    if sources_list.is_empty() {
        return Ok(HashSet::new());
    }
    let version = index.normalization()?;
    let mut papers: Option<HashSet<PaperId>> = None;
    for text in &plan.texts {
        let mut clause: HashSet<PaperId> = HashSet::new();
        let variants = clause_variants(text, version);
        let mut needles: Vec<String> = Vec::new();
        for variant in &variants {
            let tokenizers: &[Tokenizer] = if variant.words_only || is_short(variant) {
                &[Tokenizer::Words]
            } else {
                &[Tokenizer::Words, Tokenizer::Trigram]
            };
            for tokenizer in tokenizers {
                if Instant::now() >= deadline {
                    return Err(match_timeout());
                }
                // Membership needs no ranking: the unranked port is the same match.
                let found = index.fts_papers(*tokenizer, &variant.text, filter, &sources_list)?;
                clause.extend(found);
            }
            if is_short(variant) && !needles.contains(&variant.text) {
                needles.push(variant.text.clone());
            }
        }
        if !needles.is_empty() {
            // `ShortTermScope::Bounded`: pages only under a narrowing condition.
            let scan_sources: Vec<DocumentSource> = sources_list
                .iter()
                .copied()
                .filter(|s| *s != DocumentSource::Page || filter.narrows())
                .collect();
            let mut after = 0;
            loop {
                if Instant::now() >= deadline {
                    return Err(match_timeout());
                }
                let window = index.scan(
                    &needles,
                    filter,
                    &scan_sources,
                    after,
                    MAX_CANDIDATE_LIMIT,
                    deadline,
                )?;
                clause.extend(
                    window
                        .rows
                        .iter()
                        .filter(|r| r.masks.iter().any(|m| *m != 0))
                        .map(|r| r.paper_id),
                );
                if window.timed_out {
                    return Err(match_timeout());
                }
                match window.last_id {
                    Some(last) if !window.exhausted => after = last,
                    _ => break,
                }
            }
        }
        papers = Some(match papers {
            None => clause,
            Some(p) => p.intersection(&clause).copied().collect(),
        });
        if papers.as_ref().is_some_and(HashSet::is_empty) {
            break;
        }
    }
    Ok(papers.unwrap_or_default())
}
