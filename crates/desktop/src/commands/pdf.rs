use super::{Command, Requirement};

/// #21: PDF navigation/search/annotation commands and cross search. `pdf.save` is #20's
/// (`commands::pdf_export`); API settings stay with #26.
pub mod ids {
    pub const NEXT_PAGE: &str = "pdf.next_page";
    pub const PREVIOUS_PAGE: &str = "pdf.previous_page";
    pub const FIRST_PAGE: &str = "pdf.first_page";
    pub const LAST_PAGE: &str = "pdf.last_page";
    pub const FIND: &str = "pdf.find";
    pub const FIND_NEXT: &str = "pdf.find_next";
    pub const FIND_PREVIOUS: &str = "pdf.find_previous";
    pub const ZOOM_IN: &str = "pdf.zoom_in";
    pub const ZOOM_OUT: &str = "pdf.zoom_out";
    pub const FIT_WIDTH: &str = "pdf.fit_width";
    pub const ROTATE: &str = "pdf.rotate";
    pub const HIGHLIGHT: &str = "pdf.highlight_selection";
    pub const ADD_NOTE: &str = "pdf.add_note";
    pub const PLACE_NOTE: &str = "pdf.place_note";
    pub const SHOW_ANNOTATIONS: &str = "pdf.show_annotations";
    pub const FULL_TEXT: &str = "search.full_text";
    pub const COPY_LINK: &str = "link.copy";
    pub const OPEN_LINK: &str = "link.open_clipboard";
    /// #107 "Copy" for selected PDF text (the viewer's ⌘C / Ctrl+C).
    pub const COPY_SELECTION: &str = "pdf.copy_selection";
    /// #94 the PDF tab's own page history (⌥← / ⌥→ in the pages; not the app-wide ⌘[ / ⌘]).
    pub const PAGE_BACK: &str = "pdf.page_back";
    pub const PAGE_FORWARD: &str = "pdf.page_forward";
    /// #94 the outline beside the pages, and Focus mode (the PDF only).
    pub const TOGGLE_OUTLINE: &str = "pdf.toggle_outline";
    pub const FOCUS_MODE: &str = "pdf.focus_mode";
    /// #95 Split View: the active PDF beside the PDF tab used before it (or beside itself), the
    /// active PDF twice, scroll sync, and moving the keyboard to the other pane. `pdf.split`
    /// keeps the ID #107 registered as a placeholder.
    pub const SPLIT: &str = "pdf.split";
    pub const SPLIT_SAME: &str = "pdf.split_same";
    pub const SPLIT_SYNC: &str = "pdf.split_sync";
    pub const SPLIT_OTHER_PANE: &str = "pdf.split_other_pane";
    /// #95 the split bar's Swap sides and Close split (wireframe `split-view.svg`).
    pub const SPLIT_SWAP: &str = "pdf.split_swap";
    pub const SPLIT_CLOSE: &str = "pdf.split_close";
}

pub fn pdf_commands() -> Vec<Command> {
    use Requirement::{Library, Pdf, PdfHistory, PdfOutline, PdfSplit, PdfText, Selection, Split};
    let commands = super::rows([
        (
            ids::NEXT_PAGE,
            "Next Page",
            "Show the next PDF page",
            Selection,
        ),
        (
            ids::PREVIOUS_PAGE,
            "Previous Page",
            "Show the previous PDF page",
            Selection,
        ),
        (
            ids::FIRST_PAGE,
            "First Page",
            "Show the first PDF page",
            Selection,
        ),
        (
            ids::LAST_PAGE,
            "Last Page",
            "Show the last PDF page",
            Selection,
        ),
        (ids::FIND, "Find in PDF", "Search the open PDF's text", Pdf),
        (
            ids::FIND_NEXT,
            "Find Next",
            "Next match in the open PDF",
            Selection,
        ),
        (
            ids::FIND_PREVIOUS,
            "Find Previous",
            "Previous match in the open PDF",
            Selection,
        ),
        (ids::ZOOM_IN, "Zoom In", "Enlarge the PDF", Selection),
        (ids::ZOOM_OUT, "Zoom Out", "Shrink the PDF", Selection),
        (
            ids::FIT_WIDTH,
            "Fit Width",
            "Fit the PDF to the pane width",
            Selection,
        ),
        (
            ids::ROTATE,
            "Rotate Pages",
            "Rotate PDF pages clockwise",
            Selection,
        ),
        (
            ids::HIGHLIGHT,
            "Highlight Selection",
            "Highlight the selected PDF text",
            PdfText,
        ),
        (
            ids::ADD_NOTE,
            "Add Page Note",
            "Add a note to the current PDF page",
            Pdf,
        ),
        (
            ids::PLACE_NOTE,
            "Place Note on Current Page",
            "Place the selected unresolved note on the PDF page being viewed",
            Selection,
        ),
        (
            ids::SHOW_ANNOTATIONS,
            "Show Annotations",
            "List highlights and notes of the selected paper",
            Selection,
        ),
        (
            ids::FULL_TEXT,
            "Search Full Text",
            "Search titles, abstracts, annotations and PDF text",
            Library,
        ),
        (
            ids::COPY_LINK,
            "Copy Link to Paper/Page",
            "Copy a paper:// link to the paper or the current PDF page",
            Selection,
        ),
        (
            ids::OPEN_LINK,
            "Open paper:// Link from Clipboard",
            "Jump to the paper, page or annotation a copied paper:// link points to",
            Library,
        ),
        (
            ids::COPY_SELECTION,
            "Copy Selected Text",
            "Copy the text selected in the PDF",
            PdfText,
        ),
        (
            ids::PAGE_BACK,
            "Previous Location in PDF",
            "Go back to the page this PDF tab showed before the last jump (outline, hit, note, link)",
            PdfHistory { forward: false },
        ),
        (
            ids::PAGE_FORWARD,
            "Next Location in PDF",
            "Go forward again in this PDF tab's page history",
            PdfHistory { forward: true },
        ),
        (
            ids::TOGGLE_OUTLINE,
            "Show / Hide Outline",
            "The PDF's table of contents beside the pages",
            PdfOutline,
        ),
        (
            ids::FOCUS_MODE,
            "Focus Mode",
            "Show only the PDF: hide the navigation, outline and annotations (saved panes are kept)",
            Pdf,
        ),
        (
            ids::SPLIT,
            "Split View",
            "Show this PDF beside the PDF tab used before it (or beside itself), each side with its own page, zoom and find",
            PdfSplit,
        ),
        (
            ids::SPLIT_SAME,
            "Split View: This PDF Twice",
            "Show two places of this PDF side by side",
            PdfSplit,
        ),
        (
            ids::SPLIT_SYNC,
            "Sync Split View Scrolling",
            "Turn on or off: scrolling one side scrolls the other by the same number of pages",
            Split,
        ),
        (
            ids::SPLIT_OTHER_PANE,
            "Focus Other Split Pane",
            "Move the keyboard, find and annotation tools to the other side of the Split View",
            Split,
        ),
        (
            ids::SPLIT_SWAP,
            "Swap Split View Sides",
            "Put the left PDF on the right and the right one on the left, each with its page and zoom",
            Split,
        ),
        (
            ids::SPLIT_CLOSE,
            "Close Split View",
            "Show only the side with the keyboard in this tab, at its page and zoom",
            Split,
        ),
    ]);
    use crate::ui::icons::Icon;
    super::with_icons(
        commands,
        &[
            (ids::FIND, Icon::Search),
            (ids::HIGHLIGHT, Icon::Highlighter),
            (ids::ADD_NOTE, Icon::StickyNote),
            (ids::COPY_SELECTION, Icon::Copy),
            (ids::SHOW_ANNOTATIONS, Icon::StickyNote),
            (ids::ROTATE, Icon::RotateCw),
            (ids::PAGE_BACK, Icon::ArrowLeft),
            (ids::PAGE_FORWARD, Icon::ArrowRight),
            (ids::FOCUS_MODE, Icon::Maximize),
            (ids::SPLIT, Icon::Columns),
            (ids::SPLIT_SAME, Icon::Columns),
        ],
    )
}
