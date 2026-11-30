//! #91 SQL functions over `cm_core::search::normalize`. The version-1 projection triggers
//! and the `search_documents_v1` content view call `cm_search_normalize_v1`; the short-term
//! scan compares `cm_search_scan_v1`. Both are deterministic, so FTS5 'delete' and
//! integrity-check recompute exactly what was indexed. Every library connection opened by
//! cm_storage registers them before migrations run.
use cm_core::search::normalize;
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

/// Registers the search normalization functions on `db`. A connection without them cannot
/// write anything that changes the search projection once the version-1 index is active.
pub fn register_search_functions(db: &Connection) -> rusqlite::Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8
        | FunctionFlags::SQLITE_DETERMINISTIC
        | FunctionFlags::SQLITE_INNOCUOUS;
    db.create_scalar_function("cm_search_normalize_v1", 1, flags, |ctx| {
        text_function(ctx, |text| normalize::normalize(text).into_owned())
    })?;
    db.create_scalar_function("cm_search_scan_v1", 1, flags, |ctx| {
        text_function(ctx, normalize::scan_text)
    })
}
