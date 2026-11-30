//! Private UI preferences. Persistence belongs to the worker, not the GUI.
pub use cm_core::library_query::{LibrarySort, SortDirection, SortField};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub name: String,
    pub visible: bool,
    pub width: u16,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub version: u8,
    pub columns: Vec<Column>,
    pub sort: LibrarySort,
    pub navigation_width: u16,
    pub details_width: u16,
    pub reading: bool,
    pub details_tab: String,
    /// Vim-style Normal mode for the library table (j/k/gg/G/y and /). Off = plain keys only.
    #[serde(default = "enabled")]
    pub vim: bool,
    /// Most-recent-first Command Palette history (command IDs only, no arguments).
    #[serde(default)]
    pub recent_commands: Vec<String>,
    /// #87 colour scheme: Light, Dark or follow the system appearance.
    #[serde(default)]
    pub theme: ThemeMode,
    /// #87 display density of tables, lists and buttons.
    #[serde(default)]
    pub density: Density,
    /// #93 how paper lists are shown: table, two-line compact rows or cards.
    #[serde(default)]
    pub list_layout: ListLayout,
}
/// #93 the form of a paper list (Library, Trash, collections, paper-only searches).
/// `Table` is the layout used before #93.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ListLayout {
    #[default]
    Table,
    Compact,
    Cards,
}
impl ListLayout {
    pub const ALL: [ListLayout; 3] = [ListLayout::Table, ListLayout::Compact, ListLayout::Cards];
    pub fn label(self) -> &'static str {
        match self {
            ListLayout::Table => "Table",
            ListLayout::Compact => "Compact",
            ListLayout::Cards => "Cards",
        }
    }
}
/// #87 colour scheme preference. `System` follows the window appearance reported by the OS.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ThemeMode {
    Light,
    Dark,
    #[default]
    System,
}
impl ThemeMode {
    pub const ALL: [ThemeMode; 3] = [ThemeMode::Light, ThemeMode::Dark, ThemeMode::System];
    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::Light => "Light",
            ThemeMode::Dark => "Dark",
            ThemeMode::System => "System",
        }
    }
}
/// #87 display density. `Comfortable` is the layout used before #87.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
}
impl Density {
    pub const ALL: [Density; 2] = [Density::Compact, Density::Comfortable];
    pub fn label(self) -> &'static str {
        match self {
            Density::Compact => "Compact",
            Density::Comfortable => "Comfortable",
        }
    }
}
fn enabled() -> bool {
    true
}
/// #106 Upper bound of the private window session (`ui-session.json` beside the settings
/// file: tabs, back/forward history, Recents, Favorites, tree expansion, selection and pane
/// state). The desktop owns and validates the format (`cm_desktop::shell::session`); the
/// worker only stores the text under the same private-file rules as the settings.
pub const MAX_SESSION_BYTES: usize = 256 * 1024;
/// #89 Upper bound of the private editing drafts (`ui-drafts.json` beside the settings file:
/// unsaved metadata edits per paper). The desktop owns and validates the format
/// (`cm_desktop::drafts`); the worker only stores the text under the same private-file rules.
pub const MAX_DRAFTS_BYTES: usize = 1024 * 1024;
/// Upper bound for `recent_commands`, matching the palette's history length.
pub const MAX_RECENT_COMMANDS: usize = 16;
/// Library table columns in default display order: (name, default width, visible by
/// default). #93: the user may reorder them; `Settings::valid` accepts any order of these.
/// Title must stay visible so rows remain identifiable.
pub const COLUMNS: [(&str, u16, bool); 8] = [
    ("Author", 160, true),
    ("Title", 300, true),
    ("Year", 60, true),
    ("Journal", 170, true),
    ("PDF", 50, true),
    ("Type", 110, false),
    ("DOI", 180, false),
    ("Added", 100, false),
];
/// The column layout written before #84 (Title/Year/Type/DOI, all visible by default).
const LEGACY_COLUMNS: [&str; 4] = ["Title", "Year", "Type", "DOI"];
/// The default column layout (order, widths and visibility of [`COLUMNS`]).
pub fn default_columns() -> Vec<Column> {
    COLUMNS
        .into_iter()
        .map(|(name, width, visible)| Column {
            name: name.into(),
            visible,
            width,
        })
        .collect()
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            columns: default_columns(),
            sort: LibrarySort::default(),
            navigation_width: 220,
            details_width: 380,
            reading: false,
            details_tab: "Info".into(),
            vim: true,
            recent_commands: vec![],
            theme: ThemeMode::default(),
            density: Density::default(),
            list_layout: ListLayout::default(),
        }
    }
}
impl Settings {
    pub fn valid(&self) -> bool {
        self.version == 1
            && (160..=360).contains(&self.navigation_width)
            && (300..=700).contains(&self.details_width)
            && ["Info", "Notes", "PDF"].contains(&self.details_tab.as_str())
            // #93 columns can be reordered: each known column exactly once, in any order.
            && self.columns.len() == COLUMNS.len()
            && COLUMNS
                .iter()
                .all(|(name, _, _)| self.columns.iter().filter(|c| c.name == *name).count() == 1)
            && self.columns.iter().all(|c| (50..=800).contains(&c.width))
            && self.columns.iter().any(|c| c.name == "Title" && c.visible)
            && self.recent_commands.len() <= MAX_RECENT_COMMANDS
            && self.recent_commands.iter().all(|id| {
                (3..=96).contains(&id.len())
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._".contains(&b))
            })
    }
    /// Bring a settings file written by an older version to the current column layout.
    /// The pre-#84 four-column table keeps its widths; visibility follows the new
    /// defaults (Author/Title/Year/Journal/PDF shown, Type/DOI/Added via the column
    /// toggles), since the old file never chose anything for columns that did not exist.
    /// Any other layout is left as it is and still has to pass `valid`.
    pub fn upgrade(&mut self) {
        let legacy = self.columns.len() == LEGACY_COLUMNS.len()
            && self
                .columns
                .iter()
                .zip(LEGACY_COLUMNS)
                .all(|(c, name)| c.name == name);
        if !legacy {
            return;
        }
        let old = std::mem::replace(&mut self.columns, default_columns());
        for column in &mut self.columns {
            if let Some(previous) = old.iter().find(|c| c.name == column.name) {
                column.width = previous.width;
            }
        }
    }
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SettingsLoaded {
    pub settings: Settings,
    pub warning: Option<String>,
    /// Raw user keymap document (`keymap.json` beside the settings file), if one exists.
    /// The desktop validates it as a whole and falls back to defaults with diagnostics.
    pub keymap: Option<Vec<u8>>,
    /// Where a user keymap is read from, for display; present even when no file exists.
    pub keymap_path: Option<std::path::PathBuf>,
}
