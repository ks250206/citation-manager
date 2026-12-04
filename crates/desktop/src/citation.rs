//! #97 (M6-14) quick copy of citations, framework-free: which format each copy command uses,
//! the labels every entry point shows ("Copy 3 Citations (ACS)"), and the binding of the
//! daemon's reply to the copy that asked for it.
//!
//! One copy is in flight at a time. Each copy gets a serial; a reply for an older serial (a
//! newer copy replaced it) is dropped, and so is a reply that arrives after the selection
//! changed: the clipboard only ever receives the text of the papers that were selected when
//! the person asked, while they are still the selection. The papers are cited in list order
//! (the order the rows are shown, top to bottom), which is also the order of IEEE's [1], [2]…
use crate::commands::citation_ids as ids;
use cm_protocol::{
    citation::{CitationFormat, Citations, CiteRequest},
    domain::PaperId,
    library::ServiceError,
};

/// The command that copies in `format`.
pub fn command(format: CitationFormat) -> &'static str {
    match format {
        CitationFormat::Acs => ids::ACS,
        CitationFormat::Rsc => ids::RSC,
        CitationFormat::Nature => ids::NATURE,
        CitationFormat::Ieee => ids::IEEE,
        CitationFormat::Apa => ids::APA,
        CitationFormat::Bibtex => ids::BIBTEX,
        CitationFormat::Ris => ids::RIS,
    }
}

/// The format a per-format copy command uses (`None` for "Copy Citation", which uses the
/// last one chosen, and every other command).
pub fn format_of(command: &str) -> Option<CitationFormat> {
    CitationFormat::ALL
        .into_iter()
        .find(|f| self::command(*f) == command)
}

/// Whether `command` copies citations (the plain copy or a per-format one).
pub fn is_copy(command: &str) -> bool {
    command == ids::COPY || format_of(command).is_some()
}

fn citations(n: usize) -> String {
    if n == 1 {
        "1 citation".into()
    } else {
        format!("{n} citations")
    }
}

/// Menus, the Inspector and the palette: "Copy Citation (ACS)" / "Copy 3 Citations (ACS)".
pub fn copy_label(format: CitationFormat, n: usize) -> String {
    if n <= 1 {
        format!("Copy Citation ({})", format.label())
    } else {
        format!("Copy {n} Citations ({})", format.label())
    }
}

/// The context toolbar's short form: "Cite (ACS)" / "Cite 3 (ACS)".
pub fn toolbar_label(format: CitationFormat, n: usize) -> String {
    if n <= 1 {
        format!("Cite ({})", format.label())
    } else {
        format!("Cite {n} ({})", format.label())
    }
}

/// A row of the "Copy Citation As" menu: "IEEE — 3 citations, list order".
pub fn menu_row(format: CitationFormat, n: usize) -> String {
    if n <= 1 {
        format.label().to_owned()
    } else {
        format!("{} — {}, list order", format.label(), citations(n))
    }
}

/// The palette's second line for a copy command, saying what it would copy now.
pub fn palette_hint(command: &str, last: CitationFormat, n: usize) -> Option<String> {
    let format = if command == ids::COPY {
        last
    } else {
        format_of(command)?
    };
    Some(match n {
        0 => return None,
        1 => format!("{} of the selected paper", copy_label(format, 1)),
        n => format!("{} in list order", copy_label(format, n)),
    })
}

/// Status while the text is prepared.
pub fn progress_label(format: CitationFormat, n: usize) -> String {
    format!("Copying {} ({})…", citations(n), format.label())
}

/// Status and toast after the clipboard was written: "Copied 3 citations (Nature)".
pub fn copied_label(format: CitationFormat, n: usize) -> String {
    format!("Copied {} ({})", citations(n), format.label())
}

/// What a failed copy says (nothing was put on the clipboard).
pub fn failure_text(error: &ServiceError) -> String {
    match error {
        ServiceError::NotFound => {
            "A selected paper is in the Trash or no longer exists; nothing was copied".into()
        }
        ServiceError::InvalidInput(reason) => format!("Nothing was copied: {reason}"),
        ServiceError::Unavailable => {
            "The library service is unavailable; nothing was copied".into()
        }
        ServiceError::Conflict => "Nothing was copied: the library changed; try again".into(),
    }
}

/// The copy waiting for its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub serial: u64,
    pub request: CiteRequest,
    /// The selection when the copy was asked for (list order). The reply is used only
    /// while the selection is still exactly this.
    pub selection: Vec<PaperId>,
}

/// What to do with a reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Not the copy in flight (a newer one replaced it): ignore it silently.
    Stale,
    /// The selection changed while the text was prepared: nothing is copied.
    SelectionChanged,
    Failed(String),
    /// Put `text` on the clipboard and say `message`.
    Copy {
        text: String,
        message: String,
    },
}

/// The copy in flight and the last format chosen (what "Copy Citation", ⌘⇧C and `y` use).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CopyState {
    pub format: CitationFormat,
    serial: u64,
    pending: Option<Pending>,
}

impl CopyState {
    pub fn new(format: CitationFormat) -> Self {
        Self {
            format,
            ..Self::default()
        }
    }
    pub fn pending(&self) -> Option<&Pending> {
        self.pending.as_ref()
    }
    /// Start copying `papers` (the invocation's captured target, in list order) in
    /// `format`, replacing any copy in flight. A per-format command also makes `format` the
    /// one the plain copy uses from now on (`remember`).
    pub fn begin(
        &mut self,
        papers: Vec<PaperId>,
        format: CitationFormat,
        selection: Vec<PaperId>,
        remember: bool,
    ) -> Pending {
        if remember {
            self.format = format;
        }
        self.serial += 1;
        let pending = Pending {
            serial: self.serial,
            request: CiteRequest { papers, format },
            selection,
        };
        self.pending = Some(pending.clone());
        pending
    }
    /// The reply for copy `serial`, with the selection as it is now.
    pub fn finish(
        &mut self,
        serial: u64,
        result: Result<Citations, ServiceError>,
        selection: &[PaperId],
    ) -> Outcome {
        let Some(pending) = self.pending.take_if(|p| p.serial == serial) else {
            return Outcome::Stale;
        };
        if pending.selection != selection {
            return Outcome::SelectionChanged;
        }
        match result {
            // The daemon cites exactly what was asked; anything else is not used.
            Ok(c)
                if c.format == pending.request.format
                    && c.count == pending.request.papers.len() =>
            {
                Outcome::Copy {
                    message: copied_label(c.format, c.count),
                    text: c.text,
                }
            }
            Ok(_) => Outcome::Failed(failure_text(&ServiceError::Conflict)),
            Err(e) => Outcome::Failed(failure_text(&e)),
        }
    }
    /// The copy in flight could not be sent: forget it.
    pub fn abandon(&mut self, serial: u64) {
        self.pending.take_if(|p| p.serial == serial);
    }
}
