//! Search text normalization (#91), applied identically to indexed text and to queries.
//!
//! Version 1 (`VERSION`), in this order:
//! 1. Unicode NFKC (`tables`, generated from the Unicode version in `UNICODE_VERSION`):
//!    full-width/half-width forms, super/subscript digits (`Li₆PS₅Cl` → `Li6PS5Cl`),
//!    ligatures, the micro sign, Greek symbol variants (`ϕ` → `φ`) and canonical
//!    composition (decomposed dakuten, combining accents).
//! 2. Dashes: every character of `DASHES` becomes ASCII `-` (en/em dash, minus sign,
//!    hyphen variants, …). Japanese wave/double-hyphen marks are not dashes here.
//!
//! The result is idempotent (`normalize(normalize(x)) == normalize(x)`). Case and Latin
//! diacritics are left to the FTS tokenizers (unicode61 folds both, trigram folds case).
//!
//! Greek letters stay letters in the index. A query is expanded instead (`variants`): a
//! Greek name typed as a whole ASCII word (`alpha`) also searches the letter (`α`), and a
//! Greek letter also searches its name as a token (`alpha`, unicode61 only, so the name is
//! not matched inside other words such as `metal` for `eta`).
//!
//! Every normalized piece keeps the original byte range it came from (`segments`), so
//! snippets and highlights over normalized text map back to the original text.
mod tables;

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    ops::Range,
    sync::OnceLock,
};

/// Version of this normalization, stored with the index
/// (`search_index_state.normalization`). Any change of the output for any input needs a
/// new version, a migration and an index rebuild (docs/ADR/search-normalization.md).
pub const VERSION: u32 = 1;
/// Unicode version of the NFKC tables.
pub const UNICODE_VERSION: &str = tables::UNICODE_VERSION;

/// Characters that become ASCII `-` after NFKC: Unicode dash punctuation (Pd) except the
/// Japanese wave dash, wavy dash and katakana-hiragana double hyphen, plus the minus sign
/// and the modifier letter minus. The soft hyphen (invisible) is not a dash here.
pub const DASHES: &[char] = &[
    '\u{02D7}',  // modifier letter minus sign
    '\u{058A}',  // Armenian hyphen
    '\u{05BE}',  // Hebrew punctuation maqaf
    '\u{1400}',  // Canadian syllabics hyphen
    '\u{1806}',  // Mongolian todo soft hyphen
    '\u{2010}',  // hyphen
    '\u{2011}',  // non-breaking hyphen
    '\u{2012}',  // figure dash
    '\u{2013}',  // en dash
    '\u{2014}',  // em dash
    '\u{2015}',  // horizontal bar
    '\u{2212}',  // minus sign
    '\u{2E17}',  // double oblique hyphen
    '\u{2E1A}',  // hyphen with diaeresis
    '\u{2E3A}',  // two-em dash
    '\u{2E3B}',  // three-em dash
    '\u{2E40}',  // double hyphen
    '\u{2E5D}',  // oblique hyphen
    '\u{FE31}',  // presentation form for vertical em dash
    '\u{FE32}',  // presentation form for vertical en dash
    '\u{FE58}',  // small em dash
    '\u{FE63}',  // small hyphen-minus
    '\u{FF0D}',  // full-width hyphen-minus
    '\u{10EAD}', // Yezidi hyphenation mark
];

/// Lowercase Greek letters and their English names (query expansion).
pub const GREEK: [(char, &str); 24] = [
    ('α', "alpha"),
    ('β', "beta"),
    ('γ', "gamma"),
    ('δ', "delta"),
    ('ε', "epsilon"),
    ('ζ', "zeta"),
    ('η', "eta"),
    ('θ', "theta"),
    ('ι', "iota"),
    ('κ', "kappa"),
    ('λ', "lambda"),
    ('μ', "mu"),
    ('ν', "nu"),
    ('ξ', "xi"),
    ('ο', "omicron"),
    ('π', "pi"),
    ('ρ', "rho"),
    ('σ', "sigma"),
    ('τ', "tau"),
    ('υ', "upsilon"),
    ('φ', "phi"),
    ('χ', "chi"),
    ('ψ', "psi"),
    ('ω', "omega"),
];

struct Tables {
    decomposition: HashMap<char, Box<[char]>>,
    /// `(first, last, class)`, sorted, non-overlapping.
    classes: Vec<(u32, u32, u8)>,
    composition: HashMap<(char, char), char>,
    /// Characters that can be the second of a composition (never start a segment).
    seconds: HashSet<char>,
}

fn hex(value: &str) -> u32 {
    u32::from_str_radix(value, 16).expect("generated table")
}
fn scalar(value: &str) -> char {
    char::from_u32(hex(value)).expect("generated table")
}
fn entries(table: &'static str) -> impl Iterator<Item = (&'static str, &'static str)> {
    table
        .split(';')
        .filter(|e| !e.is_empty())
        .map(|e| e.split_once(':').expect("generated table"))
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let decomposition = entries(tables::DECOMPOSITION)
            .map(|(code, mapping)| (scalar(code), mapping.split(' ').map(scalar).collect()))
            .collect();
        let classes = entries(tables::COMBINING_CLASS)
            .map(|(range, class)| {
                let (first, last) = range.split_once('-').expect("generated table");
                (hex(first), hex(last), hex(class) as u8)
            })
            .collect();
        let composition: HashMap<(char, char), char> = entries(tables::COMPOSITION)
            .map(|(pair, composite)| {
                let (a, b) = pair.split_once(' ').expect("generated table");
                ((scalar(a), scalar(b)), scalar(composite))
            })
            .collect();
        let seconds = composition
            .keys()
            .map(|(_, b)| *b)
            .chain((V_BASE..V_BASE + V_COUNT).filter_map(char::from_u32))
            .chain((T_BASE + 1..T_BASE + T_COUNT).filter_map(char::from_u32))
            .collect();
        Tables {
            decomposition,
            classes,
            composition,
            seconds,
        }
    })
}

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT;
const S_COUNT: u32 = L_COUNT * N_COUNT;

fn hangul(c: char) -> Option<u32> {
    (c as u32)
        .checked_sub(S_BASE)
        .filter(|index| *index < S_COUNT)
}

fn decompose(c: char, out: &mut Vec<char>) {
    if c.is_ascii() {
        out.push(c);
    } else if let Some(index) = hangul(c) {
        let chars = [
            L_BASE + index / N_COUNT,
            V_BASE + (index % N_COUNT) / T_COUNT,
            T_BASE + index % T_COUNT,
        ];
        let len = if index % T_COUNT == 0 { 2 } else { 3 };
        out.extend(chars[..len].iter().filter_map(|c| char::from_u32(*c)));
    } else if let Some(mapping) = tables().decomposition.get(&c) {
        out.extend_from_slice(mapping);
    } else {
        out.push(c);
    }
}

fn class(c: char) -> u8 {
    if c.is_ascii() {
        return 0;
    }
    let classes = &tables().classes;
    let code = c as u32;
    let at = classes.partition_point(|(_, last, _)| *last < code);
    classes
        .get(at)
        .filter(|(first, _, _)| *first <= code)
        .map_or(0, |(_, _, class)| *class)
}

fn compose_pair(a: char, b: char) -> Option<char> {
    let (a32, b32) = (a as u32, b as u32);
    if (L_BASE..L_BASE + L_COUNT).contains(&a32) && (V_BASE..V_BASE + V_COUNT).contains(&b32) {
        return char::from_u32(S_BASE + ((a32 - L_BASE) * V_COUNT + (b32 - V_BASE)) * T_COUNT);
    }
    if let Some(index) = hangul(a)
        && index % T_COUNT == 0
        && (T_BASE + 1..T_BASE + T_COUNT).contains(&b32)
    {
        return char::from_u32(a32 + (b32 - T_BASE));
    }
    tables().composition.get(&(a, b)).copied()
}

/// A segment may start at `c`: nothing before `c` can reorder or compose with it, so NFKC
/// of the concatenation equals the concatenation of the segments' NFKC.
fn starts_segment(c: char) -> bool {
    if c.is_ascii() || hangul(c).is_some() {
        return true;
    }
    let tables = tables();
    let first = tables.decomposition.get(&c).map_or(c, |mapping| mapping[0]);
    class(first) == 0 && !tables.seconds.contains(&first)
}

/// NFKC of one segment (canonical ordering, then canonical composition), then `DASHES`.
fn normalize_segment(segment: &str, out: &mut String) {
    let mut chars = Vec::with_capacity(segment.len());
    for c in segment.chars() {
        decompose(c, &mut chars);
    }
    // Canonical ordering: stable sort of every run of non-starters by class.
    let mut start = 0;
    while start < chars.len() {
        if class(chars[start]) == 0 {
            start += 1;
            continue;
        }
        let end = (start..chars.len())
            .find(|i| class(chars[*i]) == 0)
            .unwrap_or(chars.len());
        chars[start..end].sort_by_key(|c| class(*c));
        start = end;
    }
    // Canonical composition (UAX #15).
    let mut composed: Vec<char> = Vec::with_capacity(chars.len());
    let mut starter: Option<usize> = None;
    let mut last_class: u16 = 0;
    for c in chars {
        let c_class = u16::from(class(c));
        if let Some(at) = starter
            && (last_class < c_class || last_class == 0)
            && let Some(composite) = compose_pair(composed[at], c)
        {
            composed[at] = composite;
            continue;
        }
        if c_class == 0 {
            starter = Some(composed.len());
        } else if starter.is_none() {
            // A leading non-starter blocks everything after it until the next starter.
            last_class = 256;
            composed.push(c);
            continue;
        }
        last_class = c_class;
        composed.push(c);
    }
    out.extend(
        composed
            .into_iter()
            .map(|c| if DASHES.contains(&c) { '-' } else { c }),
    );
}

/// Calls `visit(original byte range, normalized text)` for consecutive segments of `text`
/// (a segment is one character plus whatever can combine with it). The concatenation of
/// the normalized texts is `normalize(text)`.
pub fn segments(text: &str, mut visit: impl FnMut(Range<usize>, &str)) {
    segments_while(text, |range, piece| {
        visit(range, piece);
        true
    });
}

/// `segments`, stopping as soon as `visit` returns false (no later segment is normalized).
pub fn segments_while(text: &str, mut visit: impl FnMut(Range<usize>, &str) -> bool) {
    let mut buffer = String::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        let mut end = start + c.len_utf8();
        while let Some((at, next)) = chars.peek().copied() {
            if starts_segment(next) {
                break;
            }
            end = at + next.len_utf8();
            chars.next();
        }
        let segment = &text[start..end];
        if c.is_ascii() && end == start + 1 {
            if !visit(start..end, segment) {
                return;
            }
            continue;
        }
        buffer.clear();
        normalize_segment(segment, &mut buffer);
        if !visit(start..end, &buffer) {
            return;
        }
    }
}

/// The search normalization of `text` (see the module documentation).
pub fn normalize(text: &str) -> Cow<'_, str> {
    if text.is_ascii() {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    segments(text, |_, piece| out.push_str(piece));
    if out == text {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(out)
    }
}

/// `normalize`, stopping once the output reaches `max_bytes` (cut at the last character
/// boundary within it): no segment after the bound is normalized or allocated.
pub fn normalize_bounded(text: &str, max_bytes: usize) -> String {
    let mut out = String::with_capacity(text.len().min(max_bytes));
    segments_while(text, |_, piece| {
        out.push_str(piece);
        out.len() < max_bytes
    });
    truncate_at_boundary(&mut out, max_bytes);
    out
}

/// `scan_text` of the same prefix `normalize_bounded` keeps: the bound applies to the
/// normalized text only, so the scan covers exactly what the indexes cover. Lowercasing then
/// grows it by at most half (`İ` is 2 bytes and lowercases to the 3 bytes of `i̇`; no
/// scalar's lowercase is longer relative to it), so the result stays within `max_bytes * 3 / 2`.
pub fn scan_text_bounded(text: &str, max_bytes: usize) -> String {
    let normalized = normalize_bounded(text, max_bytes);
    if normalized.is_ascii() {
        return normalized.to_ascii_lowercase();
    }
    normalized.chars().flat_map(char::to_lowercase).collect()
}

fn truncate_at_boundary(text: &mut String, max_bytes: usize) {
    if text.len() > max_bytes {
        let mut end = max_bytes;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
}

/// Text compared by the short-term literal scan: `normalize`, then the Unicode lowercase
/// of every character (context-free, so `Σ` and `σ` compare equal everywhere).
pub fn scan_text(text: &str) -> String {
    let normalized = normalize(text);
    if normalized.is_ascii() {
        return normalized.to_ascii_lowercase();
    }
    normalized.chars().flat_map(char::to_lowercase).collect()
}

/// The Greek letter (lowercase) of `c`, if it is one of `GREEK` in either case or the final
/// sigma.
pub fn greek_letter(c: char) -> Option<(char, &'static str)> {
    let lower = match c {
        'ς' => 'σ',
        'Α'..='Ω' => c.to_lowercase().next()?,
        _ => c,
    };
    GREEK.iter().find(|(letter, _)| *letter == lower).copied()
}

/// One way of searching a query term or phrase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    /// Normalized text.
    pub text: String,
    /// Only matched as unicode61 tokens (Greek names spelled out for letters), never as a
    /// substring.
    pub words_only: bool,
}

impl Variant {
    /// The text the literal excerpt/highlight matcher looks for. A `words_only` variant
    /// pads each spelled-out Greek name with spaces so FTS sees separate tokens; in the
    /// document the name may touch punctuation ("Alpha-Fe2O3" for `α-Fe₂O₃`), so a space is
    /// kept only between two letters or digits and dropped elsewhere.
    pub fn locate_text(&self) -> Cow<'_, str> {
        if !self.words_only {
            return Cow::Borrowed(&self.text);
        }
        let chars: Vec<char> = self.text.chars().collect();
        let mut out = String::with_capacity(self.text.len());
        let mut i = 0;
        while i < chars.len() {
            if chars[i].is_whitespace() {
                let end = chars[i..]
                    .iter()
                    .position(|c| !c.is_whitespace())
                    .map_or(chars.len(), |n| i + n);
                let before = out.chars().next_back();
                let after = chars.get(end).copied();
                if before.is_some_and(char::is_alphanumeric)
                    && after.is_some_and(char::is_alphanumeric)
                {
                    out.push(' ');
                }
                i = end;
            } else {
                out.push(chars[i]);
                i += 1;
            }
        }
        Cow::Owned(out)
    }
}

/// How a (normalized) query term or phrase is searched: the text itself; with Greek names
/// typed as whole ASCII words replaced by their letters; and, when it contains Greek
/// letters, with each letter spelled as a separate name token (`words_only`).
pub fn variants(text: &str) -> Vec<Variant> {
    let text = normalize(text).into_owned();
    let mut out = vec![Variant {
        text: text.clone(),
        words_only: false,
    }];
    let letters = names_to_letters(&text);
    if letters != text {
        out.push(Variant {
            text: letters,
            words_only: false,
        });
    }
    if text.chars().any(|c| greek_letter(c).is_some()) {
        let mut names = String::with_capacity(text.len() * 2);
        for c in text.chars() {
            match greek_letter(c) {
                Some((_, name)) => {
                    names.push(' ');
                    names.push_str(name);
                    names.push(' ');
                }
                None => names.push(c),
            }
        }
        out.push(Variant {
            text: names,
            words_only: true,
        });
    }
    out
}

/// Replaces every maximal run of ASCII letters that is a Greek name (any case) by its
/// letter.
fn names_to_letters(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| c.is_ascii_alphabetic()) {
        out.push_str(&rest[..start]);
        let run = &rest[start..];
        let len = run
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(run.len());
        let word = &run[..len];
        match GREEK
            .iter()
            .find(|(_, name)| name.eq_ignore_ascii_case(word))
        {
            Some((letter, _)) => out.push(*letter),
            None => out.push_str(word),
        }
        rest = &run[len..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests;
