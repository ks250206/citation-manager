use super::{Command, Requirement};

/// #93 (M6-10) list forms, columns and pane sizes. The pane toggles themselves are the
/// shell's `layout.toggle_navigation` / `layout.toggle_inspector` (⌘B / ⌥⌘B).
pub mod ids {
    pub const TABLE: &str = "list.view_table";
    pub const COMPACT: &str = "list.view_compact";
    pub const CARDS: &str = "list.view_cards";
    pub const RESET_COLUMNS: &str = "library.reset_columns";
    pub const WIDEN_NAVIGATION: &str = "layout.widen_navigation";
    pub const NARROW_NAVIGATION: &str = "layout.narrow_navigation";
    pub const WIDEN_INSPECTOR: &str = "layout.widen_inspector";
    pub const NARROW_INSPECTOR: &str = "layout.narrow_inspector";
    pub const RESET_PANES: &str = "layout.reset_panes";
}

pub fn view_commands() -> Vec<Command> {
    use crate::ui::icons::Icon;
    use Requirement::Ui;
    super::with_icons(
        super::rows([
            (
                ids::TABLE,
                "Show List as Table",
                "One row per paper with sortable, resizable columns (saved)",
                Ui,
            ),
            (
                ids::COMPACT,
                "Show List as Compact Rows",
                "Two lines per paper: title, then authors · year · journal (saved)",
                Ui,
            ),
            (
                ids::CARDS,
                "Show List as Cards",
                "A grid of cards with title, authors, year, journal and badges (saved)",
                Ui,
            ),
            (
                ids::RESET_COLUMNS,
                "Reset Column Order and Widths",
                "Put the table columns back in their default order and widths (shown columns stay)",
                Ui,
            ),
            (
                ids::WIDEN_NAVIGATION,
                "Widen Navigation",
                "Make the navigation and collections pane wider (also: drag its edge)",
                Ui,
            ),
            (
                ids::NARROW_NAVIGATION,
                "Narrow Navigation",
                "Make the navigation and collections pane narrower (also: drag its edge)",
                Ui,
            ),
            (
                ids::WIDEN_INSPECTOR,
                "Widen Inspector",
                "Make the details pane wider (also: drag its edge)",
                Ui,
            ),
            (
                ids::NARROW_INSPECTOR,
                "Narrow Inspector",
                "Make the details pane narrower (also: drag its edge)",
                Ui,
            ),
            (
                ids::RESET_PANES,
                "Reset Pane Widths",
                "Default widths for the navigation and the Inspector, both shown",
                Ui,
            ),
        ]),
        &[(ids::RESET_COLUMNS, Icon::Columns)],
    )
}
