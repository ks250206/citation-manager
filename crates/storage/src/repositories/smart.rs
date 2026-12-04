//! #96 smart collections: definitions only (`smart_collections`); members are evaluated
//! on read through `cm_core::search::service::matching_papers` over this connection.
use super::organization::require_id;
use crate::{
    error::{SqlFault, service_error, sql_fault},
    fts::{Deadline, SqliteSearch},
};
use cm_core::{
    ServiceError,
    search::{
        service::{match_timeout, matching_papers},
        types::MAX_TIMEOUT_MS,
    },
    smart_collections::{
        MAX_SMART_COLLECTIONS, SMART_QUERY_VERSION, SmartCollection, SmartCollectionInput,
        SmartCollectionLibrary, SmartFilter, SmartQuery,
    },
};
use cm_domain::{PaperId, SmartCollectionId};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub struct SqliteSmartCollections<'a> {
    pub(crate) connection: &'a mut Connection,
}

/// `options_json` of a version-1 definition.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    sources: cm_core::search::types::SourceSet,
    filter: SmartFilter,
}

const COLUMNS: &str = "id,name,sort_order,revision,query_version,query,options_json";

fn decode(db: &Connection, row: &rusqlite::Row<'_>) -> Result<SmartCollection, ServiceError> {
    let id: String = row.get(0).map_err(service_error)?;
    let version: i64 = row.get(4).map_err(service_error)?;
    let text: String = row.get(5).map_err(service_error)?;
    let options: String = row.get(6).map_err(service_error)?;
    let mut query = SmartQuery {
        version: u32::try_from(version).unwrap_or(u32::MAX),
        query: text,
        sources: Default::default(),
        filter: SmartFilter::default(),
    };
    let error = if query.version != SMART_QUERY_VERSION {
        Some(format!(
            "this smart collection was saved with definition version {version}, which this version of the app cannot evaluate"
        ))
    } else {
        match serde_json::from_str::<Options>(&options) {
            Err(_) => Some("the stored smart collection definition is damaged".to_owned()),
            Ok(options) => {
                query.sources = options.sources;
                query.filter = options.filter;
                match query.check() {
                    Err(ServiceError::InvalidInput(reason)) => Some(reason),
                    Err(other) => return Err(other),
                    Ok(()) => missing_reference(db, &query.filter)?,
                }
            }
        }
    };
    Ok(SmartCollection {
        id: SmartCollectionId(Uuid::parse_str(&id).map_err(|_| ServiceError::Unavailable)?),
        name: row.get(1).map_err(service_error)?,
        sort_order: row.get(2).map_err(service_error)?,
        revision: row.get(3).map_err(service_error)?,
        query,
        error,
    })
}

/// A tag or collection the definition names by ID that no longer exists: the condition can
/// never hold, so the collection is reported instead of silently listing nothing.
fn missing_reference(
    db: &Connection,
    filter: &SmartFilter,
) -> Result<Option<String>, ServiceError> {
    let exists = |table: &str, id: Uuid| -> Result<bool, ServiceError> {
        db.query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE id=?1)"),
            [id.to_string()],
            |r| r.get(0),
        )
        .map_err(service_error)
    };
    for tag in &filter.tags {
        if !exists("tags", tag.0)? {
            return Ok(Some(
                "a tag this smart collection requires was deleted".into(),
            ));
        }
    }
    for collection in &filter.collections {
        if !exists("collections", collection.0)? {
            return Ok(Some(
                "a collection this smart collection requires was deleted".into(),
            ));
        }
    }
    Ok(None)
}

pub(crate) fn get(
    db: &Connection,
    id: SmartCollectionId,
) -> Result<Option<SmartCollection>, ServiceError> {
    require_id(id.0)?;
    let mut statement = db
        .prepare(&format!(
            "SELECT {COLUMNS} FROM smart_collections WHERE id=?1"
        ))
        .map_err(service_error)?;
    let mut rows = statement.query([id.0.to_string()]).map_err(service_error)?;
    match rows.next().map_err(service_error)? {
        Some(row) => Ok(Some(decode(db, row)?)),
        None => Ok(None),
    }
}

pub(crate) fn list(db: &Connection) -> Result<Vec<SmartCollection>, ServiceError> {
    let mut statement = db
        .prepare(&format!(
            "SELECT {COLUMNS} FROM smart_collections ORDER BY sort_order,name,id"
        ))
        .map_err(service_error)?;
    let mut rows = statement.query([]).map_err(service_error)?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().map_err(service_error)? {
        result.push(decode(db, row)?);
    }
    Ok(result)
}

/// The smart collection's conditions and, when it has search text, its current members.
/// Unknown: `NotFound`. A definition that does not evaluate: `InvalidInput` with the reason
/// (the list shows an error state, never every paper), and so is one that takes longer than
/// the search time budget (`MAX_TIMEOUT_MS`).
pub(crate) fn members(
    db: &Connection,
    deadline: &Deadline,
    id: SmartCollectionId,
) -> Result<Members, ServiceError> {
    members_within(
        db,
        deadline,
        id,
        Duration::from_millis(u64::from(MAX_TIMEOUT_MS)),
    )
}

type Members = (SmartFilter, Option<HashSet<PaperId>>);

/// Clears the connection's interrupt deadline however the evaluation ends, so nothing run on
/// the connection afterwards is interrupted.
struct Armed<'a>(&'a Deadline);
impl Drop for Armed<'_> {
    fn drop(&mut self) {
        self.0.set(None);
    }
}

fn members_within(
    db: &Connection,
    deadline: &Deadline,
    id: SmartCollectionId,
    budget: Duration,
) -> Result<Members, ServiceError> {
    let smart = get(db, id)?.ok_or(ServiceError::NotFound)?;
    if let Some(reason) = smart.error {
        return Err(ServiceError::InvalidInput(reason));
    }
    let query = smart.query;
    if query.query.is_empty() {
        return Ok((query.filter, None));
    }
    // The connection's progress handler interrupts any statement still running at `until`
    // (FTS, scan, chip scope); the read transaction stays open and the caller rolls it back.
    let until = Instant::now() + budget;
    let _armed = Armed(deadline);
    deadline.set(Some(until));
    let mut scope = query.filter.match_scope();
    if query.filter.needs_prefilter() {
        let papers = super::queries::chip_papers(db, &query.filter).map_err(|e| {
            if sql_fault(&e) == SqlFault::Interrupted {
                match_timeout()
            } else {
                service_error(e)
            }
        })?;
        scope.papers = Some(papers);
    }
    let index = SqliteSearch::new(db, Some(deadline));
    let found = matching_papers(&index, &query.query, query.sources, &scope, until)?;
    Ok((query.filter, Some(found)))
}

fn check_references(db: &Connection, query: &SmartQuery) -> Result<(), ServiceError> {
    if missing_reference(db, &query.filter)?.is_some() {
        return Err(ServiceError::InvalidInput(
            "the definition names a tag or collection that does not exist".into(),
        ));
    }
    Ok(())
}

fn options_json(query: &SmartQuery) -> Result<String, ServiceError> {
    serde_json::to_string(&Options {
        sources: query.sources,
        filter: query.filter.clone(),
    })
    .map_err(|_| ServiceError::Unavailable)
}

impl SmartCollectionLibrary for SqliteSmartCollections<'_> {
    fn create(&mut self, input: SmartCollectionInput) -> Result<SmartCollection, ServiceError> {
        let (name, query) = input.validate()?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(service_error)?;
        let count: i64 = tx
            .query_row("SELECT count(*) FROM smart_collections", [], |r| r.get(0))
            .map_err(service_error)?;
        if count >= MAX_SMART_COLLECTIONS as i64 {
            return Err(ServiceError::InvalidInput(
                "a library holds at most 1000 smart collections".into(),
            ));
        }
        check_references(&tx, &query)?;
        let id = SmartCollectionId(Uuid::now_v7());
        tx.execute(
            "INSERT INTO smart_collections(id,name,sort_order,revision,query_version,query,options_json,created_at,updated_at)
             VALUES (?1,?2,?3,1,?4,?5,?6,strftime('%Y-%m-%dT%H:%M:%fZ','now'),strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
            params![
                id.0.to_string(),
                name,
                input.sort_order,
                query.version,
                query.query,
                options_json(&query)?
            ],
        )
        .map_err(service_error)?;
        let created = get(&tx, id)?.ok_or(ServiceError::Unavailable)?;
        tx.commit().map_err(service_error)?;
        Ok(created)
    }
    fn get(&self, id: SmartCollectionId) -> Result<Option<SmartCollection>, ServiceError> {
        get(self.connection, id)
    }
    fn list(&self) -> Result<Vec<SmartCollection>, ServiceError> {
        list(self.connection)
    }
    fn update(
        &mut self,
        id: SmartCollectionId,
        input: SmartCollectionInput,
    ) -> Result<SmartCollection, ServiceError> {
        require_id(id.0)?;
        let (name, query) = input.validate()?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(service_error)?;
        check_references(&tx, &query)?;
        let changed = tx
            .execute(
                "UPDATE smart_collections SET name=?1,sort_order=?2,revision=revision+1,query_version=?3,query=?4,options_json=?5,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?6",
                params![
                    name,
                    input.sort_order,
                    query.version,
                    query.query,
                    options_json(&query)?,
                    id.0.to_string()
                ],
            )
            .map_err(service_error)?;
        if changed == 0 {
            return Err(ServiceError::NotFound);
        }
        let updated = get(&tx, id)?.ok_or(ServiceError::Unavailable)?;
        tx.commit().map_err(service_error)?;
        Ok(updated)
    }
    fn delete(&mut self, id: SmartCollectionId) -> Result<(), ServiceError> {
        require_id(id.0)?;
        let deleted = self
            .connection
            .execute(
                "DELETE FROM smart_collections WHERE id=?1",
                [id.0.to_string()],
            )
            .map_err(service_error)?;
        if deleted == 0 {
            return Err(ServiceError::NotFound);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LibraryDb;
    use cm_core::{
        library_query::{LibraryFilter, LibraryQuery, LibraryQueryService},
        papers::{NewPaper, PaperService},
        search::types::SourceSet,
        smart_collections::{SmartCollectionInput, SmartCollectionService},
    };

    /// A statement that runs for a long time (far more than `PROGRESS_OPS` VM instructions).
    const HEAVY: &str = "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c WHERE x<3000000) SELECT count(*) FROM c";

    fn heavy(db: &LibraryDb) -> rusqlite::Result<i64> {
        db.connection.query_row(HEAVY, [], |r| r.get(0))
    }
    fn smart(db: &mut LibraryDb, text: &str, filter: SmartFilter) -> SmartCollectionId {
        SmartCollectionService::new(db.smart_collections())
            .create(SmartCollectionInput::new(
                "Smart",
                SmartQuery::new(text, SourceSet::default(), filter).unwrap(),
            ))
            .unwrap()
            .id
    }
    fn library(papers: usize) -> LibraryDb {
        let mut db = LibraryDb::in_memory().unwrap();
        for i in 0..papers {
            let mut input = NewPaper::titled(format!("Lithium transport study {i}"));
            input.bibliography.paper_type = Some("article".into());
            PaperService::new(db.papers()).create(input).unwrap();
        }
        db
    }
    fn timed_out(result: Result<Members, ServiceError>) -> bool {
        matches!(result, Err(ServiceError::InvalidInput(reason)) if reason.contains("too long"))
    }
    /// The connection is as before: nothing it runs is interrupted, reads and writes work.
    fn usable(db: &mut LibraryDb, id: SmartCollectionId) {
        assert!(!db.deadline.expired(), "the deadline is cleared");
        assert!(db.connection.is_autocommit());
        assert_eq!(heavy(db).unwrap(), 3_000_000);
        PaperService::new(db.papers())
            .create(NewPaper::titled("Written afterwards"))
            .unwrap();
        let page = LibraryQueryService::new(db.library_query())
            .query(&LibraryQuery {
                filter: LibraryFilter {
                    smart_collection: Some(id),
                    ..Default::default()
                },
                ..Default::default()
            })
            .unwrap();
        assert!(!page.papers.is_empty());
    }

    #[test]
    fn the_connection_interrupts_a_statement_only_past_its_deadline() {
        let db = LibraryDb::in_memory().unwrap();
        assert_eq!(
            heavy(&db).unwrap(),
            3_000_000,
            "no deadline: never interrupted"
        );
        db.deadline
            .set(Some(Instant::now() + Duration::from_secs(3600)));
        assert_eq!(heavy(&db).unwrap(), 3_000_000, "a later deadline");
        db.deadline.set(Some(Instant::now()));
        let e = heavy(&db).unwrap_err();
        assert_eq!(sql_fault(&e), SqlFault::Interrupted, "{e}");
        db.deadline.set(None);
        assert_eq!(heavy(&db).unwrap(), 3_000_000, "cleared");
    }

    #[test]
    fn an_evaluation_past_its_budget_is_the_timeout_error_and_the_connection_stays_usable() {
        // Text only (FTS), text with a chip the DSL cannot say (chip scope + FTS), and a short
        // term (scan): each path ends at the deadline, inside SQLite or after it.
        for (text, filter) in [
            ("lithium", SmartFilter::default()),
            (
                "transport",
                SmartFilter {
                    paper_type: Some("article".into()),
                    ..Default::default()
                },
            ),
            ("ud", SmartFilter::default()),
        ] {
            let mut db = library(400);
            let id = smart(&mut db, text, filter);
            let tx = db.connection.unchecked_transaction().unwrap();
            let result = members_within(&tx, &db.deadline, id, Duration::ZERO);
            assert!(timed_out(result.clone()), "{text}: {result:?}");
            drop(tx);
            usable(&mut db, id);
            // Within the budget the same definition evaluates.
            let tx = db.connection.unchecked_transaction().unwrap();
            let (_, members) = members(&tx, &db.deadline, id).unwrap();
            assert!(!members.unwrap().is_empty() || text == "ud", "{text}");
            drop(tx);
        }
    }

    #[test]
    fn a_long_running_member_query_is_interrupted_inside_sqlite() {
        // A broad search over many documents, with a budget that ends while the statement runs.
        let mut db = library(3000);
        let id = smart(&mut db, "lithium", SmartFilter::default());
        let tx = db.connection.unchecked_transaction().unwrap();
        let started = Instant::now();
        let result = members_within(&tx, &db.deadline, id, Duration::from_micros(200));
        assert!(timed_out(result.clone()), "{result:?}");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "ended at the deadline"
        );
        drop(tx);
        usable(&mut db, id);
    }
}
