use super::*;

fn n(text: &str) -> String {
    normalize(text).into_owned()
}

#[test]
fn chemical_formula_sub_and_superscript_digits_become_ascii() {
    assert_eq!(n("Li₆PS₅Cl"), "Li6PS5Cl");
    assert_eq!(n("Li⁶PS⁵Cl"), "Li6PS5Cl");
    assert_eq!(n("H₂O and cm⁻¹ and x²"), "H2O and cm-1 and x2");
    assert_eq!(n("₀₁₂₃₄₅₆₇₈₉⁰¹²³⁴⁵⁶⁷⁸⁹"), "01234567890123456789");
}

#[test]
fn dash_variants_become_hyphen_minus() {
    for dash in DASHES {
        assert_eq!(n(&format!("Li{dash}Mg")), "Li-Mg", "U+{:04X}", *dash as u32);
    }
    // Through NFKC: superscript/subscript minus, small and full-width forms.
    for text in [
        "Li\u{207B}Mg",
        "Li\u{208B}Mg",
        "Li\u{FE63}Mg",
        "Li\u{FF0D}Mg",
    ] {
        assert_eq!(n(text), "Li-Mg", "{text:?}");
    }
    // Japanese wave dash / wavy dash / prolonged sound mark and the soft hyphen stay.
    for kept in [
        "1\u{301C}2",
        "1\u{3030}2",
        "ガラス\u{30FC}",
        "elec\u{00AD}trolyte",
    ] {
        assert_eq!(n(kept), kept);
    }
}

#[test]
fn width_kana_and_compatibility_forms_follow_nfkc() {
    assert_eq!(n("ＡＢＣ　ｌｉｔｈｉｕｍ１２３"), "ABC lithium123");
    // Half-width katakana with voiced marks, decomposed dakuten: composed full-width.
    assert_eq!(n("ｶﾞﾗｽ"), "ガラス");
    assert_eq!(n("\u{30AB}\u{3099}\u{30E9}\u{30B9}"), "ガラス");
    assert_eq!(n("ﬁlm ﬂow"), "film flow");
    assert_eq!(n("5 µm"), "5 μm");
    assert_eq!(n("ϕ ϑ ϵ"), "φ θ ε");
    assert_eq!(n("cafe\u{0301}"), "café");
    assert_eq!(n("㍿"), "株式会社");
    // Hangul: algorithmic composition of conjoining jamo.
    assert_eq!(n("\u{1112}\u{1161}\u{11AB}"), "한");
    // Canonical ordering of combining marks before composition.
    assert_eq!(n("a\u{0323}\u{0302}"), n("a\u{0302}\u{0323}"));
    assert_eq!(n("a\u{0302}\u{0323}"), "ậ");
}

#[test]
fn normalization_is_idempotent_and_ascii_is_borrowed() {
    let samples = [
        "Li₆PS₅Cl – α-Fe₂O₃ ｶﾞﾗｽ ﬁ µ ϕ e\u{0301} \u{1100}\u{1161}\u{11A8}",
        "\u{0301}leading mark",
        "\u{0F73}\u{0F75}\u{0F81}",
        "電池と全固体電池",
    ];
    for sample in samples {
        let once = n(sample);
        assert_eq!(n(&once), once, "{sample:?}");
    }
    assert!(matches!(normalize("plain ascii"), Cow::Borrowed(_)));
    assert!(matches!(normalize("電池"), Cow::Borrowed(_)));
}

#[test]
fn segments_cover_the_text_and_map_back_to_original_ranges() {
    let text = "xLi₆–Mg ｶﾞ e\u{0301}!";
    let mut pieces = Vec::new();
    let mut next = 0;
    segments(text, |range, piece| {
        assert_eq!(range.start, next, "contiguous");
        next = range.end;
        pieces.push((text[range].to_string(), piece.to_string()));
    });
    assert_eq!(next, text.len());
    let joined: String = pieces.iter().map(|(_, p)| p.as_str()).collect();
    assert_eq!(joined, n(text));
    assert!(pieces.contains(&("₆".into(), "6".into())));
    assert!(pieces.contains(&("–".into(), "-".into())));
    assert!(pieces.contains(&("ｶﾞ".into(), "ガ".into())));
    assert!(pieces.contains(&("e\u{0301}".into(), "é".into())));
}

#[test]
fn scan_text_lowercases_after_normalizing() {
    assert_eq!(scan_text("ＬＩ₆–ΔG"), "li6-δg");
    assert_eq!(scan_text("ΣΑΣ"), "σασ");
}

#[test]
fn greek_letters_and_names_expand_into_variants() {
    let texts = |v: Vec<Variant>| -> Vec<(String, bool)> {
        v.into_iter().map(|v| (v.text, v.words_only)).collect()
    };
    assert_eq!(
        texts(variants("α-Fe₂O₃")),
        vec![("α-Fe2O3".into(), false), (" alpha -Fe2O3".into(), true)]
    );
    assert_eq!(
        texts(variants("Alpha-Fe2O3")),
        vec![("Alpha-Fe2O3".into(), false), ("α-Fe2O3".into(), false)]
    );
    assert_eq!(
        texts(variants("ΔG")),
        vec![("ΔG".into(), false), (" delta G".into(), true)]
    );
    // Names only as whole ASCII-letter words: `metal`, `alphabet`, `beta2`→`β2`.
    assert_eq!(texts(variants("metal")), vec![("metal".into(), false)]);
    assert_eq!(
        texts(variants("alphabet")),
        vec![("alphabet".into(), false)]
    );
    assert_eq!(
        texts(variants("beta2")),
        vec![("beta2".into(), false), ("β2".into(), false)]
    );
    assert_eq!(texts(variants("Li-Mg")), vec![("Li-Mg".into(), false)]);
    // The excerpt matcher drops the token padding next to punctuation and the ends.
    let located = |q: &str| -> Vec<String> {
        variants(q)
            .iter()
            .map(|v| v.locate_text().into_owned())
            .collect()
    };
    assert_eq!(located("α-Fe₂O₃"), vec!["α-Fe2O3", "alpha-Fe2O3"]);
    assert_eq!(located("ΔG"), vec!["ΔG", "delta G"]);
    assert_eq!(located("(β)"), vec!["(β)", "(beta)"]);
    assert_eq!(located("α phase"), vec!["α phase", "alpha phase"]);
    assert_eq!(greek_letter('ς'), Some(('σ', "sigma")));
    assert_eq!(greek_letter('Ω'), Some(('ω', "omega")));
    assert_eq!(greek_letter('o'), None);
}

/// Pins version 1: any output change here needs a new `VERSION`, migration and rebuild.
#[test]
fn version_one_golden_output() {
    assert_eq!(VERSION, 1);
    assert_eq!(UNICODE_VERSION, "15.1.0");
    let input = "Ｌｉ₆ＰＳ₅Ｃｌ — Li–Mg − α ﬁ µm ｶﾞﾗｽ ①";
    assert_eq!(n(input), "Li6PS5Cl - Li-Mg - α fi μm ガラス 1");
}

/// Checks the tables and algorithm against Python's NFKC for every scalar value plus
/// 200,000 composed sequences. Generate the vectors with
/// `python3 scripts/unicode/generate_nfkc_tables.py --vectors FILE` (same Unicode version
/// as `UNICODE_VERSION`) and run with `CM_NFKC_VECTORS=FILE cargo test -p cm-core --lib
/// matches_reference_vectors -- --ignored`.
#[test]
#[ignore = "needs CM_NFKC_VECTORS generated by scripts/unicode/generate_nfkc_tables.py"]
fn matches_reference_vectors() {
    let path = std::env::var("CM_NFKC_VECTORS").expect("CM_NFKC_VECTORS");
    let data = std::fs::read_to_string(path).unwrap();
    let decode = |field: &str| -> String {
        field
            .split(' ')
            .filter(|h| !h.is_empty())
            .map(|h| char::from_u32(u32::from_str_radix(h, 16).unwrap()).unwrap())
            .collect()
    };
    let mut checked = 0;
    for line in data.lines() {
        let (input, expected) = line.split_once('\t').unwrap();
        let (input, expected) = (decode(input), decode(expected));
        let expected: String = expected
            .chars()
            .map(|c| if DASHES.contains(&c) { '-' } else { c })
            .collect();
        assert_eq!(
            n(&input),
            expected,
            "{:?}",
            input.chars().collect::<Vec<_>>()
        );
        checked += 1;
    }
    assert!(checked > 1_000_000);
}

#[test]
fn nfkc_grows_text_by_at_most_eleven_bytes_per_byte() {
    // Storage estimates a normalization step's size from stored byte lengths with this bound.
    let mut worst = (0usize, 1usize, '\0');
    for c in (0..=0x10FFFF).filter_map(char::from_u32) {
        let mut buf = [0; 4];
        let raw = c.encode_utf8(&mut buf);
        let grown = normalize(raw).len();
        if grown * worst.1 > worst.0 * raw.len() {
            worst = (grown, raw.len(), c);
        }
    }
    assert_eq!(worst, (33, 3, '\u{FDFA}'));
}

#[test]
fn bounded_normalization_stops_at_the_bound() {
    // U+FDFA expands to 33 bytes: only the segments needed to reach the bound are produced.
    let text = "\u{FDFA}".repeat(100_000);
    let out = normalize_bounded(&text, 1000);
    assert!(out.len() <= 1000 && out.len() > 1000 - 4);
    assert!(normalize(&text).starts_with(&out));
    assert_eq!(normalize_bounded("Li₆PS₅Cl", 1000), "Li6PS5Cl");
    assert_eq!(normalize_bounded("Li₆PS₅Cl", 3), "Li6");
    let scanned = scan_text_bounded(&text, 1000);
    assert!(scanned.len() <= 1000 && scan_text(&text).starts_with(&scanned));
    assert_eq!(scan_text_bounded("ＬＩ₆–ΔG", 1000), "li6-δg");
}

#[test]
fn bounded_scan_text_covers_the_whole_indexed_prefix() {
    // Lowercasing `İ` grows it from 2 to 3 bytes: the scan keeps every character of the
    // normalized prefix (here the trailing "xyz") rather than cutting again after lowercasing.
    let text = "\u{337F}".repeat(320) + &"İ".repeat(70) + "xyz";
    let indexed = normalize_bounded(&text, 4000);
    assert!(indexed.ends_with("xyz"));
    let scanned = scan_text_bounded(&text, 4000);
    assert!(scanned.len() > 4000 && scanned.len() <= 4000 * 3 / 2);
    assert!(scanned.ends_with("xyz"));
    assert_eq!(scanned, scan_text(&indexed));
}

#[test]
fn lowercasing_grows_a_scalar_by_at_most_half() {
    let worst = (0..=0x10FFFFu32)
        .filter_map(char::from_u32)
        .map(|c| {
            (
                c.to_lowercase().map(char::len_utf8).sum::<usize>(),
                c.len_utf8(),
            )
        })
        .filter(|(lower, len)| lower * 2 > len * 3)
        .count();
    assert_eq!(worst, 0);
}
