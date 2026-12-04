//! #96 (M6-13) smart collections over real SQLite: definitions, members through the search
//! path, error states, paging, and the migration on an existing library.
use cm_core::{
    ServiceError,
    collections::{CollectionInput, CollectionService},
    library_query::{
        LibraryFilter, LibraryQuery, LibraryQueryService, LibrarySort, SortDirection, SortField,
    },
    papers::{NewPaper, PaperService, PaperVisibility},
    search::{
        search,
        types::{SearchReply, SearchRequest, ShortTermScope, SourceSet},
    },
    smart_collections::{
        SMART_QUERY_VERSION, SmartCollectionInput, SmartCollectionService, SmartFilter, SmartQuery,
    },
    tags::{TagInput, TagService},
};
use cm_domain::{PaperId, SmartCollectionId};
use cm_storage::{LibraryDb, LibraryDirectory};
use rusqlite::{Connection, params};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use uuid::Uuid;

fn library() -> (tempfile::TempDir, LibraryDirectory, LibraryDb) {
    let temp = tempfile::tempdir().unwrap();
    let directory =
        LibraryDirectory::prepare(temp.path().canonicalize().unwrap().join("library")).unwrap();
    let db = LibraryDb::open(&directory).unwrap();
    (temp, directory, db)
}
fn paper(db: &mut LibraryDb, title: &str, year: i32) -> PaperId {
    let mut input = NewPaper::titled(title);
    input.bibliography.year = Some(year);
    PaperService::new(db.papers()).create(input).unwrap().id
}
fn query(text: &str, filter: SmartFilter) -> SmartQuery {
    SmartQuery::new(text, SourceSet::default(), filter).unwrap()
}
fn create(db: &mut LibraryDb, name: &str, q: SmartQuery) -> SmartCollectionId {
    SmartCollectionService::new(db.smart_collections())
        .create(SmartCollectionInput::new(name, q))
        .unwrap()
        .id
}
fn smart_filter(id: SmartCollectionId) -> LibraryFilter {
    LibraryFilter {
        smart_collection: Some(id),
        ..Default::default()
    }
}
fn members(db: &LibraryDb, id: SmartCollectionId) -> Result<HashSet<PaperId>, ServiceError> {
    let page = LibraryQueryService::new(db.library_query()).query(&LibraryQuery {
        filter: smart_filter(id),
        limit: 500,
        ..Default::default()
    })?;
    assert!(page.next.is_none());
    Ok(page.papers.into_iter().map(|p| p.id).collect())
}
/// Every paper the Search tab finds for `text`, walking every page and continuation window.
fn searched(db: &LibraryDb, text: &str) -> HashSet<PaperId> {
    let mut request = SearchRequest::new(text);
    request.limit = 100;
    request.short_term_scope = ShortTermScope::Bounded;
    let mut found = HashSet::new();
    loop {
        let page = match search(&db.search_index(), &request).unwrap() {
            SearchReply::Results(page) => page,
            SearchReply::Invalid(e) => panic!("{e:?}"),
        };
        assert!(!page.coverage.fts_truncated && !page.coverage.timed_out);
        found.extend(page.hits.iter().map(|h| h.paper_id));
        if let Some(next) = page.next_page {
            request.cursor = Some(next);
        } else if let Some(next) = page.coverage.continuation {
            request.cursor = Some(next);
        } else {
            return found;
        }
    }
}

#[test]
fn definitions_are_stored_canonical_revised_and_deleted_without_touching_papers() {
    let (_t, _d, mut db) = library();
    let kept = paper(&mut db, "Lithium anode", 2020);
    let id = create(
        &mut db,
        "  Anode   work ",
        query("  Lithium   anode ", SmartFilter::default()),
    );
    let mut service = SmartCollectionService::new(db.smart_collections());
    let stored = service.get(id).unwrap();
    assert_eq!(stored.name, "Anode work");
    assert_eq!(stored.revision, 1);
    assert_eq!(stored.query.query, "Lithium anode");
    assert_eq!(stored.query.version, SMART_QUERY_VERSION);
    assert!(stored.error.is_none());
    // Rename keeps the definition and bumps the revision; so does a query edit.
    let renamed = service
        .update(
            id,
            SmartCollectionInput::new("Renamed", stored.query.clone()),
        )
        .unwrap();
    assert_eq!((renamed.name.as_str(), renamed.revision), ("Renamed", 2));
    let edited = service
        .update(
            id,
            SmartCollectionInput::new("Renamed", query("anode", SmartFilter::default())),
        )
        .unwrap();
    assert_eq!((edited.query.query.as_str(), edited.revision), ("anode", 3));
    // Invalid writes change nothing.
    assert!(matches!(
        service.update(id, SmartCollectionInput::new(" ", edited.query.clone())),
        Err(ServiceError::InvalidInput(_))
    ));
    let mut empty = edited.query.clone();
    empty.query = String::new();
    assert!(matches!(
        service.update(id, SmartCollectionInput::new("x", empty)),
        Err(ServiceError::InvalidInput(_))
    ));
    assert_eq!(service.get(id).unwrap(), edited);
    assert!(matches!(
        service.update(
            SmartCollectionId(Uuid::now_v7()),
            SmartCollectionInput::new("x", edited.query.clone())
        ),
        Err(ServiceError::NotFound)
    ));
    assert_eq!(service.list().unwrap(), vec![edited]);
    service.delete(id).unwrap();
    assert!(matches!(service.delete(id), Err(ServiceError::NotFound)));
    assert!(service.list().unwrap().is_empty());
    assert_eq!(
        PaperService::new(db.papers()).get(kept).unwrap().title,
        "Lithium anode"
    );
    assert!(matches!(members(&db, id), Err(ServiceError::NotFound)));
}

#[test]
fn members_follow_the_search_path_and_chip_conditions_by_id() {
    let (_t, directory, mut db) = library();
    let a = paper(&mut db, "Solid electrolyte interphase", 2019);
    let b = paper(&mut db, "Electrolyte additives", 2023);
    let c = paper(&mut db, "Cathode coatings", 2023);
    let deleted = paper(&mut db, "Electrolyte in the trash", 2023);
    PaperService::new(db.papers()).soft_delete(deleted).unwrap();
    let tag = TagService::new(db.tags())
        .create(TagInput::named("Reading"))
        .unwrap();
    TagService::new(db.tags()).add_paper(b, tag.id).unwrap();
    TagService::new(db.tags()).add_paper(c, tag.id).unwrap();
    let shelf = CollectionService::new(db.collections())
        .create(CollectionInput::named("Shelf"))
        .unwrap();
    CollectionService::new(db.collections())
        .add_paper(a, shelf.id)
        .unwrap();

    let text = create(
        &mut db,
        "Electrolytes",
        query("electrolyte", SmartFilter::default()),
    );
    assert_eq!(members(&db, text).unwrap(), HashSet::from([a, b]));
    assert_eq!(members(&db, text).unwrap(), searched(&db, "electrolyte"));

    // Chips by ID: the tag keeps matching after a rename (never keyed by name).
    let tagged = create(
        &mut db,
        "Tagged",
        query(
            "",
            SmartFilter {
                tags: vec![tag.id],
                year_from: Some(2023),
                ..Default::default()
            },
        ),
    );
    assert_eq!(members(&db, tagged).unwrap(), HashSet::from([b, c]));
    TagService::new(db.tags())
        .update(tag.id, TagInput::named("Renamed tag"))
        .unwrap();
    assert_eq!(members(&db, tagged).unwrap(), HashSet::from([b, c]));

    // Text AND chips (collection by ID; no-PDF is a library predicate).
    let both = create(
        &mut db,
        "Both",
        query(
            "electrolyte",
            SmartFilter {
                collections: vec![shelf.id],
                has_pdf: Some(false),
                ..Default::default()
            },
        ),
    );
    assert_eq!(members(&db, both).unwrap(), HashSet::from([a]));

    // A paper added later that matches appears on the next listing; trash leaves it.
    let d = paper(&mut db, "Polymer electrolyte", 2024);
    assert_eq!(members(&db, text).unwrap(), HashSet::from([a, b, d]));
    PaperService::new(db.papers()).soft_delete(d).unwrap();
    assert_eq!(members(&db, text).unwrap(), HashSet::from([a, b]));

    // Short terms use the same scan as the Search tab (exhaustively).
    let short = create(&mut db, "Short", query("in", SmartFilter::default()));
    assert_eq!(members(&db, short).unwrap(), searched(&db, "in"));
    assert!(!members(&db, short).unwrap().is_empty());

    // Unknown DSL names match nothing, as in search.
    let unknown = create(
        &mut db,
        "Unknown",
        query("tag:nothing", SmartFilter::default()),
    );
    assert!(members(&db, unknown).unwrap().is_empty());

    // Smart collections list active papers only; other filter fields AND.
    let trash = LibraryQueryService::new(db.library_query()).query(&LibraryQuery {
        filter: LibraryFilter {
            visibility: PaperVisibility::Deleted,
            ..smart_filter(text)
        },
        ..Default::default()
    });
    assert!(matches!(trash, Err(ServiceError::InvalidInput(_))));
    let narrowed = LibraryQueryService::new(db.library_query())
        .query(&LibraryQuery {
            filter: LibraryFilter {
                year_from: Some(2020),
                ..smart_filter(text)
            },
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        narrowed.papers.iter().map(|p| p.id).collect::<Vec<_>>(),
        vec![b]
    );

    // A deleted tag the definition requires is an error state, never "everything".
    TagService::new(db.tags()).delete(tag.id).unwrap();
    let listed = SmartCollectionService::new(db.smart_collections())
        .get(tagged)
        .unwrap();
    assert!(listed.error.as_deref().unwrap().contains("tag"));
    assert!(matches!(
        members(&db, tagged),
        Err(ServiceError::InvalidInput(_))
    ));
    drop(db);
    drop(directory);
}

#[test]
fn stored_definitions_that_do_not_evaluate_are_error_states() {
    let (_t, directory, mut db) = library();
    paper(&mut db, "Anything at all", 2020);
    let future = create(&mut db, "Future", query("anything", SmartFilter::default()));
    let damaged = create(
        &mut db,
        "Damaged",
        query("anything", SmartFilter::default()),
    );
    let unparsable = create(
        &mut db,
        "Unparsable",
        query("anything", SmartFilter::default()),
    );
    let raw = Connection::open(directory.database_path()).unwrap();
    cm_storage::fts::register_search_functions(&raw).unwrap();
    raw.execute(
        "UPDATE smart_collections SET query_version=2 WHERE id=?1",
        [future.0.to_string()],
    )
    .unwrap();
    raw.execute(
        "UPDATE smart_collections SET options_json='{\"filter\":{\"unknown\":1}}' WHERE id=?1",
        [damaged.0.to_string()],
    )
    .unwrap();
    raw.execute(
        "UPDATE smart_collections SET query='\"open' WHERE id=?1",
        [unparsable.0.to_string()],
    )
    .unwrap();
    drop(raw);
    let listed = SmartCollectionService::new(db.smart_collections())
        .list()
        .unwrap();
    assert_eq!(listed.len(), 3);
    for smart in &listed {
        assert!(smart.error.is_some(), "{smart:?}");
        assert!(
            matches!(members(&db, smart.id), Err(ServiceError::InvalidInput(_))),
            "{}",
            smart.name
        );
    }
    let future = listed.iter().find(|s| s.id == future).unwrap();
    assert_eq!(future.query.version, 2);
    assert!(future.error.as_deref().unwrap().contains("version 2"));
}

#[test]
fn smart_members_page_and_sort_like_a_collection() {
    let (_t, _d, mut db) = library();
    let mut expected = Vec::new();
    for i in 0..23 {
        expected.push(paper(&mut db, &format!("Needle {i:02}"), 2000 + i));
        paper(&mut db, &format!("Hay {i:02}"), 2000 + i);
    }
    let id = create(&mut db, "Needles", query("needle", SmartFilter::default()));
    let sort = LibrarySort {
        field: SortField::Year,
        direction: SortDirection::Desc,
    };
    let mut seen = Vec::new();
    let mut after = None;
    loop {
        let page = LibraryQueryService::new(db.library_query())
            .query(&LibraryQuery {
                filter: smart_filter(id),
                sort,
                after: after.clone(),
                limit: 5,
            })
            .unwrap();
        seen.extend(page.papers.iter().map(|p| p.id));
        match page.next {
            Some(next) => after = Some(next),
            None => break,
        }
    }
    expected.reverse();
    assert_eq!(seen, expected);
}

const EARLIER: [(&str, &str); 7] = [
    (
        "20261106T090000Z_issue-8_001_papers.sql",
        "b0c824cfd8123b9d13b52eace3d577342a4031bfd06dce6657f474aac3b7367f",
    ),
    (
        "20261106T090000Z_issue-8_002_relations.sql",
        "54f446f55adc0602c24d2489075b3e6ad6092907aaa31fc60863701d1b29cd9c",
    ),
    (
        "20261124T000000Z_issue-25_001_daemon-grants-jobs.sql",
        "4c5690efda4ab5b506584afe3366b7af3e98eb3bfb5cb75b0b33a307bd494b9c",
    ),
    (
        "20261124T120000Z_issue-18_001_fulltext-search.sql",
        "b9730dfaf9c25ce0a739545021de4bae05d812772d960038b590098d6ec0c182",
    ),
    (
        "20261124T120000Z_issue-19_001_annotation-review.sql",
        "9d59414d62bdcdd42e707cb7d3259cd8139cd2bb03cf662e5c81f4ad07a92fc0",
    ),
    (
        "20261124T180000Z_issue-26_001_tokens-settings.sql",
        "653498d6dbfa2514062445ab6a86fd84efa231f9844e1770049d0ea498327cb6",
    ),
    (
        "20261130T090000Z_issue-91_001_search-normalization.sql",
        "83ba9480e15cbaf7ee5944286051dddbcab00bc03e8dd7228ebfc44b2d6f42a2",
    ),
];
const SOURCES: [&str; 7] = [
    include_str!("../migrations/20261106T090000Z_issue-8_001_papers.sql"),
    include_str!("../migrations/20261106T090000Z_issue-8_002_relations.sql"),
    include_str!("../migrations/20261124T000000Z_issue-25_001_daemon-grants-jobs.sql"),
    include_str!("../migrations/20261124T120000Z_issue-18_001_fulltext-search.sql"),
    include_str!("../migrations/20261124T120000Z_issue-19_001_annotation-review.sql"),
    include_str!("../migrations/20261124T180000Z_issue-26_001_tokens-settings.sql"),
    include_str!("../migrations/20261130T090000Z_issue-91_001_search-normalization.sql"),
];

#[test]
fn applied_migrations_and_their_checksums_are_unchanged() {
    let manifest: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(include_str!("../migrations/manifest.json")).unwrap();
    for ((name, checksum), sql) in EARLIER.iter().zip(SOURCES) {
        assert_eq!(manifest[*name], *checksum, "{name}");
        assert_eq!(format!("{:x}", Sha256::digest(sql.as_bytes())), *checksum);
    }
    let new = "20261204T090000Z_issue-96_001_smart-collections.sql";
    assert_eq!(
        manifest[new],
        format!(
            "{:x}",
            Sha256::digest(
                include_str!("../migrations/20261204T090000Z_issue-96_001_smart-collections.sql")
                    .as_bytes()
            )
        )
    );
    assert_eq!(manifest.len(), EARLIER.len() + 1);
}

#[test]
fn migration_applies_to_an_existing_library_and_keeps_its_data() {
    let temp = tempfile::tempdir().unwrap();
    let directory =
        LibraryDirectory::prepare(temp.path().canonicalize().unwrap().join("old")).unwrap();
    {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(directory.database_path())
            .unwrap();
    }
    let raw = Connection::open(directory.database_path()).unwrap();
    cm_storage::fts::register_search_functions(&raw).unwrap();
    raw.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON")
        .unwrap();
    raw.execute_batch("CREATE TABLE schema_migrations(version TEXT PRIMARY KEY NOT NULL, checksum TEXT NOT NULL, applied_at TEXT NOT NULL)").unwrap();
    for ((name, checksum), sql) in EARLIER.iter().zip(SOURCES) {
        raw.execute_batch(sql).unwrap();
        raw.execute(
            "INSERT INTO schema_migrations VALUES (?1,?2,'2026-12-01T00:00:00Z')",
            params![name, checksum],
        )
        .unwrap();
    }
    let id = Uuid::now_v7();
    raw.execute(
        "INSERT INTO papers(id,title,created_at,updated_at) VALUES (?1,'Old electrolyte record','now','now')",
        [id.to_string()],
    )
    .unwrap();
    drop(raw);
    let refused = LibraryDb::open(&directory).err();
    assert!(
        matches!(refused, Some(cm_storage::StorageError::BackupRequired)),
        "{refused:?}"
    );
    let mut db = LibraryDb::open_with_safety_backups(&directory).unwrap();
    let smart = create(&mut db, "Old", query("electrolyte", SmartFilter::default()));
    assert_eq!(members(&db, smart).unwrap(), HashSet::from([PaperId(id)]));
    drop(db);
    let raw = Connection::open(directory.database_path()).unwrap();
    let versions: HashSet<String> = raw
        .prepare("SELECT version FROM schema_migrations")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(versions.contains("20261204T090000Z_issue-96_001_smart-collections.sql"));
    assert_eq!(versions.len(), EARLIER.len() + 1);
    // Earlier history rows are untouched.
    let applied: String = raw
        .query_row(
            "SELECT applied_at FROM schema_migrations WHERE version=?1",
            [EARLIER[0].0],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(applied, "2026-12-01T00:00:00Z");
}
