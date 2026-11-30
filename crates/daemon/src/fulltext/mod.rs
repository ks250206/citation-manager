//! #18 composition: extraction/rebuild job handlers, automatic extraction submission and
//! the PDFium-backed `PageTextExtractor` (behind `pdf-metadata`, the PDF runtime feature).
//!
//! Interaction with #33 import previews: every committed library write invalidates open
//! previews (conservative `data_version`). Extraction therefore commits pages in large
//! batches (`COMMIT_PAGES`/`COMMIT_TEXT_BYTES`, i.e. typically one commit per document) and
//! the automatic submission is a single job row per pending set. A preview opened while an
//! extraction job runs may need to be re-created; commits themselves never lose data.
#[cfg(feature = "pdf-metadata")]
pub mod pdf_runtime;
pub mod readers;
#[cfg(feature = "pdf-metadata")]
pub use pdf_runtime::PdfiumExtractor;

use crate::jobs::{JobContext, JobHandler, Outcome};
use cm_core::{
    ServiceError,
    policy::Capability,
    search::extraction::{self, PageTextExtractor, RunError},
};
use cm_protocol::jobs::{
    JobProgress,
    kinds::{self, FulltextExtract, SearchRebuild},
};
use serde_json::{Value, json};
use std::sync::Arc;

fn parse<T: serde::de::DeserializeOwned>(payload: &Value) -> Result<T, ServiceError> {
    serde_json::from_value(payload.clone())
        .map_err(|e| ServiceError::InvalidInput(format!("invalid job payload: {e}")))
}

/// `fulltext.extract`: resumable, cancellable, bounded page text extraction.
pub struct FulltextExtractHandler {
    pub extractor: Arc<dyn PageTextExtractor>,
}
impl JobHandler for FulltextExtractHandler {
    fn kind(&self) -> &'static str {
        kinds::FULLTEXT_EXTRACT
    }
    fn required(&self) -> &'static [Capability] {
        &[Capability::LibraryWrite]
    }
    /// A run ends itself after `RUN_TIME_BUDGET` (20 min) plus at most one batch (60 s
    /// worker budget); progress is reported before every batch.
    fn max_run(&self) -> std::time::Duration {
        extraction::RUN_TIME_BUDGET + std::time::Duration::from_secs(10 * 60)
    }
    fn validate(&self, payload: &Value) -> Result<(), ServiceError> {
        let job: FulltextExtract = parse(payload)?;
        match job.scope {
            extraction::ExtractScope::Attachment(id) if id.0.is_nil() => {
                Err(ServiceError::InvalidInput("attachment ID required".into()))
            }
            extraction::ExtractScope::Paper(id) if id.0.is_nil() => {
                Err(ServiceError::InvalidInput("paper ID required".into()))
            }
            _ => Ok(()),
        }
    }
    fn run(&self, ctx: &mut JobContext<'_>) -> Outcome {
        let job: FulltextExtract = match parse(ctx.payload) {
            Ok(job) => job,
            Err(e) => return Outcome::Fatal(e.to_string()),
        };
        let cancel = ctx.cancel.clone();
        let report = ctx.reporter();
        let mut progress = |p: extraction::Progress| {
            report(JobProgress {
                done: u64::from(p.attachments_done),
                total: Some(u64::from(p.attachments_total)),
                message: Some(if p.page_count > 0 {
                    format!("page {} of {}", p.page, p.page_count)
                } else {
                    format!("page {}", p.page)
                }),
            })
        };
        let mut store = match ctx.db.fulltext(ctx.directory) {
            Ok(store) => store,
            Err(e) => return Outcome::Retryable(e.to_string()),
        };
        match extraction::run(
            &mut store,
            self.extractor.as_ref(),
            job.scope,
            job.force,
            &cancel,
            &mut progress,
        ) {
            // Transient per-attachment failures: committed work stays, the job is retried
            // with the runner's backoff and the attachment's own attempt count bounds it.
            Ok(summary) if summary.deferred > 0 => Outcome::Retryable(format!(
                "{} attachment(s) hit a transient extraction error",
                summary.deferred
            )),
            Ok(summary) if summary.attachments == 0 => {
                // Nothing left to do: an earlier (possibly crashed) attempt committed it.
                Outcome::AlreadyCommitted(json!(summary))
            }
            Ok(summary) => Outcome::Succeeded(json!(summary)),
            Err(RunError::Cancelled) => {
                if cancel.is_cancelled() {
                    Outcome::Cancelled
                } else {
                    Outcome::Retryable("lease lost".into())
                }
            }
            Err(RunError::Retryable(reason)) => Outcome::Retryable(reason),
            Err(RunError::Fatal(reason)) => Outcome::Fatal(reason),
        }
    }
}

/// Projection documents per committed step of the #91 normalization migration. Each step is
/// one write transaction (it invalidates open #33 import previews), so steps are large.
pub const NORMALIZE_BATCH: u32 = 1_000;

/// A migration step failure that a later attempt can get past by itself (another writer
/// held the lock, the step was interrupted, or the file could not be read or written).
fn transient(e: &cm_storage::StorageError) -> bool {
    match e {
        cm_storage::StorageError::Sqlite(e) => matches!(
            cm_storage::sql_fault(e),
            cm_storage::SqlFault::Busy | cm_storage::SqlFault::Interrupted
        ),
        cm_storage::StorageError::Io(_) => true,
        _ => false,
    }
}

/// `search.rebuild`. On a library indexed before the current search normalization (#91) it
/// is the resumable migration: `normalize_batch` steps with progress (documents done/total),
/// cancellable between steps; a retry or a restarted daemon resumes after the last committed
/// step, and searches keep using the old index until the final step switches. Otherwise it
/// rebuilds the projection and FTS indexes from source tables in one transaction.
pub struct SearchRebuildHandler;
impl JobHandler for SearchRebuildHandler {
    fn kind(&self) -> &'static str {
        kinds::SEARCH_REBUILD
    }
    fn required(&self) -> &'static [Capability] {
        &[Capability::LibraryWrite]
    }
    fn validate(&self, payload: &Value) -> Result<(), ServiceError> {
        parse::<SearchRebuild>(payload).map(|_| ())
    }
    fn run(&self, ctx: &mut JobContext<'_>) -> Outcome {
        let cancel = ctx.cancel.clone();
        let report = ctx.reporter();
        let index = ctx.db.search_index();
        let pending = match index.normalization_progress() {
            Ok(progress) => !progress.complete(),
            Err(e) => return Outcome::Retryable(e.to_string()),
        };
        if pending {
            let normalized = index.normalize(NORMALIZE_BATCH, |p| {
                report(JobProgress {
                    done: p.done,
                    total: Some(p.total),
                    message: Some(format!(
                        "normalizing search index to version {}: {} of {} documents",
                        p.target, p.done, p.total
                    )),
                })
            });
            match normalized {
                // The steps were transactional: check only the projection (a read), not
                // a whole-index integrity-check holding the writer lock (#91).
                Ok(Some(progress)) => match index.verify_projection() {
                    Ok(health) if health.ok() => {
                        return Outcome::Succeeded(json!({
                            "documents": progress.total,
                            "generation": index.generation().unwrap_or_default(),
                            "normalization": progress.active,
                        }));
                    }
                    // A projection that drifted behind the triggers: rebuild it below.
                    Ok(_) => {}
                    Err(e) => return Outcome::Retryable(e.to_string()),
                },
                Ok(None) if cancel.is_cancelled() => return Outcome::Cancelled,
                Ok(None) => return Outcome::Retryable("lease lost".into()),
                // Out of disk: the partial index was discarded; retrying alone cannot help.
                Err(e @ cm_storage::StorageError::Migration(_)) => {
                    return Outcome::Fatal(e.to_string());
                }
                // A busy writer or an interrupt: the next attempt resumes the migration.
                Err(e) if transient(&e) => return Outcome::Retryable(e.to_string()),
                // Anything else (a damaged partial or old index reports corruption or a
                // constraint failure): the full rebuild below replaces both, as for any
                // damaged index, instead of resuming into the same failure.
                Err(_) => {}
            }
        }
        match index.rebuild() {
            Ok(documents) => match index.verify() {
                Ok(health) if health.ok() => Outcome::Succeeded(json!({
                    "documents": documents,
                    "generation": index.generation().unwrap_or_default(),
                    "normalization": cm_core::search::normalize::VERSION,
                })),
                Ok(health) => Outcome::Fatal(
                    health
                        .detail
                        .unwrap_or_else(|| "index still inconsistent after rebuild".into()),
                ),
                Err(e) => Outcome::Retryable(e.to_string()),
            },
            Err(e) => Outcome::Retryable(e.to_string()),
        }
    }
}
