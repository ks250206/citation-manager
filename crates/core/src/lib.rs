//! Application contracts independent of UI, storage drivers and transports.
pub mod annotations;
pub mod attachments;
pub mod capture;
/// #97 (M6-14) quick copy of citations: formats, request/reply and the plain-text styles.
pub mod citation;
pub mod collections;
pub mod export;
/// PDF page geometry shared by the PDF worker and the desktop viewer (no PDF runtime).
pub mod geometry;
pub mod import;
pub mod library_query;
pub mod metadata_resolve;
pub mod papers;
/// #20 annotated PDF export plan and re-read verification (no PDF runtime or file IO).
pub mod pdf_export;
pub mod policy;
pub mod ports;
pub mod search;
/// #96 (M6-13) smart collections: saved searches evaluated on every listing.
pub mod smart_collections;
pub mod tags;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ServiceError {
    Unavailable,
    Conflict,
    NotFound,
    InvalidInput(String),
}
impl std::fmt::Display for ServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable => f.write_str("service unavailable"),
            Self::Conflict => f.write_str("record conflicts with existing data or state"),
            Self::NotFound => f.write_str("record not found"),
            Self::InvalidInput(reason) => write!(f, "invalid input: {reason}"),
        }
    }
}
impl std::error::Error for ServiceError {}
