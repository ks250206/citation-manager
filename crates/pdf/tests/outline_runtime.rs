//! #94 (M6-11) the outline read for the PDF tab: nesting, page destinations (direct and
//! through a GoTo action), entries without a destination, and a damaged bookmark chain that
//! loops. Needs the pinned PDFium (`CM_PDFIUM_LIBRARY`, `python3 scripts/pdfium/fetch.py`).
use cm_pdf::worker::*;
use std::{fs, path::Path, time::Duration};

/// A small PDF with three pages and the given outline objects (numbered from 6; object 6 is
/// the outline root). Offsets are computed, so the file is well formed.
fn pdf_with_outline(path: &Path, outline: &[&str]) {
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R /Outlines 6 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 >>".into(),
    ];
    for _ in 0..3 {
        objects.push("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>".into());
    }
    objects.extend(outline.iter().map(|s| s.to_string()));
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = vec![];
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{}\nendobj\n", i + 1, body).as_bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for o in offsets {
        out.extend(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    fs::write(path, out).unwrap();
}

fn outline(w: &PdfWorker, path: &Path) -> Vec<OutlineEntry> {
    let wait = Duration::from_secs(30);
    let op = Operation::Outline {
        source: Source {
            path: path.to_path_buf(),
            password: None,
        },
    };
    match w
        .submit(op, Cancellation::default(), wait)
        .unwrap()
        .wait(wait)
    {
        Ok(Output::Outline(entries)) => entries,
        _ => panic!("expected an outline"),
    }
}

#[test]
fn outlines_are_flattened_bounded_and_survive_loops() {
    let library = std::env::var_os("CM_PDFIUM_LIBRARY")
        .expect("runtime test requires pinned dylib; run python3 scripts/pdfium/fetch.py first");
    let dir = tempfile_dir();
    let w = PdfWorker::start(library.into()).unwrap();

    let nested = dir.join("nested.pdf");
    pdf_with_outline(
        &nested,
        &[
            "<< /Type /Outlines /First 7 0 R /Last 10 0 R /Count 4 >>",
            "<< /Title (1 Introduction) /Parent 6 0 R /Next 9 0 R /First 8 0 R /Last 8 0 R /Count 1 /Dest [3 0 R /Fit] >>",
            "<< /Title (1.1 Background) /Parent 7 0 R /Dest [4 0 R /Fit] >>",
            "<< /Title (2 Results) /Parent 6 0 R /Prev 7 0 R /Next 10 0 R /A << /S /GoTo /D [5 0 R /Fit] >> >>",
            "<< /Title (Website) /Parent 6 0 R /Prev 9 0 R /A << /S /URI /URI (https://example.org) >> >>",
        ],
    );
    let rows: Vec<(String, u8, Option<u32>)> = outline(&w, &nested)
        .into_iter()
        .map(|e| (e.title, e.depth, e.page))
        .collect();
    assert_eq!(
        rows,
        [
            ("1 Introduction".to_string(), 0, Some(0)),
            ("1.1 Background".to_string(), 1, Some(1)),
            ("2 Results".to_string(), 0, Some(2)),
            ("Website".to_string(), 0, None),
        ]
    );

    // No outline at all: an empty list (the viewer says the PDF has none).
    let bare = dir.join("bare.pdf");
    pdf_with_outline(&bare, &["<< /Type /Outlines /Count 0 >>"]);
    assert!(outline(&w, &bare).is_empty());

    // A damaged chain whose /Next points back at itself ends within the visit bound.
    let looping = dir.join("loop.pdf");
    pdf_with_outline(
        &looping,
        &[
            "<< /Type /Outlines /First 7 0 R /Last 7 0 R /Count 1 >>",
            "<< /Title (Again) /Parent 6 0 R /Next 7 0 R /Dest [3 0 R /Fit] >>",
        ],
    );
    let entries = outline(&w, &looping);
    assert!(!entries.is_empty());
    assert!(entries.len() <= MAX_OUTLINE_ENTRIES);
    w.shutdown().unwrap();
    let _ = fs::remove_dir_all(&dir);
}

fn tempfile_dir() -> std::path::PathBuf {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../target/pdfium-outline-{}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}
