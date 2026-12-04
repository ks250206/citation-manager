use super::{Command, Requirement};

/// #106 (M6-16) Application Shell commands: global navigation, app-wide back/forward,
/// object tabs, panes, region focus, Recents and Favorites (ADR §7). M6-17 adds the
/// contextual availability; here they are descriptors the native host connects.
pub mod ids {
    pub const BACK: &str = "nav.back";
    pub const FORWARD: &str = "nav.forward";
    pub const VIEW_SEARCH: &str = "view.search";
    pub const VIEW_RECENTS: &str = "view.recents";
    pub const VIEW_FAVORITES: &str = "view.favorites";
    pub const SEARCH_ALL: &str = "search.all_library";
    pub const CLOSE_TAB: &str = "tab.close";
    pub const REOPEN_TAB: &str = "tab.reopen";
    pub const NEXT_TAB: &str = "tab.next";
    pub const PREVIOUS_TAB: &str = "tab.previous";
    pub const PIN_TAB: &str = "tab.toggle_pin";
    pub const DUPLICATE_TAB: &str = "tab.duplicate";
    /// #109 the keyboard path of dragging a tab along the strip.
    pub const MOVE_TAB_LEFT: &str = "tab.move_left";
    pub const MOVE_TAB_RIGHT: &str = "tab.move_right";
    pub const TOGGLE_NAVIGATION: &str = "layout.toggle_navigation";
    pub const TOGGLE_INSPECTOR: &str = "layout.toggle_inspector";
    pub const NEXT_REGION: &str = "focus.next_region";
    pub const PREVIOUS_REGION: &str = "focus.previous_region";
    pub const OPEN_PAPER_TAB: &str = "paper.open_tab";
    pub const TOGGLE_FAVORITE: &str = "favorites.toggle";
    pub const CLEAR_RECENTS: &str = "recents.clear";
    pub const CLEAR_FAVORITES: &str = "favorites.clear";
}

pub fn shell_commands() -> Vec<Command> {
    use Requirement::{OnePaper, Ui};
    let commands = super::rows([
        (
            ids::BACK,
            "Back",
            "Show the previous place or object (app-wide history)",
            Ui,
        ),
        (
            ids::FORWARD,
            "Forward",
            "Show the next place or object (app-wide history)",
            Ui,
        ),
        (
            ids::VIEW_SEARCH,
            "Go to Search",
            "Search in the current scope, or show the open search results",
            Ui,
        ),
        (
            ids::VIEW_RECENTS,
            "Go to Recents",
            "Papers and collections you opened recently (kept on this computer only)",
            Ui,
        ),
        (
            ids::VIEW_FAVORITES,
            "Go to Favorites",
            "Papers and collections you starred",
            Ui,
        ),
        (
            ids::SEARCH_ALL,
            "Search Whole Library",
            "Search all papers instead of the current collection",
            Ui,
        ),
        (
            ids::CLOSE_TAB,
            "Close Tab",
            "Close the active tab; drafts are kept",
            Ui,
        ),
        (
            ids::REOPEN_TAB,
            "Reopen Closed Tab",
            "Bring back the most recently closed tab",
            Ui,
        ),
        (
            ids::NEXT_TAB,
            "Next Tab",
            "Activate the tab to the right",
            Ui,
        ),
        (
            ids::PREVIOUS_TAB,
            "Previous Tab",
            "Activate the tab to the left",
            Ui,
        ),
        (
            ids::PIN_TAB,
            "Pin / Unpin Tab",
            "Keep the active tab at the left; tree clicks never replace it",
            Ui,
        ),
        (
            ids::DUPLICATE_TAB,
            "Duplicate Tab",
            "Open the active search (or PDF) again in a new tab",
            Ui,
        ),
        (
            ids::MOVE_TAB_LEFT,
            "Move Tab Left",
            "Move the active tab one place left (pinned tabs stay among the pinned)",
            Ui,
        ),
        (
            ids::MOVE_TAB_RIGHT,
            "Move Tab Right",
            "Move the active tab one place right (pinned tabs stay among the pinned)",
            Ui,
        ),
        (
            ids::TOGGLE_NAVIGATION,
            "Toggle Navigation",
            "Show the navigation and collections, or only the icon rail",
            Ui,
        ),
        (
            ids::TOGGLE_INSPECTOR,
            "Toggle Inspector",
            "Show or hide the details pane (a drawer in narrow windows)",
            Ui,
        ),
        (
            ids::NEXT_REGION,
            "Focus Next Region",
            "Move keyboard focus to the next area of the window",
            Ui,
        ),
        (
            ids::PREVIOUS_REGION,
            "Focus Previous Region",
            "Move keyboard focus to the previous area of the window",
            Ui,
        ),
        (
            ids::OPEN_PAPER_TAB,
            "Open Paper in Tab",
            "Open the selected paper's page in its own tab",
            OnePaper,
        ),
        (
            ids::TOGGLE_FAVORITE,
            "Add / Remove Favorite",
            "Star the selected paper, or the current collection",
            Ui,
        ),
        (
            ids::CLEAR_RECENTS,
            "Clear Recents",
            "Forget the recently opened papers and collections",
            Ui,
        ),
        (
            ids::CLEAR_FAVORITES,
            "Clear Favorites",
            "Remove every favorite (papers and collections stay in the library)",
            Ui,
        ),
    ]);
    use crate::ui::icons::Icon;
    super::with_icons(
        commands,
        &[
            (ids::OPEN_PAPER_TAB, Icon::FileText),
            (ids::TOGGLE_FAVORITE, Icon::Star),
            (ids::TOGGLE_INSPECTOR, Icon::PanelRight),
            (ids::TOGGLE_NAVIGATION, Icon::PanelLeft),
            (ids::BACK, Icon::ArrowLeft),
            (ids::FORWARD, Icon::ArrowRight),
        ],
    )
}
