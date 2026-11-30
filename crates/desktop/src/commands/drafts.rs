use super::{Command, Requirement};

/// #89 (M6-6) the actions on a paper's unsaved editing draft. The toolbar, the row menu, the
/// list badge's menu and the palette all run these through the registry, so they show the
/// same availability and reasons. Saving still goes through a preview the person confirms.
pub mod ids {
    pub const SAVE: &str = "draft.save";
    pub const DISCARD: &str = "draft.discard";
    pub const RESOLVE: &str = "draft.resolve";
    /// The list of every paper with a draft (status bar, palette).
    pub const LIST: &str = "draft.list";
}

pub fn draft_commands() -> Vec<Command> {
    use crate::ui::icons::Icon;
    use Requirement::{Draft, DraftConflict, Ui};
    super::with_icons(
        super::rows([
            (
                ids::SAVE,
                "Save Draft (Preview)…",
                "Show what saving the paper's draft would change, then save it after you confirm",
                Draft,
            ),
            (
                ids::DISCARD,
                "Discard Draft",
                "Drop the paper's unsaved edits; the stored paper is unchanged (Undo in the notice)",
                Draft,
            ),
            (
                ids::RESOLVE,
                "Resolve Draft Conflict…",
                "The paper changed elsewhere: compare field by field, then keep the draft, take the stored values or discard",
                DraftConflict,
            ),
            (
                ids::LIST,
                "Unsaved Drafts…",
                "List every paper with unsaved edits, to open, save or discard them",
                Ui,
            ),
        ]),
        &[
            (ids::SAVE, Icon::Check),
            (ids::DISCARD, Icon::Undo),
            (ids::RESOLVE, Icon::TriangleAlert),
        ],
    )
}
