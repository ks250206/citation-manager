use super::{Command, Requirement};

/// #96 (M6-13) smart collections: saving the Search tab's query, and the explicit
/// operations on a saved one. There is no "add papers" command: a smart collection's
/// members are the papers its query matches (`DisabledReason::SmartMembership`).
pub mod ids {
    pub const SAVE: &str = "search.save_smart";
    pub const EDIT_QUERY: &str = "smart.edit_query";
    pub const RENAME: &str = "smart.rename";
    pub const DELETE: &str = "smart.delete";
}

pub fn smart_commands() -> Vec<Command> {
    use Requirement::{SearchSave, Smart, SmartEditable, SmartValid};
    let commands = super::rows([
        (
            ids::SAVE,
            "Save as Smart Collection…",
            "Keep this search (text, target and filters) as a collection that always lists the papers matching it",
            SearchSave,
        ),
        (
            ids::EDIT_QUERY,
            "Edit Smart Collection Query",
            "Open the smart collection's search in a Search tab, change it and save it back",
            SmartEditable,
        ),
        (
            ids::RENAME,
            "Rename Smart Collection…",
            "Change the smart collection's name (its tab, favorite and view stay)",
            SmartValid,
        ),
        (
            ids::DELETE,
            "Delete Smart Collection…",
            "Delete the saved search; no paper is deleted or changed",
            Smart,
        ),
    ]);
    use crate::ui::icons::Icon;
    super::with_icons(
        commands,
        &[
            (ids::SAVE, Icon::FolderSearch),
            (ids::EDIT_QUERY, Icon::Search),
            (ids::RENAME, Icon::Pencil),
            (ids::DELETE, Icon::Trash),
        ],
    )
}
