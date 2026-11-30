//! Match normalization for snippets, highlights and `matched_fields` (#18).
//!
//! The FTS indexes match through the unicode61 tokenizer (`remove_diacritics 1`), which
//! ignores case, Latin diacritics and how tokens are separated, so a phrase may span a PDF
//! line break ("solid\r\nelectrolyte") or match "Müller" for "muller". Locating the match for
//! the excerpt uses the same approximation: lowercase, Latin letters without their
//! diacritics (precomposed or combining marks) and every run of whitespace/control
//! characters as one space. Each folded character keeps the byte range of the original text
//! it came from, so a folded match maps back to exact original offsets.
//!
//! With the #91 normalization (`normalized = true`, an index built with
//! `normalize::VERSION`) the text is first normalized segment by segment (NFKC, dashes):
//! every folded character keeps the original range of its whole segment, so a match of
//! `li6` covers the original `Li₆` and one of `ガ` the original `ｶﾞ`.
use super::extraction::MAX_CHARS_PER_PAGE;
use super::normalize;
use std::{collections::HashMap, sync::OnceLock};

/// Lowercase precomposed Latin letters (U+00C0..U+024F, U+1E00..U+1EFF) whose canonical
/// decomposition is an ASCII letter plus combining marks, as (letter, base) pairs.
const LATIN: &str = "\
    àaáaâaãaäaåaçcèeéeêeëeìiíiîiïiñnòoóoôoõo\
    öoùuúuûuüuýyÿyāaăaąaćcĉcċcčcďdēeĕeėeęeěe\
    ĝgğgġgģgĥhĩiīiĭiįiĵjķkĺlļlľlńnņnňnōoŏoőo\
    ŕrŗrřrśsŝsşsšsţtťtũuūuŭuůuűuųuŵwŷyźzżzžz\
    ơoưuǎaǐiǒoǔuǖuǘuǚuǜuǟaǡaǧgǩkǫoǭoǰjǵgǹnǻa\
    ȁaȃaȅeȇeȉiȋiȍoȏoȑrȓrȕuȗușsțtȟhȧaȩeȫoȭoȯo\
    ȱoȳyḁaḃbḅbḇbḉcḋdḍdḏdḑdḓdḕeḗeḙeḛeḝeḟfḡgḣh\
    ḥhḧhḩhḫhḭiḯiḱkḳkḵkḷlḹlḻlḽlḿmṁmṃmṅnṇnṉnṋn\
    ṍoṏoṑoṓoṕpṗpṙrṛrṝrṟrṡsṣsṥsṧsṩsṫtṭtṯtṱtṳu\
    ṵuṷuṹuṻuṽvṿvẁwẃwẅwẇwẉwẋxẍxẏyẑzẓzẕzẖhẗtẘw\
    ẙyạaảaấaầaẩaẫaậaắaằaẳaẵaặaẹeẻeẽeếeềeểeễe\
    ệeỉiịiọoỏoốoồoổoỗoộoớoờoởoỡoợoụuủuứuừuửu\
    ữuựuỳyỵyỷyỹy\
";

fn latin() -> &'static HashMap<char, char> {
    static TABLE: OnceLock<HashMap<char, char>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let chars: Vec<char> = LATIN.chars().collect();
        chars
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[c, b]| (*c, *b))
            .collect()
    })
}

/// Combining marks that unicode61 drops with `remove_diacritics`.
fn combining(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036F}'
        | '\u{1AB0}'..='\u{1AFF}'
        | '\u{1DC0}'..='\u{1DFF}'
        | '\u{20D0}'..='\u{20FF}'
        | '\u{FE20}'..='\u{FE2F}')
}
fn base(c: char) -> char {
    if c.is_ascii() {
        c
    } else {
        latin().get(&c).copied().unwrap_or(c)
    }
}

/// Folded text with, per folded character, `(folded byte start, original byte start,
/// original byte end)`.
pub(crate) struct Folded {
    pub text: String,
    spans: Vec<(usize, usize, usize)>,
}
impl Folded {
    /// Original byte range of the folded byte range `start..end` (character boundaries).
    fn original(&self, start: usize, end: usize) -> (usize, usize) {
        let first = self.spans.partition_point(|s| s.0 < start);
        let last = self.spans.partition_point(|s| s.0 < end) - 1;
        (self.spans[first].1, self.spans[last].2)
    }
    /// Original byte ranges of every (non-overlapping) occurrence of each folded needle,
    /// at most `max` in total.
    #[cfg(test)]
    pub fn find_all(&self, needles: &[String], max: usize) -> Vec<(usize, usize)> {
        let needles: Vec<(&str, bool)> = needles.iter().map(|n| (n.as_str(), false)).collect();
        self.find_bounded(&needles, max)
    }
    /// `find_all` for `(needle, words)` pairs: a `words` needle only matches as whole
    /// unicode61-like tokens (no letter or digit right before or after it), as FTS matched
    /// it (a Greek name spelled out for a letter, `eta`, is not the end of `metal`).
    pub fn find_bounded(&self, needles: &[(&str, bool)], max: usize) -> Vec<(usize, usize)> {
        let mut found = Vec::new();
        for (needle, words) in needles.iter().filter(|(n, _)| !n.is_empty()) {
            let mut from = 0;
            while let Some(at) = self.text[from..].find(needle) {
                let start = from + at;
                let end = start + needle.len();
                if !words || self.bounded(start, end) {
                    found.push(self.original(start, end));
                    if found.len() >= max {
                        return found;
                    }
                    from = end;
                } else {
                    from = start + self.text[start..].chars().next().map_or(1, char::len_utf8);
                }
            }
        }
        found
    }
    /// Whether any `(needle, words)` pair occurs (see `find_bounded`).
    pub fn contains(&self, needles: &[(&str, bool)]) -> bool {
        !self.find_bounded(needles, 1).is_empty()
    }
    fn bounded(&self, start: usize, end: usize) -> bool {
        !self.text[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
            && !self.text[end..]
                .chars()
                .next()
                .is_some_and(char::is_alphanumeric)
    }
}

/// Normalized text (UTF-8 bytes, before folding) kept per field: the size of the largest
/// raw page the extractor accepts, the same cut the search indexes apply (#91,
/// `normalize::normalize_bounded`). NFKC can expand a scalar many times over (U+FDFA into
/// 18), so folding stops there rather than materializing the whole expansion; matches past
/// it are not located (the indexes do not hold that text either). Counting before folding
/// (whitespace runs, dropped marks) keeps the cut at exactly the indexed character.
pub(crate) const MAX_FOLDED_BYTES: usize = 4 * MAX_CHARS_PER_PAGE as usize;

pub(crate) fn fold(text: &str, normalized: bool) -> Folded {
    let mut out = Folded {
        text: String::with_capacity(text.len().min(MAX_FOLDED_BYTES)),
        spans: Vec::with_capacity(text.len().min(MAX_FOLDED_BYTES)),
    };
    let mut in_space = false;
    let mut consumed = 0;
    // Folds one piece; false once the bound is reached (the caller stops).
    let mut push = |at: usize, end: usize, piece: &str| -> bool {
        for c in piece.chars() {
            if consumed + c.len_utf8() > MAX_FOLDED_BYTES {
                return false;
            }
            consumed += c.len_utf8();
            if c.is_whitespace() || c.is_control() {
                if in_space {
                    if let Some(last) = out.spans.last_mut() {
                        last.2 = end;
                    }
                } else {
                    out.spans.push((out.text.len(), at, end));
                    out.text.push(' ');
                    in_space = true;
                }
                continue;
            }
            if combining(c) {
                // Dropped, but a highlight of the preceding letter covers it.
                if let Some(last) = out.spans.last_mut() {
                    last.2 = end;
                }
                continue;
            }
            in_space = false;
            for lower in c.to_lowercase().filter(|l| !combining(*l)) {
                out.spans.push((out.text.len(), at, end));
                out.text.push(base(lower));
            }
        }
        consumed < MAX_FOLDED_BYTES
    };
    if normalized {
        normalize::segments_while(text, |range, piece| push(range.start, range.end, piece));
    } else {
        for (at, c) in text.char_indices() {
            if !push(at, at + c.len_utf8(), c.encode_utf8(&mut [0; 4])) {
                break;
            }
        }
    }
    out
}

/// A query term/phrase folded the same way; surrounding whitespace is not part of a match.
pub(crate) fn fold_needle(needle: &str, normalized: bool) -> String {
    fold(needle.trim(), normalized).text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_case_diacritics_and_whitespace_runs_with_original_offsets() {
        let text = "Solid\r\n  ELECTROLYTE by Mu\u{0308}ller and Müller";
        let folded = fold(text, false);
        assert_eq!(folded.text, "solid electrolyte by muller and muller");
        let found = folded.find_all(&[fold_needle("solid electrolyte", false)], 10);
        assert_eq!(found, vec![(0, 20)]);
        assert_eq!(&text[0..20], "Solid\r\n  ELECTROLYTE");
        let names: Vec<&str> = folded
            .find_all(&[fold_needle("MULLER", false)], 10)
            .into_iter()
            .map(|(s, e)| &text[s..e])
            .collect();
        assert_eq!(names, vec!["Mu\u{0308}ller", "Müller"]);
        assert_eq!(fold_needle(" 電池 ", false), "電池");
        // The same holds with the #91 normalization.
        assert_eq!(fold(text, true).text, folded.text);
    }

    #[test]
    fn normalized_matches_map_back_to_the_original_variant_text() {
        let text = "Li₆PS₅Cl, Li–Mg, ＬＩＴＨＩＵＭ, ｶﾞﾗｽ, α-Fe₂O₃ and cafe\u{0301}";
        let folded = fold(text, true);
        assert_eq!(
            folded.text,
            "li6ps5cl, li-mg, lithium, ガラス, α-fe2o3 and cafe"
        );
        let found = |needle: &str| -> Vec<&str> {
            folded
                .find_all(&[fold_needle(needle, true)], 10)
                .into_iter()
                .map(|(s, e)| &text[s..e])
                .collect()
        };
        assert_eq!(found("Li6PS5Cl"), vec!["Li₆PS₅Cl"]);
        assert_eq!(found("Li6"), vec!["Li₆"]);
        assert_eq!(found("li-mg"), vec!["Li–Mg"]);
        assert_eq!(found("lithium"), vec!["ＬＩＴＨＩＵＭ"]);
        assert_eq!(found("ガラス"), vec!["ｶﾞﾗｽ"]);
        assert_eq!(found("α-Fe₂O₃"), vec!["α-Fe₂O₃"]);
        assert_eq!(found("café"), vec!["cafe\u{0301}"]);
        // Whole-token needles skip occurrences inside a longer word.
        let words = |needle: &str| -> Vec<&str> {
            let needle = fold_needle(needle, true);
            folded
                .find_bounded(&[(needle.as_str(), true)], 10)
                .into_iter()
                .map(|(s, e)| &text[s..e])
                .collect()
        };
        assert_eq!(words("Li-Mg"), vec!["Li–Mg"]);
        assert!(words("thium").is_empty());
        let metal = fold("Metal with eta-phase", true);
        assert_eq!(metal.find_bounded(&[("eta", true)], 10), vec![(11, 14)]);
        assert_eq!(metal.find_bounded(&[("eta", false)], 10).len(), 2);
        // Without the normalization (index not rebuilt yet) the variants stay distinct.
        assert!(
            fold(text, false)
                .find_all(&[fold_needle("Li6", false)], 10)
                .is_empty()
        );
    }

    #[test]
    fn folding_stops_at_the_indexed_size() {
        // U+FDFA (3 bytes) expands to 18 scalars: a maximal page would fold to ~3.3 MB.
        let page = "\u{FDFA}".repeat(MAX_CHARS_PER_PAGE as usize);
        let folded = fold(&page, true);
        assert!(folded.text.len() <= MAX_FOLDED_BYTES);
        // The cut is where the indexes cut: a needle past the indexed prefix is not found,
        // even when folding (whitespace runs) makes the folded text shorter.
        let spaced = format!("{}{}needle", "㍿".repeat(32_000), " ".repeat(20_000));
        assert!(!normalize::normalize_bounded(&spaced, MAX_FOLDED_BYTES).contains("needle"));
        assert!(!fold(&spaced, true).contains(&[("needle", false)]));
        let early = format!("{}{}needle", "㍿".repeat(100), " ".repeat(200));
        assert!(fold(&early, true).contains(&[("needle", false)]));
        // Raw text of the same bound is still folded whole.
        let plain = "a".repeat(MAX_FOLDED_BYTES - 1);
        assert_eq!(fold(&plain, true).text.len(), MAX_FOLDED_BYTES - 1);
        assert_eq!(fold(&plain, false).text.len(), MAX_FOLDED_BYTES - 1);
        // Matches inside the folded prefix map back to the original text.
        let text = format!("Li₆ {page}");
        let found = fold(&text, true).find_bounded(&[("li6", false)], 4);
        assert_eq!(found, vec![(0, 5)]);
    }
}
