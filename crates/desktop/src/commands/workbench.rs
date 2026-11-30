use super::{Command, Requirement};

/// Workbench (#15/#16) commands the native host connects: screens, layout, organization
/// and keyboard settings. Additive feature module; library/import IDs live in `library`.
pub mod ids {
    pub const VIEW_LIBRARY: &str = "view.library";
    pub const VIEW_IMPORT_REVIEW: &str = "view.import_review";
    pub const VIEW_PDFS: &str = "view.pdfs";
    pub const VIEW_ORGANIZE: &str = "view.organize";
    pub const RELOAD: &str = "library.reload";
    pub const CLEAR_FILTERS: &str = "library.clear_filters";
    pub const SHOW_TRASH: &str = "library.show_trash";
    pub const SHOW_ALL: &str = "library.show_all";
    pub const TRASH: &str = "paper.move_to_trash";
    pub const DISCARD: &str = "paper.discard_edits";
    pub const READING: &str = "layout.toggle_reading";
    pub const EXPORT: &str = "export.bibliography";
    pub const TOGGLE_VIM: &str = "keymap.toggle_vim";
    /// #87 Light → Dark → System → Light.
    pub const CYCLE_THEME: &str = "appearance.cycle_theme";
    /// #87 Compact ↔ Comfortable.
    pub const TOGGLE_DENSITY: &str = "appearance.toggle_density";
    pub const RELOAD_KEYMAP: &str = "keymap.reload";
    pub const COPY_DEFAULT_KEYMAP: &str = "keymap.copy_default";
    /// #107 the collection actions (toolbar, tree menu, palette).
    pub const RENAME_COLLECTION: &str = "collection.rename";
    pub const NEW_SUBCOLLECTION: &str = "collection.new_child";
}

pub fn workbench_commands() -> Vec<Command> {
    use Requirement::{Collection, Library, Selection, Ui};
    let commands = super::rows([
        (
            ids::VIEW_LIBRARY,
            "Go to Library",
            "Show all papers in the active list tab",
            Ui,
        ),
        (
            ids::VIEW_IMPORT_REVIEW,
            "Go to Import Review",
            "Show pending import previews and decisions",
            Ui,
        ),
        (
            ids::VIEW_PDFS,
            // #92 adding papers starts in Add Papers; this is the PDF inspection screen it
            // hands PDFs to (also where PDFs are attached to the selected paper).
            "Go to Add PDFs",
            "The PDF inspection screen: register PDFs after review, or attach them to the selected paper",
            Library,
        ),
        (
            ids::VIEW_ORGANIZE,
            "Settings: Organize & Export",
            "Open the Settings tab: collections, tags, export and layout settings",
            Ui,
        ),
        (
            ids::RELOAD,
            "Reload Library",
            "Re-run the current library query",
            Library,
        ),
        (
            ids::CLEAR_FILTERS,
            "Clear Filters",
            "Reset keyword, author, year, type, PDF, collection and tag filters",
            Library,
        ),
        (
            ids::SHOW_TRASH,
            "Show Trash",
            "List papers moved to Trash",
            Library,
        ),
        (
            ids::SHOW_ALL,
            "Show All Papers",
            "List all active papers",
            Library,
        ),
        (
            ids::TRASH,
            "Move Paper to Trash / Restore",
            "Move the selected paper to Trash, or restore it from Trash",
            Selection,
        ),
        (
            ids::DISCARD,
            "Discard Metadata Edits",
            "Restore the unsaved form to the stored values",
            Ui,
        ),
        (
            ids::READING,
            "Toggle Reading Layout",
            "Expand the details pane or return to three panes",
            Ui,
        ),
        (
            ids::EXPORT,
            "Export Bibliography",
            "Write the selected papers to a new BibTeX/RIS file (none selected: choose in Settings)",
            Library,
        ),
        (
            ids::TOGGLE_VIM,
            "Toggle Vim Keys",
            "Turn j/k/gg/G/y and / navigation in the library table on or off",
            Ui,
        ),
        (
            ids::CYCLE_THEME,
            "Switch Theme",
            "Cycle Light, Dark and System (follows the OS) colours; saved in settings",
            Ui,
        ),
        (
            ids::TOGGLE_DENSITY,
            "Toggle Density",
            "Switch between Compact and Comfortable rows and controls; saved in settings",
            Ui,
        ),
        (
            ids::RELOAD_KEYMAP,
            "Reload Keymap",
            "Re-read keymap.json beside the settings file",
            Ui,
        ),
        (
            ids::COPY_DEFAULT_KEYMAP,
            "Copy Default Keymap JSON",
            "Copy the built-in keymap document to start a keymap.json",
            Ui,
        ),
        (
            ids::RENAME_COLLECTION,
            "Rename Collection…",
            "Rename (or move) the collection in Settings; saved when you press Save collection",
            Collection,
        ),
        (
            ids::NEW_SUBCOLLECTION,
            "New Subcollection…",
            "Create a collection inside this one; saved when you press Create collection",
            Collection,
        ),
    ]);
    use crate::ui::icons::Icon;
    super::with_icons(
        commands,
        &[
            (ids::EXPORT, Icon::Download),
            (ids::TRASH, Icon::Trash),
            (ids::RENAME_COLLECTION, Icon::Pencil),
            (ids::NEW_SUBCOLLECTION, Icon::FolderPlus),
            (ids::VIEW_PDFS, Icon::FileText),
            (ids::RELOAD, Icon::Refresh),
        ],
    )
}
