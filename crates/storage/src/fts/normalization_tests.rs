//! #91 evidence over real bundled SQLite: notation variants find each other with highlights
//! on the original text, and a library indexed before #91 migrates through the resumable
//! `normalize_batch` steps (interrupted, with writes in between) to the same index a full
//! rebuild produces, while searches keep the old behaviour until the switch.
use super::tests::{annotate, assert_synced, attachment, page, paper, papers_of, query, results};
use crate::{
    LibraryDb, LibraryDirectory, StorageError,
    db::configure,
    migrations::{self, MigrationBackup},
};
use cm_core::search::{normalize, types::*};
use cm_domain::PaperId;
use rusqlite::{Connection, OpenFlags};

/// The last migration before #91 (a library as the previous release left it).
const BEFORE_91: &str = "20261124T180000Z_issue-26_001_tokens-settings.sql";

fn sorted(mut papers: Vec<PaperId>) -> Vec<PaperId> {
    papers.sort_by_key(|p| p.0);
    papers.dedup();
    papers
}
fn found(db: &LibraryDb, q: &str) -> Vec<PaperId> {
    let mut request = SearchRequest::new(q);
    request.limit = 100;
    request.short_term_scope = ShortTermScope::AllPages;
    sorted(papers_of(&results(db, &request)))
}

#[test]
fn notation_variants_find_each_other_and_highlight_the_original_text() {
    let mut db = LibraryDb::in_memory().unwrap();
    let sub = paper(&mut db, "Li₆PS₅Cl argyrodite electrolytes", 2024, "a");
    let sup = paper(&mut db, "Li⁶PS⁵Cl misprinted formula", 2024, "a");
    let plain = paper(&mut db, "Li6PS5Cl thin films", 2024, "a");
    let en = paper(&mut db, "Li–Mg alloy anodes", 2023, "a");
    let em = paper(&mut db, "Li—Mg interphases", 2023, "a");
    let hyphen = paper(&mut db, "Li-Mg phase diagram", 2023, "a");
    let minus = paper(&mut db, "Li−Mg solid solution", 2023, "a");
    let greek = paper(&mut db, "α-Fe₂O₃ photoanodes", 2022, "a");
    let name = paper(&mut db, "Alpha-Fe2O3 nanorods", 2022, "a");
    let wide = paper(&mut db, "ＬＬＺＯ garnet", 2021, "a");
    let narrow = paper(&mut db, "LLZO garnet", 2021, "a");
    let unrelated = paper(&mut db, "Metal alphabet soup", 2020, "a");
    let metal = paper(&mut db, "Metal electrodes", 2020, "the eta phase");
    let owner = paper(&mut db, "Page owner", 2020, "a");
    let att = attachment(&db, owner, 7);
    page(
        &db,
        att,
        0,
        "1",
        "We cycled Li₆PS₅Cl against Li–Mg at 25 °C.",
    );
    annotate(&db, att, "β-Li₃PS₄ glass", "beta phase");

    let formula = sorted(vec![sub, sup, plain, owner]);
    for q in ["Li6PS5Cl", "Li₆PS₅Cl", "Li⁶PS⁵Cl", "\"li6ps5cl\""] {
        assert_eq!(found(&db, q), formula, "{q}");
    }
    let alloy = sorted(vec![en, em, hyphen, minus, owner]);
    for q in ["Li-Mg", "Li–Mg", "Li—Mg", "Li−Mg", "Li‐Mg"] {
        assert_eq!(found(&db, q), alloy, "{q}");
    }
    let hematite = sorted(vec![greek, name]);
    for q in ["α-Fe2O3", "alpha-Fe2O3", "ALPHA-Fe₂O₃", "α"] {
        assert_eq!(found(&db, q), hematite, "{q}");
    }
    // A Greek name is a whole word: `alpha` also finds `α`, but `α` does not find
    // `alphabet` (its name variant is a unicode61 token).
    assert_eq!(found(&db, "alpha"), sorted(vec![greek, name, unrelated]));
    assert_eq!(found(&db, "β"), vec![owner]);
    assert_eq!(found(&db, "beta"), vec![owner]);
    for q in ["LLZO", "ＬＬＺＯ", "llzo"] {
        assert_eq!(found(&db, q), sorted(vec![wide, narrow]), "{q}");
    }

    // Highlights land on the original variant text.
    let marked = |q: &str, paper: PaperId| -> Vec<String> {
        let page = query(&db, q);
        let hit = page
            .hits
            .iter()
            .find(|h| h.paper_id == paper)
            .unwrap_or_else(|| panic!("{q}: {page:?}"));
        hit.highlights
            .iter()
            .map(|r| hit.snippet[r.start..r.end].to_string())
            .collect()
    };
    assert_eq!(marked("Li6PS5Cl", sub), vec!["Li₆PS₅Cl"]);
    assert_eq!(marked("Li6", sub), vec!["Li₆"]);
    assert_eq!(marked("Li-Mg", en), vec!["Li–Mg"]);
    assert_eq!(marked("alpha-Fe2O3", greek), vec!["α-Fe₂O₃"]);
    // The letter's spelled-out name still locates text that touches punctuation.
    assert_eq!(marked("α-Fe₂O₃", name), vec!["Alpha-Fe2O3"]);
    assert_eq!(marked("α", name), vec!["Alpha"]);
    // ... but only as a whole word: `η` finds the abstract's `eta`, never `Metal`.
    let page = query(&db, "η");
    let hit = page.hits.iter().find(|h| h.paper_id == metal).unwrap();
    assert_eq!(hit.matched_fields, vec![SearchField::Abstract]);
    assert_eq!(
        hit.highlights
            .iter()
            .map(|r| &hit.snippet[r.start..r.end])
            .collect::<Vec<_>>(),
        vec!["eta"]
    );
    assert_eq!(marked("LLZO", wide), vec!["ＬＬＺＯ"]);
    let page_hit = query(&db, "Li6PS5Cl");
    let body = page_hit
        .hits
        .iter()
        .find(|h| h.source == DocumentSource::Page)
        .unwrap();
    assert_eq!(body.matched_fields, vec![SearchField::Body]);
    assert_eq!(
        &body.snippet[body.highlights[0].start..body.highlights[0].end],
        "Li₆PS₅Cl"
    );
    assert_synced(&db);
}

struct NoBackup;
impl MigrationBackup for NoBackup {
    fn before_migration(&mut self, _: &Connection, _: &[&str]) -> Result<(), StorageError> {
        Ok(())
    }
}

/// A file library at the last pre-#91 migration with variant-spelled papers and pages.
fn legacy_library() -> (tempfile::TempDir, LibraryDirectory, Vec<PaperId>) {
    let temp = tempfile::tempdir().unwrap();
    let directory =
        LibraryDirectory::prepare(temp.path().canonicalize().unwrap().join("library")).unwrap();
    directory.create_database().unwrap();
    let mut connection = Connection::open_with_flags(
        directory.database_path(),
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .unwrap();
    configure(&connection, true).unwrap();
    migrations::run_until(&mut connection, BEFORE_91).unwrap();
    let mut db = LibraryDb { connection };
    let titles = [
        "Li₆PS₅Cl argyrodite",
        "Li6PS5Cl films",
        "Li–Mg anodes",
        "Li-Mg diagram",
        "α-Fe₂O₃ photoanodes",
        "alpha-Fe2O3 rods",
        "ＬＬＺＯ garnet",
        "LLZO garnet",
    ];
    let papers: Vec<PaperId> = titles
        .iter()
        .map(|t| paper(&mut db, t, 2024, "abstract"))
        .collect();
    let att = attachment(&db, papers[0], 3);
    for (i, text) in ["Li₆PS₅Cl page", "Li–Mg page", "plain page"]
        .iter()
        .enumerate()
    {
        page(&db, att, i as u32, "p", text);
    }
    (temp, directory, papers)
}

#[test]
fn pre_normalization_library_migrates_in_resumable_batches() {
    let (_temp, directory, papers) = legacy_library();
    let mut db = LibraryDb::open_with_backup(&directory, &mut NoBackup).unwrap();
    let index = db.search_index();
    let start = index.normalization_progress().unwrap();
    assert_eq!(
        (start.active, start.target, start.done),
        (0, normalize::VERSION, 0)
    );
    assert_eq!(start.total, 11);
    assert!(!start.complete());
    let generation = index.generation().unwrap();
    assert_synced(&db);
    // Until the switch searches keep the #18 behaviour (raw text, no folding).
    assert_eq!(found(&db, "Li6PS5Cl"), vec![papers[1]]);
    assert_eq!(found(&db, "LLZO"), vec![papers[7]]);

    let step = db.search_index().normalize_batch(4).unwrap();
    assert_eq!((step.active, step.done), (0, 4));
    assert_synced(&db);
    // Writes between steps: a renamed row already in the version-1 index, a new paper after
    // the cursor, a deleted page not yet reached, an annotation.
    db.connection
        .execute(
            "UPDATE papers SET title='Li₆PS₅Cl renamed' WHERE id=?1",
            [papers[1].0.to_string()],
        )
        .unwrap();
    let late = paper(&mut db, "Li₆PS₅Cl late arrival", 2025, "abstract");
    db.connection
        .execute("DELETE FROM fulltext_pages WHERE text='plain page'", [])
        .unwrap();
    let att: String = db
        .connection
        .query_row("SELECT id FROM attachments", [], |r| r.get(0))
        .unwrap();
    annotate(
        &db,
        cm_domain::AttachmentId(uuid::Uuid::parse_str(&att).unwrap()),
        "Li−Mg quote",
        "",
    );
    assert_synced(&db);
    assert_eq!(
        db.search_index().normalization_progress().unwrap().active,
        0
    );
    // Interruption: the connection goes away after a committed step.
    let step = db.search_index().normalize_batch(4).unwrap();
    assert_eq!(step.done, 8);
    drop(db);
    let db = LibraryDb::open(&directory).unwrap();
    let resumed = db.search_index().normalization_progress().unwrap();
    assert_eq!((resumed.active, resumed.done, resumed.total), (0, 8, 12));
    assert_synced(&db);
    let mut steps = 0;
    while !db.search_index().normalize_batch(4).unwrap().complete() {
        steps += 1;
        assert!(steps < 10);
    }
    let done = db.search_index().normalization_progress().unwrap();
    assert_eq!((done.active, done.done, done.total), (1, 12, 12));
    assert_eq!(db.search_index().generation().unwrap(), generation + 1);
    assert_synced(&db);
    // A further step is a no-op.
    assert_eq!(db.search_index().normalize_batch(4).unwrap(), done);

    let owner = papers[0];
    let expected = [
        ("Li6PS5Cl", sorted(vec![papers[0], papers[1], late])),
        ("Li-Mg", sorted(vec![owner, papers[2], papers[3]])),
        ("alpha-Fe2O3", sorted(vec![papers[4], papers[5]])),
        ("LLZO", sorted(vec![papers[6], papers[7]])),
        ("plain", vec![]),
    ];
    for (q, papers) in &expected {
        assert_eq!(&found(&db, q), papers, "{q}");
    }
    let check: String = db
        .connection
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(check, "ok", "emptied #18 indexes are internally consistent");
    // The #18 indexes are emptied and no longer maintained.
    let legacy: i64 = db
        .connection
        .query_row(
            "SELECT count(*) FROM search_fts_words WHERE search_fts_words MATCH 'garnet'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(legacy, 0);
    // Same results as a full rebuild from the source tables.
    db.search_index().rebuild().unwrap();
    assert_synced(&db);
    for (q, papers) in &expected {
        assert_eq!(&found(&db, q), papers, "{q} after rebuild");
    }
}

/// The job loop: progress before every step; a stop (cancel, lost lease) keeps committed
/// steps and the next run resumes after them.
#[test]
fn normalization_run_reports_progress_stops_and_resumes() {
    let (_temp, directory, _) = legacy_library();
    let db = LibraryDb::open_with_backup(&directory, &mut NoBackup).unwrap();
    let mut seen = Vec::new();
    let stopped = db
        .search_index()
        .normalize(4, |p| {
            seen.push((p.done, p.total));
            seen.len() < 2
        })
        .unwrap();
    assert_eq!(stopped, None);
    assert_eq!(seen, vec![(0, 11), (4, 11)]);
    assert_eq!(db.search_index().normalization_progress().unwrap().done, 4);
    let mut resumed = Vec::new();
    let finished = db
        .search_index()
        .normalize(4, |p| {
            resumed.push(p.done);
            true
        })
        .unwrap()
        .unwrap();
    assert_eq!(resumed, vec![4, 8, 11]);
    assert!(finished.complete());
    assert_synced(&db);
}

#[test]
fn full_rebuild_completes_a_pending_normalization() {
    let (_temp, directory, papers) = legacy_library();
    let db = LibraryDb::open_with_backup(&directory, &mut NoBackup).unwrap();
    db.search_index().normalize_batch(3).unwrap();
    db.search_index().rebuild().unwrap();
    let progress = db.search_index().normalization_progress().unwrap();
    assert!(progress.complete());
    assert_eq!(progress.done, progress.total);
    assert_synced(&db);
    assert_eq!(found(&db, "LLZO"), sorted(vec![papers[6], papers[7]]));
}

#[test]
fn new_library_starts_normalized_and_raw_writers_need_the_function() {
    let (_temp, directory) = {
        let temp = tempfile::tempdir().unwrap();
        let directory =
            LibraryDirectory::prepare(temp.path().canonicalize().unwrap().join("library")).unwrap();
        (temp, directory)
    };
    let db = LibraryDb::open(&directory).unwrap();
    assert!(
        db.search_index()
            .normalization_progress()
            .unwrap()
            .complete()
    );
    drop(db);
    // A connection without the functions cannot change the projection (fail closed).
    let raw = Connection::open(directory.database_path()).unwrap();
    let error = raw
        .execute(
            "INSERT INTO papers(id,title,created_at,updated_at) VALUES ('x','Li₆','now','now')",
            [],
        )
        .unwrap_err();
    assert!(
        error.to_string().contains("cm_search_normalize_v1"),
        "{error}"
    );
    crate::fts::register_search_functions(&raw).unwrap();
    raw.execute(
        "INSERT INTO papers(id,title,created_at,updated_at) VALUES ('x','Li₆','now','now')",
        [],
    )
    .unwrap();
    drop(raw);
    // Reading and SQLite's own integrity check need no registered function.
    let reader = Connection::open(directory.database_path()).unwrap();
    let check: String = reader
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(check, "ok");
    let title: String = reader
        .query_row("SELECT title FROM search_documents", [], |r| r.get(0))
        .unwrap();
    assert_eq!(title, "Li₆");
}

#[test]
fn normalization_steps_are_bounded_by_normalized_bytes() {
    use super::rebuild::NORMALIZE_BATCH_BYTES;
    let (_temp, directory, _papers) = legacy_library();
    // 30 pages of 300 KB: more than a step's byte budget although far fewer rows than its
    // row limit.
    let mut db = LibraryDb::open_with_backup(&directory, &mut NoBackup).unwrap();
    let owner = paper(&mut db, "Large pages", 2024, "abstract");
    let att = attachment(&db, owner, 9);
    let size = 300_000;
    let big = "x".repeat(size);
    for i in 0..30 {
        page(&db, att, i, "p", &big);
    }
    let per_step = (NORMALIZE_BATCH_BYTES as usize).div_ceil(size) as u64 + 1;
    let total = db.search_index().normalization_progress().unwrap().total;
    let (mut copies, mut done) = (0, 0);
    loop {
        let step = db.search_index().normalize_batch(1_000).unwrap();
        if step.complete() {
            break;
        }
        copies += 1;
        assert!(step.done > done, "a step always advances");
        // Small rows aside, no step takes more big pages than the budget allows.
        assert!(
            step.done - done <= per_step + 13,
            "{} rows",
            step.done - done
        );
        done = step.done;
    }
    assert_eq!(done, total);
    assert!(copies >= 2, "{copies} copy steps");
    // The migration ends with the projection-only check (a read, no FTS integrity-check).
    assert!(db.search_index().verify_projection().unwrap().ok());
    assert_synced(&db);
}

#[test]
fn a_migration_out_of_disk_discards_the_partial_index_and_keeps_searching() {
    let (_temp, directory, papers) = legacy_library();
    let mut db = LibraryDb::open_with_backup(&directory, &mut NoBackup).unwrap();
    let owner = paper(&mut db, "Large pages", 2024, "abstract");
    let att = attachment(&db, owner, 9);
    let big = "word ".repeat(60_000);
    for i in 0..20 {
        page(&db, att, i, "p", &big);
    }
    // Room for a step or two of the new index, not for all of it: SQLITE_FULL mid-way.
    let pages: i64 = db
        .connection
        .query_row("PRAGMA page_count", [], |r| r.get(0))
        .unwrap();
    db.connection
        .execute_batch(&format!("PRAGMA max_page_count = {}", pages + 400))
        .unwrap();
    let err = db.search_index().normalize(1, |_| true).unwrap_err();
    assert!(matches!(err, StorageError::Migration(_)), "{err}");
    let state = db.search_index().normalization_progress().unwrap();
    assert_eq!((state.active, state.done), (0, 0));
    let v1: i64 = db
        .connection
        .query_row(
            "SELECT count(*) FROM search_fts_words_v1_docsize",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(v1, 0, "partial version-1 index discarded");
    // Searches keep the #18 behaviour, and the migration completes once space is back.
    assert_eq!(found(&db, "Li6PS5Cl"), vec![papers[1]]);
    db.connection
        .execute_batch("PRAGMA max_page_count = 1073741823")
        .unwrap();
    assert!(
        db.search_index()
            .normalize(1_000, |_| true)
            .unwrap()
            .is_some()
    );
    assert_eq!(found(&db, "Li6PS5Cl"), sorted(vec![papers[0], papers[1]]));
    assert_synced(&db);
}

#[test]
fn damage_in_a_partial_migration_fails_the_step_and_a_rebuild_recovers() {
    let (_temp, directory, papers) = legacy_library();
    let db = LibraryDb::open_with_backup(&directory, &mut NoBackup).unwrap();
    db.search_index().normalize_batch(4).unwrap();
    // Damage the structure record of the partial version-1 word index.
    db.connection
        .execute(
            "UPDATE search_fts_words_v1_data SET block = zeroblob(64) WHERE id = 10",
            [],
        )
        .unwrap();
    let err = db.search_index().normalize(1_000, |_| true).unwrap_err();
    let StorageError::Sqlite(e) = &err else {
        panic!("{err}")
    };
    // Not a busy lock or an interrupt: the daemon replaces the indexes with a full rebuild
    // instead of retrying the step (here the damage shows as a constraint failure).
    assert!(
        !matches!(
            crate::sql_fault(e),
            crate::SqlFault::Busy | crate::SqlFault::Interrupted
        ),
        "{err}"
    );
    db.search_index().rebuild().unwrap();
    assert!(db.search_index().verify().unwrap().ok());
    assert_eq!(found(&db, "Li6PS5Cl"), sorted(vec![papers[0], papers[1]]));
}

#[test]
fn a_literal_past_the_indexed_prefix_does_not_count_as_a_matched_field() {
    let mut db = LibraryDb::in_memory().unwrap();
    // The title's "needle" lies past the indexed prefix (㍿ is 3 bytes, 12 normalized); the
    // abstract's is what the index found, so it is the matched field and the excerpt.
    let title = format!("{}needle", "㍿".repeat(34_000));
    let p = paper(&mut db, &title, 2024, "the needle in the abstract");
    let page = query(&db, "needle");
    let hit = page.hits.iter().find(|h| h.paper_id == p).expect("found");
    assert_eq!(hit.matched_fields, vec![SearchField::Abstract]);
    assert_eq!(hit.snippet_field, Some(SearchField::Abstract));
    assert!(!hit.highlights.is_empty());
}
