pub mod paths;
use crate::{
    StorageError,
    migrations::{self, MigrationBackup},
    repositories::{
        SqliteAttachments, SqliteCollections, SqliteLibraryQuery, SqlitePapers, SqliteTags,
    },
};
use paths::LibraryDirectory;
use rusqlite::{Connection, OpenFlags};

/// Owns one worker-side connection. Never opens the default user library implicitly.
pub struct LibraryDb {
    pub(crate) connection: Connection,
}
impl LibraryDb {
    pub fn open(directory: &LibraryDirectory) -> Result<Self, StorageError> {
        Self::open_inner(directory, None)
    }
    pub fn open_with_backup(
        directory: &LibraryDirectory,
        backup: &mut dyn MigrationBackup,
    ) -> Result<Self, StorageError> {
        Self::open_inner(directory, Some(backup))
    }
    fn open_inner(
        directory: &LibraryDirectory,
        backup: Option<&mut dyn MigrationBackup>,
    ) -> Result<Self, StorageError> {
        directory.create_database()?;
        let mut connection = Connection::open_with_flags(
            directory.database_path(),
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        directory.check()?;
        configure(&connection, true)?;
        migrations::run(&mut connection, backup)?;
        directory.check()?;
        crate::backup::ensure_initial(&connection, directory)?;
        directory.check()?;
        Ok(Self { connection })
    }
    /// SQLite in-memory databases use journal_mode=memory; WAL is disk-only.
    /// Foreign keys and identical schema/repositories remain enabled.
    pub fn in_memory() -> Result<Self, StorageError> {
        let mut connection = Connection::open_in_memory()?;
        configure(&connection, false)?;
        migrations::run(&mut connection, None)?;
        Ok(Self { connection })
    }
    pub fn papers(&mut self) -> SqlitePapers<'_> {
        SqlitePapers {
            connection: &mut self.connection,
        }
    }
    pub fn annotations(&self) -> crate::repositories::annotations::SqliteAnnotations<'_> {
        crate::repositories::annotations::SqliteAnnotations {
            connection: &self.connection,
        }
    }
    pub fn attachments(&self) -> SqliteAttachments<'_> {
        SqliteAttachments {
            connection: &self.connection,
        }
    }
    pub fn collections(&mut self) -> SqliteCollections<'_> {
        SqliteCollections {
            connection: &mut self.connection,
        }
    }
    pub fn tags(&mut self) -> SqliteTags<'_> {
        SqliteTags {
            connection: &mut self.connection,
        }
    }
    /// #96 smart collection definitions (members: `library_query` with `smart_collection`).
    pub fn smart_collections(&mut self) -> crate::repositories::SqliteSmartCollections<'_> {
        crate::repositories::SqliteSmartCollections {
            connection: &mut self.connection,
        }
    }
    pub fn library_query(&self) -> SqliteLibraryQuery<'_> {
        SqliteLibraryQuery {
            connection: &self.connection,
        }
    }
    pub fn journal_mode(&self) -> Result<String, StorageError> {
        Ok(self
            .connection
            .pragma_query_value(None, "journal_mode", |r| r.get(0))?)
    }
    pub fn foreign_keys_enabled(&self) -> Result<bool, StorageError> {
        Ok(self
            .connection
            .pragma_query_value(None, "foreign_keys", |r| r.get(0))?)
    }
}
pub(crate) fn configure(db: &Connection, disk: bool) -> Result<(), StorageError> {
    db.busy_timeout(std::time::Duration::from_secs(5))?;
    // #91: the search projection triggers and views call these (before any migration).
    crate::fts::register_search_functions(db)?;
    db.pragma_update(None, "foreign_keys", true)?;
    let mode: String = db.pragma_update_and_check(
        None,
        "journal_mode",
        if disk { "WAL" } else { "MEMORY" },
        |r| r.get(0),
    )?;
    let fk: bool = db.pragma_query_value(None, "foreign_keys", |r| r.get(0))?;
    if !fk || mode != if disk { "wal" } else { "memory" } {
        return Err(StorageError::Migration(
            "connection pragmas not enabled".into(),
        ));
    }
    db.pragma_update(None, "synchronous", "FULL")?;
    Ok(())
}
