use super::{Command, Requirement};

/// #90 (M6-7) the unified search component: running a search, choosing what it looks in,
/// its filter chips and history, and walking the results with the keyboard. `search.focus`
/// (⌘F), `search.all_library` (⇧⌘F) and `view.search` (⌘2) stay where #21 / #106 put them.
pub mod ids {
    pub const RUN: &str = "search.run";
    pub const TARGET_ALL: &str = "search.target_all";
    pub const TARGET_PAPERS: &str = "search.target_papers";
    pub const TARGET_PDF_TEXT: &str = "search.target_pdf_text";
    pub const TARGET_NOTES: &str = "search.target_notes";
    pub const ADD_FILTER: &str = "search.add_filter";
    pub const HISTORY: &str = "search.history";
    pub const CLEAR_HISTORY: &str = "search.clear_history";
    pub const NEXT_HIT: &str = "search.next_hit";
    pub const PREVIOUS_HIT: &str = "search.previous_hit";
    pub const OPEN_HIT: &str = "search.open_hit";
    pub const EXPAND_HIT: &str = "search.expand_hit";
    pub const COLLAPSE_HIT: &str = "search.collapse_hit";
}

pub fn search_commands() -> Vec<Command> {
    use Requirement::{Library, Ui};
    let commands = super::rows([
        (
            ids::RUN,
            "Search Now",
            "Run the search in the box now, 1–2 character terms included (↩)",
            Library,
        ),
        (
            ids::TARGET_ALL,
            "Search In: All",
            "Search papers, PDF text and notes",
            Ui,
        ),
        (
            ids::TARGET_PAPERS,
            "Search In: Papers",
            "Search titles, authors, abstracts, journals, tags and identifiers",
            Ui,
        ),
        (
            ids::TARGET_PDF_TEXT,
            "Search In: PDF Text",
            "Search the text of attached PDFs",
            Ui,
        ),
        (
            ids::TARGET_NOTES,
            "Search In: Notes",
            "Search highlights, comments and notes",
            Ui,
        ),
        (
            ids::ADD_FILTER,
            "Add Search Filter…",
            "Filter the search by year, PDF, type, author, collection or tag",
            Ui,
        ),
        (
            ids::HISTORY,
            "Recent Searches…",
            "Run a search again (kept on this computer only)",
            Ui,
        ),
        (
            ids::CLEAR_HISTORY,
            "Clear Search History",
            "Forget the searches kept on this computer",
            Ui,
        ),
        (
            ids::NEXT_HIT,
            "Next Search Result",
            "Move to the next search result",
            Ui,
        ),
        (
            ids::PREVIOUS_HIT,
            "Previous Search Result",
            "Move to the previous search result",
            Ui,
        ),
        (
            ids::OPEN_HIT,
            "Open Search Result",
            "Open the paper, the PDF at the page or the note of the result",
            Ui,
        ),
        (
            ids::EXPAND_HIT,
            "Show All Pages",
            "Show every page hit of the paper",
            Ui,
        ),
        (
            ids::COLLAPSE_HIT,
            "Show Fewer Pages",
            "Show only the first page hits of the paper",
            Ui,
        ),
    ]);
    use crate::ui::icons::Icon;
    super::with_icons(
        commands,
        &[
            (ids::RUN, Icon::Search),
            (ids::ADD_FILTER, Icon::Plus),
            (ids::HISTORY, Icon::Clock),
            (ids::CLEAR_HISTORY, Icon::Trash),
        ],
    )
}
