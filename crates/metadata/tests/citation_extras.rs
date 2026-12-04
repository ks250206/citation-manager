//! #97 the plain-text extras a citation style needs (`citation_extras`): BibTeX values are
//! stored raw by the importer and decoded on read; RIS values are used as stored.
use cm_core::citation::{CitationExtras, CitationStyle, reference};
use cm_domain::Paper;
use cm_metadata::{bibtex, citation::citation_extras};
use serde_json::json;

/// The paper a BibTeX import of `text` stores (the draft as committed).
fn imported(text: &str) -> Paper {
    let parsed = bibtex::parse(text.as_bytes()).unwrap();
    assert_eq!(parsed.candidates.len(), 1);
    let draft = parsed.candidates.into_iter().next().unwrap();
    Paper {
        id: serde_json::from_value(json!("00000000-0000-0000-0000-000000000097")).unwrap(),
        title: draft.title,
        external_ids: draft.external_ids,
        bibliography: draft.bibliography,
        created_at: None,
        updated_at: None,
        deleted_at: None,
    }
}

fn text(value: &str) -> Option<String> {
    Some(value.into())
}

#[test]
fn bibtex_escapes_and_protection_braces_are_decoded_for_styles() {
    let p = imported(
        r#"@book{weber2007,
  author = {Weber, Max},
  title = {Advanced Organic Chemistry},
  publisher = {Wiley \& Sons},
  edition = {2},
  year = {2007},
}
"#,
    );
    // The importer keeps the raw value; nothing about storage changes.
    let stored = p.bibliography.extra_json.as_ref().unwrap()["bibtex"].clone();
    assert!(
        stored
            .as_array()
            .unwrap()
            .contains(&json!(["publisher", r"Wiley \& Sons"]))
    );
    let x = citation_extras(&p);
    assert_eq!(x.publisher, text("Wiley & Sons"));
    assert_eq!(x.edition, text("2"));
    assert_eq!(
        reference(CitationStyle::Apa, &p, &x),
        "Weber, M. (2007). Advanced Organic Chemistry (2nd ed.). Wiley & Sons."
    );

    let chapter = imported(
        r#"@incollection{smith2010,
  author = {Smith, John},
  editor = {Doe, Jane},
  title = {Polymer Synthesis},
  booktitle = {{Protected} Handbook of {\"O}kologie},
  publisher = {G{\"o}ttingen {University} Press},
  pages = {45--67},
  year = {2010},
}
"#,
    );
    let x = citation_extras(&chapter);
    assert_eq!(x.book_title, text("Protected Handbook of Ökologie"));
    assert_eq!(x.publisher, text("Göttingen University Press"));
    assert_eq!(
        reference(CitationStyle::Acs, &chapter, &x),
        "Smith, J. Polymer Synthesis. In Protected Handbook of Ökologie; Doe, J., Ed.; Göttingen University Press, 2010; pp 45–67."
    );
    assert_eq!(
        reference(CitationStyle::Ieee, &chapter, &x),
        "J. Smith, “Polymer Synthesis,” in Protected Handbook of Ökologie, J. Doe, Ed. Göttingen University Press, 2010, pp. 45–67."
    );

    let thesis = imported(
        r#"@phdthesis{garcia2015,
  author = {Garc{\'\i}a, Jos{\'e}},
  title = {Catalysis in Confined Spaces},
  school = {Universidad de Sevilla, {Departamento} de Qu{\'\i}mica},
  year = {2015},
}
"#,
    );
    let x = citation_extras(&thesis);
    assert_eq!(
        x.school,
        text("Universidad de Sevilla, Departamento de Química")
    );
    assert_eq!(
        reference(CitationStyle::Rsc, &thesis, &x),
        "J. García, PhD thesis, Universidad de Sevilla, Departamento de Química, 2015."
    );
}

#[test]
fn only_the_named_bibtex_fields_are_read_and_unknown_commands_stay_literal() {
    // The importer's markers (`raw:`, `protection:`, `expression:`) are not values.
    let mut p = imported("@book{k, title = {T}, year = {2000}}\n");
    p.bibliography.extra_json = Some(json!({"bibtex": [
        ["protection:publisher", "{Raw}"],
        ["expression:edition", "ed # x"],
        ["Publisher", r"\unknowncmd{Press}"],
        ["institution", r"{MIT}"],
    ]}));
    let x = citation_extras(&p);
    assert_eq!(x.publisher, text(r"\unknowncmd{Press}"));
    assert_eq!(x.edition, None);
    assert_eq!(x.school, text("MIT"));
    assert_eq!(x.book_title, None);
}

#[test]
fn ris_values_are_used_as_stored() {
    let mut p = imported("@book{k, title = {T}, year = {2000}}\n");
    // RIS text is plain: a backslash or brace there is part of the name.
    p.bibliography.extra_json = Some(json!({"ris": [["PB", r"Wiley \& {Sons}"], ["ET", "2"]]}));
    assert_eq!(
        citation_extras(&p),
        CitationExtras {
            publisher: text(r"Wiley \& {Sons}"),
            edition: text("2"),
            ..Default::default()
        }
    );
    // BibTeX wins when both are present.
    p.bibliography.extra_json = Some(json!({
        "bibtex": [["publisher", r"Wiley \& Sons"]],
        "ris": [["PB", "Other"]],
    }));
    assert_eq!(citation_extras(&p).publisher, text("Wiley & Sons"));
    // A blank BibTeX value (`{}` decodes to nothing) leaves the field to RIS.
    p.bibliography.extra_json = Some(json!({
        "bibtex": [["publisher", "{ }"]],
        "ris": [["PB", "Other"]],
    }));
    assert_eq!(citation_extras(&p).publisher, text("Other"));
}
