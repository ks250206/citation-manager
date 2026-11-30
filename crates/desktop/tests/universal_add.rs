//! #92 (M6-9) Universal Add: classification of pastes, routing of drops, the dialog's main
//! button and texts, DOI lookup failures, and when a preview is saved or reviewed.
use cm_desktop::universal_add::*;
use cm_protocol::{
    domain::{Bibliography, Paper, PaperId},
    exchange::{Format, MetadataResolution, Provider, ProviderOutcome, ProviderStatus},
    import::{
        DuplicateCandidate, ImportAction, ImportPreview, MatchKind, PaperDraft, PreviewCandidate,
        PreviewId, RowDiagnostic,
    },
    library::ServiceError,
};
use std::path::PathBuf;

fn dois(input: &str) -> Vec<String> {
    match classify(input) {
        Input::Dois(items) => items.into_iter().map(|i| i.doi).collect(),
        other => panic!("{input:?}: expected DOIs, got {other:?}"),
    }
}

fn one(input: &str) -> DoiItem {
    match classify(input) {
        Input::Dois(mut items) if items.len() == 1 => items.remove(0),
        other => panic!("{input:?}: expected one DOI, got {other:?}"),
    }
}

#[test]
fn doi_forms_are_recognised_and_normalised() {
    for input in [
        "10.1038/nphys1170",
        "  10.1038/NPHYS1170 \n",
        "doi:10.1038/nphys1170",
        "DOI: 10.1038/nphys1170",
        "https://doi.org/10.1038/nphys1170",
        "http://dx.doi.org/10.1038/nphys1170",
        "doi.org/10.1038/nphys1170",
        "https://www.doi.org/10.1038/nphys1170",
        "<https://doi.org/10.1038/nphys1170>.",
    ] {
        let item = one(input);
        assert_eq!(item.doi, "10.1038/nphys1170", "{input}");
        assert_eq!(item.origin, DoiOrigin::Doi, "{input}");
    }
    // Resolver links decode their suffix once (the core normalization).
    assert_eq!(
        one("https://doi.org/10.1002/%28SICI%291097-4636").doi,
        "10.1002/(sici)1097-4636"
    );
    // Not DOIs: wrong prefix, no suffix, a registrant with letters.
    for input in ["11.1038/x", "10.1038/", "10.abc/x", "doi:"] {
        assert!(!matches!(classify(input), Input::Dois(_)), "{input}");
    }
}

#[test]
fn links_with_a_doi_or_an_arxiv_id_are_looked_up_others_are_not_fetched() {
    let acm = one("https://dl.acm.org/doi/10.1145/3290605.3300233");
    assert_eq!(acm.doi, "10.1145/3290605.3300233");
    assert!(matches!(acm.origin, DoiOrigin::Link(_)));
    assert_eq!(
        one("https://onlinelibrary.wiley.com/doi/full/10.1002/anie.201915678?af=R").doi,
        "10.1002/anie.201915678"
    );
    assert_eq!(
        one("https://www.frontiersin.org/articles/10.3389/fpsyg.2020.01234/full").doi,
        "10.3389/fpsyg.2020.01234"
    );
    assert_eq!(
        one("https://dl.acm.org/doi/pdf/10.1145/3290605.3300233").doi,
        "10.1145/3290605.3300233"
    );
    assert_eq!(
        one("https://link.springer.com/content/pdf/10.1007/s00253-020-10557-3.pdf").doi,
        "10.1007/s00253-020-10557-3"
    );
    // arXiv: abs / pdf links, versions and the arXiv: prefix map to arXiv's DataCite DOI.
    for input in [
        "https://arxiv.org/abs/1706.03762",
        "https://arxiv.org/abs/1706.03762v7",
        "http://arxiv.org/pdf/1706.03762v5.pdf",
        "arXiv:1706.03762",
        "arxiv:1706.03762v2",
        "https://www.arxiv.org/abs/1706.03762#",
    ] {
        let item = one(input);
        assert_eq!(item.doi, "10.48550/arxiv.1706.03762", "{input}");
        assert_eq!(item.arxiv(), Some("1706.03762"), "{input}");
    }
    let old = one("https://arxiv.org/abs/math.GT/0309136");
    assert_eq!(old.doi, "10.48550/arxiv.math.gt/0309136");
    assert_eq!(old.arxiv(), Some("math.GT/0309136"));
    assert_eq!(
        one("arXiv:hep-th/9901001v1").arxiv(),
        Some("hep-th/9901001")
    );
    // A bare number is not taken for an arXiv id.
    assert!(matches!(classify("1706.03762"), Input::Unrecognized(_)));
    // A web page without a DOI: offered, never fetched.
    assert_eq!(
        classify("https://www.nature.com/articles/s41586-020-2649-2"),
        Input::Link("https://www.nature.com/articles/s41586-020-2649-2".into())
    );
    assert!(matches!(classify("www.example.org/paper"), Input::Link(_)));
    assert!(primary(&classify("https://example.org/paper")).is_none());
    // Other schemes are not links.
    for input in [
        "file:///home/a.pdf",
        "ftp://example.org/a",
        "javascript:alert(1)",
    ] {
        assert!(
            matches!(classify(input), Input::Unrecognized(_)),
            "{input}: {:?}",
            classify(input)
        );
    }
}

#[test]
fn several_dois_are_one_fetch_deduplicated_and_bounded() {
    assert_eq!(
        dois("10.1038/nphys1170\nhttps://doi.org/10.1145/3290605.3300233\n\n10.1038/NPHYS1170"),
        vec!["10.1038/nphys1170", "10.1145/3290605.3300233"]
    );
    assert_eq!(
        dois("10.1/a, 10.2/b; arXiv:2101.00001"),
        vec!["10.1/a", "10.2/b", "10.48550/arxiv.2101.00001"]
    );
    // Separators without spaces still split a list, although a DOI suffix may hold `,`/`;`.
    assert_eq!(
        dois("10.1038/nphys1170,10.1145/3290605.3300233"),
        vec!["10.1038/nphys1170", "10.1145/3290605.3300233"]
    );
    assert_eq!(dois("10.1/a;10.2/b"), vec!["10.1/a", "10.2/b"]);
    assert_eq!(dois("doi: 10.1038/nphys1170"), vec!["10.1038/nphys1170"]);
    // A single DOI whose suffix has a `;` followed by no DOI stays one DOI.
    assert_eq!(
        dois("10.1002/(SICI)1097-4636(199706)35:4<1::AID-JBM1>3.0.CO;2-X"),
        vec!["10.1002/(sici)1097-4636(199706)35:4<1::aid-jbm1>3.0.co;2-x"]
    );
    // Brackets that belong to a DOI stay; wrapping ones and prose punctuation go.
    assert_eq!(dois("10.12.34/A(B)"), vec!["10.12.34/a(b)"]);
    assert_eq!(dois("https://doi.org/10.12.34/A(B)"), vec!["10.12.34/a(b)"]);
    assert_eq!(dois("(10.12.34/A(B))."), vec!["10.12.34/a(b)"]);
    assert_eq!(dois("<10.1/x>"), vec!["10.1/x"]);
    assert_eq!(dois("10.1/x),"), vec!["10.1/x"]);
    assert_eq!(dois("[10.1/x]"), vec!["10.1/x"]);
    let (kind, label) = primary(&classify("10.1/a 10.2/b")).unwrap();
    assert_eq!((kind, label.as_str()), (Primary::Fetch, "Fetch 2 DOIs"));
    let (kind, label) = primary(&classify("10.1/a")).unwrap();
    assert_eq!((kind, label.as_str()), (Primary::Fetch, "Fetch metadata"));
    let many: String = (0..=MAX_DOIS).map(|n| format!("10.1/{n}\n")).collect();
    assert!(matches!(classify(&many), Input::Unrecognized(r) if r.contains("at most 20")));
    // A DOI among words is not a DOI list (it is a title-like line or more).
    assert!(matches!(
        classify("See 10.1038/nphys1170 for details"),
        Input::Title(_)
    ));
}

const BIBTEX: &str = r#"
@comment{exported}
@string{nat = "Nature"}
@article{a2020,
  title = {First paper},
  doi = {10.1/a},
}
  @InProceedings( b2021,
  title = {Second paper} )
@misc{c, title={Mentions an email@example.org address}}
"#;

const RIS: &str = "TY  - JOUR\nTI  - First\nER  - \n\nTY  - BOOK\nTI  - Second\nER  - \n";

#[test]
fn bibtex_and_ris_are_recognised_with_their_entry_counts() {
    assert_eq!(
        classify(BIBTEX),
        Input::Bibliography {
            format: Format::Bibtex,
            entries: 3
        }
    );
    assert_eq!(
        classify(RIS),
        Input::Bibliography {
            format: Format::Ris,
            entries: 2
        }
    );
    // A byte-order mark and Windows line ends do not hide a record.
    assert_eq!(
        classify("\u{feff}TY  - JOUR\r\nTI  - One\r\nER  - \r\n"),
        Input::Bibliography {
            format: Format::Ris,
            entries: 1
        }
    );
    assert_eq!(
        classify("@article{x, title={One}}"),
        Input::Bibliography {
            format: Format::Bibtex,
            entries: 1
        }
    );
    let (kind, label) = primary(&classify(BIBTEX)).unwrap();
    assert_eq!((kind, label.as_str()), (Primary::Add, "Add 3 papers"));
    let (_, label) = primary(&classify("@article{x, title={One}}")).unwrap();
    assert_eq!(label, "Add paper");
    assert!(describe(&classify(RIS)).starts_with("RIS · 2 entries"));
    // Only comments / strings: no entry, and not a title either (it has 3 lines).
    assert!(!matches!(
        classify("@comment{a}\n@string{b = \"c\"}\n@preamble{\"x\"}\n@comment{d}"),
        Input::Bibliography { .. }
    ));
    // An address in a title is not an entry.
    assert_eq!(
        classify("Mail me at someone@example.org please"),
        Input::Title("Mail me at someone@example.org please".into())
    );
}

#[test]
fn plain_text_is_a_title_and_garbage_is_refused_with_a_reason() {
    assert_eq!(
        classify("  Attention   Is All\tYou Need "),
        Input::Title("Attention Is All You Need".into())
    );
    // A title copied from a PDF over two lines; Japanese titles count as words.
    assert_eq!(
        classify("Deep Residual Learning\nfor Image Recognition"),
        Input::Title("Deep Residual Learning for Image Recognition".into())
    );
    assert_eq!(
        classify("リチウム電池の界面設計"),
        Input::Title("リチウム電池の界面設計".into())
    );
    let (kind, label) = primary(&classify("A title")).unwrap();
    assert_eq!((kind, label.as_str()), (Primary::Add, "Add paper"));
    assert_eq!(classify(""), Input::Empty);
    assert_eq!(classify(" \n\t \r\n"), Input::Empty);
    assert!(primary(&Input::Empty).is_none());
    for garbage in ["%%%%", "12345", "—", "!!", "a"] {
        assert!(
            matches!(classify(garbage), Input::Unrecognized(_)),
            "{garbage}: {:?}",
            classify(garbage)
        );
        assert!(primary(&classify(garbage)).is_none());
    }
    assert!(matches!(classify("bad\u{0}bytes"), Input::Unrecognized(r) if r.contains("control")));
    // Many lines of prose: not one title.
    assert!(matches!(
        classify("one line\ntwo line\nthree line\nfour line"),
        Input::Unrecognized(r) if r.contains("4 lines")
    ));
    let long = "word ".repeat(200);
    assert!(matches!(classify(&long), Input::Unrecognized(r) if r.contains("Too long")));
}

#[test]
fn very_large_pastes_are_refused_without_being_scanned() {
    let huge = format!("@article{{x, title={{{}}}}}", "a".repeat(MAX_PASTE_BYTES));
    assert!(huge.len() > MAX_PASTE_BYTES);
    let input = classify(&huge);
    assert_eq!(input, Input::TooLarge { bytes: huge.len() });
    assert!(describe(&input).contains("drop the file"));
    assert!(primary(&input).is_none());
    // Just under the bound is still classified (a large BibTeX paste).
    let entry = "@article{k, title={A reasonably long title for a paper}}\n";
    let big: String = entry.repeat(MAX_PASTE_BYTES / entry.len());
    assert!(big.len() <= MAX_PASTE_BYTES);
    assert!(matches!(
        classify(&big),
        Input::Bibliography { format: Format::Bibtex, entries } if entries == MAX_PASTE_BYTES / entry.len()
    ));
}

#[test]
fn pastes_with_lines_or_of_some_length_are_kept_as_blocks() {
    assert!(!is_block("10.1038/nphys1170"));
    assert!(!is_block("Attention Is All You Need\n"));
    assert!(is_block(RIS));
    assert!(is_block(&"x".repeat(BLOCK_BYTES + 1)));
    let (lines, more) = block_preview(RIS, 3);
    assert_eq!(lines, vec!["TY  - JOUR", "TI  - First", "ER  -"]);
    assert_eq!(more, 4);
    let (lines, more) = block_preview(&"y".repeat(400), 5);
    assert_eq!(lines[0].chars().count(), 120);
    assert!(lines[0].ends_with('…'));
    assert_eq!(more, 0);
}

fn dropped(path: &str, is_dir: bool) -> DroppedPath {
    DroppedPath {
        path: PathBuf::from(path),
        is_dir,
    }
}

#[test]
fn drops_route_pdfs_a_folder_or_one_bibliography_file() {
    assert_eq!(
        route_files(&[dropped("/d/a.pdf", false), dropped("/d/B.PDF", false)]),
        FileRoute::Pdfs(vec!["/d/a.pdf".into(), "/d/B.PDF".into()])
    );
    assert_eq!(
        route_files(&[dropped("/d/papers", true)]),
        FileRoute::Folder("/d/papers".into())
    );
    assert_eq!(
        route_files(&[dropped("/d/refs.bib", false)]),
        FileRoute::Bibliography {
            path: "/d/refs.bib".into(),
            format: Format::Bibtex
        }
    );
    assert_eq!(
        route_files(&[dropped("/d/refs.RIS", false)]),
        FileRoute::Bibliography {
            path: "/d/refs.RIS".into(),
            format: Format::Ris
        }
    );
    // Refusals say why, naming the files.
    let reason = |route| match route {
        FileRoute::Rejected(r) => r,
        other => panic!("expected a refusal, got {other:?}"),
    };
    assert!(reason(route_files(&[])).contains("Nothing"));
    let r = reason(route_files(&[
        dropped("/d/a.pdf", false),
        dropped("/d/notes.docx", false),
    ]));
    assert!(r.starts_with("notes.docx:"), "{r}");
    let r = reason(route_files(&[
        dropped("/d/a.pdf", false),
        dropped("/d/b.pdf", false),
        dropped("/d/refs.bib", false),
    ]));
    assert!(r.contains("2 PDFs and 1 bibliography file"), "{r}");
    assert!(
        reason(route_files(&[dropped("/a", true), dropped("/b", true)])).contains("one folder")
    );
    assert!(
        reason(route_files(&[
            dropped("/a.bib", false),
            dropped("/b.ris", false)
        ]))
        .contains("one .bib or .ris")
    );
    let many: Vec<_> = (0..5)
        .map(|n| dropped(&format!("/d/{n}.txt"), false))
        .collect();
    assert!(reason(route_files(&many)).contains("and 2 more"));
    // Labels of the main button.
    assert_eq!(
        file_primary(&route_files(&[dropped("/a.pdf", false)])).map(|p| p.1),
        Some("Add 1 PDF…".into())
    );
    assert_eq!(
        file_primary(&route_files(&[dropped("/d", true)])).map(|p| p.0),
        Some(Primary::Inspect)
    );
    assert_eq!(
        file_primary(&route_files(&[dropped("/a.bib", false)])).map(|p| p.0),
        Some(Primary::Add)
    );
    assert!(file_primary(&FileRoute::Rejected("x".into())).is_none());
}

fn outcome(provider: Provider, status: ProviderStatus) -> ProviderOutcome {
    ProviderOutcome {
        provider,
        status,
        attempts: 1,
        cached: false,
        retry_after_seconds: None,
    }
}

fn resolution(title: &str, outcomes: Vec<ProviderOutcome>) -> MetadataResolution {
    let mut draft = PaperDraft::titled(title);
    draft.bibliography.doi = Some("10.1/x".into());
    MetadataResolution {
        canonical_doi: "10.1/x".into(),
        draft,
        manual_add: title.is_empty(),
        outcomes,
        fields: vec![],
        pdf_candidates: vec![],
    }
}

#[test]
fn lookup_failures_say_why_offline_included() {
    use ProviderStatus::*;
    assert_eq!(
        fetch_problem(&resolution(
            "Found",
            vec![
                outcome(Provider::Crossref, Found),
                outcome(Provider::DataCite, NotNeeded)
            ]
        )),
        None
    );
    let offline = fetch_problem(&resolution(
        "",
        vec![
            outcome(Provider::Crossref, Network),
            outcome(Provider::DataCite, Timeout),
        ],
    ))
    .unwrap();
    assert!(offline.contains("You may be offline"), "{offline}");
    assert!(offline.contains("Crossref: network error, DataCite: timed out"));
    let missing = fetch_problem(&resolution(
        "",
        vec![
            outcome(Provider::Crossref, NotFound),
            outcome(Provider::DataCite, NotFound),
        ],
    ))
    .unwrap();
    assert!(missing.starts_with("No record for 10.1/x"), "{missing}");
    let mut limited = outcome(Provider::Crossref, RateLimited);
    limited.retry_after_seconds = Some(30);
    let wait = fetch_problem(&resolution(
        "",
        vec![limited, outcome(Provider::DataCite, NotFound)],
    ))
    .unwrap();
    assert!(wait.contains("wait 30 s"), "{wait}");
    let http = fetch_problem(&resolution(
        "",
        vec![
            outcome(Provider::Crossref, Http(503)),
            outcome(Provider::DataCite, NotFound),
        ],
    ))
    .unwrap();
    assert!(
        http.contains("Crossref: HTTP 503, DataCite: not found"),
        "{http}"
    );
    assert!(fetch_error("10.1/x", &ServiceError::Unavailable).contains("not running"));
    assert!(
        fetch_error("10.1/x", &ServiceError::InvalidInput("invalid DOI".into()))
            .contains("invalid DOI")
    );
}

#[test]
fn a_fetch_of_several_dois_collects_drafts_and_failures_in_order() {
    use ProviderStatus::*;
    let items = match classify("10.1/x arXiv:1706.03762 10.3/z") {
        Input::Dois(items) => items,
        other => panic!("{other:?}"),
    };
    let mut fetch = DoiFetch::new(items);
    assert_eq!((fetch.done(), fetch.total()), (0, 3));
    assert_eq!(fetch.current().unwrap().doi, "10.1/x");
    fetch.record(Ok(resolution(
        "Found one",
        vec![outcome(Provider::Crossref, Found)],
    )));
    assert_eq!(fetch.current().unwrap().doi, "10.48550/arxiv.1706.03762");
    let mut arxiv = resolution("Attention", vec![outcome(Provider::DataCite, Found)]);
    arxiv.canonical_doi = "10.48550/arxiv.1706.03762".into();
    fetch.record(Ok(arxiv));
    fetch.record(Err(ServiceError::Unavailable));
    assert!(fetch.finished());
    assert!(fetch.current().is_none());
    // Extra replies are ignored.
    fetch.record(Ok(resolution("Late", vec![])));
    assert_eq!(
        fetch
            .fetched()
            .iter()
            .map(|d| d.title.as_str())
            .collect::<Vec<_>>(),
        vec!["Found one", "Attention"]
    );
    // The arXiv id the person pasted is kept with the paper.
    assert!(
        fetch.fetched()[1]
            .external_ids
            .iter()
            .any(|e| e.namespace == "arxiv" && e.value == "1706.03762")
    );
    assert_eq!(fetch.failed().len(), 1);
    assert_eq!(fetch.failed()[0].0, "10.3/z");
    let problem = fetch.problem().unwrap();
    assert!(
        problem.starts_with("1 of 3 DOIs could not be fetched"),
        "{problem}"
    );
    // One DOI: its own reason, word for word.
    let mut single = DoiFetch::new(vec![one("10.1/x")]);
    single.record(Ok(resolution(
        "",
        vec![
            outcome(Provider::Crossref, Network),
            outcome(Provider::DataCite, Network),
        ],
    )));
    assert!(single.fetched().is_empty());
    assert!(single.problem().unwrap().contains("You may be offline"));
}

fn paper() -> Paper {
    Paper {
        id: PaperId(uuid::Uuid::from_u128(7)),
        title: "Existing".into(),
        external_ids: vec![],
        bibliography: Bibliography::default(),
        created_at: None,
        updated_at: None,
        deleted_at: None,
    }
}

fn candidate(title: &str) -> PreviewCandidate {
    PreviewCandidate {
        draft: PaperDraft::titled(title),
        existing_match: None,
        matches: vec![],
        batch_matches: vec![],
        diagnostics: vec![],
    }
}

fn preview(candidates: Vec<PreviewCandidate>) -> ImportPreview {
    ImportPreview {
        id: PreviewId("p1".into()),
        candidates,
        warnings: vec!["Commit requires one decision per row".into()],
    }
}

fn matched(kind: MatchKind) -> DuplicateCandidate {
    DuplicateCandidate {
        existing: paper(),
        kind,
        differences: vec![],
    }
}

#[test]
fn clean_previews_are_saved_and_duplicates_or_problems_open_the_review() {
    // Clean (warnings alone do not stop the save): Create every row.
    let mut warned = candidate("B");
    warned.diagnostics.push(RowDiagnostic {
        field: "year".into(),
        message: "kept as text".into(),
        error: false,
    });
    match settle(&preview(vec![candidate("A"), warned]), None) {
        Settle::Save(commit) => {
            assert_eq!(commit.preview_id, PreviewId("p1".into()));
            assert_eq!(commit.decisions.len(), 2);
            assert!(
                commit
                    .decisions
                    .iter()
                    .enumerate()
                    .all(|(i, d)| d.candidate_index == i && d.action == ImportAction::Create)
            );
        }
        other => panic!("{other:?}"),
    }
    let review = |p: ImportPreview, file: Option<FileFacts>| match settle(&p, file) {
        Settle::Review(reason) => reason,
        Settle::Save(_) => panic!("expected a review"),
    };
    let mut exact = candidate("A");
    exact.matches.push(matched(MatchKind::Doi));
    let mut fuzzy = candidate("B");
    fuzzy.matches.push(matched(MatchKind::SimilarTitle));
    let mut repeated = candidate("C");
    repeated.batch_matches.push(0);
    let mut broken = candidate("");
    broken.diagnostics.push(RowDiagnostic {
        field: "title".into(),
        message: "required".into(),
        error: true,
    });
    let reason = review(
        preview(vec![exact, fuzzy, repeated, broken, candidate("ok")]),
        None,
    );
    assert_eq!(
        reason,
        ReviewReason {
            duplicates: 1,
            possible: 1,
            repeated: 1,
            errors: 1,
            ..Default::default()
        }
    );
    let text = reason.text();
    assert!(
        text.starts_with("1 entry is already in the library"),
        "{text}"
    );
    assert!(text.ends_with("Choose Create, Merge or Skip for each row, then Commit."));
    // File facts: rejected records and further batches open the review too.
    assert_eq!(
        review(
            preview(vec![candidate("A")]),
            Some(FileFacts {
                errors: 2,
                total: 1
            })
        )
        .file_errors,
        2
    );
    assert!(
        review(
            preview(vec![candidate("A")]),
            Some(FileFacts {
                errors: 0,
                total: 150
            })
        )
        .more_batches
    );
    // A file whose single batch is all there is and clean is saved.
    assert!(matches!(
        settle(
            &preview(vec![candidate("A")]),
            Some(FileFacts {
                errors: 0,
                total: 1
            })
        ),
        Settle::Save(_)
    ));
    // Nothing to add is never "saved".
    assert!(matches!(settle(&preview(vec![]), None), Settle::Review(_)));
}

#[test]
fn texts_and_drafts_for_the_other_choices() {
    assert_eq!(title_draft("A title").title, "A title");
    assert_eq!(
        link_draft("https://example.org/p")
            .bibliography
            .url
            .as_deref(),
        Some("https://example.org/p")
    );
    assert_eq!(
        saved_text(1, Some("Attention Is All You Need"), Some("Reading list")),
        "Added “Attention Is All You Need” to Reading list"
    );
    assert_eq!(saved_text(3, None, None), "Added 3 papers");
    assert!(saved_text(1, Some(&"x".repeat(80)), None).ends_with("…”"));
    assert!(describe(&classify("10.1/x")).contains("Nothing is fetched until you press"));
    assert!(describe(&classify("https://arxiv.org/abs/1706.03762")).contains("arXiv 1706.03762"));
    assert!(describe(&classify("https://example.org/p")).contains("Web pages are not fetched"));
    assert!(describe(&classify("A title")).contains("nothing is fetched"));
    assert!(describe_files(&FileRoute::Pdfs(vec!["a.pdf".into()])).starts_with("1 PDF"));
}

#[test]
fn the_collection_list_puts_parents_before_children_with_their_paths() {
    use cm_protocol::domain::{Collection, CollectionId};
    let id = |n: u128| CollectionId(uuid::Uuid::from_u128(n));
    let c = |n: u128, parent: Option<u128>, name: &str, sort_order: i64| Collection {
        id: id(n),
        parent: parent.map(id),
        name: name.into(),
        sort_order,
    };
    let choices = collection_choices(&[
        c(3, Some(1), "Transformers", 0),
        c(2, None, "Thesis", 1),
        c(1, None, "Reading list", 0),
        // A cycle in stored data is not followed.
        c(8, Some(9), "Loop A", 0),
        c(9, Some(8), "Loop B", 0),
    ]);
    assert_eq!(
        choices,
        vec![
            (id(1), "Reading list".into(), 0),
            (id(3), "Reading list › Transformers".into(), 1),
            (id(2), "Thesis".into(), 0),
        ]
    );
}

#[test]
fn bibtex_detection_is_linear_in_the_paste() {
    // A 1 MiB line of `@` (and many lines of them) classifies at once, not after minutes.
    let started = std::time::Instant::now();
    let line = "@".repeat(1 << 20);
    assert!(!matches!(classify(&line), Input::Bibliography { .. }));
    let lines = "@\n".repeat(1 << 19);
    assert!(!matches!(classify(&lines), Input::Bibliography { .. }));
    // Long bracket runs and huge DOI lists are refused without quadratic work.
    let brackets = "(".repeat(64 << 10);
    assert!(!matches!(classify(&brackets), Input::Dois(_)));
    let many: String = (0..80_000).map(|n| format!("10.1/{n}\n")).collect();
    assert!(matches!(classify(&many), Input::Unrecognized(r) if r.contains("More than 20")));
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    // Entries still count only at line starts, without @comment / @string / @preamble.
    let bib = "@article{a, title={x}}\n  @book(b, title={y})\n@comment{z}\nsee @misc{c}\n";
    assert!(matches!(
        classify(bib),
        Input::Bibliography { entries: 2, .. }
    ));
}
