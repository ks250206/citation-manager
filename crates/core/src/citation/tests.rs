//! Hand-checked expected strings for every style (rules: the `citation-copy` ADR).
use super::*;
use cm_domain::{Bibliography, Contributor, Paper, PaperId};
use uuid::Uuid;

fn person(family: &str, given: &str) -> Contributor {
    Contributor {
        given_name: (!given.is_empty()).then(|| given.into()),
        family_name: Some(family.into()),
        literal_name: None,
        orcid: None,
        role: "author".into(),
    }
}

fn editor(family: &str, given: &str) -> Contributor {
    Contributor {
        role: "editor".into(),
        ..person(family, given)
    }
}

fn literal(name: &str) -> Contributor {
    Contributor {
        given_name: None,
        family_name: None,
        literal_name: Some(name.into()),
        orcid: None,
        role: "author".into(),
    }
}

fn paper(title: &str, b: Bibliography) -> Paper {
    Paper {
        id: PaperId(Uuid::from_u128(1)),
        title: title.into(),
        external_ids: vec![],
        bibliography: b,
        created_at: None,
        updated_at: None,
        deleted_at: None,
    }
}

/// J. Am. Chem. Soc. 2019, 141, 2742 (five authors, issue, page range, DOI).
fn article() -> Paper {
    paper(
        "Getting into Shape: Reflections on a New Generation of Cylindrical Nanostructures' Self-Assembly Using Polymer Building Blocks",
        Bibliography {
            paper_type: Some("journal-article".into()),
            year: Some(2019),
            journal: Some("J. Am. Chem. Soc.".into()),
            volume: Some("141".into()),
            issue: Some("7".into()),
            pages: Some("2742-2753".into()),
            doi: Some("10.1021/jacs.8b08648".into()),
            authors: vec![
                person("Foster", "Jeffrey C."),
                person("Varlas", "Spyridon"),
                person("Couturaud", "Benoît"),
                person("Coe", "Zachary"),
                person("O'Reilly", "Rachel K."),
            ],
            ..Default::default()
        },
    )
}

fn book() -> Paper {
    paper(
        "Advanced Organic Chemistry",
        Bibliography {
            paper_type: Some("book".into()),
            year: Some(2007),
            authors: vec![
                person("Carey", "Francis A."),
                person("Sundberg", "Richard J."),
            ],
            ..Default::default()
        },
    )
}

fn chapter() -> Paper {
    paper(
        "Polymer Synthesis",
        Bibliography {
            paper_type: Some("incollection".into()),
            year: Some(2010),
            pages: Some("45--67".into()),
            authors: vec![person("Smith", "John"), editor("Doe", "Jane")],
            ..Default::default()
        },
    )
}

fn proceedings() -> Paper {
    paper(
        "Fast Sparse Solvers",
        Bibliography {
            paper_type: Some("proceedings-article".into()),
            year: Some(2021),
            journal: Some("Proceedings of the International Conference on Solvers".into()),
            pages: Some("101-110".into()),
            doi: Some("10.1000/icos.2021.12".into()),
            authors: vec![person("Lee", "Min-Jun"), person("Kim", "Ji Woo")],
            ..Default::default()
        },
    )
}

fn thesis() -> Paper {
    paper(
        "Catalysis in Confined Spaces",
        Bibliography {
            paper_type: Some("phdthesis".into()),
            year: Some(2015),
            authors: vec![person("García", "José")],
            ..Default::default()
        },
    )
}

fn text(value: &str) -> Option<String> {
    Some(value.into())
}

fn book_extras() -> CitationExtras {
    CitationExtras {
        publisher: text("Springer"),
        ..Default::default()
    }
}

fn chapter_extras() -> CitationExtras {
    CitationExtras {
        book_title: text("Handbook of Polymers"),
        publisher: text("Wiley"),
        ..Default::default()
    }
}

fn thesis_extras() -> CitationExtras {
    CitationExtras {
        school: text("Universidad de Sevilla"),
        ..Default::default()
    }
}

fn cite(style: CitationStyle, p: &Paper) -> String {
    reference(style, p, &CitationExtras::default())
}

fn cite_with(style: CitationStyle, p: &Paper, x: &CitationExtras) -> String {
    reference(style, p, x)
}

#[test]
fn journal_article_in_every_style() {
    let p = article();
    assert_eq!(
        cite(CitationStyle::Acs, &p),
        "Foster, J. C.; Varlas, S.; Couturaud, B.; Coe, Z.; O'Reilly, R. K. Getting into Shape: Reflections on a New Generation of Cylindrical Nanostructures' Self-Assembly Using Polymer Building Blocks. J. Am. Chem. Soc. 2019, 141 (7), 2742–2753. DOI: 10.1021/jacs.8b08648."
    );
    assert_eq!(
        cite(CitationStyle::Rsc, &p),
        "J. C. Foster, S. Varlas, B. Couturaud, Z. Coe and R. K. O'Reilly, J. Am. Chem. Soc., 2019, 141, 2742–2753."
    );
    assert_eq!(
        cite(CitationStyle::Nature, &p),
        "Foster, J. C., Varlas, S., Couturaud, B., Coe, Z. & O'Reilly, R. K. Getting into Shape: Reflections on a New Generation of Cylindrical Nanostructures' Self-Assembly Using Polymer Building Blocks. J. Am. Chem. Soc. 141, 2742–2753 (2019)."
    );
    assert_eq!(
        cite(CitationStyle::Ieee, &p),
        "J. C. Foster, S. Varlas, B. Couturaud, Z. Coe, and R. K. O'Reilly, “Getting into Shape: Reflections on a New Generation of Cylindrical Nanostructures' Self-Assembly Using Polymer Building Blocks,” J. Am. Chem. Soc., vol. 141, no. 7, pp. 2742–2753, 2019, doi: 10.1021/jacs.8b08648."
    );
    assert_eq!(
        cite(CitationStyle::Apa, &p),
        "Foster, J. C., Varlas, S., Couturaud, B., Coe, Z., & O'Reilly, R. K. (2019). Getting into Shape: Reflections on a New Generation of Cylindrical Nanostructures' Self-Assembly Using Polymer Building Blocks. J. Am. Chem. Soc., 141(7), 2742–2753. https://doi.org/10.1021/jacs.8b08648"
    );
}

#[test]
fn book_in_every_style() {
    let (p, x) = (book(), book_extras());
    assert_eq!(
        cite_with(CitationStyle::Acs, &p, &x),
        "Carey, F. A.; Sundberg, R. J. Advanced Organic Chemistry; Springer, 2007."
    );
    assert_eq!(
        cite_with(CitationStyle::Rsc, &p, &x),
        "F. A. Carey and R. J. Sundberg, Advanced Organic Chemistry, Springer, 2007."
    );
    assert_eq!(
        cite_with(CitationStyle::Nature, &p, &x),
        "Carey, F. A. & Sundberg, R. J. Advanced Organic Chemistry (Springer, 2007)."
    );
    assert_eq!(
        cite_with(CitationStyle::Ieee, &p, &x),
        "F. A. Carey and R. J. Sundberg, Advanced Organic Chemistry. Springer, 2007."
    );
    assert_eq!(
        cite_with(CitationStyle::Apa, &p, &x),
        "Carey, F. A., & Sundberg, R. J. (2007). Advanced Organic Chemistry. Springer."
    );
}

#[test]
fn a_book_edition_is_cited_in_each_styles_words() {
    let p = book();
    let x = CitationExtras {
        edition: text("5"),
        ..book_extras()
    };
    assert_eq!(
        cite_with(CitationStyle::Acs, &p, &x),
        "Carey, F. A.; Sundberg, R. J. Advanced Organic Chemistry, 5th ed.; Springer, 2007."
    );
    assert_eq!(
        cite_with(CitationStyle::Rsc, &p, &x),
        "F. A. Carey and R. J. Sundberg, Advanced Organic Chemistry, Springer, 5th edn, 2007."
    );
    assert_eq!(
        cite_with(CitationStyle::Nature, &p, &x),
        "Carey, F. A. & Sundberg, R. J. Advanced Organic Chemistry 5th edn (Springer, 2007)."
    );
    assert_eq!(
        cite_with(CitationStyle::Ieee, &p, &x),
        "F. A. Carey and R. J. Sundberg, Advanced Organic Chemistry, 5th ed. Springer, 2007."
    );
    assert_eq!(
        cite_with(CitationStyle::Apa, &p, &x),
        "Carey, F. A., & Sundberg, R. J. (2007). Advanced Organic Chemistry (5th ed.). Springer."
    );
    // Ordinals, a stored ordinal, free text, and a first edition (not cited).
    let with = |e: &str| {
        let x = CitationExtras {
            edition: text(e),
            ..Default::default()
        };
        cite_with(CitationStyle::Acs, &p, &x)
    };
    assert!(with("11").contains("Chemistry, 11th ed."), "{}", with("11"));
    assert!(with("12").contains("Chemistry, 12th ed."));
    assert!(with("22").contains("Chemistry, 22nd ed."));
    assert!(with("3rd").contains("Chemistry, 3rd ed."));
    assert!(with("Revised edition").contains("Chemistry, Revised edition, 2007."));
    for first in ["1", "1st", "First"] {
        assert_eq!(with(first), cite(CitationStyle::Acs, &p));
    }
    // Plain text is printed as given: decoding TeX is the caller's job.
    let x = CitationExtras {
        publisher: text("  Wiley   & Sons "),
        ..Default::default()
    };
    assert!(cite_with(CitationStyle::Apa, &p, &x).ends_with("Chemistry. Wiley & Sons."));
}

#[test]
fn chapter_with_editor_in_every_style() {
    let (p, x) = (chapter(), chapter_extras());
    assert_eq!(
        cite_with(CitationStyle::Acs, &p, &x),
        "Smith, J. Polymer Synthesis. In Handbook of Polymers; Doe, J., Ed.; Wiley, 2010; pp 45–67."
    );
    assert_eq!(
        cite_with(CitationStyle::Rsc, &p, &x),
        "J. Smith, in Handbook of Polymers, ed. J. Doe, Wiley, 2010, pp. 45–67."
    );
    assert_eq!(
        cite_with(CitationStyle::Nature, &p, &x),
        "Smith, J. in Handbook of Polymers (ed. Doe, J.) 45–67 (Wiley, 2010)."
    );
    assert_eq!(
        cite_with(CitationStyle::Ieee, &p, &x),
        "J. Smith, “Polymer Synthesis,” in Handbook of Polymers, J. Doe, Ed. Wiley, 2010, pp. 45–67."
    );
    assert_eq!(
        cite_with(CitationStyle::Apa, &p, &x),
        "Smith, J. (2010). Polymer Synthesis. In J. Doe (Ed.), Handbook of Polymers (pp. 45–67). Wiley."
    );
}

#[test]
fn several_editors_are_listed_per_style() {
    let (mut p, x) = (chapter(), chapter_extras());
    p.bibliography.authors.push(editor("Roe", "Richard"));
    assert_eq!(
        cite_with(CitationStyle::Acs, &p, &x),
        "Smith, J. Polymer Synthesis. In Handbook of Polymers; Doe, J.; Roe, R., Eds.; Wiley, 2010; pp 45–67."
    );
    assert_eq!(
        cite_with(CitationStyle::Rsc, &p, &x),
        "J. Smith, in Handbook of Polymers, eds. J. Doe and R. Roe, Wiley, 2010, pp. 45–67."
    );
    assert_eq!(
        cite_with(CitationStyle::Nature, &p, &x),
        "Smith, J. in Handbook of Polymers (eds Doe, J. & Roe, R.) 45–67 (Wiley, 2010)."
    );
    assert_eq!(
        cite_with(CitationStyle::Ieee, &p, &x),
        "J. Smith, “Polymer Synthesis,” in Handbook of Polymers, J. Doe and R. Roe, Eds. Wiley, 2010, pp. 45–67."
    );
    assert_eq!(
        cite_with(CitationStyle::Apa, &p, &x),
        "Smith, J. (2010). Polymer Synthesis. In J. Doe & R. Roe (Eds.), Handbook of Polymers (pp. 45–67). Wiley."
    );
}

#[test]
fn proceedings_paper_in_every_style() {
    let p = proceedings();
    assert_eq!(
        cite(CitationStyle::Acs, &p),
        "Lee, M.-J.; Kim, J. W. Fast Sparse Solvers. In Proceedings of the International Conference on Solvers; 2021; pp 101–110. DOI: 10.1000/icos.2021.12."
    );
    assert_eq!(
        cite(CitationStyle::Rsc, &p),
        "M.-J. Lee and J. W. Kim, in Proceedings of the International Conference on Solvers, 2021, pp. 101–110."
    );
    assert_eq!(
        cite(CitationStyle::Nature, &p),
        // A conference paper keeps its title; a book chapter is named by its book only.
        "Lee, M.-J. & Kim, J. W. Fast Sparse Solvers. In Proceedings of the International Conference on Solvers 101–110 (2021)."
    );
    assert_eq!(
        cite(CitationStyle::Ieee, &p),
        "M.-J. Lee and J. W. Kim, “Fast Sparse Solvers,” in Proceedings of the International Conference on Solvers, 2021, pp. 101–110, doi: 10.1000/icos.2021.12."
    );
    assert_eq!(
        cite(CitationStyle::Apa, &p),
        "Lee, M.-J., & Kim, J. W. (2021). Fast Sparse Solvers. In Proceedings of the International Conference on Solvers (pp. 101–110). https://doi.org/10.1000/icos.2021.12"
    );
}

#[test]
fn thesis_in_every_style() {
    let (p, x) = (thesis(), thesis_extras());
    assert_eq!(
        cite_with(CitationStyle::Acs, &p, &x),
        "García, J. Catalysis in Confined Spaces. Ph.D. Dissertation, Universidad de Sevilla, 2015."
    );
    assert_eq!(
        cite_with(CitationStyle::Rsc, &p, &x),
        "J. García, PhD thesis, Universidad de Sevilla, 2015."
    );
    assert_eq!(
        cite_with(CitationStyle::Nature, &p, &x),
        "García, J. Catalysis in Confined Spaces. PhD thesis, Universidad de Sevilla (2015)."
    );
    assert_eq!(
        cite_with(CitationStyle::Ieee, &p, &x),
        "J. García, “Catalysis in Confined Spaces,” Ph.D. dissertation, Universidad de Sevilla, 2015."
    );
    assert_eq!(
        cite_with(CitationStyle::Apa, &p, &x),
        "García, J. (2015). Catalysis in Confined Spaces [Doctoral dissertation, Universidad de Sevilla]."
    );
}

fn many_authors(n: usize) -> Paper {
    let mut p = article();
    p.bibliography.authors = (1..=n)
        .map(|i| person(&format!("Author{i}"), "Ann"))
        .collect();
    p
}

#[test]
fn et_al_rules_differ_per_style() {
    // Nature: up to five authors listed, six or more → first author et al.
    let five = many_authors(5);
    assert!(
        cite(CitationStyle::Nature, &five).starts_with(
            "Author1, A., Author2, A., Author3, A., Author4, A. & Author5, A. Getting"
        )
    );
    let six = many_authors(6);
    assert!(cite(CitationStyle::Nature, &six).starts_with("Author1, A. et al. Getting"));
    // IEEE: up to six listed, seven or more → first author et al.
    assert!(cite(CitationStyle::Ieee, &six).starts_with(
        "A. Author1, A. Author2, A. Author3, A. Author4, A. Author5, and A. Author6, “Getting"
    ));
    let seven = many_authors(7);
    assert!(cite(CitationStyle::Ieee, &seven).starts_with("A. Author1 et al., “Getting"));
    // ACS and RSC list every author.
    let thirty = many_authors(30);
    let acs = cite(CitationStyle::Acs, &thirty);
    assert!(acs.starts_with("Author1, A.; Author2, A.;"));
    assert!(acs.contains("Author29, A.; Author30, A. Getting"));
    assert!(cite(CitationStyle::Rsc, &thirty).contains("A. Author29 and A. Author30, J. Am."));
    // APA: up to 20 with "&"; 21 or more → first 19, an ellipsis, the last.
    let twenty = many_authors(20);
    assert!(cite(CitationStyle::Apa, &twenty).contains("Author19, A., & Author20, A. (2019)."));
    let twenty_one = many_authors(21);
    let apa = cite(CitationStyle::Apa, &twenty_one);
    assert!(apa.contains("Author19, A., . . . Author21, A. (2019)."));
    assert!(!apa.contains("Author20"));
}

#[test]
fn two_authors_and_one_author() {
    let mut p = article();
    p.bibliography.authors.truncate(2);
    assert!(cite(CitationStyle::Apa, &p).starts_with("Foster, J. C., & Varlas, S. (2019)."));
    assert!(cite(CitationStyle::Ieee, &p).starts_with("J. C. Foster and S. Varlas, “"));
    assert!(cite(CitationStyle::Nature, &p).starts_with("Foster, J. C. & Varlas, S. Getting"));
    assert!(cite(CitationStyle::Rsc, &p).starts_with("J. C. Foster and S. Varlas, J. Am."));
    p.bibliography.authors.truncate(1);
    assert!(cite(CitationStyle::Apa, &p).starts_with("Foster, J. C. (2019)."));
    assert!(cite(CitationStyle::Acs, &p).starts_with("Foster, J. C. Getting"));
}

#[test]
fn missing_fields_are_left_out_and_what_exists_is_copied() {
    let p = paper(
        "Only a title",
        Bibliography {
            ..Default::default()
        },
    );
    assert_eq!(cite(CitationStyle::Acs, &p), "Only a title.");
    assert_eq!(cite(CitationStyle::Rsc, &p), "Only a title.");
    assert_eq!(cite(CitationStyle::Nature, &p), "Only a title.");
    assert_eq!(cite(CitationStyle::Ieee, &p), "“Only a title.”");
    assert_eq!(cite(CitationStyle::Apa, &p), "Only a title. (n.d.).");

    // No DOI, pages, volume or year.
    let mut q = article();
    q.bibliography.doi = None;
    q.bibliography.pages = None;
    q.bibliography.volume = None;
    q.bibliography.issue = None;
    q.bibliography.year = None;
    q.bibliography.authors.truncate(1);
    assert_eq!(
        cite(CitationStyle::Acs, &q),
        format!("Foster, J. C. {}. J. Am. Chem. Soc.", q.title)
    );
    assert_eq!(
        cite(CitationStyle::Rsc, &q),
        "J. C. Foster, J. Am. Chem. Soc."
    );
    assert_eq!(
        cite(CitationStyle::Nature, &q),
        format!("Foster, J. C. {}. J. Am. Chem. Soc.", q.title)
    );
    assert_eq!(
        cite(CitationStyle::Ieee, &q),
        format!("J. C. Foster, “{},” J. Am. Chem. Soc.", q.title)
    );
    assert_eq!(
        cite(CitationStyle::Apa, &q),
        format!("Foster, J. C. (n.d.). {}. J. Am. Chem. Soc.", q.title)
    );
}

#[test]
fn doi_or_url_placement_per_style() {
    // RSC and Nature give a DOI only for work without page numbers.
    let mut p = article();
    p.bibliography.pages = None;
    assert_eq!(
        cite(CitationStyle::Rsc, &p),
        "J. C. Foster, S. Varlas, B. Couturaud, Z. Coe and R. K. O'Reilly, J. Am. Chem. Soc., 2019, 141, DOI: 10.1021/jacs.8b08648."
    );
    assert!(
        cite(CitationStyle::Nature, &p)
            .ends_with("J. Am. Chem. Soc. 141 https://doi.org/10.1021/jacs.8b08648 (2019).")
    );
    // Without a DOI the URL takes its place; no period follows a URL.
    p.bibliography.doi = None;
    p.bibliography.url = Some("https://example.org/paper".into());
    assert!(cite(CitationStyle::Rsc, &p).ends_with("141, https://example.org/paper"));
    assert!(cite(CitationStyle::Acs, &p).ends_with("2019, 141 (7). https://example.org/paper"));
    assert!(
        cite(CitationStyle::Ieee, &p)
            .ends_with("vol. 141, no. 7, 2019. [Online]. Available: https://example.org/paper")
    );
    assert!(cite(CitationStyle::Apa, &p).ends_with("141(7). https://example.org/paper"));
    // A DOI stored as a resolver URL is written once.
    let mut q = article();
    q.bibliography.doi = Some("https://doi.org/10.1021/jacs.8b08648".into());
    assert!(cite(CitationStyle::Apa, &q).ends_with(" https://doi.org/10.1021/jacs.8b08648"));
    assert!(cite(CitationStyle::Acs, &q).ends_with(" DOI: 10.1021/jacs.8b08648."));
}

#[test]
fn non_ascii_and_corporate_names() {
    let mut p = article();
    p.bibliography.authors = vec![
        person("Øster", "Åse"),
        person("Łukasiewicz", "Jan-Paweł"),
        person("山田", "太郎"),
        literal("IUPAC Task Group on Polymers"),
    ];
    assert!(cite(CitationStyle::Acs, &p).starts_with(
        "Øster, Å.; Łukasiewicz, J.-P.; 山田太郎; IUPAC Task Group on Polymers. Getting"
    ));
    assert!(cite(CitationStyle::Ieee, &p).starts_with(
        "Å. Øster, J.-P. Łukasiewicz, 山田太郎, and IUPAC Task Group on Polymers, “Getting"
    ));
    assert!(cite(CitationStyle::Apa, &p).starts_with(
        "Øster, Å., Łukasiewicz, J.-P., 山田太郎, & IUPAC Task Group on Polymers. (2019)."
    ));
    // A corporate author alone.
    p.bibliography.authors = vec![literal("World Health Organization")];
    assert!(cite(CitationStyle::Nature, &p).starts_with("World Health Organization. Getting"));
    assert!(cite(CitationStyle::Rsc, &p).starts_with("World Health Organization, J. Am."));
    // A single name stored as the given name (a mononym) is cited as is, never initialized.
    p.bibliography.authors = vec![Contributor {
        given_name: Some("Aristotle".into()),
        family_name: None,
        literal_name: None,
        orcid: None,
        role: "author".into(),
    }];
    assert!(cite(CitationStyle::Acs, &p).starts_with("Aristotle. Getting"));
    assert!(cite(CitationStyle::Ieee, &p).starts_with("Aristotle, “Getting"));
    assert!(cite(CitationStyle::Apa, &p).starts_with("Aristotle. (2019)."));
}

#[test]
fn initials_handle_dots_hyphens_and_several_given_names() {
    assert_eq!(initials("John Ronald Reuel"), "J. R. R.");
    assert_eq!(initials("J.R.R."), "J. R. R.");
    assert_eq!(initials("Jean-Paul"), "J.-P.");
    assert_eq!(initials("Émile"), "É.");
    assert_eq!(initials(""), "");
}

#[test]
fn pages_become_en_dash_ranges() {
    assert_eq!(page_range("12-15"), "12–15");
    assert_eq!(page_range("12--15"), "12–15");
    assert_eq!(page_range("12 - 15"), "12–15");
    assert_eq!(page_range("e1234"), "e1234");
    assert_eq!(page_range("S1–S5"), "S1–S5");
    assert_eq!(page_range("123-"), "123-");
}

#[test]
fn single_page_uses_p_in_ieee_and_rsc_chapters() {
    let mut p = article();
    p.bibliography.pages = Some("e1004".into());
    assert!(cite(CitationStyle::Ieee, &p).contains(", p. e1004, 2019"));
    let mut c = chapter();
    c.bibliography.pages = Some("45".into());
    assert!(cite_with(CitationStyle::Rsc, &c, &chapter_extras()).ends_with("2010, p. 45."));
}

#[test]
fn titles_ending_with_a_question_mark_keep_it() {
    let mut p = article();
    p.title = "Is It Shape?".into();
    assert!(cite(CitationStyle::Acs, &p).contains("O'Reilly, R. K. Is It Shape? J. Am."));
    assert!(cite(CitationStyle::Ieee, &p).contains("“Is It Shape?” J. Am."));
    assert!(cite(CitationStyle::Apa, &p).contains("(2019). Is It Shape? J. Am."));
}

#[test]
fn type_falls_back_to_article_when_a_journal_is_named() {
    let mut p = article();
    p.bibliography.paper_type = None;
    assert_eq!(
        cite(CitationStyle::Rsc, &p),
        cite(CitationStyle::Rsc, &article())
    );
    p.bibliography.paper_type = Some("misc".into());
    // Not an article: RSC keeps the title.
    assert!(cite(CitationStyle::Rsc, &p).contains("O'Reilly, Getting into Shape"));
}

#[test]
fn bibliography_numbers_entries_in_the_given_order() {
    let book = (book(), book_extras());
    let article = (article(), CitationExtras::default());
    let papers = vec![book.clone(), article.clone()];
    let ieee = bibliography(CitationStyle::Ieee, &papers);
    let lines: Vec<&str> = ieee.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("[1] F. A. Carey"));
    assert!(lines[1].starts_with("[2] J. C. Foster"));
    assert!(bibliography(CitationStyle::Acs, &papers).starts_with("(1) Carey"));
    assert!(bibliography(CitationStyle::Nature, &papers).contains("\n2. Foster"));
    assert!(bibliography(CitationStyle::Rsc, &papers).starts_with("1 F. A. Carey"));
    assert!(bibliography(CitationStyle::Apa, &papers).starts_with("Carey, F. A."));
    // Reversed input, reversed output: the order is the caller's, never sorted.
    let reversed = bibliography(CitationStyle::Ieee, &[article, book.clone()]);
    assert!(reversed.starts_with("[1] J. C. Foster"));
    // One paper: no marker.
    assert!(bibliography(CitationStyle::Ieee, &[book]).starts_with("F. A. Carey"));
}

#[test]
fn requests_are_bounded_and_unique() {
    let id = |n: u128| PaperId(Uuid::from_u128(n));
    let ok = CiteRequest {
        papers: vec![id(1), id(2)],
        format: CitationFormat::Ieee,
    };
    assert!(ok.validate().is_ok());
    for papers in [
        vec![],
        vec![id(1), id(1)],
        vec![PaperId(Uuid::nil())],
        (1..=(MAX_CITE_PAPERS as u128 + 1)).map(id).collect(),
    ] {
        let request = CiteRequest {
            papers,
            format: CitationFormat::Acs,
        };
        assert!(request.validate().is_err());
    }
    let max = CiteRequest {
        papers: (1..=MAX_CITE_PAPERS as u128).map(id).collect(),
        format: CitationFormat::Acs,
    };
    assert!(max.validate().is_ok());
}

#[test]
fn formats_serialize_as_lowercase_names_and_default_to_acs() {
    assert_eq!(CitationFormat::default(), CitationFormat::Acs);
    for format in CitationFormat::ALL {
        let text = serde_json::to_string(&format).unwrap();
        assert_eq!(text, format!("\"{}\"", format.label().to_lowercase()));
        assert_eq!(
            serde_json::from_str::<CitationFormat>(&text).unwrap(),
            format
        );
    }
    assert_eq!(CitationFormat::Bibtex.style(), None);
    assert_eq!(CitationFormat::Ieee.style(), Some(CitationStyle::Ieee));
}

#[test]
fn thousands_of_papers_format_quickly() {
    let papers: Vec<_> = (0..5_000)
        .map(|_| (article(), CitationExtras::default()))
        .collect();
    let started = std::time::Instant::now();
    let text = bibliography(CitationStyle::Ieee, &papers);
    assert_eq!(text.lines().count(), 5_000);
    assert!(text.lines().last().unwrap().starts_with("[5000] "));
    // Generous bound for slow CI machines; the real cost is a few milliseconds.
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}
