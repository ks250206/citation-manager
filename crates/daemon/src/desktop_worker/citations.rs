//! #97 (M6-14) the text a "Copy citation" puts on the clipboard: the stored papers, read by
//! ID in the order asked, in one citation style (`cm_core::citation`) or as BibTeX / RIS
//! (the #13 serializers' public form: standard types, no private extension). Read only.
//! A style gets the imported book title, publisher, edition and university as plain text
//! from `cm_metadata::citation::citation_extras` (BibTeX values decoded on read); the
//! BibTeX / RIS serializers read `extra_json` themselves.
use cm_core::{
    ServiceError,
    citation::{self, CitationFormat, Citations, CiteRequest, MAX_CITE_BYTES},
    papers::{PaperLibrary, PaperService},
};
use cm_metadata::citation::citation_extras;

pub(super) fn cite<R: PaperLibrary>(
    service: &PaperService<R>,
    request: CiteRequest,
) -> Result<Citations, ServiceError> {
    request.validate()?;
    let papers = request
        .papers
        .iter()
        .map(|id| service.get(*id))
        .collect::<Result<Vec<_>, _>>()?;
    let count = papers.len();
    let text = match request.format.style() {
        Some(style) => {
            let entries: Vec<_> = papers
                .into_iter()
                .map(|paper| {
                    let extras = citation_extras(&paper);
                    (paper, extras)
                })
                .collect();
            citation::bibliography(style, &entries)
        }
        None => {
            let mut out = String::new();
            for paper in &papers {
                let record = match request.format {
                    CitationFormat::Bibtex => {
                        cm_metadata::bibtex::BibtexSerializer.encode_public(paper)
                    }
                    _ => cm_metadata::ris::RisSerializer.encode_public(paper),
                }
                .map_err(|e| {
                    ServiceError::InvalidInput(format!(
                        "“{}” cannot be written as {}: {e}",
                        paper.title,
                        request.format.label()
                    ))
                })?;
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&record);
                if out.len() > MAX_CITE_BYTES {
                    break;
                }
            }
            // Keep the RIS end tag "ER  - " whole (its space is part of the tag).
            out.trim_end_matches('\n').to_owned()
        }
    };
    if text.len() > MAX_CITE_BYTES {
        return Err(ServiceError::InvalidInput(format!(
            "the citations exceed {} MiB; copy fewer papers or export them to a file",
            MAX_CITE_BYTES / (1024 * 1024)
        )));
    }
    Ok(Citations {
        format: request.format,
        count,
        text,
    })
}
