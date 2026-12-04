//! #97 (M6-14) `LibraryRequest::Cite` on the real worker and database: every format, the
//! requested order (never ID or creation order), stored values only, and its refusals.
use cm_daemon::desktop_worker::InProcessLibraryClient;
use cm_protocol::{
    citation::{CitationFormat, Citations, CiteRequest, MAX_CITE_PAPERS},
    domain::{Contributor, Paper, PaperId},
    library::{LibraryClient, LibraryReply, LibraryRequest, NewPaper, ServiceError},
};
use std::{sync::mpsc, time::Duration};

fn request(client: &dyn LibraryClient, r: LibraryRequest) -> Result<LibraryReply, ServiceError> {
    let (tx, rx) = mpsc::channel();
    client
        .submit(r, Box::new(move |reply| tx.send(reply).unwrap()))
        .unwrap();
    rx.recv_timeout(Duration::from_secs(30)).unwrap()
}

fn author(family: &str, given: &str) -> Contributor {
    Contributor {
        given_name: Some(given.into()),
        family_name: Some(family.into()),
        literal_name: None,
        orcid: None,
        role: "author".into(),
    }
}

fn create(client: &dyn LibraryClient, title: &str, family: &str, year: i32, key: &str) -> Paper {
    let mut input = NewPaper::titled(title);
    let b = &mut input.bibliography;
    b.year = Some(year);
    b.journal = Some("J. Test. Chem.".into());
    b.volume = Some("12".into());
    b.pages = Some("100-110".into());
    b.citation_key = Some(key.into());
    b.authors = vec![author(family, "Ada")];
    match request(client, LibraryRequest::Create(Box::new(input))).unwrap() {
        LibraryReply::Paper(p) => *p,
        other => panic!("{other:?}"),
    }
}

fn cite(
    client: &dyn LibraryClient,
    papers: Vec<PaperId>,
    format: CitationFormat,
) -> Result<Citations, ServiceError> {
    match request(client, LibraryRequest::Cite(CiteRequest { papers, format }))? {
        LibraryReply::Citations(c) => Ok(c),
        other => panic!("{other:?}"),
    }
}

fn library() -> (tempfile::TempDir, InProcessLibraryClient) {
    let temp = tempfile::tempdir().unwrap();
    let client =
        InProcessLibraryClient::start(temp.path().canonicalize().unwrap().join("library")).unwrap();
    (temp, client)
}

#[test]
fn every_format_follows_the_requested_order() {
    let (_temp, client) = library();
    let a = create(&client, "Alpha", "Ames", 2001, "ames2001");
    let b = create(&client, "Beta", "Brown", 2002, "brown2002");
    let c = create(&client, "Gamma", "Clark", 2003, "clark2003");
    // Neither creation nor ID order: the order the list shows (here: c, a, b).
    let order = vec![c.id, a.id, b.id];
    let ieee = cite(&client, order.clone(), CitationFormat::Ieee).unwrap();
    assert_eq!(ieee.count, 3);
    assert_eq!(ieee.format, CitationFormat::Ieee);
    assert_eq!(
        ieee.text,
        "[1] A. Clark, “Gamma,” J. Test. Chem., vol. 12, pp. 100–110, 2003.\n\
         [2] A. Ames, “Alpha,” J. Test. Chem., vol. 12, pp. 100–110, 2001.\n\
         [3] A. Brown, “Beta,” J. Test. Chem., vol. 12, pp. 100–110, 2002."
    );
    let acs = cite(&client, order.clone(), CitationFormat::Acs)
        .unwrap()
        .text;
    assert_eq!(
        acs.lines().collect::<Vec<_>>(),
        [
            "(1) Clark, A. Gamma. J. Test. Chem. 2003, 12, 100–110.",
            "(2) Ames, A. Alpha. J. Test. Chem. 2001, 12, 100–110.",
            "(3) Brown, A. Beta. J. Test. Chem. 2002, 12, 100–110.",
        ]
    );
    for format in [
        CitationFormat::Rsc,
        CitationFormat::Nature,
        CitationFormat::Apa,
    ] {
        let text = cite(&client, order.clone(), format).unwrap().text;
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{format:?}");
        assert!(lines[0].contains("Clark"), "{format:?}: {text}");
        assert!(lines[1].contains("Ames"), "{format:?}: {text}");
        assert!(lines[2].contains("Brown"), "{format:?}: {text}");
    }
    let bibtex = cite(&client, order.clone(), CitationFormat::Bibtex)
        .unwrap()
        .text;
    let keys: Vec<&str> = bibtex.lines().filter(|l| l.starts_with('@')).collect();
    assert_eq!(
        keys,
        [
            "@article{clark2003,",
            "@article{ames2001,",
            "@article{brown2002,"
        ]
    );
    assert!(!bibtex.contains("cm_data"));
    assert!(bibtex.ends_with('}'));
    // The copied BibTeX imports again as three records.
    assert_eq!(
        cm_metadata::bibtex::parse(bibtex.as_bytes())
            .unwrap()
            .candidates
            .len(),
        3
    );
    let ris = cite(&client, order, CitationFormat::Ris).unwrap().text;
    assert_eq!(ris.matches("TY  - JOUR").count(), 3);
    assert!(ris.find("Clark").unwrap() < ris.find("Ames").unwrap());
    assert!(!ris.contains("cm-v1"));
    assert!(ris.ends_with("ER  - "));
    assert_eq!(
        cm_metadata::ris::parse(ris.as_bytes())
            .unwrap()
            .candidates
            .len(),
        3
    );
}

#[test]
fn stored_values_are_cited_and_one_paper_has_no_marker() {
    let (_temp, client) = library();
    let mut p = create(&client, "Old title", "Ames", 2001, "ames2001");
    p.title = "New title".into();
    let LibraryReply::Paper(saved) = request(&client, LibraryRequest::Update(Box::new(p))).unwrap()
    else {
        panic!()
    };
    let one = cite(&client, vec![saved.id], CitationFormat::Nature).unwrap();
    assert_eq!(one.count, 1);
    assert_eq!(
        one.text,
        "Ames, A. New title. J. Test. Chem. 12, 100–110 (2001)."
    );
}

#[test]
fn trashed_papers_are_not_cited() {
    // Citing reads active papers, like `Get`; the desktop disables the commands in the Trash.
    let (_temp, client) = library();
    let p = create(&client, "Binned", "Ames", 2001, "ames2001");
    let kept = create(&client, "Kept", "Brown", 2002, "brown2002");
    let (tx, rx) = mpsc::channel();
    client
        .lifecycle(p.id, true, Box::new(move |r| tx.send(r).unwrap()))
        .unwrap();
    rx.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    assert_eq!(
        cite(&client, vec![kept.id, p.id], CitationFormat::Apa),
        Err(ServiceError::NotFound)
    );
}

#[test]
fn missing_duplicate_empty_and_oversized_requests_are_refused() {
    let (_temp, client) = library();
    let p = create(&client, "Alpha", "Ames", 2001, "ames2001");
    let gone = PaperId(uuid::Uuid::from_u128(0xdead));
    assert_eq!(
        cite(&client, vec![p.id, gone], CitationFormat::Acs),
        Err(ServiceError::NotFound)
    );
    for papers in [
        vec![],
        vec![p.id, p.id],
        (1..=(MAX_CITE_PAPERS as u128 + 1))
            .map(|n| PaperId(uuid::Uuid::from_u128(n)))
            .collect(),
    ] {
        assert!(matches!(
            cite(&client, papers, CitationFormat::Bibtex),
            Err(ServiceError::InvalidInput(_))
        ));
    }
}

#[test]
fn a_paper_bibtex_cannot_represent_is_named_in_the_error() {
    let (_temp, client) = library();
    let p = create(&client, "Spaced key", "Ames", 2001, "bad key");
    let err = cite(&client, vec![p.id], CitationFormat::Bibtex).unwrap_err();
    let ServiceError::InvalidInput(message) = err else {
        panic!("{err:?}")
    };
    assert!(
        message.contains("“Spaced key” cannot be written as BibTeX"),
        "{message}"
    );
    // The same paper is still citable in a style.
    assert!(cite(&client, vec![p.id], CitationFormat::Acs).is_ok());
}

#[test]
fn thousands_of_papers_are_cited_within_the_bounds() {
    let (_temp, client) = library();
    let ids: Vec<PaperId> = (0..1_000)
        .map(|i| {
            create(
                &client,
                &format!("Paper {i}"),
                "Ames",
                2000,
                &format!("k{i}"),
            )
            .id
        })
        .collect();
    let started = std::time::Instant::now();
    let c = cite(&client, ids.clone(), CitationFormat::Ieee).unwrap();
    assert_eq!(c.count, 1_000);
    assert!(
        c.text
            .lines()
            .nth(999)
            .unwrap()
            .starts_with("[1000] A. Ames, “Paper 999,”")
    );
    let bib = cite(&client, ids, CitationFormat::Bibtex).unwrap();
    assert_eq!(bib.text.matches("@article{").count(), 1_000);
    eprintln!("1000 papers cited twice in {:?}", started.elapsed());
}

/// Import BibTeX `text` through the real parse / preview / commit path and return the one
/// paper it created, as stored (raw TeX kept in `extra_json` for the fields the domain has
/// no column for).
fn import_bibtex(client: &InProcessLibraryClient, text: &str) -> Paper {
    use cm_protocol::{
        exchange::{Format, ImportReply, ImportRequestUi},
        import::{ImportAction, ImportCommit, ImportDecision},
    };
    let import = |r: ImportRequestUi| {
        let (tx, rx) = mpsc::channel();
        client
            .import(r, Box::new(move |reply| tx.send(reply).unwrap()))
            .unwrap();
        rx.recv_timeout(Duration::from_secs(30)).unwrap().unwrap()
    };
    let ImportReply::Parsed(parsed) = import(ImportRequestUi::ParseText {
        text: text.into(),
        format: Format::Bibtex,
    }) else {
        panic!("parsed expected")
    };
    assert_eq!(parsed.records, 1);
    let ImportReply::Preview(preview) = import(ImportRequestUi::PreviewFile {
        start: 0,
        count: 1,
        destination: Default::default(),
    }) else {
        panic!("preview expected")
    };
    let ImportReply::Committed(outcome) = import(ImportRequestUi::Commit(ImportCommit {
        preview_id: preview.id,
        decisions: vec![ImportDecision {
            candidate_index: 0,
            action: ImportAction::Create,
        }],
    })) else {
        panic!("commit expected")
    };
    assert_eq!(outcome.created.len(), 1);
    match request(client, LibraryRequest::Get(outcome.created[0])).unwrap() {
        LibraryReply::Paper(p) => *p,
        other => panic!("{other:?}"),
    }
}

/// Review of #125: the book title, publisher, edition and university a BibTeX import
/// keeps are raw TeX; a style prints them decoded, while the public BibTeX re-emits them
/// escaped exactly once.
#[test]
fn bibtex_imported_values_are_cited_as_plain_text() {
    let (_temp, client) = library();
    let chapter = import_bibtex(
        &client,
        r#"@incollection{muller2020,
  author = {M{\"u}ller, Hans},
  title = {Polymer Synthesis},
  booktitle = {{Protected} Handbook of {\"O}kologie},
  publisher = {Wiley \& Sons},
  pages = {45--67},
  year = {2020},
}
"#,
    );
    // What is stored stays raw (the fix is on read).
    let stored = serde_json::to_string(&chapter.bibliography.extra_json).unwrap();
    assert!(stored.contains(r#"Wiley \\& Sons"#), "{stored}");
    assert!(stored.contains(r#"{Protected}"#), "{stored}");
    for format in CitationFormat::ALL {
        let Some(_) = format.style() else { continue };
        let text = cite(&client, vec![chapter.id], format).unwrap().text;
        assert!(
            text.contains("Protected Handbook of Ökologie"),
            "{format:?}: {text}"
        );
        assert!(text.contains("Wiley & Sons"), "{format:?}: {text}");
        assert!(text.contains("Müller"), "{format:?}: {text}");
        assert!(!text.contains(['\\', '{', '}']), "{format:?}: {text}");
    }
    assert_eq!(
        cite(&client, vec![chapter.id], CitationFormat::Apa)
            .unwrap()
            .text,
        "Müller, H. (2020). Polymer Synthesis. In Protected Handbook of Ökologie (pp. 45–67). Wiley & Sons."
    );
    // BibTeX re-emits the publisher escaped once, never `\\&`.
    let bibtex = cite(&client, vec![chapter.id], CitationFormat::Bibtex)
        .unwrap()
        .text;
    assert!(bibtex.contains(r"publisher = {Wiley \& Sons}"), "{bibtex}");
    assert!(!bibtex.contains(r"\\&"), "{bibtex}");
    // RIS carries only plain text.
    let ris = cite(&client, vec![chapter.id], CitationFormat::Ris)
        .unwrap()
        .text;
    assert!(!ris.contains(['\\', '{', '}']), "{ris}");
}
