//! #91 SQL functions over `cm_core::search::normalize`. The version-1 projection triggers
//! and the `search_documents_v1` content view call `cm_search_normalize_v1`; the short-term
//! scan compares `cm_search_scan_v1`. Both are deterministic, so FTS5 'delete' and
//! integrity-check recompute exactly what was indexed. Every library connection opened by
//! cm_storage registers them before migrations run.
use cm_core::search::{extraction::MAX_CHARS_PER_PAGE, normalize};
use rusqlite::{
    Connection,
    functions::{Context, FunctionFlags},
    types::{Value, ValueRef},
};

/// Applies `f` to a TEXT argument; NULL and other types pass through unchanged.
fn text_function(ctx: &Context<'_>, f: fn(&str) -> String) -> rusqlite::Result<Value> {
    Ok(match ctx.get_raw(0) {
        ValueRef::Text(bytes) => Value::Text(f(std::str::from_utf8(bytes)
            .map_err(|e| rusqlite::Error::UserFunctionError(Box::new(e)))?)),
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => Value::Integer(i),
        ValueRef::Real(r) => Value::Real(r),
        ValueRef::Blob(b) => Value::Blob(b.to_vec()),
    })
}

/// Upper bound, in UTF-8 bytes, of the normalized text one indexed field contributes to each
/// FTS index: the largest raw page the extractor accepts (`MAX_CHARS_PER_PAGE` scalars of at
/// most 4 bytes). NFKC can expand one scalar into many (U+FDFA into 18), so without it an
/// accepted page could grow an order of magnitude in both indexes; text past the bound is not
/// indexed. Deterministic, so FTS 'delete' recomputes exactly what was inserted.
pub const MAX_INDEXED_BYTES: usize = 4 * MAX_CHARS_PER_PAGE as usize;

/// `normalize`, cut at the last character boundary within `MAX_INDEXED_BYTES`.
fn indexed_text(text: &str) -> String {
    bounded(normalize::normalize(text).into_owned())
}

/// `normalize::scan_text` under the same bound: the short-term scan materializes this for
/// every row of a chunk, so a row costs no more than the raw text of a maximal page (as the
/// version-0 `lower()` scan already did), whatever NFKC expands.
fn scan_text(text: &str) -> String {
    bounded(normalize::scan_text(text))
}

fn bounded(mut out: String) -> String {
    if out.len() > MAX_INDEXED_BYTES {
        let mut end = MAX_INDEXED_BYTES;
        while !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
    }
    out
}

/// Registers the search normalization functions on `db`. A connection without them cannot
/// write anything that changes the search projection once the version-1 index is active.
pub fn register_search_functions(db: &Connection) -> rusqlite::Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8
        | FunctionFlags::SQLITE_DETERMINISTIC
        | FunctionFlags::SQLITE_INNOCUOUS;
    db.create_scalar_function("cm_search_normalize_v1", 1, flags, |ctx| {
        text_function(ctx, indexed_text)
    })?;
    db.create_scalar_function("cm_search_scan_v1", 1, flags, |ctx| {
        text_function(ctx, scan_text)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_text_is_bounded_after_expansion() {
        // U+FDFA is 3 bytes and expands to 18 scalars (33 bytes) under NFKC.
        let page = "\u{FDFA}".repeat(MAX_CHARS_PER_PAGE as usize);
        assert!(normalize::normalize(&page).len() > 10 * MAX_INDEXED_BYTES / 4);
        let indexed = indexed_text(&page);
        assert!(indexed.len() <= MAX_INDEXED_BYTES);
        assert!(indexed.len() > MAX_INDEXED_BYTES - 4);
        assert_eq!(indexed_text("Li₆PS₅Cl"), "Li6PS5Cl");
        // Through SQLite as the triggers call it.
        let db = Connection::open_in_memory().unwrap();
        register_search_functions(&db).unwrap();
        let len: i64 = db
            .query_row(
                "SELECT length(CAST(cm_search_normalize_v1(?1) AS BLOB))",
                [&page],
                |r| r.get(0),
            )
            .unwrap();
        assert!(len as usize <= MAX_INDEXED_BYTES);
        // The short-term scan folds rows under the same bound.
        let scanned = scan_text(&page);
        assert!(scanned.len() <= MAX_INDEXED_BYTES && scanned.len() > MAX_INDEXED_BYTES - 4);
        assert_eq!(scan_text("ＬＩ₆–ΔG"), "li6-δg");
        let len: i64 = db
            .query_row(
                "SELECT length(CAST(cm_search_scan_v1(?1) AS BLOB))",
                [&page],
                |r| r.get(0),
            )
            .unwrap();
        assert!(len as usize <= MAX_INDEXED_BYTES);
    }
}
