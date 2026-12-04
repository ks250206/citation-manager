//! #18 full-text index: the trigger-maintained `search_documents` projection, the
//! unicode61/trigram FTS5 indexes over it, page text storage and extraction state.
//! All SQL stays here; ranking/merging/snippets are in `cm_core::search::service`.
mod extraction;
mod functions;
#[cfg(test)]
mod measure;
#[cfg(test)]
mod normalization_measure;
#[cfg(test)]
mod normalization_tests;
mod reader;
mod rebuild;
mod search;
#[cfg(test)]
mod tests;
pub use extraction::{FulltextReader, SqliteFulltext, Unfinished};
pub use functions::register_search_functions;
pub(crate) use reader::{Deadline, interruptible};
pub use reader::{SearchReader, SearchSnapshot};
pub use rebuild::{IndexHealth, NormalizationProgress};
pub use search::SqliteSearch;

use crate::{LibraryDb, LibraryDirectory, StorageError};

impl LibraryDb {
    /// Read-side search port (`cm_core::search::SearchIndex`), rebuild and verification.
    pub fn search_index(&self) -> SqliteSearch<'_> {
        SqliteSearch::new(&self.connection, None)
    }
    /// Extraction store. Rejects pairing a DB with another library's file root.
    pub fn fulltext(
        &mut self,
        directory: &LibraryDirectory,
    ) -> Result<SqliteFulltext<'_>, StorageError> {
        self.check_directory(directory)?;
        Ok(SqliteFulltext {
            connection: &mut self.connection,
            directory: directory.clone(),
        })
    }
    /// Read-only extraction status/page access (no file root needed).
    pub fn fulltext_reader(&self) -> FulltextReader<'_> {
        extraction::FulltextReader {
            connection: &self.connection,
        }
    }
}

/// `has:pdf` metadata predicate shared with M1 `LibraryQuery` (alias `a`).
pub(crate) const PDF_ATTACHMENT: &str = "a.kind='pdf' AND lower(trim(substr(a.mime_type,1,instr(a.mime_type||';',';')-1),char(9)||' '))='application/pdf'";

#[cfg(any(test, feature = "test-support"))]
impl LibraryDb {
    /// Test support: a PDF attachment of `paper` (no file on disk) whose pages were extracted
    /// with `pages` as their text, so page search can be exercised without PDFium.
    pub fn insert_extracted_pdf(
        &self,
        paper: cm_domain::PaperId,
        pages: &[&str],
    ) -> Result<cm_domain::AttachmentId, StorageError> {
        let id = uuid::Uuid::now_v7();
        let hash: Vec<u8> = [id.as_bytes().as_slice(), id.as_bytes().as_slice()].concat();
        let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
        let tx = self.connection.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO attachments(id,paper_id,kind,file_hash,relative_path,original_name,mime_type,byte_size,added_at)
             VALUES (?1,?2,'pdf',?3,?4,'x.pdf','application/pdf',1,'2026-12-04T00:00:00Z')",
            rusqlite::params![
                id.to_string(),
                paper.0.to_string(),
                hash,
                format!("attachments/{}/{}/{hex}.pdf", &hex[..2], &hex[2..4])
            ],
        )?;
        for (index, text) in pages.iter().enumerate() {
            tx.execute(
                "INSERT INTO fulltext_pages(attachment_id,page_index,page_label,text,extraction_status,updated_at)
                 VALUES (?1,?2,?3,?4,'complete','2026-12-04T00:00:00Z')",
                rusqlite::params![id.to_string(), index as i64, (index + 1).to_string(), text],
            )?;
        }
        tx.commit()?;
        Ok(cm_domain::AttachmentId(id))
    }
}
