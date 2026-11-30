//! Recovery for a damaged/out-of-sync search index: verify, then rebuild the projection
//! and both FTS indexes from the authoritative source tables in one transaction.
//! Source tables (papers, contributors, tags, annotations, fulltext_pages) are only read.
//!
//! #91 normalization migration: a library indexed before #91 (`normalization = 0`) is
//! brought to `normalize::VERSION` by `normalize_batch`, a bounded, resumable step that
//! copies the next projection rows (ascending id) into the version-1 indexes and records
//! `normalized_through` in the same transaction; the last step switches searches to the
//! version-1 indexes and empties the #18 ones. A full `rebuild` always produces the
//! current version.
use super::{SqliteSearch, functions::MAX_INDEXED_BYTES};
use crate::{
    StorageError,
    error::{SqlFault, sql_fault},
};
use cm_core::{ServiceError, search::normalize};
use rusqlite::{TransactionBehavior, params};

/// `normalized_through` of a complete version-1 index.
const COMPLETE: i64 = i64::MAX;
/// Normalized text (bytes, all fields) one normalization step copies into each version-1
/// index, beyond its first row. A row is at most a few maximal pages of text, so a step's
/// write lock stays well under the 5 s busy timeout even when every page is near the
/// extractor's limit (a 1,000-row step of such pages would hold it for tens of seconds).
pub const NORMALIZE_BATCH_BYTES: i64 = 8 << 20;

/// Upper bound of the normalized size of a field of `raw` bytes: NFKC grows text by at most
/// 11 bytes per input byte (U+FDFA, 3 bytes, becomes 33; no scalar of Unicode 15.1 expands
/// more), and the index function caps a field at `MAX_INDEXED_BYTES`.
fn normalized_estimate(raw: i64) -> i64 {
    raw.saturating_mul(11).min(MAX_INDEXED_BYTES as i64)
}
const WORDS_V1: &str = "search_fts_words_v1";
const TRIGRAM_V1: &str = "search_fts_trigram_v1";
const WORDS_V0: &str = "search_fts_words";
const TRIGRAM_V0: &str = "search_fts_trigram";

/// Where a library's search index stands with respect to `normalize::VERSION`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NormalizationProgress {
    /// Version searches use now (0: the #18 indexes over raw text).
    pub active: u32,
    /// `normalize::VERSION`.
    pub target: u32,
    /// Projection documents already in the version-1 indexes.
    pub done: u64,
    /// Projection documents.
    pub total: u64,
}
impl NormalizationProgress {
    pub fn complete(&self) -> bool {
        self.active == self.target
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexHealth {
    /// FTS5 `integrity-check` (index vs. external content) passed for both indexes.
    pub fts_ok: bool,
    /// The projection equals what the source tables produce now.
    pub projection_ok: bool,
    /// Fixed diagnostic (never document text).
    pub detail: Option<String>,
}
impl IndexHealth {
    pub fn ok(&self) -> bool {
        self.fts_ok && self.projection_ok
    }
}

/// The same projection the migration backfills and the triggers maintain.
const REFILL: &str = "
INSERT INTO search_documents(source, source_key, paper_id, title, authors, abstract, journal, tags, identifiers)
SELECT 'paper', paper_id, paper_id, title, authors, abstract, journal, tags, identifiers FROM search_paper_projection;
INSERT INTO search_documents(source, source_key, paper_id, attachment_id, page_index, page_label, notes)
SELECT 'annotation', annotation_id, paper_id, attachment_id, page_index, page_label, notes FROM search_annotation_projection;
INSERT INTO search_documents(source, source_key, paper_id, attachment_id, page_index, page_label, body)
SELECT 'page', CAST(page_id AS TEXT), paper_id, attachment_id, page_index, page_label, body FROM search_page_projection;
";

/// Expected projection rows (source, key, paper, attachment, page, label, 8 fields).
const EXPECTED: &str = "
SELECT 'paper', paper_id, paper_id, NULL, NULL, NULL, title, authors, abstract, journal, tags, identifiers, NULL, NULL FROM search_paper_projection
UNION ALL
SELECT 'annotation', annotation_id, paper_id, attachment_id, page_index, page_label, NULL, NULL, NULL, NULL, NULL, NULL, notes, NULL FROM search_annotation_projection
UNION ALL
SELECT 'page', CAST(page_id AS TEXT), paper_id, attachment_id, page_index, page_label, NULL, NULL, NULL, NULL, NULL, NULL, NULL, body FROM search_page_projection";
const ACTUAL: &str = "SELECT source, source_key, paper_id, attachment_id, page_index, page_label, title, authors, abstract, journal, tags, identifiers, notes, body FROM search_documents";

impl SqliteSearch<'_> {
    /// Checks both FTS indexes against their content and the projection against sources.
    ///
    /// Only real damage is reported as unhealthy: an FTS `integrity-check` that fails with
    /// SQLITE_CORRUPT (or an FTS5 "malformed" report) sets `fts_ok=false`. Lock contention
    /// (BUSY/LOCKED: the check is an INSERT and needs the write lock), an interrupt or any
    /// other error is returned as `Err` (no verdict), so callers never rebuild a healthy
    /// index because the writer was busy. `fault()` tells which it was.
    pub fn verify(&self) -> Result<IndexHealth, ServiceError> {
        let mut fts_ok = true;
        let mut detail = None;
        // The version-1 indexes always hold exactly the rows of their (filtered) content
        // view; the #18 indexes only while they are still the active ones.
        let tables: &[&str] = match self.normalization_progress()?.active {
            0 => &[WORDS_V0, TRIGRAM_V0, WORDS_V1, TRIGRAM_V1],
            _ => &[WORDS_V1, TRIGRAM_V1],
        };
        for table in tables {
            // rank=1: also compare the index with the external content table.
            if let Err(e) = self.connection.execute(
                &format!("INSERT INTO {table}({table}, rank) VALUES ('integrity-check', 1)"),
                [],
            ) {
                if sql_fault(&e) != SqlFault::Corrupt {
                    return Err(self.err(e));
                }
                fts_ok = false;
                detail = Some(format!("{table} integrity-check failed: {}", code(&e)));
            }
        }
        let projection = self.verify_projection()?;
        if detail.is_none() {
            detail = projection.detail;
        }
        Ok(IndexHealth {
            fts_ok,
            projection_ok: projection.projection_ok,
            detail,
        })
    }
    /// Only the projection half of `verify`: a read (no write lock, no FTS integrity-check,
    /// no renormalization of indexed text). The end of the #91 migration uses it: each step
    /// copied rows through the same normalization in one transaction, so a whole-index rank-1
    /// check there would only hold the writer lock for as long as the library is large.
    /// `fts_ok` is reported true (not checked).
    pub fn verify_projection(&self) -> Result<IndexHealth, ServiceError> {
        let mut detail = None;
        // One statement = one read snapshot: both EXCEPT directions and the row counts see
        // the same committed state, so a write committed between them cannot look like drift.
        let projection_ok = match self.connection.query_row(
            &format!(
                "SELECT (SELECT count(*) FROM (SELECT * FROM ({EXPECTED}) EXCEPT SELECT * FROM ({ACTUAL})))
                      + (SELECT count(*) FROM (SELECT * FROM ({ACTUAL}) EXCEPT SELECT * FROM ({EXPECTED}))) = 0
                    AND (SELECT count(*) FROM ({EXPECTED})) = (SELECT count(*) FROM search_documents)"
            ),
            [],
            |r| r.get::<_, bool>(0),
        ) {
            Ok(same) => same,
            Err(e) if sql_fault(&e) == SqlFault::Corrupt => {
                detail.get_or_insert_with(|| format!("search projection unreadable: {}", code(&e)));
                false
            }
            Err(e) => return Err(self.err(e)),
        };
        if !projection_ok && detail.is_none() {
            detail = Some("search projection differs from source tables".into());
        }
        Ok(IndexHealth {
            fts_ok: true,
            projection_ok,
            detail,
        })
    }
    /// Rebuilds the projection and the version-1 FTS indexes (one IMMEDIATE
    /// transaction). The projection triggers are suspended so clearing it issues no per-row
    /// FTS deletes against a possibly damaged index. The result is always at
    /// `normalize::VERSION` (a pending normalization migration completes here) and the #18
    /// indexes are emptied. Returns the number of indexed documents.
    pub fn rebuild(&self) -> Result<u64, StorageError> {
        self.version.set(None);
        let tx =
            rusqlite::Transaction::new_unchecked(self.connection, TransactionBehavior::Immediate)?;
        tx.execute_batch(
            "UPDATE search_index_state SET suspended=1 WHERE id=1; DELETE FROM search_documents;",
        )?;
        tx.execute_batch(REFILL)?;
        tx.execute(
            "UPDATE search_index_state SET suspended=0, generation=generation+1,
                 rebuilt_at=strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                 normalization=?1, normalized_through=?2 WHERE id=1",
            params![normalize::VERSION, COMPLETE],
        )?;
        tx.execute_batch(
            "INSERT INTO search_fts_words_v1(search_fts_words_v1) VALUES ('rebuild');
             INSERT INTO search_fts_trigram_v1(search_fts_trigram_v1) VALUES ('rebuild');
             INSERT INTO search_fts_words(search_fts_words) VALUES ('delete-all');
             INSERT INTO search_fts_trigram(search_fts_trigram) VALUES ('delete-all');",
        )?;
        let count: i64 = tx.query_row("SELECT count(*) FROM search_documents", [], |r| r.get(0))?;
        tx.commit()?;
        Ok(count as u64)
    }
    /// Normalization state of the index (read in the caller's snapshot, never cached).
    pub fn normalization_progress(&self) -> Result<NormalizationProgress, ServiceError> {
        progress_of(self.connection).map_err(|e| self.err(e))
    }
    /// Runs `normalize_batch` steps of `batch` documents until the index is at
    /// `normalize::VERSION`, calling `progress` before every step. When `progress` returns
    /// false the run stops (`Ok(None)`); committed steps stay and a later run resumes after
    /// them. Returns the final state when complete.
    pub fn normalize(
        &self,
        batch: u32,
        mut progress: impl FnMut(NormalizationProgress) -> bool,
    ) -> Result<Option<NormalizationProgress>, StorageError> {
        let mut current = progress_of(self.connection)?;
        while !current.complete() {
            if !progress(current) {
                return Ok(None);
            }
            current = match self.normalize_batch(batch) {
                Ok(next) => next,
                // Out of disk while both index pairs exist: give the space of the partial
                // version-1 indexes back (searches keep the #18 ones) and stop for good, so
                // retries do not fill the disk again and normal writes keep working.
                Err(StorageError::Sqlite(e))
                    if matches!(e.sqlite_error_code(), Some(rusqlite::ErrorCode::DiskFull)) =>
                {
                    self.abandon_normalization()?;
                    return Err(StorageError::Migration(
                        "not enough disk space to migrate the search index; the partial new \
                         index was discarded and searches keep the previous one. Free space, \
                         then retry the search.rebuild job"
                            .into(),
                    ));
                }
                Err(e) => return Err(e),
            };
        }
        Ok(Some(current))
    }
    /// Discards the partial version-1 indexes of an unfinished migration (back to its start;
    /// the #18 indexes stay active and complete).
    fn abandon_normalization(&self) -> Result<(), StorageError> {
        self.version.set(None);
        let tx =
            rusqlite::Transaction::new_unchecked(self.connection, TransactionBehavior::Immediate)?;
        tx.execute_batch(
            "UPDATE search_index_state SET normalized_through=0 WHERE id=1 AND normalization=0;
             INSERT INTO search_fts_words_v1(search_fts_words_v1) VALUES ('delete-all');
             INSERT INTO search_fts_trigram_v1(search_fts_trigram_v1) VALUES ('delete-all');",
        )?;
        tx.commit()?;
        Ok(())
    }
    /// Test support: puts a current library into the state the #91 migration leaves a
    /// library indexed before it (version 0 active, #18 indexes rebuilt from the projection,
    /// version-1 indexes empty), so the migration job can be exercised end to end.
    #[cfg(any(test, feature = "test-support"))]
    pub fn simulate_pre_normalization_index(&self) -> Result<(), StorageError> {
        self.version.set(None);
        let tx =
            rusqlite::Transaction::new_unchecked(self.connection, TransactionBehavior::Immediate)?;
        tx.execute_batch(
            "UPDATE search_index_state SET normalization=0, normalized_through=0 WHERE id=1;
             INSERT INTO search_fts_words_v1(search_fts_words_v1) VALUES ('delete-all');
             INSERT INTO search_fts_trigram_v1(search_fts_trigram_v1) VALUES ('delete-all');
             INSERT INTO search_fts_words(search_fts_words) VALUES ('rebuild');
             INSERT INTO search_fts_trigram(search_fts_trigram) VALUES ('rebuild');",
        )?;
        tx.commit()?;
        Ok(())
    }
    /// One resumable step of the normalization migration (one IMMEDIATE transaction):
    /// copies up to `max_documents` projection rows after `normalized_through` (and, after
    /// the first, no more than `NORMALIZE_BATCH_BYTES` of normalized text) into the
    /// version-1 indexes and advances `normalized_through` to the last of them. When no row
    /// is left, switches searches to version 1 (bumping `generation`) and empties the #18
    /// indexes. Rows written meanwhile are kept in sync by the triggers (those up to
    /// `normalized_through` in the version-1 indexes, all of them in the #18 indexes until
    /// the switch), so an interrupted migration resumes where its last step committed.
    pub fn normalize_batch(
        &self,
        max_documents: u32,
    ) -> Result<NormalizationProgress, StorageError> {
        self.version.set(None);
        let tx =
            rusqlite::Transaction::new_unchecked(self.connection, TransactionBehavior::Immediate)?;
        let (active, through): (u32, i64) = tx.query_row(
            "SELECT normalization, normalized_through FROM search_index_state WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if active != normalize::VERSION {
            // At most `max_documents` rows and an estimated `NORMALIZE_BATCH_BYTES` of
            // normalized text (always at least one row), so one step's write lock stays short
            // whatever the pages hold. The estimate reads only stored byte lengths (no
            // normalization) and rows are read one by one until the budget is spent.
            let lengths = "title, authors, abstract, journal, tags, identifiers, notes, body"
                .split(", ")
                .map(|c| format!("coalesce(octet_length({c}),0)"))
                .collect::<Vec<_>>()
                .join(", ");
            let mut upto: Option<i64> = None;
            {
                let mut statement = tx.prepare(&format!(
                    "SELECT id, {lengths} FROM search_documents WHERE id > ?1 ORDER BY id LIMIT ?2"
                ))?;
                let mut rows =
                    statement.query(params![through, i64::from(max_documents.max(1))])?;
                let mut budget = NORMALIZE_BATCH_BYTES;
                while budget > 0
                    && let Some(row) = rows.next()?
                {
                    upto = Some(row.get(0)?);
                    for field in 1..=8 {
                        budget -= normalized_estimate(row.get(field)?);
                    }
                }
            }
            match upto {
                Some(upto) => {
                    let columns =
                        "title, authors, abstract, journal, tags, identifiers, notes, body";
                    let trigram = "title, authors, abstract, journal, tags, notes, body";
                    let normalized = |list: &str| {
                        list.split(", ")
                            .map(|c| format!("cm_search_normalize_v1({c})"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    };
                    tx.execute(
                        &format!(
                            "INSERT INTO {WORDS_V1}(rowid, {columns}) SELECT id, {}
                             FROM search_documents WHERE id > ?1 AND id <= ?2",
                            normalized(columns)
                        ),
                        params![through, upto],
                    )?;
                    tx.execute(
                        &format!(
                            "INSERT INTO {TRIGRAM_V1}(rowid, {trigram}) SELECT id, {}
                             FROM search_documents WHERE id > ?1 AND id <= ?2",
                            normalized(trigram)
                        ),
                        params![through, upto],
                    )?;
                    tx.execute(
                        "UPDATE search_index_state SET normalized_through=?1 WHERE id=1",
                        [upto],
                    )?;
                }
                None => {
                    tx.execute(
                        "UPDATE search_index_state SET normalization=?1, normalized_through=?2,
                             generation=generation+1,
                             rebuilt_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=1",
                        params![normalize::VERSION, COMPLETE],
                    )?;
                    tx.execute_batch(
                        "INSERT INTO search_fts_words(search_fts_words) VALUES ('delete-all');
                         INSERT INTO search_fts_trigram(search_fts_trigram) VALUES ('delete-all');",
                    )?;
                }
            }
        }
        let progress = progress_of(&tx)?;
        tx.commit()?;
        Ok(progress)
    }
    /// Allocated bytes per search object (projection, its indexes and FTS shadow tables),
    /// from the bundled SQLite's DBSTAT virtual table. Diagnostics/benchmarks (#30) only.
    pub fn index_bytes(&self) -> Result<Vec<(String, u64)>, ServiceError> {
        self.connection
            .prepare(
                "SELECT name, sum(pgsize) FROM dbstat
                 WHERE name GLOB 'search_*' OR name IN ('fulltext_pages','sqlite_autoindex_search_documents_1')
                 GROUP BY name ORDER BY name",
            )
            .map_err(|e| self.err(e))?
            .query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))
            .map_err(|e| self.err(e))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| self.err(e))
    }
    pub fn generation(&self) -> Result<u64, ServiceError> {
        self.connection
            .query_row(
                "SELECT generation FROM search_index_state WHERE id=1",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|g| g as u64)
            .map_err(|e| self.err(e))
    }
}

fn progress_of(connection: &rusqlite::Connection) -> rusqlite::Result<NormalizationProgress> {
    connection.query_row(
        "SELECT s.normalization,
                (SELECT count(*) FROM search_documents d WHERE d.id <= s.normalized_through),
                (SELECT count(*) FROM search_documents)
         FROM search_index_state s WHERE s.id=1",
        [],
        |r| {
            Ok(NormalizationProgress {
                active: r.get(0)?,
                target: normalize::VERSION,
                done: r.get::<_, i64>(1)? as u64,
                total: r.get::<_, i64>(2)? as u64,
            })
        },
    )
}

fn code(e: &rusqlite::Error) -> String {
    match e {
        rusqlite::Error::SqliteFailure(f, _) => format!("sqlite code {}", f.extended_code),
        _ => "error".into(),
    }
}
