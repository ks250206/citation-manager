use super::{Command, Requirement};

/// Only the known library/import and navigation surface. This is not a product-wide ID list.
pub mod ids {
    pub const NEXT: &str = "library.select_next";
    pub const PREVIOUS: &str = "library.select_previous";
    pub const FIRST: &str = "library.select_first";
    pub const LAST: &str = "library.select_last";
    pub const OPEN: &str = "paper.open";
    pub const SEARCH: &str = "search.focus";
    pub const COPY: &str = "citation.copy";
    pub const RESTORE_FOCUS: &str = "focus.restore";
    pub const PALETTE: &str = "palette.open";
    pub const NEW: &str = "paper.new";
    pub const SAVE: &str = "paper.save";
    pub const DOI: &str = "paper.add_by_doi";
    pub const IMPORT: &str = "import.bibliography";
    /// #84: RIS has its own entry next to BibTeX (Import menu and the palette).
    pub const IMPORT_RIS: &str = "import.ris";
    /// #92 Add Papers (Universal Add): the ＋ Add button, ⇧⌘N and the toolbar's Add. The ID
    /// is the one #84 registered for the ＋ Add menu, kept so keymaps naming it stay valid.
    pub const ADD_MENU: &str = "add.menu";
    /// #84 row context menu for the selection (Shift+F10 / Menu key).
    pub const ACTIONS: &str = "paper.actions";
    pub const SELECT_ALL: &str = "library.select_all";
    pub const COLUMNS: &str = "library.columns";
    pub const SORT_AUTHOR: &str = "library.sort_author";
    pub const SORT_TITLE: &str = "library.sort_title";
    pub const SORT_YEAR: &str = "library.sort_year";
    pub const SORT_JOURNAL: &str = "library.sort_journal";
    pub const SORT_ADDED: &str = "library.sort_added";
    /// #107 "Import" in the toolbar when nothing is selected: BibTeX or RIS.
    pub const IMPORT_MENU: &str = "import.menu";
    /// #107 "Tag" for one or more selected papers (the bulk tag menu).
    pub const TAG: &str = "paper.tag";
}

pub fn library_commands() -> Vec<Command> {
    use Requirement::{Cite, Filing, Library, OnePaper, Selection, Ui};
    let commands = super::rows([
        (
            ids::NEXT,
            "Next paper",
            "Select the next library/search row",
            Library,
        ),
        (
            ids::PREVIOUS,
            "Previous paper",
            "Select the previous library/search row",
            Library,
        ),
        (
            ids::FIRST,
            "First paper",
            "Select the first library/search row",
            Library,
        ),
        (
            ids::LAST,
            "Last paper",
            "Select the last library/search row",
            Library,
        ),
        (
            ids::OPEN,
            // #107: this is what ↩ always did (focus the metadata form), so the toolbar's
            // "Edit" and the palette say the same thing. One paper only.
            "Edit Paper",
            "Edit the open paper's details; nothing is saved until you press Save",
            OnePaper,
        ),
        (
            ids::SEARCH,
            "Focus search",
            "Focus the search box (papers, PDF text and notes in the current scope)",
            Ui,
        ),
        (
            ids::COPY,
            "Copy Citation",
            "Copy the selected papers' citations in the format chosen last (list order)",
            Cite,
        ),
        (
            ids::RESTORE_FOCUS,
            "Restore focus",
            "Request return to the library/search navigation host",
            Ui,
        ),
        (
            ids::PALETTE,
            "Command Palette",
            "Request the command palette",
            Ui,
        ),
        (
            ids::NEW,
            "New paper",
            "Create a manual paper draft",
            Library,
        ),
        (
            ids::SAVE,
            "Save paper",
            "Save the current manual paper draft",
            Library,
        ),
        (
            ids::DOI,
            "Add Paper by DOI…",
            "Open Add Papers for a DOI; metadata is fetched only when you press Fetch",
            Library,
        ),
        (
            ids::IMPORT,
            "Import BibTeX…",
            "Choose a .bib file in Add Papers; duplicates and problems open Import review",
            Library,
        ),
        (
            ids::IMPORT_RIS,
            "Import RIS…",
            "Choose a .ris file in Add Papers; duplicates and problems open Import review",
            Library,
        ),
        (
            ids::ADD_MENU,
            "Add Papers…",
            "Paste a DOI, link, title, BibTeX or RIS, or drop PDFs, a folder or a .bib/.ris file",
            Ui,
        ),
        (
            ids::ACTIONS,
            "Paper Actions…",
            "Open, copy citation, collections, tags and Trash for the selected papers",
            Selection,
        ),
        (
            ids::SELECT_ALL,
            "Select All Papers",
            "Select every paper on the loaded page",
            Library,
        ),
        (
            ids::COLUMNS,
            "Table Columns…",
            "Show or hide Author, Journal, PDF, Type, DOI and Added columns",
            Ui,
        ),
        (
            ids::SORT_AUTHOR,
            "Sort by First Author",
            "Sort the library by first author (again: reverse)",
            Library,
        ),
        (
            ids::SORT_TITLE,
            "Sort by Title",
            "Sort the library by title (again: reverse)",
            Library,
        ),
        (
            ids::SORT_YEAR,
            "Sort by Year",
            "Sort the library by year (again: reverse)",
            Library,
        ),
        (
            ids::SORT_JOURNAL,
            "Sort by Journal",
            "Sort the library by journal (again: reverse)",
            Library,
        ),
        (
            ids::SORT_ADDED,
            "Sort by Date Added",
            "Newest papers first (again: oldest first)",
            Library,
        ),
        (
            ids::IMPORT_MENU,
            "Import…",
            "Import a BibTeX or RIS file; you review the preview before anything is saved",
            Ui,
        ),
        (
            ids::TAG,
            "Tag Papers…",
            "Add or remove a tag on the selected papers",
            Filing,
        ),
    ]);
    use crate::ui::icons::Icon;
    super::with_icons(
        commands,
        &[
            (ids::ADD_MENU, Icon::Plus),
            (ids::IMPORT_MENU, Icon::Import),
            (ids::IMPORT, Icon::Import),
            (ids::IMPORT_RIS, Icon::Import),
            (ids::OPEN, Icon::Pencil),
            (ids::COPY, Icon::Quote),
            (ids::TAG, Icon::Tag),
            (ids::NEW, Icon::Plus),
            (ids::SEARCH, Icon::Search),
        ],
    )
}
