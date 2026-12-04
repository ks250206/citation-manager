//! #88 shared components: the bindings table that registers keys and supplies shortcut text,
//! the toast queue, and the #105 metrics the components size themselves with.
use cm_desktop::commands::{
    CommandRegistry, ids, pdf_ids as pdf, shell_ids as shell, workbench_ids as wb,
};
use cm_desktop::keymap::{Keymap, Mode};
use cm_desktop::ui::shortcuts::{
    self, Bound, FIXED, KeyHints, VIEWER_VIM, action_keys, display, fixed_keys, to_gpui,
};
use cm_desktop::ui::theme::{self, Density};
use cm_desktop::ui::toast::{DURATION_MS, MAX_VISIBLE, ToastKind, Toasts, UNDO_DURATION_MS};

fn primary(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("cmd-{key}")
    } else {
        format!("ctrl-{key}")
    }
}

#[test]
fn bindings_table_registers_exactly_the_keys_the_host_bound_before() {
    // The GPUI key strings and contexts `native::key_bindings` used before #88, in order
    // (GPUI prefers the later of two equal bindings, so the order is part of the contract).
    let before: Vec<(String, Option<&str>)> = vec![
        (primary("n"), Some("Library")),
        (primary("s"), Some("Library")),
        (primary("r"), Some("Library")),
        (primary("f"), Some("Library")),
        (primary("k"), Some("Library")),
        ("down".into(), Some("Palette")),
        ("up".into(), Some("Palette")),
        ("escape".into(), Some("Palette")),
        (primary("c"), Some("PdfViewer")),
        (primary("z"), Some("PdfViewer")),
        (primary("shift-z"), Some("PdfViewer")),
        ("tab".into(), Some("Library")),
        ("shift-tab".into(), Some("Library")),
        (primary("q"), None),
        ("escape".into(), Some("Library")),
        (primary("1"), Some("Library")),
        (primary("2"), Some("Library")),
        (primary(","), Some("Library")),
        ("down".into(), Some("PaperTable")),
        ("up".into(), Some("PaperTable")),
        ("enter".into(), Some("PaperTable")),
        ("shift-down".into(), Some("PaperTable")),
        ("shift-up".into(), Some("PaperTable")),
        (primary("a"), Some("PaperTable")),
        ("shift-f10".into(), Some("PaperTable")),
        ("menu".into(), Some("PaperTable")),
        ("delete".into(), Some("PaperTable")),
        (primary("backspace"), Some("PaperTable")),
        (primary("shift-c"), Some("PaperTable")),
        ("down".into(), Some("Menu")),
        ("up".into(), Some("Menu")),
        ("tab".into(), Some("Menu")),
        ("shift-tab".into(), Some("Menu")),
        ("right".into(), Some("Menu")),
        ("left".into(), Some("Menu")),
        ("enter".into(), Some("Menu")),
        ("space".into(), Some("Menu")),
        ("escape".into(), Some("Menu")),
    ];
    let now: Vec<(String, Option<&str>)> = FIXED
        .iter()
        .take(before.len())
        .map(|f| (to_gpui(f.keys), f.context))
        .collect();
    assert_eq!(now, before);
    // #106 (ADR §14.2) changed what one of them does on purpose: ⌘2 is Search, no longer
    // Import review (which moved to ⇧⌘I below). The keys and contexts are unchanged.
    let cmd2 = FIXED.iter().find(|f| f.keys == "Cmd+2").unwrap();
    assert_eq!(cmd2.action, Bound::ShowSearch);
    // #88 adds only component navigation after them, in component contexts.
    let components = &FIXED[before.len()..before.len() + 6];
    for f in components {
        assert!(
            matches!(f.context, Some("TabList" | "Tree" | "Toast" | "Dialog")),
            "{f:?}"
        );
        assert!(matches!(
            f.action,
            Bound::FocusNext | Bound::FocusPrevious | Bound::Dismiss
        ));
    }
    // #106 adds the Application Shell keys of ADR §7, after everything bound before.
    let shell_keys: Vec<(String, Option<&str>)> = FIXED[before.len() + 6..before.len() + 21]
        .iter()
        .map(|f| (to_gpui(f.keys), f.context))
        .collect();
    let alt_b = if cfg!(target_os = "macos") {
        "cmd-alt-b".to_string()
    } else {
        "ctrl-alt-b".to_string()
    };
    assert_eq!(
        shell_keys,
        vec![
            (primary("3"), Some("Library")),
            (primary("4"), Some("Library")),
            (primary("shift-i"), Some("Library")),
            (primary("shift-f"), Some("Library")),
            (primary("["), Some("Library")),
            (primary("]"), Some("Library")),
            (primary("w"), Some("Library")),
            (primary("shift-t"), Some("Library")),
            ("ctrl-tab".into(), Some("Library")),
            ("ctrl-shift-tab".into(), Some("Library")),
            (primary("b"), Some("Library")),
            (alt_b, Some("Library")),
            ("f6".into(), Some("Library")),
            ("shift-f6".into(), Some("Library")),
            (primary("enter"), Some("PaperTable")),
        ]
    );
    // #90 (M6-7) adds the search results keys and ↓ from the search box, after the shell's.
    let search_keys: Vec<(String, Option<&str>)> = FIXED[before.len() + 21..before.len() + 27]
        .iter()
        .map(|f| (to_gpui(f.keys), f.context))
        .collect();
    assert_eq!(
        search_keys,
        vec![
            ("down".into(), Some("SearchResults")),
            ("up".into(), Some("SearchResults")),
            ("enter".into(), Some("SearchResults")),
            ("right".into(), Some("SearchResults")),
            ("left".into(), Some("SearchResults")),
            ("down".into(), Some("SearchBox")),
        ]
    );
    // #92 (M6-9) adds ⇧⌘N for Add Papers last; ⌘N stays New paper.
    let add_keys: Vec<(String, Option<&str>, Bound)> = FIXED[before.len() + 27..before.len() + 28]
        .iter()
        .map(|f| (to_gpui(f.keys), f.context, f.action))
        .collect();
    assert_eq!(
        add_keys,
        vec![(primary("shift-n"), Some("Library"), Bound::AddPapers)]
    );
    assert_eq!(shortcuts::fixed_keys(ids::ADD_MENU), Some("Cmd+Shift+n"));
    assert_eq!(shortcuts::fixed_keys(ids::NEW), Some("Cmd+n"));
    // #93 (M6-10) adds the list forms, after Add Papers.
    let list_keys: Vec<(String, Option<&str>)> = FIXED[before.len() + 28..before.len() + 31]
        .iter()
        .map(|f| (to_gpui(f.keys), f.context))
        .collect();
    let alt = |n: &str| {
        if cfg!(target_os = "macos") {
            format!("cmd-alt-{n}")
        } else {
            format!("ctrl-alt-{n}")
        }
    };
    assert_eq!(
        list_keys,
        vec![
            (alt("1"), Some("Library")),
            (alt("2"), Some("Library")),
            (alt("3"), Some("Library")),
        ]
    );
    // #94 (M6-11) adds the PDF tab's page history (⌥← / ⌥→ in the pages, ADR §6.4) and Focus
    // mode (⇧⌘↩), after the list forms.
    let pdf_keys: Vec<(String, Option<&str>, Bound)> = FIXED[before.len() + 31..before.len() + 34]
        .iter()
        .map(|f| (to_gpui(f.keys), f.context, f.action))
        .collect();
    assert_eq!(
        pdf_keys,
        vec![
            ("alt-left".into(), Some("PdfViewer"), Bound::PdfPageBack),
            ("alt-right".into(), Some("PdfViewer"), Bound::PdfPageForward),
            (primary("shift-enter"), Some("Library"), Bound::PdfFocusMode),
        ]
    );
    assert_eq!(shortcuts::fixed_keys(pdf::PAGE_BACK), Some("Alt+Left"));
    assert_eq!(shortcuts::fixed_keys(pdf::PAGE_FORWARD), Some("Alt+Right"));
    assert_eq!(
        shortcuts::fixed_keys(pdf::FOCUS_MODE),
        Some("Cmd+Shift+Enter")
    );
    // #95 (M6-12) adds Split View (⌘\), its scroll sync (⌥⌘S) and the other pane (⌥⌘O),
    // window-wide, after the PDF tab's keys.
    let split_keys: Vec<(String, Option<&str>, Bound)> = FIXED
        [before.len() + 34..before.len() + 37]
        .iter()
        .map(|f| (to_gpui(f.keys), f.context, f.action))
        .collect();
    let alt_split = |n: &str| {
        if cfg!(target_os = "macos") {
            format!("cmd-alt-{n}")
        } else {
            format!("ctrl-alt-{n}")
        }
    };
    assert_eq!(
        split_keys,
        vec![
            (primary("\\"), Some("Library"), Bound::SplitView),
            (alt_split("s"), Some("Library"), Bound::SplitSync),
            (alt_split("o"), Some("Library"), Bound::SplitOtherPane),
        ]
    );
    assert_eq!(shortcuts::fixed_keys(pdf::SPLIT), Some("Cmd+\\"));
    assert_eq!(shortcuts::fixed_keys(pdf::SPLIT_SYNC), Some("Cmd+Alt+s"));
    assert_eq!(
        shortcuts::fixed_keys(pdf::SPLIT_OTHER_PANE),
        Some("Cmd+Alt+o")
    );
    // #97 (M6-14) adds "Copy Citation As…" (⌥⌘C), window-wide, after Split View's keys.
    // ⌘⇧C and `y` keep running "Copy Citation" in the format chosen last.
    let cite_keys: Vec<(String, Option<&str>, Bound)> = FIXED[before.len() + 37..before.len() + 38]
        .iter()
        .map(|f| (to_gpui(f.keys), f.context, f.action))
        .collect();
    assert_eq!(
        cite_keys,
        vec![(alt_split("c"), Some("Library"), Bound::CopyCitationAs)]
    );
    assert_eq!(
        shortcuts::fixed_keys(cm_desktop::commands::citation_ids::COPY_AS),
        Some("Cmd+Alt+c")
    );
    // #109 (M6-19) adds moving the active tab (⌃⇧PgUp / ⌃⇧PgDn, window-wide) and the menu of
    // a focused tab (Shift+F10 / Menu in the strip), after the #97 key.
    let tab_keys: Vec<(String, Option<&str>, Bound)> = FIXED[before.len() + 38..]
        .iter()
        .map(|f| (to_gpui(f.keys), f.context, f.action))
        .collect();
    assert_eq!(
        tab_keys,
        vec![
            (
                "ctrl-shift-pageup".into(),
                Some("Library"),
                Bound::MoveTabLeft
            ),
            (
                "ctrl-shift-pagedown".into(),
                Some("Library"),
                Bound::MoveTabRight
            ),
            ("shift-f10".into(), Some("TabList"), Bound::ShowActions),
            ("menu".into(), Some("TabList"), Bound::ShowActions),
        ]
    );
    assert_eq!(
        shortcuts::fixed_keys(shell::MOVE_TAB_LEFT),
        Some("Ctrl+Shift+PageUp")
    );
    assert_eq!(
        shortcuts::fixed_keys(shell::MOVE_TAB_RIGHT),
        Some("Ctrl+Shift+PageDown")
    );
    // The app-wide history keeps ⌘[ / ⌘]; the page history never takes them.
    assert_eq!(shortcuts::fixed_keys(shell::BACK), Some("Cmd+["));
    // No two bindings share keys and context (a later one would silently win).
    for (i, a) in FIXED.iter().enumerate() {
        for b in &FIXED[i + 1..] {
            assert!(
                !(a.keys == b.keys && a.context == b.context),
                "{a:?} / {b:?}"
            );
        }
    }
}

#[test]
fn every_command_a_key_names_is_registered() {
    let registry = CommandRegistry::m1();
    assert_eq!(
        shortcuts::unregistered_commands(&registry),
        Vec::<&str>::new()
    );
    for (key, id) in VIEWER_VIM {
        assert_eq!(shortcuts::viewer_vim_command(key), Some(*id));
    }
    assert_eq!(shortcuts::viewer_vim_command("x"), None);
}

#[test]
fn shortcut_text_comes_from_the_table_not_from_views() {
    // The text the menus and palette showed before #88 (`fixed_shortcut`), now derived.
    for (id, keys) in [
        (ids::NEW, "Cmd+n"),
        (ids::SAVE, "Cmd+s"),
        (ids::SEARCH, "Cmd+f"),
        (ids::PALETTE, "Cmd+k"),
        (pdf::FIND, "/"),
        (pdf::NEXT_PAGE, "J"),
        (pdf::PREVIOUS_PAGE, "K"),
        (pdf::HIGHLIGHT, "h"),
        (pdf::SHOW_ANNOTATIONS, "a"),
        (pdf::FIND_NEXT, "n"),
        (pdf::FIND_PREVIOUS, "N"),
        (ids::OPEN, "Enter"),
        (ids::NEXT, "Down"),
        (ids::PREVIOUS, "Up"),
        (ids::RESTORE_FOCUS, "Esc"),
        (wb::VIEW_LIBRARY, "Cmd+1"),
        // #106: ⌘2 is Search; Import review moved to ⇧⌘I (ADR §14.2).
        (shell::VIEW_SEARCH, "Cmd+2"),
        (shell::VIEW_RECENTS, "Cmd+3"),
        (shell::VIEW_FAVORITES, "Cmd+4"),
        (wb::VIEW_IMPORT_REVIEW, "Cmd+Shift+i"),
        (shell::BACK, "Cmd+["),
        (shell::FORWARD, "Cmd+]"),
        (shell::CLOSE_TAB, "Cmd+w"),
        (shell::REOPEN_TAB, "Cmd+Shift+t"),
        (shell::NEXT_TAB, "Ctrl+Tab"),
        (shell::TOGGLE_INSPECTOR, "Cmd+Alt+b"),
        (shell::NEXT_REGION, "F6"),
        (wb::VIEW_ORGANIZE, "Cmd+,"),
        (wb::RELOAD, "Cmd+r"),
        (ids::SELECT_ALL, "Cmd+a"),
        (ids::ACTIONS, "Shift+F10"),
        (ids::COPY, "Cmd+Shift+c"),
        (wb::TRASH, "Delete"),
    ] {
        assert_eq!(fixed_keys(id), Some(keys), "{id}");
    }
    assert_eq!(fixed_keys(wb::EXPORT), None);
    assert_eq!(action_keys(Bound::AnnotationUndo), Some("Cmd+z"));
    assert_eq!(action_keys(Bound::AnnotationRedo), Some("Cmd+Shift+z"));
}

#[test]
fn display_follows_the_platform() {
    if cfg!(target_os = "macos") {
        assert_eq!(display("Cmd+k"), "⌘K");
        assert_eq!(display("Cmd+Shift+c"), "⌘⇧C");
    } else {
        assert_eq!(display("Cmd+k"), "Ctrl+K");
        assert_eq!(display("Cmd+Shift+c"), "Ctrl+Shift+C");
        assert_eq!(display("Delete"), "Delete");
    }
    assert_eq!(display("g g"), "g g");
    assert_eq!(display("Enter"), "↩");
    assert_eq!(display("Down"), "↓");
    assert_eq!(display("Esc"), "esc");
    // #109 a named key keeps its name after modifiers.
    assert!(display("Ctrl+Shift+PageUp").ends_with("PageUp"));
    assert!(display("Ctrl+Tab").ends_with("Tab"));
    assert_eq!(to_gpui("Cmd++"), primary("+"));
}

#[test]
fn hints_read_the_users_keymap_and_mode() {
    let hints = KeyHints::defaults();
    // Palette column: user keymap (Vim normal mode) first; menus: the fixed binding first.
    assert_eq!(hints.label(ids::FIRST).as_deref(), Some("g g"));
    assert_eq!(hints.label(ids::OPEN), Some(display("Enter")));
    assert_eq!(hints.menu_label(ids::COPY), Some(display("Cmd+Shift+c")));
    assert_eq!(hints.label(ids::COPY).as_deref(), Some("y"));
    assert_eq!(hints.title(ids::SAVE), Some("Save paper"));
    assert!(hints.description(ids::SAVE).is_some());

    // A user keymap that binds palette.open elsewhere shows in the palette column.
    let registry = CommandRegistry::m1();
    let custom = br#"{"version":1,"bindings":[
        {"context":"library","mode":"vim_off","keys":["Cmd+p"],"command":"palette.open"}
    ]}"#;
    let keymap = Keymap::parse(custom, &registry).expect("valid keymap");
    let hints = KeyHints::new(keymap, Mode::VimOff);
    assert_eq!(hints.label(ids::PALETTE), Some(display("Cmd+p")));
    // ... while the menus keep the fixed binding, which works in every mode.
    assert_eq!(hints.menu_label(ids::PALETTE), Some(display("Cmd+k")));
    // Vim keys are off: `y` is not offered for copying.
    assert_eq!(hints.label(ids::COPY), Some(display("Cmd+Shift+c")));
}

#[test]
fn toasts_expire_stack_and_undo_once() {
    let mut toasts: Toasts<&str> = Toasts::default();
    let saved = toasts.push(ToastKind::Success, "Saved locally", None, 1_000);
    let trashed = toasts.push(ToastKind::Info, "Moved to Trash", Some("restore"), 1_000);
    assert_eq!(toasts.visible().len(), 2);
    // Plain toasts go first; Undo stays longer so it can be reached.
    assert!(!toasts.expire(1_000 + DURATION_MS - 1));
    assert!(toasts.expire(1_000 + DURATION_MS));
    assert_eq!(toasts.visible().len(), 1);
    assert_eq!(toasts.visible()[0].id, trashed);
    assert!(toasts.visible()[0].expires_at_ms == 1_000 + UNDO_DURATION_MS);
    assert!(!toasts.dismiss(saved));
    // Undo is handed back once and closes the toast.
    assert_eq!(toasts.take_undo(trashed), Some("restore"));
    assert_eq!(toasts.take_undo(trashed), None);
    assert!(toasts.is_empty());

    // The same text replaces the older toast; at most MAX_VISIBLE stay, newest kept.
    for i in 0..5 {
        toasts.push(ToastKind::Success, format!("Copied {i}"), None, 0);
    }
    toasts.push(ToastKind::Success, "Copied 4", None, 10);
    assert_eq!(toasts.visible().len(), MAX_VISIBLE);
    let texts: Vec<_> = toasts.visible().iter().map(|t| t.text.as_str()).collect();
    assert_eq!(texts, ["Copied 2", "Copied 3", "Copied 4"]);
    assert_eq!(toasts.visible()[2].expires_at_ms, 10 + DURATION_MS);
    assert!(toasts.dismiss_latest());
    assert_eq!(toasts.visible().len(), 2);

    // A newer change makes older undo toasts of the same kind stale.
    toasts.push(ToastKind::Info, "Annotation deleted", Some("annotation"), 0);
    toasts.push(ToastKind::Info, "Moved to Trash", Some("restore"), 0);
    toasts.remove_where(|u| *u == "annotation");
    assert!(
        toasts
            .visible()
            .iter()
            .all(|t| t.undo != Some("annotation"))
    );
    assert!(toasts.visible().iter().any(|t| t.undo == Some("restore")));
}

#[test]
fn shell_metrics_are_added_without_changing_the_87_values() {
    let comfortable = theme::metrics(Density::Comfortable);
    let compact = theme::metrics(Density::Compact);
    // #105 §8 / §14.
    assert_eq!(
        (comfortable.toolbar_height, compact.toolbar_height),
        (36., 32.)
    );
    assert_eq!((comfortable.tab_height, compact.tab_height), (32., 28.));
    assert_eq!((comfortable.chrome_icon, compact.chrome_icon), (16., 16.));
    assert_eq!(comfortable.toolbar_control_height(), 28.);
    assert_eq!(compact.toolbar_control_height(), 24.);
    // #87 values unchanged (row height stays 32 / 24, #105 §14).
    assert_eq!((comfortable.row_height, compact.row_height), (32., 24.));
    assert_eq!((comfortable.icon, compact.icon), (14., 13.));
    assert_eq!((comfortable.bar_height, compact.bar_height), (34., 28.));
    assert_eq!((comfortable.field_height, compact.field_height), (32., 26.));
}

#[test]
fn annotation_opacity_is_a_token() {
    assert_eq!(
        theme::with_alpha(0xffd84d, theme::ANNOTATION_FILL_ALPHA),
        0xffd84d66
    );
    assert_eq!(theme::with_alpha(0xff_ffd84d, 0x80), 0xffd84d80);
}
