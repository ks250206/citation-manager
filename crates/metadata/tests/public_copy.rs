//! #97 the clipboard form of the #13 serializers (`encode_public`): the same fields as a
//! file export, standard entry types, and no private cm-v1 extension.
use cm_core::export::BibliographySerializer;
use cm_domain::Paper;
use cm_metadata::{bibtex, exchange::public_type, ris};
use serde_json::json;

fn paper(kind: &str) -> Paper {
    serde_json::from_value(json!({
        "id": "00000000-0000-0000-0000-000000000097",
        "title": "Getting into Shape",
        "external_ids": [],
        "type": kind,
        "year": 2019,
        "journal": "J. Am. Chem. Soc.",
        "volume": "141",
        "issue": "7",
        "pages": "2742--2753",
        "doi": "10.1021/jacs.8b08648",
        "citation_key": "foster2019",
        "authors": [
            {"given_name": "Jeffrey C.", "family_name": "Foster", "literal_name": null, "orcid": null, "role": "author"},
            {"given_name": "Rachel K.", "family_name": "O'Reilly", "literal_name": null, "orcid": null, "role": "author"}
        ]
    }))
    .unwrap()
}

#[test]
fn bibtex_copy_has_a_standard_type_and_no_extension() {
    let p = paper("journal-article");
    let text = bibtex::BibtexSerializer.encode_public(&p).unwrap();
    assert_eq!(
        text,
        "@article{foster2019,\n  title = {Getting into Shape},\n  journal = {J. Am. Chem. Soc.},\n  volume = {141},\n  number = {7},\n  pages = {2742--2753},\n  doi = {10.1021/jacs.8b08648},\n  year = {2019},\n  author = {Foster, Jeffrey C. and O'Reilly, Rachel K.},\n}\n"
    );
    // It is valid BibTeX: the importer reads it back without errors.
    let parsed = bibtex::parse(text.as_bytes()).unwrap();
    assert_eq!(parsed.candidates.len(), 1);
    assert!(parsed.candidates[0].diagnostics.iter().all(|d| !d.error));
    assert_eq!(parsed.candidates[0].title, "Getting into Shape");
    // A file export of the same paper keeps its exact type and the extension.
    let file = bibtex::BibtexSerializer.encode(&p).unwrap().text;
    assert!(file.starts_with("@journal-article{foster2019,"));
    assert!(file.contains("cm_data = {"));
}

#[test]
fn ris_copy_has_a_standard_ty_and_no_extension() {
    let p = paper("journal-article");
    let text = ris::RisSerializer.encode_public(&p).unwrap();
    assert_eq!(
        text,
        "TY  - JOUR\nTI  - Getting into Shape\nAU  - Foster, Jeffrey C.\nAU  - O'Reilly, Rachel K.\nJO  - J. Am. Chem. Soc.\nVL  - 141\nIS  - 7\nSP  - 2742--2753\nDO  - 10.1021/jacs.8b08648\nID  - foster2019\nPY  - 2019\nER  - \n"
    );
    let parsed = ris::parse(text.as_bytes()).unwrap();
    assert_eq!(parsed.candidates.len(), 1);
    assert!(!text.contains("cm-v1"));
    let file = ris::RisSerializer.encode(&p).unwrap().text;
    assert!(file.contains("C9  - cm-v1:"));
}

#[test]
fn public_types_map_crossref_names_to_bibtex() {
    for (stored, public) in [
        ("journal-article", "article"),
        ("book-chapter", "incollection"),
        ("proceedings-article", "inproceedings"),
        ("monograph", "book"),
        ("dissertation", "phdthesis"),
        ("report", "techreport"),
        ("article", "article"),
        ("mastersthesis", "mastersthesis"),
        ("dataset", "misc"),
        ("posted-content", "misc"),
    ] {
        assert_eq!(public_type(stored), public, "{stored}");
    }
    let chapter = bibtex::BibtexSerializer
        .encode_public(&paper("book-chapter"))
        .unwrap();
    assert!(chapter.starts_with("@incollection{foster2019,"));
    let chapter = ris::RisSerializer
        .encode_public(&paper("book-chapter"))
        .unwrap();
    assert!(chapter.starts_with("TY  - CHAP\n"));
}
