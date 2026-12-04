//! #88 Every keyboard shortcut the native host binds, in one table, and the text shown for a
//! command in tooltips, menus, labels and the Command Palette.
//!
//! The native host registers its GPUI key bindings from [`FIXED`] (`native::key_bindings`)
//! and dispatches the PDF Vim keys from [`VIEWER_VIM`], so the text shown next to a command
//! is read from the same table that makes the key work; no view writes shortcut text by
//! hand. The user's `keymap.json` ([`Keymap`]) adds the configurable bindings on top.
//! GPUI-free so the default lane tests it.
use crate::commands::{
    CommandRegistry, citation_ids as citation, ids, pdf_ids as pdf, search_ids as search,
    shell_ids as shell, view_ids as view, workbench_ids as wb,
};
use crate::keymap::{Context, Keymap, Mode};

/// One GPUI action the native host binds. The native host maps each variant to its action
/// type in an exhaustive `match`, so a new variant cannot be left unbound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bound {
    New,
    Save,
    Refresh,
    Find,
    OpenPalette,
    PaletteNext,
    PalettePrevious,
    PaletteClose,
    CopySelection,
    AnnotationUndo,
    AnnotationRedo,
    NextField,
    PreviousField,
    Quit,
    Back,
    ShowLibrary,
    ShowImportReview,
    ShowOrganize,
    SelectNext,
    SelectPrevious,
    EditSelected,
    ExtendNext,
    ExtendPrevious,
    SelectAll,
    ShowActions,
    TrashSelected,
    CopyCitation,
    MenuNext,
    MenuPrevious,
    MenuOpenSubmenu,
    MenuCloseSubmenu,
    MenuConfirm,
    MenuClose,
    /// #88 arrow keys inside a tab list, tree or toolbar move focus between its items.
    FocusNext,
    FocusPrevious,
    /// #88 Esc on a toast or dialog.
    Dismiss,
    // #106 Application Shell (ADR §7).
    ShowSearch,
    ShowRecents,
    ShowFavorites,
    SearchAll,
    HistoryBack,
    HistoryForward,
    CloseTab,
    ReopenTab,
    NextTab,
    PreviousTab,
    ToggleNavigation,
    ToggleInspector,
    NextRegion,
    PreviousRegion,
    OpenPaperTab,
    // #90 the unified search: the results list and the search box.
    SearchNextHit,
    SearchPreviousHit,
    SearchOpenHit,
    SearchExpandHit,
    SearchCollapseHit,
    /// #92 Add Papers (Universal Add).
    AddPapers,
    // #93 the list forms.
    ShowTable,
    ShowCompact,
    ShowCards,
    // #94 the PDF tab: its page history and Focus mode.
    PdfPageBack,
    PdfPageForward,
    PdfFocusMode,
    // #95 Split View.
    SplitView,
    SplitSync,
    SplitOtherPane,
    /// #97 the Copy Citation As format menu.
    CopyCitationAs,
    /// #109 move the active tab one place left / right.
    MoveTabLeft,
    MoveTabRight,
}

/// A key binding: keys in the keymap's canonical spelling (`Cmd+n`, `Shift+F10`; `Cmd` is
/// Ctrl off macOS), the GPUI key context it is active in, the action and the palette command
/// it performs, if the same operation is also a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fixed {
    pub keys: &'static str,
    pub context: Option<&'static str>,
    pub action: Bound,
    pub command: Option<&'static str>,
}

const fn bind(
    keys: &'static str,
    context: &'static str,
    action: Bound,
    command: Option<&'static str>,
) -> Fixed {
    Fixed {
        keys,
        context: Some(context),
        action,
        command,
    }
}

/// Key contexts of the shared components (`ui::components`).
pub mod contexts {
    pub const LIBRARY: &str = "Library";
    pub const PALETTE: &str = "Palette";
    pub const PDF_VIEWER: &str = "PdfViewer";
    pub const PAPER_TABLE: &str = "PaperTable";
    pub const MENU: &str = "Menu";
    /// Tab lists, trees and toolbars: ←/→ or ↑/↓ move between items.
    pub const TAB_LIST: &str = "TabList";
    pub const TREE: &str = "Tree";
    pub const TOAST: &str = "Toast";
    pub const DIALOG: &str = "Dialog";
    /// #90 the search results list (↑/↓ move, →/← expand / collapse pages, ↩ opens).
    pub const SEARCH_RESULTS: &str = "SearchResults";
    /// #90 around the header's search box: ↓ moves into the results.
    pub const SEARCH_BOX: &str = "SearchBox";
}
use contexts as cx;

/// Bindings in registration order. GPUI prefers the later of two bindings for the same keys
/// in the same context; the order is the one the host used before #88.
pub const FIXED: &[Fixed] = &[
    bind("Cmd+n", cx::LIBRARY, Bound::New, Some(ids::NEW)),
    bind("Cmd+s", cx::LIBRARY, Bound::Save, Some(ids::SAVE)),
    bind("Cmd+r", cx::LIBRARY, Bound::Refresh, Some(wb::RELOAD)),
    bind("Cmd+f", cx::LIBRARY, Bound::Find, Some(ids::SEARCH)),
    bind("Cmd+k", cx::LIBRARY, Bound::OpenPalette, Some(ids::PALETTE)),
    bind("Down", cx::PALETTE, Bound::PaletteNext, None),
    bind("Up", cx::PALETTE, Bound::PalettePrevious, None),
    bind("Esc", cx::PALETTE, Bound::PaletteClose, None),
    bind(
        "Cmd+c",
        cx::PDF_VIEWER,
        Bound::CopySelection,
        Some(pdf::COPY_SELECTION),
    ),
    bind("Cmd+z", cx::PDF_VIEWER, Bound::AnnotationUndo, None),
    bind("Cmd+Shift+z", cx::PDF_VIEWER, Bound::AnnotationRedo, None),
    bind("Tab", cx::LIBRARY, Bound::NextField, None),
    bind("Shift+Tab", cx::LIBRARY, Bound::PreviousField, None),
    Fixed {
        keys: "Cmd+q",
        context: None,
        action: Bound::Quit,
        command: None,
    },
    bind("Esc", cx::LIBRARY, Bound::Back, Some(ids::RESTORE_FOCUS)),
    bind(
        "Cmd+1",
        cx::LIBRARY,
        Bound::ShowLibrary,
        Some(wb::VIEW_LIBRARY),
    ),
    // #106 (ADR §14.2): ⌘2 is Search now; Import review moved to ⇧⌘I (below).
    bind(
        "Cmd+2",
        cx::LIBRARY,
        Bound::ShowSearch,
        Some(shell::VIEW_SEARCH),
    ),
    bind(
        "Cmd+,",
        cx::LIBRARY,
        Bound::ShowOrganize,
        Some(wb::VIEW_ORGANIZE),
    ),
    bind("Down", cx::PAPER_TABLE, Bound::SelectNext, Some(ids::NEXT)),
    bind(
        "Up",
        cx::PAPER_TABLE,
        Bound::SelectPrevious,
        Some(ids::PREVIOUS),
    ),
    bind(
        "Enter",
        cx::PAPER_TABLE,
        Bound::EditSelected,
        Some(ids::OPEN),
    ),
    bind("Shift+Down", cx::PAPER_TABLE, Bound::ExtendNext, None),
    bind("Shift+Up", cx::PAPER_TABLE, Bound::ExtendPrevious, None),
    bind(
        "Cmd+a",
        cx::PAPER_TABLE,
        Bound::SelectAll,
        Some(ids::SELECT_ALL),
    ),
    bind(
        "Shift+F10",
        cx::PAPER_TABLE,
        Bound::ShowActions,
        Some(ids::ACTIONS),
    ),
    bind(
        "Menu",
        cx::PAPER_TABLE,
        Bound::ShowActions,
        Some(ids::ACTIONS),
    ),
    bind(
        "Delete",
        cx::PAPER_TABLE,
        Bound::TrashSelected,
        Some(wb::TRASH),
    ),
    bind(
        "Cmd+Backspace",
        cx::PAPER_TABLE,
        Bound::TrashSelected,
        Some(wb::TRASH),
    ),
    bind(
        "Cmd+Shift+c",
        cx::PAPER_TABLE,
        Bound::CopyCitation,
        Some(ids::COPY),
    ),
    bind("Down", cx::MENU, Bound::MenuNext, None),
    bind("Up", cx::MENU, Bound::MenuPrevious, None),
    bind("Tab", cx::MENU, Bound::MenuNext, None),
    bind("Shift+Tab", cx::MENU, Bound::MenuPrevious, None),
    bind("Right", cx::MENU, Bound::MenuOpenSubmenu, None),
    bind("Left", cx::MENU, Bound::MenuCloseSubmenu, None),
    bind("Enter", cx::MENU, Bound::MenuConfirm, None),
    bind("Space", cx::MENU, Bound::MenuConfirm, None),
    bind("Esc", cx::MENU, Bound::MenuClose, None),
    // #88 shared components.
    bind("Right", cx::TAB_LIST, Bound::FocusNext, None),
    bind("Left", cx::TAB_LIST, Bound::FocusPrevious, None),
    bind("Down", cx::TREE, Bound::FocusNext, None),
    bind("Up", cx::TREE, Bound::FocusPrevious, None),
    bind("Esc", cx::TOAST, Bound::Dismiss, None),
    bind("Esc", cx::DIALOG, Bound::Dismiss, None),
    // #106 Application Shell (ADR §7). Esc (`Back` above) no longer switches screens: it
    // closes a drawer and returns focus to the main pane; ⌘[ is Back.
    bind(
        "Cmd+3",
        cx::LIBRARY,
        Bound::ShowRecents,
        Some(shell::VIEW_RECENTS),
    ),
    bind(
        "Cmd+4",
        cx::LIBRARY,
        Bound::ShowFavorites,
        Some(shell::VIEW_FAVORITES),
    ),
    bind(
        "Cmd+Shift+i",
        cx::LIBRARY,
        Bound::ShowImportReview,
        Some(wb::VIEW_IMPORT_REVIEW),
    ),
    bind(
        "Cmd+Shift+f",
        cx::LIBRARY,
        Bound::SearchAll,
        Some(shell::SEARCH_ALL),
    ),
    bind("Cmd+[", cx::LIBRARY, Bound::HistoryBack, Some(shell::BACK)),
    bind(
        "Cmd+]",
        cx::LIBRARY,
        Bound::HistoryForward,
        Some(shell::FORWARD),
    ),
    bind(
        "Cmd+w",
        cx::LIBRARY,
        Bound::CloseTab,
        Some(shell::CLOSE_TAB),
    ),
    bind(
        "Cmd+Shift+t",
        cx::LIBRARY,
        Bound::ReopenTab,
        Some(shell::REOPEN_TAB),
    ),
    bind(
        "Ctrl+Tab",
        cx::LIBRARY,
        Bound::NextTab,
        Some(shell::NEXT_TAB),
    ),
    bind(
        "Ctrl+Shift+Tab",
        cx::LIBRARY,
        Bound::PreviousTab,
        Some(shell::PREVIOUS_TAB),
    ),
    bind(
        "Cmd+b",
        cx::LIBRARY,
        Bound::ToggleNavigation,
        Some(shell::TOGGLE_NAVIGATION),
    ),
    bind(
        "Cmd+Alt+b",
        cx::LIBRARY,
        Bound::ToggleInspector,
        Some(shell::TOGGLE_INSPECTOR),
    ),
    bind(
        "F6",
        cx::LIBRARY,
        Bound::NextRegion,
        Some(shell::NEXT_REGION),
    ),
    bind(
        "Shift+F6",
        cx::LIBRARY,
        Bound::PreviousRegion,
        Some(shell::PREVIOUS_REGION),
    ),
    bind(
        "Cmd+Enter",
        cx::PAPER_TABLE,
        Bound::OpenPaperTab,
        Some(shell::OPEN_PAPER_TAB),
    ),
    // #90 (M6-7) the search results, and ↓ from the search box into them. The box itself
    // keeps every other key (text inputs take precedence, ADR §7).
    bind(
        "Down",
        cx::SEARCH_RESULTS,
        Bound::SearchNextHit,
        Some(search::NEXT_HIT),
    ),
    bind(
        "Up",
        cx::SEARCH_RESULTS,
        Bound::SearchPreviousHit,
        Some(search::PREVIOUS_HIT),
    ),
    bind(
        "Enter",
        cx::SEARCH_RESULTS,
        Bound::SearchOpenHit,
        Some(search::OPEN_HIT),
    ),
    bind(
        "Right",
        cx::SEARCH_RESULTS,
        Bound::SearchExpandHit,
        Some(search::EXPAND_HIT),
    ),
    bind(
        "Left",
        cx::SEARCH_RESULTS,
        Bound::SearchCollapseHit,
        Some(search::COLLAPSE_HIT),
    ),
    bind(
        "Down",
        cx::SEARCH_BOX,
        Bound::SearchNextHit,
        Some(search::NEXT_HIT),
    ),
    // #92 (M6-9) Add Papers. ⌘N stays New paper (the manual form).
    bind(
        "Cmd+Shift+n",
        cx::LIBRARY,
        Bound::AddPapers,
        Some(ids::ADD_MENU),
    ),
    // #93 (M6-10) the list forms: ⌥⌘1–3 (⌘1–⌘4 are the global navigation, ADR §14.2).
    bind(
        "Cmd+Alt+1",
        cx::LIBRARY,
        Bound::ShowTable,
        Some(view::TABLE),
    ),
    bind(
        "Cmd+Alt+2",
        cx::LIBRARY,
        Bound::ShowCompact,
        Some(view::COMPACT),
    ),
    bind(
        "Cmd+Alt+3",
        cx::LIBRARY,
        Bound::ShowCards,
        Some(view::CARDS),
    ),
    // #94 (M6-11) the PDF tab's page history (ADR §6.4: ⌥← / ⌥→ while the pages have focus;
    // ⌘[ / ⌘] stay the app-wide history) and Focus mode (⇧⌘↩, unused before).
    bind(
        "Alt+Left",
        cx::PDF_VIEWER,
        Bound::PdfPageBack,
        Some(pdf::PAGE_BACK),
    ),
    bind(
        "Alt+Right",
        cx::PDF_VIEWER,
        Bound::PdfPageForward,
        Some(pdf::PAGE_FORWARD),
    ),
    bind(
        "Cmd+Shift+Enter",
        cx::LIBRARY,
        Bound::PdfFocusMode,
        Some(pdf::FOCUS_MODE),
    ),
    // #95 (M6-12) Split View (ADR §23): ⌘\ opens it from a PDF tab, ⌥⌘S turns scroll sync on
    // or off, ⌥⌘O moves the keyboard to the other pane. Window-wide (`Library`), so they work
    // from either pane and from the split's own bar; none was bound before in any context.
    bind("Cmd+\\", cx::LIBRARY, Bound::SplitView, Some(pdf::SPLIT)),
    bind(
        "Cmd+Alt+s",
        cx::LIBRARY,
        Bound::SplitSync,
        Some(pdf::SPLIT_SYNC),
    ),
    bind(
        "Cmd+Alt+o",
        cx::LIBRARY,
        Bound::SplitOtherPane,
        Some(pdf::SPLIT_OTHER_PANE),
    ),
    // #97 (M6-14) Copy Citation As… (⌥⌘C, Ctrl+Alt+C off macOS): the format menu,
    // window-wide so it works from the list, the Inspector and a PDF tab. It opens on the
    // format used last, so ⌥⌘C ↩ copies in it from anywhere; ⌘⇧C (table) and Vim `y` copy
    // directly. No binding used these keys in any context before.
    bind(
        "Cmd+Alt+c",
        cx::LIBRARY,
        Bound::CopyCitationAs,
        Some(citation::COPY_AS),
    ),
    // #109 (M6-19) the keyboard path of dragging tabs (ADR §26): ⌃⇧PgUp / ⌃⇧PgDn move the
    // active tab within its group, window-wide; Shift+F10 / Menu with the tab strip focused (F6)
    // open the active tab's menu (move, Split View sides, pin, close). No binding used these
    // keys in these contexts before.
    bind(
        "Ctrl+Shift+PageUp",
        cx::LIBRARY,
        Bound::MoveTabLeft,
        Some(shell::MOVE_TAB_LEFT),
    ),
    bind(
        "Ctrl+Shift+PageDown",
        cx::LIBRARY,
        Bound::MoveTabRight,
        Some(shell::MOVE_TAB_RIGHT),
    ),
    bind("Shift+F10", cx::TAB_LIST, Bound::ShowActions, None),
    bind("Menu", cx::TAB_LIST, Bound::ShowActions, None),
];

/// PDF Vim keys handled by the page area's key handler (`viewer_key`), which reads this
/// table: a key here and the text shown for its command cannot drift apart.
pub const VIEWER_VIM: &[(&str, &str)] = &[
    ("J", pdf::NEXT_PAGE),
    ("K", pdf::PREVIOUS_PAGE),
    ("h", pdf::HIGHLIGHT),
    ("a", pdf::SHOW_ANNOTATIONS),
    ("/", pdf::FIND),
    ("n", pdf::FIND_NEXT),
    ("N", pdf::FIND_PREVIOUS),
];

/// The PDF Vim command a typed character runs, if any.
pub fn viewer_vim_command(key: &str) -> Option<&'static str> {
    VIEWER_VIM
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, id)| *id)
}

/// Keys of the first fixed binding (GPUI or PDF Vim key) that runs `command`.
pub fn fixed_keys(command: &str) -> Option<&'static str> {
    FIXED
        .iter()
        .find(|f| f.command == Some(command))
        .map(|f| f.keys)
        .or_else(|| {
            VIEWER_VIM
                .iter()
                .find(|(_, id)| *id == command)
                .map(|(k, _)| *k)
        })
}

/// Keys of the first fixed binding for `action` (for actions that are not commands).
pub fn action_keys(action: Bound) -> Option<&'static str> {
    FIXED.iter().find(|f| f.action == action).map(|f| f.keys)
}

/// `Cmd+n` → GPUI's `cmd-n` on macOS and `ctrl-n` elsewhere; `Shift+F10` → `shift-f10`.
pub fn to_gpui(keys: &str) -> String {
    keys.split(' ')
        .map(|token| {
            let (mods, key) = split_token(token);
            let mut out = String::new();
            for m in mods.split('+').filter(|m| !m.is_empty()) {
                out.push_str(match m {
                    "Cmd" if cfg!(target_os = "macos") => "cmd-",
                    "Cmd" | "Ctrl" => "ctrl-",
                    "Alt" => "alt-",
                    "Shift" => "shift-",
                    other => panic!("unknown modifier {other} in {keys}"),
                });
            }
            out.push_str(&match key {
                "Esc" => "escape".to_owned(),
                k if k.chars().count() > 1 => k.to_lowercase(),
                k => k.to_owned(),
            });
            out
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn split_token(token: &str) -> (&str, &str) {
    match token.rfind('+') {
        Some(i) if i + 1 < token.len() => (&token[..=i], &token[i + 1..]),
        // `Cmd++`: the bound key is "+" itself.
        Some(i) if i > 0 && token.ends_with("++") => (&token[..i], "+"),
        _ => ("", token),
    }
}

/// `Cmd+k` → `⌘K` on macOS, `Ctrl+K` elsewhere; `g g` stays a two-key sequence.
pub fn display(keys: &str) -> String {
    keys.split(' ')
        .map(|token| {
            let (mods, key) = split_token(token);
            let key = match key {
                "Down" => "↓".to_owned(),
                "Up" => "↑".to_owned(),
                "Left" => "←".to_owned(),
                "Right" => "→".to_owned(),
                "Enter" => "↩".to_owned(),
                "Delete" if mods.is_empty() && cfg!(target_os = "macos") => "⌦".to_owned(),
                "Esc" => "esc".to_owned(),
                // `Ctrl+k` → `Ctrl+K`; a named key keeps its name (`Ctrl+Shift+PageUp`).
                k if !mods.is_empty() && k.chars().count() == 1 => k.to_uppercase(),
                k => k.to_owned(),
            };
            let mods = if cfg!(target_os = "macos") {
                mods.replace("Cmd+", "⌘")
                    .replace("Ctrl+", "⌃")
                    .replace("Alt+", "⌥")
                    .replace("Shift+", "⇧")
            } else {
                mods.replace("Cmd+", "Ctrl+")
            };
            format!("{mods}{key}")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// What a tooltip, menu or label shows for a command: its title, description and shortcut,
/// read from the active keymap and the fixed bindings.
#[derive(Debug, Clone)]
pub struct KeyHints {
    registry: CommandRegistry,
    keymap: Keymap,
    mode: Mode,
}

impl KeyHints {
    pub fn new(keymap: Keymap, mode: Mode) -> Self {
        Self {
            registry: CommandRegistry::m1(),
            keymap,
            mode,
        }
    }
    /// Built-in keymap, Vim keys on (the defaults of a fresh install).
    pub fn defaults() -> Self {
        let registry = CommandRegistry::m1();
        let keymap = Keymap::defaults(&registry).expect("built-in keymap is valid");
        Self {
            registry,
            keymap,
            mode: Mode::Normal,
        }
    }
    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }
    pub fn mode(&self) -> Mode {
        self.mode
    }
    /// The Command Palette's column: the user keymap in the current mode first (it is what
    /// the person configured), then the fixed bindings.
    pub fn label(&self, command: &str) -> Option<String> {
        self.keymap
            .shortcut(command, Context::Library, self.mode)
            .or_else(|| fixed_keys(command).map(str::to_owned))
            .map(|keys| display(&keys))
    }
    /// Menus and tooltips: the fixed binding first, because it works in every key mode,
    /// then the user keymap.
    pub fn menu_label(&self, command: &str) -> Option<String> {
        fixed_keys(command)
            .map(display)
            .or_else(|| self.label(command))
    }
    pub fn title(&self, command: &str) -> Option<&'static str> {
        self.registry.get(command).map(|c| c.title)
    }
    pub fn description(&self, command: &str) -> Option<&'static str> {
        self.registry.get(command).map(|c| c.description)
    }
}

/// Every command a fixed binding names is registered (checked in tests and at start-up).
pub fn unregistered_commands(registry: &CommandRegistry) -> Vec<&'static str> {
    FIXED
        .iter()
        .filter_map(|f| f.command)
        .chain(VIEWER_VIM.iter().map(|(_, id)| *id))
        .filter(|id| registry.get(id).is_none())
        .collect()
}
