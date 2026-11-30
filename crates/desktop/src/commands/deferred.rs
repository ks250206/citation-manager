use super::{Command, Requirement};

/// Known design examples only. Their feature owners replace these descriptors when connected.
/// #21's PDF/search commands and #26's `api.open_settings` were the earlier placeholders and
/// are connected. #107 (M6-17) registers Split here: the PDF toolbar names it, but Split View
/// is M6-12 (#95), so it is shown disabled with that reason and never runs.
pub mod ids {
    pub const SPLIT: &str = "pdf.split";
}

pub fn deferred_commands() -> Vec<Command> {
    vec![
        Command::new(
            ids::SPLIT,
            "Split View",
            "Show this PDF side by side with another paper or note",
            Requirement::Deferred {
                issue: 95,
                reason: "Split View arrives with M6-12",
            },
        )
        .with_icon(crate::ui::icons::Icon::Columns),
    ]
}
