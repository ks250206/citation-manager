//! #110 (M6-20) the fixed library every visual regression scene starts from: papers chosen
//! for layout stress (long titles, many authors, Japanese, chemical formulae with
//! subscripts), a collection tree with an empty collection, tags, PDFs (one paper with a main
//! PDF and supporting information) and annotations. Driven by `scripts/visual/run.py`.
//!
//! `seed <new-library-dir> <scratch-dir>`: the library directory must not exist. Papers,
//! people, collections and tags are written with fixed IDs and fixed timestamps through a
//! dedicated fixture SQL connection (as the #30 representative seed does); PDFs go through
//! the real managed attachment store and annotations through the annotation repository, then
//! their timestamps are fixed too. Nothing depends on the clock, so every run produces the
//! same library (attachment IDs aside, which no screen shows). Text extraction is left to
//! papersd, which indexes the PDFs when it first starts (`run.py` waits for it).
use cm_core::{
    annotations::{Anchor, Annotation, AnnotationId, AnnotationKind, AnnotationRepository, Source},
    attachments::{AttachmentLibrary, ImportAttachment},
    geometry::Rect,
};
use cm_domain::PaperId;
use cm_storage::{LibraryDb, LibraryDirectory};
use rusqlite::{Connection, OpenFlags, params};
use std::path::Path;
use uuid::Uuid;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Every stored timestamp of the fixture (the store's fixed-width UTC format).
pub const STAMP: &str = "2026-11-02T09:00:00.000Z";

fn id(kind: u128, index: usize) -> Uuid {
    Uuid::from_u128((kind << 96) | (index as u128 + 1))
}
pub fn paper_id(index: usize) -> PaperId {
    PaperId(id(1, index))
}

pub struct Person {
    given: Option<&'static str>,
    family: Option<&'static str>,
    literal: Option<&'static str>,
}
const fn p(given: &'static str, family: &'static str) -> Person {
    Person {
        given: Some(given),
        family: Some(family),
        literal: None,
    }
}

pub struct Fixture {
    pub title: &'static str,
    pub kind: &'static str,
    pub year: i64,
    pub journal: Option<&'static str>,
    pub doi: Option<&'static str>,
    pub language: &'static str,
    pub abstract_text: Option<&'static str>,
    pub authors: &'static [Person],
    pub collections: &'static [usize],
    pub tags: &'static [usize],
}

/// Collections: (name, parent index). "Empty for now" stays empty (the empty state).
pub const COLLECTIONS: &[(&str, Option<usize>)] = &[
    ("Reading list", None),
    ("Batteries", Some(0)),
    ("Thesis", None),
    ("Empty for now", None),
];
pub const TAGS: &[&str] = &["ml", "battery", "cathode", "要確認"];

/// In display order: the default sort is by ID.
pub const PAPERS: &[Fixture] = &[
    Fixture {
        title: "Attention Is All You Need",
        kind: "paper-conference",
        year: 2017,
        journal: Some("Advances in Neural Information Processing Systems"),
        doi: Some("10.48550/arXiv.1706.03762"),
        language: "en",
        abstract_text: Some(
            "The dominant sequence transduction models are based on complex recurrent or \
             convolutional neural networks. We propose a new simple network architecture, the \
             Transformer, based solely on attention mechanisms.",
        ),
        authors: &[
            p("Ashish", "Vaswani"),
            p("Noam", "Shazeer"),
            p("Niki", "Parmar"),
            p("Jakob", "Uszkoreit"),
            p("Llion", "Jones"),
            p("Aidan N.", "Gomez"),
            p("Łukasz", "Kaiser"),
            p("Illia", "Polosukhin"),
        ],
        collections: &[0],
        tags: &[0],
    },
    Fixture {
        title: "Olivine LiFePO₄ cathodes: phase-field modelling of Li⁺ insertion and Fe²⁺/Fe³⁺ redox",
        kind: "journal-article",
        year: 2019,
        journal: Some("Journal of Power Sources"),
        doi: Some("10.5555/visual.lifepo4"),
        language: "en",
        abstract_text: Some(
            "Phase separation in LiₓFePO₄ (0 < x < 1) controls rate capability. We couple a \
             Cahn–Hilliard model to Butler–Volmer kinetics and compare with operando XRD.",
        ),
        authors: &[
            p("Ming", "Tang"),
            p("Yet-Ming", "Chiang"),
            p("Hanna", "Berg"),
        ],
        collections: &[0, 1],
        tags: &[1, 2],
    },
    Fixture {
        title: "Proton transport in H₂O–D₂O mixtures studied by quasi-elastic neutron scattering",
        kind: "journal-article",
        year: 2021,
        journal: Some("The Journal of Chemical Physics"),
        doi: Some("10.5555/visual.water"),
        language: "en",
        abstract_text: Some("Grotthuss hopping in H₂O, D₂O and HDO at 280–320 K."),
        authors: &[p("Anna", "Lindqvist"), p("Kenji", "Mori")],
        collections: &[2],
        tags: &[],
    },
    Fixture {
        title: "リチウムイオン電池用正極材料の合成と電気化学特性",
        kind: "journal-article",
        year: 2020,
        journal: Some("電気化学"),
        doi: Some("10.5555/visual.ja"),
        language: "ja",
        abstract_text: Some("オリビン型 LiFePO₄ を水熱合成し、粒径と充放電特性の関係を調べた。"),
        authors: &[p("太郎", "山田"), p("花子", "鈴木")],
        collections: &[1],
        tags: &[1, 3],
    },
    Fixture {
        title: "A comprehensive, multi-scale and reproducible benchmark of electrolyte additives \
                for high-voltage lithium-ion cells: from first-principles screening to pouch-cell \
                cycling under realistic conditions",
        kind: "journal-article",
        year: 2023,
        journal: Some(
            "Proceedings of the International Conference on Electrochemical Energy Storage \
             and Conversion Technologies",
        ),
        doi: Some("10.5555/visual.long"),
        language: "en",
        abstract_text: None,
        authors: &[
            p("Maria", "Rodríguez-Fernández"),
            p("Wei", "Zhang"),
            p("Olusegun", "Adeyemi"),
            p("Søren", "Kristensen"),
            p("Priya", "Raghavan"),
            p("Thomas", "Müller-Schmidt"),
            p("Aiko", "Takahashi"),
            p("Jean-Baptiste", "Lefèvre"),
            p("Chen", "Liu"),
            p("Fatima", "Al-Hassan"),
            p("Grzegorz", "Brzęczyszczykiewicz"),
        ],
        collections: &[0],
        tags: &[1],
    },
    Fixture {
        title: "CO₂ electroreduction to C₂H₄ on Cu(100) facets",
        kind: "journal-article",
        year: 2022,
        journal: Some("ACS Catalysis"),
        doi: Some("10.5555/visual.co2"),
        language: "en",
        abstract_text: None,
        authors: &[p("Elena", "Petrova"), p("Rahul", "Singh")],
        collections: &[],
        tags: &[],
    },
    Fixture {
        title: "Deep Residual Learning for Image Recognition",
        kind: "paper-conference",
        year: 2016,
        journal: Some("IEEE Conference on Computer Vision and Pattern Recognition"),
        doi: Some("10.1109/CVPR.2016.90"),
        language: "en",
        abstract_text: None,
        authors: &[
            p("Kaiming", "He"),
            p("Xiangyu", "Zhang"),
            p("Shaoqing", "Ren"),
            p("Jian", "Sun"),
        ],
        collections: &[0],
        tags: &[0],
    },
    Fixture {
        title: "固体電解質 Li₇La₃Zr₂O₁₂ の粒界抵抗と焼結条件",
        kind: "journal-article",
        year: 2024,
        journal: Some("Journal of the Ceramic Society of Japan"),
        doi: Some("10.5555/visual.llzo"),
        language: "ja",
        abstract_text: None,
        authors: &[p("健", "佐藤")],
        collections: &[1, 2],
        tags: &[1, 3],
    },
    Fixture {
        title: "BERT: Pre-training of Deep Bidirectional Transformers for Language Understanding",
        kind: "paper-conference",
        year: 2019,
        journal: Some("NAACL-HLT"),
        doi: Some("10.18653/v1/N19-1423"),
        language: "en",
        abstract_text: None,
        authors: &[
            p("Jacob", "Devlin"),
            p("Ming-Wei", "Chang"),
            p("Kenton", "Lee"),
            p("Kristina", "Toutanova"),
        ],
        collections: &[],
        tags: &[0],
    },
    Fixture {
        title: "Thermodynamics of Na₂S₂O₃·5H₂O for latent-heat storage",
        kind: "journal-article",
        year: 2018,
        journal: Some("Solar Energy Materials and Solar Cells"),
        doi: None,
        language: "en",
        abstract_text: None,
        authors: &[p("Ingrid", "Halvorsen")],
        collections: &[],
        tags: &[],
    },
    Fixture {
        title: "Ion transport in polymer electrolytes",
        kind: "thesis",
        year: 2015,
        journal: None,
        doi: None,
        language: "en",
        abstract_text: None,
        authors: &[Person {
            given: None,
            family: None,
            literal: Some("Materials Modelling Group"),
        }],
        collections: &[2],
        tags: &[],
    },
];

/// The PDFs: (owning paper, original file name, pages). Each page is a list of text lines.
pub const PDFS: &[(usize, &str, &[&[&str]])] = &[
    (
        0,
        "attention.pdf",
        &[
            &[
                "#Attention Is All You Need",
                "Ashish Vaswani, Noam Shazeer, Niki Parmar, Jakob Uszkoreit",
                "",
                "*Abstract",
                "The dominant sequence transduction models are based on complex",
                "recurrent or convolutional neural networks that include an encoder",
                "and a decoder. We propose a new simple network architecture, the",
                "Transformer, based solely on attention mechanisms.",
                "",
                "*1 Introduction",
                "Recurrent neural networks have been firmly established as state of",
                "the art approaches in sequence modeling and transduction problems.",
            ],
            &[
                "*3 Model Architecture",
                "Most competitive neural sequence transduction models have an",
                "encoder-decoder structure. The encoder maps an input sequence of",
                "symbol representations to a sequence of continuous representations.",
                "",
                "*3.2 Attention",
                "An attention function can be described as mapping a query and a set",
                "of key-value pairs to an output.",
            ],
        ],
    ),
    (
        1,
        "lifepo4-main.pdf",
        &[
            &[
                "#Olivine LiFePO_4 cathodes",
                "Ming Tang, Yet-Ming Chiang, Hanna Berg",
                "",
                "*Abstract",
                "Phase separation in Li_xFePO_4 controls the rate capability of",
                "olivine cathodes. We couple a Cahn-Hilliard model to Butler-Volmer",
                "kinetics and compare the result with operando X-ray diffraction.",
            ],
            &[
                "*2 Methods",
                "Electrodes were cast from LiFePO_4, carbon black and PVDF (8:1:1).",
                "Cells were cycled at C/10 between 2.5 V and 4.2 V.",
            ],
        ],
    ),
    (
        1,
        "lifepo4-supporting-information.pdf",
        &[&[
            "#Supporting Information",
            "Table S1. Lattice parameters of Li_xFePO_4 (x = 0, 0.5, 1).",
            "Figure S2. Voltage profiles at C/10, C/2 and 2C.",
        ]],
    ),
    (
        2,
        "water.pdf",
        &[&[
            "#Proton transport in H_2O-D_2O mixtures",
            "Anna Lindqvist, Kenji Mori",
            "",
            "Quasi-elastic neutron scattering of H_2O, D_2O and HDO at 280-320 K.",
        ]],
    ),
];

/// A one-font PDF (Helvetica, a standard font every PDF renderer has built in). Lines
/// starting with `#` are a 20 pt title, `*` a 13 pt heading, others 11 pt body text. `_x`
/// lowers the next character as a subscript. Same input, same bytes.
pub fn pdf(pages: &[&[&str]]) -> Vec<u8> {
    fn escape(text: &str) -> String {
        text.replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)")
    }
    let mut objects: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        String::new(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".into(),
    ];
    let mut kids = Vec::new();
    for page in pages {
        let mut ops = String::from("BT 72 720 Td ");
        for line in *page {
            let (font, size, text) = if let Some(t) = line.strip_prefix('#') {
                ("/F2", 20.0, t)
            } else if let Some(t) = line.strip_prefix('*') {
                ("/F2", 13.0, t)
            } else {
                ("/F1", 11.0, *line)
            };
            let mut parts = text.split('_');
            if let Some(first) = parts.next() {
                ops.push_str(&format!("{font} {size} Tf ({}) Tj ", escape(first)));
            }
            for part in parts {
                let mut chars = part.chars();
                if let Some(sub) = chars.next() {
                    ops.push_str(&format!(
                        "{font} {} Tf -3 Ts ({}) Tj 0 Ts {font} {size} Tf ({}) Tj ",
                        size * 0.7,
                        escape(&sub.to_string()),
                        escape(chars.as_str())
                    ));
                }
            }
            ops.push_str(&format!("0 {} Td ", -(size * 1.6)));
        }
        ops.push_str("ET");
        let content = objects.len() + 2;
        kids.push(format!("{} 0 R", objects.len() + 1));
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {content} 0 R \
             /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> >>"
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{ops}\nendstream",
            ops.len()
        ));
    }
    objects[1] = format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        kids.join(" "),
        kids.len()
    );
    let mut data = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(data.len());
        data.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let xref = data.len();
    data.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        data.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    data.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    data
}

/// The key an import would give the paper: first author's family (or literal) name, year and
/// first title word, letters and digits only (cm-core `citation_keys::allocate`; the fixture's
/// keys are unique without its suffixes).
fn citation_key(f: &Fixture) -> String {
    let clean = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .take(40)
            .collect::<String>()
    };
    let author = f
        .authors
        .first()
        .and_then(|a| a.family.or(a.literal))
        .unwrap_or("Anon");
    let word = f.title.split_whitespace().next().unwrap_or("Untitled");
    format!("{}{}{}", clean(author), f.year, clean(word))
}

fn seed_records(directory: &LibraryDirectory) -> Result<()> {
    drop(LibraryDb::open(directory)?);
    let mut db = Connection::open_with_flags(
        directory.database_path(),
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    // #91: paper writes reach the search triggers, which call the normalization function.
    cm_storage::fts::register_search_functions(&db)?;
    db.pragma_update(None, "foreign_keys", true)?;
    let tx = db.transaction()?;
    for (j, (name, parent)) in COLLECTIONS.iter().enumerate() {
        tx.execute(
            "INSERT INTO collections(id,parent_id,name,sort_order) VALUES(?1,?2,?3,?4)",
            params![
                id(2, j).to_string(),
                parent.map(|p| id(2, p).to_string()),
                name,
                j as i64
            ],
        )?;
    }
    for (j, name) in TAGS.iter().enumerate() {
        tx.execute(
            "INSERT INTO tags(id,name,normalized_name) VALUES(?1,?2,?3)",
            params![
                id(3, j).to_string(),
                name,
                cm_domain::TagKey::new(name)?.as_str()
            ],
        )?;
    }
    let mut person = 0;
    for (i, f) in PAPERS.iter().enumerate() {
        let paper = paper_id(i).0.to_string();
        tx.execute(
            "INSERT INTO papers(id,type,title,abstract,year,publication_date,journal,doi_normalized,language,citation_key,extra_json,created_at,updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?11,'{}',?10,?10)",
            params![
                paper,
                f.kind,
                f.title,
                f.abstract_text,
                f.year,
                f.year.to_string(),
                f.journal,
                f.doi.map(str::to_lowercase),
                f.language,
                STAMP,
                citation_key(f)
            ],
        )?;
        if let Some(doi) = f.doi {
            tx.execute(
                "INSERT INTO paper_external_ids VALUES(?1,'doi',?2,0)",
                params![paper, doi.to_lowercase()],
            )?;
        }
        for (order, a) in f.authors.iter().enumerate() {
            let pid = id(4, person).to_string();
            person += 1;
            tx.execute(
                "INSERT INTO people(id,given_name,family_name,literal_name,orcid) VALUES(?1,?2,?3,?4,NULL)",
                params![pid, a.given, a.family, a.literal],
            )?;
            tx.execute(
                "INSERT INTO paper_people VALUES(?1,?2,'author',?3)",
                params![paper, pid, order as i64],
            )?;
        }
        for c in f.collections {
            tx.execute(
                "INSERT INTO paper_collections VALUES(?1,?2)",
                params![paper, id(2, *c).to_string()],
            )?;
        }
        for t in f.tags {
            tx.execute(
                "INSERT INTO paper_tags VALUES(?1,?2)",
                params![paper, id(3, *t).to_string()],
            )?;
        }
    }
    tx.commit()?;
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?;
    Ok(())
}

fn seed(library: &Path, scratch: &Path) -> Result<()> {
    if library.exists() || !library.is_absolute() {
        return Err("library must be a new absolute path".into());
    }
    std::fs::create_dir_all(scratch)?;
    let directory = LibraryDirectory::prepare(library)?;
    seed_records(&directory)?;
    let mut db = LibraryDb::open(&directory)?;
    let mut attachments = Vec::new();
    for (owner, name, pages) in PDFS {
        let source = scratch.join(name);
        std::fs::write(&source, pdf(pages))?;
        let attachment = db
            .managed_attachments(&directory)?
            .import(ImportAttachment {
                paper_id: paper_id(*owner),
                source,
                original_name: (*name).into(),
                media_type: "application/pdf".into(),
                expected_sha256: None,
            })
            .map_err(|e| format!("attach {name}: {e:?}"))?;
        attachments.push(attachment.id);
    }
    // A highlight with a comment and a page note on page 1 of "Attention Is All You Need".
    // Body line `n` of the abstract sits below the title, the authors, a blank line and the
    // heading (see `pdf`); `right` is the end of the highlighted text in Helvetica 11 pt.
    let body = |line: usize, right: f32| {
        let baseline = 720. - 20. * 1.6 - 2. * 11. * 1.6 - 13. * 1.6 - (line as f32) * 11. * 1.6;
        Rect {
            left: 72.,
            right,
            bottom: baseline - 3.,
            top: baseline + 9.,
        }
    };
    let annotation =
        |n: usize, kind, quads: Vec<_>, quote: &str, color, comment: &str| Annotation {
            id: AnnotationId(id(5, n)),
            attachment_id: attachments[0],
            kind,
            source: Source::Human,
            anchor: Anchor::Resolved {
                page_index: 0,
                page_label: Some("1".into()),
                quads,
            },
            quote: quote.into(),
            context_before: None,
            context_after: None,
            color,
            comment: Some(comment.into()),
            confirmed_at: None,
            created_at: STAMP.into(),
            updated_at: STAMP.into(),
        };
    let mut notes = db.annotations();
    notes.insert(&annotation(
        0,
        AnnotationKind::Highlight,
        vec![body(0, 406.).quad(), body(1, 277.).quad()],
        "The dominant sequence transduction models are based on complex recurrent or \
         convolutional neural networks",
        Some("yellow".into()),
        "Baseline architecture to compare against (Table 2).",
    ))?;
    notes.insert(&annotation(
        1,
        AnnotationKind::Note,
        vec![],
        "",
        None,
        "Read §3.2 before the group meeting.",
    ))?;
    drop(db);
    let db = Connection::open_with_flags(
        directory.database_path(),
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    // The store stamps attachments with the current time: fix them, keeping the import order.
    for (n, attachment) in attachments.iter().enumerate() {
        db.execute(
            "UPDATE attachments SET added_at = ?1 WHERE id = ?2",
            params![
                format!("2026-11-02T09:00:{:02}.000Z", n + 1),
                attachment.0.to_string()
            ],
        )?;
    }
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["seed", library, scratch] => seed(Path::new(library), Path::new(scratch)),
        _ => Err("usage: seed NEW_LIBRARY_DIR SCRATCH_DIR".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_the_same_library_every_time() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let mut dumps = Vec::new();
        for run in 0..2 {
            let library = root.join(format!("library-{run}"));
            seed(&library, &root.join(format!("pdfs-{run}")))?;
            assert!(
                seed(&library, &root.join("again")).is_err(),
                "never reuses a library"
            );
            let c = Connection::open_with_flags(
                LibraryDirectory::prepare(&library)?.database_path(),
                OpenFlags::SQLITE_OPEN_READ_ONLY,
            )?;
            assert_eq!(
                c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))?,
                "ok"
            );
            let one = |sql: &str| -> Result<String> { Ok(c.query_row(sql, [], |r| r.get(0))?) };
            dumps.push([
                one("SELECT group_concat(id || title || created_at || updated_at, '|') FROM (SELECT * FROM papers ORDER BY id)")?,
                one("SELECT group_concat(original_name || hex(file_hash) || byte_size || added_at, '|') FROM (SELECT * FROM attachments ORDER BY added_at)")?,
                one("SELECT group_concat(id || type || quote_text || created_at, '|') FROM (SELECT * FROM annotations ORDER BY id)")?,
                one("SELECT group_concat(n, '|') FROM (SELECT c.name || count(pc.paper_id) AS n FROM collections c LEFT JOIN paper_collections pc ON pc.collection_id = c.id GROUP BY c.id ORDER BY c.id)")?,
            ]);
        }
        assert_eq!(dumps[0], dumps[1]);
        assert!(dumps[0][0].contains("LiFePO₄") && dumps[0][0].contains("リチウム"));
        assert_eq!(dumps[0][1].matches(".pdf").count(), PDFS.len());
        Ok(())
    }

    #[test]
    fn papers_have_unique_import_style_citation_keys() {
        let keys: Vec<_> = PAPERS.iter().map(citation_key).collect();
        assert_eq!(keys[0], "Vaswani2017Attention");
        assert_eq!(
            keys[3],
            "山田2020リチウムイオン電池用正極材料の合成と電気化学特性"
        );
        let unique: std::collections::HashSet<_> = keys.iter().collect();
        assert_eq!(unique.len(), keys.len());
    }

    #[test]
    fn pdfs_are_byte_stable_and_well_formed() {
        for (_, name, pages) in PDFS {
            let a = pdf(pages);
            assert_eq!(a, pdf(pages), "{name}");
            let text = String::from_utf8_lossy(&a);
            assert!(
                text.starts_with("%PDF-1.4") && text.ends_with("%%EOF\n"),
                "{name}"
            );
            assert_eq!(text.matches("/Type /Page ").count(), pages.len(), "{name}");
        }
    }
}
