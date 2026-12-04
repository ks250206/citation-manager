//! #91 recall and false hits before/after the search normalization, on one synthetic
//! library indexed before #91 (migration pending, version-0 indexes) and the same library
//! after the resumable migration (version 1). Same queries, same documents.
//!
//! Oracle (independent of `normalize`): a document is expected for a query when its text
//! contains, ASCII case-insensitively, any hand-written spelling of the query's concept
//! (`CONCEPTS`). `literal_expected` is the #18 literal oracle (the query text itself, ASCII
//! case-insensitive) for comparison. Recall/false hits are over projection documents
//! (paper records and PDF pages), `AllPages` scope with a window covering the corpus.
//! `cargo test -p cm-storage --lib fts::normalization_measure -- --nocapture` prints the
//! JSON summary recorded in docs/validation/ISSUE_91/summary.json.
use super::{
    measure::{ids, timed},
    tests::{attachment, page},
};
use crate::{
    LibraryDb, StorageError,
    db::configure,
    migrations::{self, MigrationBackup},
};
use cm_core::{
    papers::{NewPaper, PaperLibrary},
    search::types::*,
};
use rusqlite::Connection;
use std::{collections::BTreeSet, time::Instant};

const BEFORE_91: &str = "20261124T180000Z_issue-26_001_tokens-settings.sql";
const PAPERS: usize = 180;

/// Spellings of each concept found in real text (the oracle).
const CONCEPTS: &[(&str, &[&str])] = &[
    ("formula", &["Li₆PS₅Cl", "Li6PS5Cl", "Ｌｉ６ＰＳ５Ｃｌ"]),
    ("dash", &["Li-Mg", "Li–Mg", "Li—Mg", "Li−Mg", "Li‐Mg"]),
    (
        "greek",
        &["α-Fe₂O₃", "alpha-Fe2O3", "α-Fe2O3", "Alpha-Fe2O3"],
    ),
    ("width", &["LLZO", "ＬＬＺＯ"]),
    (
        "kana",
        &["ガラス", "ｶﾞﾗｽ", "\u{30AB}\u{3099}\u{30E9}\u{30B9}"],
    ),
];
/// Text that must not be found for any concept query (near misses).
const DISTRACTORS: &[&str] = &[
    "Li6PS5Br argyrodite",
    "LiMg alloy",
    "alphabet soup",
    "metal oxide",
    "β-Li₃PS₄",
];

/// Queries: every spelling of every concept, plus the Greek letter and name alone.
fn queries() -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&str, &str)> = CONCEPTS
        .iter()
        .flat_map(|(concept, spellings)| spellings.iter().map(move |s| (*concept, *s)))
        .collect();
    out.push(("greek", "α"));
    out.push(("greek", "alpha"));
    out
}

struct NoBackup;
impl MigrationBackup for NoBackup {
    fn before_migration(&mut self, _: &Connection, _: &[&str]) -> Result<(), StorageError> {
        Ok(())
    }
}

/// Pre-#91 library: paper `i` carries spelling `(i / concepts) % spellings` of concept
/// `i % concepts` in its title, abstract or a page; every sixth paper a distractor.
fn legacy_corpus() -> LibraryDb {
    let mut connection = Connection::open_in_memory().unwrap();
    configure(&connection, false).unwrap();
    migrations::run_until(&mut connection, BEFORE_91).unwrap();
    let mut db = LibraryDb::wrap(connection).unwrap();
    for i in 0..PAPERS {
        let (_, spellings) = CONCEPTS[i % CONCEPTS.len()];
        let spelling = spellings[(i / CONCEPTS.len()) % spellings.len()];
        let distractor = DISTRACTORS[(i / 6) % DISTRACTORS.len()];
        let (title, abstract_text, body) = match i % 3 {
            0 => (
                format!("{spelling} interfaces"),
                "Synthesis and cycling".to_string(),
                "Figures only.".to_string(),
            ),
            1 => (
                "Interface study".to_string(),
                format!("We report {spelling} results"),
                "Figures only.".to_string(),
            ),
            _ => (
                "Electrode study".to_string(),
                "Synthesis and cycling".to_string(),
                format!("Table 2 lists {spelling} data"),
            ),
        };
        let mut input = NewPaper::titled(title);
        input.bibliography.abstract_text = Some(abstract_text);
        let paper = db.papers().create(input).unwrap().id;
        let att = attachment(&db, paper, (i % 250) as u8);
        page(&db, att, 0, "1", &body);
        let near = if i % 6 == 5 { distractor } else { "Methods" };
        page(&db, att, 1, "2", near);
        db.connection
            .execute(
                "INSERT INTO fulltext_extractions(attachment_id,file_hash,status,page_count,next_page,pages_with_text,updated_at)
                 SELECT id,file_hash,'complete',2,2,2,'now' FROM attachments WHERE id=?1",
                [att.0.to_string()],
            )
            .unwrap();
    }
    migrations::run(&mut db.connection, Some(&mut NoBackup)).unwrap();
    db
}

fn documents(db: &LibraryDb) -> Vec<(i64, String)> {
    db.connection
        .prepare("SELECT id, coalesce(title,'')||char(10)||coalesce(abstract,'')||char(10)||coalesce(body,'') FROM search_documents")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn expected(docs: &[(i64, String)], spellings: &[&str]) -> BTreeSet<i64> {
    docs.iter()
        .filter(|(_, text)| {
            let text = text.to_ascii_lowercase();
            spellings
                .iter()
                .any(|s| text.contains(&s.to_ascii_lowercase()))
        })
        .map(|(id, _)| *id)
        .collect()
}

#[derive(Debug)]
struct Row {
    json: String,
    recall: f64,
    false_positives: usize,
}

fn measure(db: &LibraryDb, docs: &[(i64, String)]) -> Vec<Row> {
    let mut rows = Vec::new();
    for (concept, term) in queries() {
        let spellings = CONCEPTS.iter().find(|(c, _)| *c == concept).unwrap().1;
        let oracle = expected(docs, spellings);
        let literal = expected(docs, &[term]);
        let mut request = SearchRequest::new(term);
        request.short_term_scope = ShortTermScope::AllPages;
        request.candidate_limit = MAX_CANDIDATE_LIMIT;
        let (found, coverage) = ids(db, &request);
        assert!(coverage.complete, "{term}: {coverage:?}");
        let hits = found.intersection(&oracle).count();
        let recall = hits as f64 / oracle.len().max(1) as f64;
        let false_positives = found.difference(&oracle).count();
        let (p50, p95) = timed(db, &request);
        rows.push(Row {
            json: format!(
                "{{\"concept\":\"{concept}\",\"term\":{},\"scalars\":{},\"scope\":\"AllPages\",\"expected\":{},\"literal_expected\":{},\"found\":{},\"recall\":{recall:.4},\"false_positives\":{false_positives},\"p50_ms\":{p50:.3},\"p95_ms\":{p95:.3}}}",
                serde_json::to_string(term).unwrap(),
                term.chars().count(),
                oracle.len(),
                literal.len(),
                found.len(),
            ),
            recall,
            false_positives,
        });
    }
    rows
}

fn total_index_bytes(db: &LibraryDb) -> u64 {
    db.search_index()
        .index_bytes()
        .unwrap()
        .iter()
        .map(|(_, b)| b)
        .sum()
}

#[test]
fn recall_and_false_hits_before_and_after_normalization() {
    let db = legacy_corpus();
    let docs = documents(&db);
    let state = db.search_index().normalization_progress().unwrap();
    assert_eq!(state.active, 0);
    let before = measure(&db, &docs);
    let before_bytes = total_index_bytes(&db);

    let started = Instant::now();
    let mut steps = 0;
    db.search_index()
        .normalize(64, |_| {
            steps += 1;
            true
        })
        .unwrap()
        .unwrap();
    let migration_ms = started.elapsed().as_secs_f64() * 1000.0;
    assert!(db.search_index().verify().unwrap().ok());
    let after = measure(&db, &docs);
    let after_bytes = total_index_bytes(&db);

    // After: every spelling finds every document of its concept. False hits are only the
    // typed Greek name matched inside a longer word (`alpha` in `alphabet`).
    for (row, (_, term)) in after.iter().zip(queries()) {
        assert_eq!(row.recall, 1.0, "{term}: {}", row.json);
        let allowed = usize::from(term == "alpha") * PAPERS;
        assert!(row.false_positives <= allowed, "{term}: {}", row.json);
    }
    // Before: at least one spelling per concept misses documents, except dashes: unicode61
    // already splits tokens at every dash, so the phrase `li mg` matched all of them.
    for (concept, _) in CONCEPTS.iter().filter(|(c, _)| *c != "dash") {
        assert!(
            before
                .iter()
                .zip(queries())
                .any(|(row, (c, _))| c == *concept && row.recall < 1.0),
            "{concept}"
        );
    }
    let list = |rows: &[Row]| {
        rows.iter()
            .map(|r| r.json.as_str())
            .collect::<Vec<_>>()
            .join(",\n    ")
    };
    println!(
        "{{\n  \"papers\": {PAPERS},\n  \"documents\": {},\n  \"migration\": {{\"batch\": 64, \"steps\": {steps}, \"ms\": {migration_ms:.3}}},\n  \"index_bytes\": {{\"before\": {before_bytes}, \"after\": {after_bytes}}},\n  \"before\": {{\"normalization\": 0, \"recall\": [\n    {}\n  ]}},\n  \"after\": {{\"normalization\": 1, \"recall\": [\n    {}\n  ]}}\n}}",
        docs.len(),
        list(&before),
        list(&after)
    );
}
