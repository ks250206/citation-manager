use super::{Command, Requirement};

/// #108 (M6-18) the Inspector: Open PDF (one paper) and going straight to a section. The
/// section commands expand the section, show the Inspector's Details and scroll there; they
/// do not act on any paper. Inline editing uses the existing Edit (`paper.open`).
pub mod ids {
    pub const OPEN_PDF: &str = "paper.open_pdf";
    pub const METADATA: &str = "inspector.show_metadata";
    pub const ABSTRACT: &str = "inspector.show_abstract";
    pub const ATTACHMENTS: &str = "inspector.show_attachments";
    pub const COLLECTIONS: &str = "inspector.show_collections";
    pub const TAGS: &str = "inspector.show_tags";
    pub const NOTES: &str = "inspector.show_notes";
    pub const RELATED: &str = "inspector.show_related";
    pub const EXPAND_ALL: &str = "inspector.expand_all";
    pub const COLLAPSE_ALL: &str = "inspector.collapse_all";
    /// The Inspector's section menu (its ≡ button): every section and Expand / Collapse all.
    pub const SECTIONS: &str = "inspector.sections";
}

pub fn inspector_commands() -> Vec<Command> {
    use crate::ui::icons::Icon;
    use Requirement::{OnePaper, Ui};
    super::with_icons(
        super::rows([
            (
                ids::OPEN_PDF,
                "Open PDF",
                "Show the paper's PDF in the Inspector (the attachment chosen under Attachments, else the first)",
                OnePaper,
            ),
            (
                ids::METADATA,
                "Inspector: Metadata",
                "Expand the Metadata section and scroll the Inspector to it",
                Ui,
            ),
            (
                ids::ABSTRACT,
                "Inspector: Abstract",
                "Expand the Abstract section and scroll the Inspector to it",
                Ui,
            ),
            (
                ids::ATTACHMENTS,
                "Inspector: Attachments",
                "Expand the Attachments section (PDFs, each opened on its own) and scroll to it",
                Ui,
            ),
            (
                ids::COLLECTIONS,
                "Inspector: Collections",
                "Expand the Collections section and scroll the Inspector to it",
                Ui,
            ),
            (
                ids::TAGS,
                "Inspector: Tags",
                "Expand the Tags section and scroll the Inspector to it",
                Ui,
            ),
            (
                ids::NOTES,
                "Inspector: Notes & Annotations",
                "Expand the highlights and notes of the paper's PDFs and scroll to them",
                Ui,
            ),
            (
                ids::RELATED,
                "Inspector: Related Papers",
                "Expand the Related papers section (not available yet) and scroll to it",
                Ui,
            ),
            (
                ids::EXPAND_ALL,
                "Expand All Inspector Sections",
                "Open every section of the Inspector (saved)",
                Ui,
            ),
            (
                ids::COLLAPSE_ALL,
                "Collapse All Inspector Sections",
                "Close every section of the Inspector, leaving the headings (saved)",
                Ui,
            ),
            (
                ids::SECTIONS,
                "Inspector Sections…",
                "Choose a section of the Inspector to go to",
                Ui,
            ),
        ]),
        &[(ids::OPEN_PDF, Icon::FileText)],
    )
}
