use super::Command;

/// Known design examples only. Their feature owners replace these descriptors when connected.
/// #21's PDF/search commands and #26's `api.open_settings` were the earlier placeholders and
/// are connected. #107 (M6-17) registered Split View here for the PDF toolbar; #95 (M6-12)
/// connected it (`commands::pdf`, `pdf.split`), so no placeholder is left. The provider stays
/// for the next feature that has to name a command before it exists.
pub mod ids {}

pub fn deferred_commands() -> Vec<Command> {
    vec![]
}
