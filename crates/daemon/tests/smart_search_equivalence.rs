//! #96 (M6-13) a smart collection lists what the Search tab found for the same query: the
//! desktop's own Search tab plan (`unified::plan`, its chip prefilter and `narrow`) run against
//! the real search service, compared with the definition "Save as Smart Collection" saves
//! (`smart::definition`) listed through the library query. Covers chips the DSL cannot say
//! (Type, Author, no PDF) with short terms that only occur inside PDF page text.
#![cfg(all(
    any(target_os = "macos", target_os = "linux"),
    feature = "desktop-bootstrap"
))]
use cm_core::{
    library_query::{LibraryFilter, LibraryQuery, LibraryQueryService, LibrarySort},
    papers::{NewPaper, PaperService},
    search::{
        search,
        types::{SearchReply, SearchRequest},
    },
    smart_collections::{SmartCollectionInput, SmartCollectionService},
};
use cm_desktop::{
    search::unified::{self, Chip, Narrowed, Plan, SearchSpec, Target},
    shell::Scope,
    smart,
};
use cm_protocol::domain::{Contributor, PaperId};
use cm_storage::{LibraryDb, LibraryDirectory};
use std::collections::HashSet;

fn paper(db: &mut LibraryDb, title: &str, kind: &str, author: &str) -> PaperId {
    let mut input = NewPaper::titled(title);
    input.bibliography.paper_type = Some(kind.into());
    input.bibliography.year = Some(2024);
    input.bibliography.authors = vec![Contributor {
        given_name: None,
        family_name: None,
        literal_name: Some(author.into()),
        orcid: None,
        role: "author".into(),
    }];
    PaperService::new(db.papers()).create(input).unwrap().id
}

/// What the Search tab shows for `spec` (↩ pressed), every page and continuation window.
fn search_tab(db: &LibraryDb, spec: &SearchSpec) -> HashSet<PaperId> {
    let Plan::Search(prepared) = unified::plan(spec, Scope::Library, true) else {
        panic!("a full-text search: {spec:?}");
    };
    let unified::Prepared {
        mut request,
        prefilter,
    } = *prepared;
    if let Some(filter) = prefilter {
        let page = LibraryQueryService::new(db.library_query())
            .query(&LibraryQuery {
                filter,
                sort: LibrarySort::default(),
                after: None,
                limit: unified::MAX_PREFILTER,
            })
            .unwrap();
        match unified::narrow(
            page.papers.iter().map(|p| p.id).collect(),
            page.next.is_some(),
        ) {
            Narrowed::Nothing => return HashSet::new(),
            Narrowed::Papers { papers, truncated } => {
                assert!(!truncated);
                request.papers = papers;
            }
        }
    }
    walk(db, request)
}
fn walk(db: &LibraryDb, mut request: SearchRequest) -> HashSet<PaperId> {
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
/// What the smart collection saved from `spec` lists.
fn saved(db: &mut LibraryDb, name: &str, spec: &SearchSpec) -> HashSet<PaperId> {
    let definition = smart::definition(spec, Scope::Library).unwrap();
    let id = SmartCollectionService::new(db.smart_collections())
        .create(SmartCollectionInput::new(name, definition))
        .unwrap()
        .id;
    let page = LibraryQueryService::new(db.library_query())
        .query(&LibraryQuery {
            filter: LibraryFilter {
                smart_collection: Some(id),
                ..Default::default()
            },
            limit: 500,
            ..Default::default()
        })
        .unwrap();
    assert!(page.next.is_none());
    page.papers.into_iter().map(|p| p.id).collect()
}

#[test]
fn a_saved_search_lists_what_the_search_tab_found_with_chips_and_short_pdf_terms() {
    let temp = tempfile::tempdir().unwrap();
    let directory =
        LibraryDirectory::prepare(temp.path().canonicalize().unwrap().join("library")).unwrap();
    let mut db = LibraryDb::open(&directory).unwrap();
    // "zq" occurs only inside longer tokens of PDF page text (never in bibliographic fields).
    let article = paper(&mut db, "Cathode coatings", "article", "Aiko Tanaka");
    db.insert_extracted_pdf(article, &["intro", "the abczqdef phase"])
        .unwrap();
    let book = paper(&mut db, "Battery handbook", "book", "Aiko Tanaka");
    db.insert_extracted_pdf(book, &["xxzqyy appendix"]).unwrap();
    let other = paper(&mut db, "Anode binders", "article", "Ben Ito");
    db.insert_extracted_pdf(other, &["nothing relevant"])
        .unwrap();
    let bare = paper(&mut db, "Electrolyte zq notes", "article", "Ben Ito");

    let spec = |text: &str, target: Target, chips: Vec<Chip>| SearchSpec {
        text: text.into(),
        target,
        chips,
    };
    let cases = [
        // The reported case: a Type chip and a 2-character term inside a PDF token.
        (
            spec("zq", Target::All, vec![Chip::Type("article".into())]),
            HashSet::from([article, bare]),
        ),
        (
            spec("zq", Target::PdfText, vec![Chip::Type("article".into())]),
            HashSet::from([article]),
        ),
        (
            spec("zq", Target::All, vec![Chip::Author("Tanaka".into())]),
            HashSet::from([article, book]),
        ),
        (
            spec(
                "zq",
                Target::PdfText,
                vec![
                    Chip::Author("Tanaka".into()),
                    Chip::Year {
                        from: Some(2020),
                        to: None,
                    },
                ],
            ),
            HashSet::from([article, book]),
        ),
        (
            spec("zq", Target::All, vec![Chip::HasPdf(false)]),
            HashSet::from([bare]),
        ),
        // Longer terms with a chip (FTS within the chip scope).
        (
            spec("phase", Target::All, vec![Chip::Type("article".into())]),
            HashSet::from([article]),
        ),
        // No chip that narrows: short terms do not scan PDF pages, in both.
        (spec("zq", Target::All, vec![]), HashSet::from([bare])),
        // A chip nothing matches: nothing, never everything.
        (
            spec("zq", Target::All, vec![Chip::Type("thesis".into())]),
            HashSet::new(),
        ),
    ];
    for (n, (spec, expected)) in cases.into_iter().enumerate() {
        let tab = search_tab(&db, &spec);
        assert_eq!(tab, expected, "Search tab: {spec:?}");
        let listed = saved(&mut db, &format!("Case {n}"), &spec);
        assert_eq!(listed, tab, "smart collection: {spec:?}");
    }
}
