//! Owned import/export UI DTOs. Coordinator state remains inside its worker.
use crate::import::*;
/// #92 the one DOI normalization (bare, `doi:`, doi.org URLs) for clients that classify input
/// before asking for a lookup; the resolver applies the same function again.
pub use cm_core::papers::normalize_doi;
pub use cm_core::{
    export::{ExportReport, ExportSelection},
    metadata_resolve::{
        Cancellation, MetadataResolution, Provider, ProviderOutcome, ProviderStatus,
    },
};
use std::path::PathBuf;
/// #92 largest pasted BibTeX / RIS text [`ImportRequestUi::ParseText`] accepts. Larger
/// bibliographies are imported from a file (bounded by the file parser's own limit).
pub const MAX_PARSE_TEXT_BYTES: usize = 1024 * 1024;
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Format {
    Bibtex,
    Ris,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FileDiagnostic {
    pub line: u64,
    pub message: String,
    pub error: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ParsedFile {
    pub records: usize,
    pub diagnostics: Vec<FileDiagnostic>,
    pub migration_notice: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum ImportRequestUi {
    Parse {
        path: PathBuf,
        format: Format,
    },
    /// #92 Universal Add: parse pasted BibTeX / RIS text (at most [`MAX_PARSE_TEXT_BYTES`])
    /// into the same retained per-session parse as `Parse`; batches are then previewed with
    /// `PreviewFile` exactly as for a file. No file is read.
    ParseText {
        text: String,
        format: Format,
    },
    PreviewFile {
        start: usize,
        count: usize,
        destination: ImportDestination,
    },
    Preview(ImportRequest),
    Commit(ImportCommit),
    Cancel(PreviewId),
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum ImportReply {
    Parsed(ParsedFile),
    Preview(ImportPreview),
    Committed(ImportOutcome),
    Cancelled,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ExportRequest {
    pub selection: ExportSelection,
    pub format: Format,
    pub path: PathBuf,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Exported {
    pub path: PathBuf,
    pub records: usize,
    pub diagnostics: Vec<String>,
    pub migration_notice: String,
}
