//! Command Palette overlay, command dispatch and Vim-key routing for the library table.
use super::*;
use crate::{
    commands::{
        Invocation, Target, api_ids, ids, pdf_ids as pdf, search_ids as sid, shell_ids as sh,
        workbench_ids as wb,
    },
    keymap::{self, InputState, KeyStroke, Mode, Resolution},
    palette,
};

/// Every non-deferred command this host dispatches. Deferred descriptors stay disabled.
pub(super) const CONNECTED: &[&str] = &[
    pdf::NEXT_PAGE,
    pdf::PREVIOUS_PAGE,
    pdf::PAGE_BACK,
    pdf::PAGE_FORWARD,
    pdf::TOGGLE_OUTLINE,
    pdf::FOCUS_MODE,
    pdf::SPLIT,
    pdf::SPLIT_SAME,
    pdf::SPLIT_SYNC,
    pdf::SPLIT_OTHER_PANE,
    pdf::SPLIT_SWAP,
    pdf::SPLIT_CLOSE,
    pdf::FIRST_PAGE,
    pdf::LAST_PAGE,
    pdf::FIND,
    pdf::FIND_NEXT,
    pdf::FIND_PREVIOUS,
    pdf::ZOOM_IN,
    pdf::ZOOM_OUT,
    pdf::FIT_WIDTH,
    pdf::ROTATE,
    pdf::HIGHLIGHT,
    pdf::ADD_NOTE,
    pdf::PLACE_NOTE,
    pdf::SHOW_ANNOTATIONS,
    pdf::FULL_TEXT,
    pdf::COPY_LINK,
    pdf::OPEN_LINK,
    ids::NEXT,
    ids::PREVIOUS,
    ids::FIRST,
    ids::LAST,
    ids::OPEN,
    ids::SEARCH,
    ids::COPY,
    ids::RESTORE_FOCUS,
    ids::PALETTE,
    ids::NEW,
    ids::SAVE,
    ids::DOI,
    ids::IMPORT,
    ids::IMPORT_RIS,
    ids::ADD_MENU,
    ids::ACTIONS,
    ids::SELECT_ALL,
    ids::COLUMNS,
    ids::SORT_AUTHOR,
    ids::SORT_TITLE,
    ids::SORT_YEAR,
    ids::SORT_JOURNAL,
    ids::SORT_ADDED,
    wb::VIEW_LIBRARY,
    wb::VIEW_IMPORT_REVIEW,
    wb::VIEW_PDFS,
    wb::VIEW_ORGANIZE,
    wb::RELOAD,
    wb::CLEAR_FILTERS,
    wb::SHOW_TRASH,
    wb::SHOW_ALL,
    wb::TRASH,
    wb::DISCARD,
    wb::READING,
    wb::EXPORT,
    wb::TOGGLE_VIM,
    wb::CYCLE_THEME,
    wb::TOGGLE_DENSITY,
    wb::RELOAD_KEYMAP,
    wb::COPY_DEFAULT_KEYMAP,
    api_ids::OPEN_SETTINGS,
    api_ids::NEW_TOKEN,
    api_ids::NEW_MCP_PROFILE,
    pdf_export_ui::SAVE_PDF,
    sh::BACK,
    sh::FORWARD,
    sh::VIEW_SEARCH,
    sh::VIEW_RECENTS,
    sh::VIEW_FAVORITES,
    sh::SEARCH_ALL,
    sh::CLOSE_TAB,
    sh::REOPEN_TAB,
    sh::NEXT_TAB,
    sh::PREVIOUS_TAB,
    sh::PIN_TAB,
    sh::DUPLICATE_TAB,
    sh::MOVE_TAB_LEFT,
    sh::MOVE_TAB_RIGHT,
    sh::TOGGLE_NAVIGATION,
    sh::TOGGLE_INSPECTOR,
    sh::NEXT_REGION,
    sh::PREVIOUS_REGION,
    sh::OPEN_PAPER_TAB,
    sh::TOGGLE_FAVORITE,
    sh::CLEAR_RECENTS,
    sh::CLEAR_FAVORITES,
    // #107 contextual actions.
    ids::IMPORT_MENU,
    ids::TAG,
    wb::RENAME_COLLECTION,
    wb::NEW_SUBCOLLECTION,
    pdf::COPY_SELECTION,
    // #90 the unified search component.
    sid::RUN,
    sid::TARGET_ALL,
    sid::TARGET_PAPERS,
    sid::TARGET_PDF_TEXT,
    sid::TARGET_NOTES,
    sid::ADD_FILTER,
    sid::HISTORY,
    sid::CLEAR_HISTORY,
    sid::NEXT_HIT,
    sid::PREVIOUS_HIT,
    sid::OPEN_HIT,
    sid::EXPAND_HIT,
    sid::COLLAPSE_HIT,
    // #96 smart collections.
    crate::commands::smart_ids::SAVE,
    crate::commands::smart_ids::EDIT_QUERY,
    crate::commands::smart_ids::RENAME,
    crate::commands::smart_ids::DELETE,
    // #89 drafts.
    crate::commands::draft_ids::SAVE,
    crate::commands::draft_ids::DISCARD,
    crate::commands::draft_ids::RESOLVE,
    crate::commands::draft_ids::LIST,
    // #108 the Inspector.
    crate::commands::inspector_ids::OPEN_PDF,
    crate::commands::inspector_ids::METADATA,
    crate::commands::inspector_ids::ABSTRACT,
    crate::commands::inspector_ids::ATTACHMENTS,
    crate::commands::inspector_ids::COLLECTIONS,
    crate::commands::inspector_ids::TAGS,
    crate::commands::inspector_ids::NOTES,
    crate::commands::inspector_ids::RELATED,
    crate::commands::inspector_ids::EXPAND_ALL,
    crate::commands::inspector_ids::COLLAPSE_ALL,
    crate::commands::inspector_ids::SECTIONS,
    // #93 list forms, columns and panes (`list_view_ui`).
    crate::commands::view_ids::TABLE,
    crate::commands::view_ids::COMPACT,
    crate::commands::view_ids::CARDS,
    crate::commands::view_ids::RESET_COLUMNS,
    crate::commands::view_ids::WIDEN_NAVIGATION,
    crate::commands::view_ids::NARROW_NAVIGATION,
    crate::commands::view_ids::WIDEN_INSPECTOR,
    crate::commands::view_ids::NARROW_INSPECTOR,
    crate::commands::view_ids::RESET_PANES,
];

impl LibraryView {
    pub(super) fn key_mode(&self) -> Mode {
        if self.settings.vim {
            Mode::Normal
        } else {
            Mode::VimOff
        }
    }
    /// The palette's shortcut column: the user keymap in the current mode first, then the
    /// fixed bindings (`ui::shortcuts`).
    pub(super) fn shortcut_label(&self, id: &str) -> Option<String> {
        self.key_hints().label(id)
    }
    /// Key hints for this frame's keymap and key mode; rebuilt only when either changed.
    pub(super) fn key_hints(&self) -> std::rc::Rc<crate::ui::shortcuts::KeyHints> {
        let mode = self.key_mode();
        let mut cached = self.hints.borrow_mut();
        if cached.mode() != mode || cached.keymap() != &self.keymap {
            *cached = std::rc::Rc::new(crate::ui::shortcuts::KeyHints::new(
                self.keymap.clone(),
                mode,
            ));
        }
        cached.clone()
    }
    /// Validate the user's keymap.json as a whole; any problem falls back to the defaults.
    pub(super) fn apply_keymap(&mut self, document: Option<&[u8]>, path: Option<&std::path::Path>) {
        self.keymap_path = path.map(|p| p.display().to_string());
        self.keymap_diagnostics.clear();
        let loaded = document.map(|bytes| keymap::load_or_default(bytes, &self.registry));
        self.keymap = match loaded {
            None => {
                self.keymap_custom = false;
                keymap::Keymap::defaults(&self.registry).expect("built-in keymap is valid")
            }
            Some(Ok(loaded)) => {
                self.keymap_custom = loaded.source == keymap::ConfigSource::User;
                self.keymap_diagnostics = loaded
                    .diagnostics
                    .iter()
                    .map(|d| match (d.line, d.column) {
                        (Some(line), Some(column)) => {
                            format!("{:?} at {} (line {line}, column {column})", d.code, d.path)
                        }
                        _ => format!("{:?} at {}", d.code, d.path),
                    })
                    .collect();
                loaded.keymap
            }
            Some(Err(_)) => unreachable!("built-in keymap is valid"),
        };
        self.resolver = keymap::KeyResolver::new(self.keymap.clone());
    }
    pub(super) fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // #107 / ADR §7 rule 2: Esc returns focus to where it was (the list, the PDF, the
        // tree, a toolbar button…), not always to the main pane.
        if !self.palette_open {
            let query = self.palette_query.focus_handle(cx);
            self.palette_restore = window.focused(cx).filter(|f| *f != query);
        }
        self.palette_open = true;
        self.palette_index = 0;
        self.palette_query
            .update(cx, |f, cx| f.set_text(String::new(), cx));
        self.palette_query.focus_handle(cx).focus(window, cx);
        cx.notify();
    }
    pub(super) fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.palette_open {
            return;
        }
        self.palette_open = false;
        match self.palette_restore.take() {
            Some(previous) => previous.focus(window, cx),
            None => self.main_focus().focus(window, cx),
        }
        cx.notify();
    }
    fn palette_entries(&self, cx: &App) -> Vec<palette::Entry> {
        let action = self.action_context();
        palette::rank(
            &self.registry,
            &self.command_context(&action),
            &self.palette_query.read(cx).content,
            &self.settings.recent_commands,
        )
    }
    pub(super) fn palette_move(&mut self, delta: isize, cx: &mut Context<Self>) {
        let count = self.palette_entries(cx).len();
        if count == 0 {
            return;
        }
        self.palette_index =
            (self.palette_index as isize + delta).rem_euclid(count as isize) as usize;
        self.palette_scroll.scroll_to_item(self.palette_index);
        cx.notify();
    }
    pub(super) fn palette_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.palette_entries(cx);
        let Some(entry) = entries.get(self.palette_index.min(entries.len().saturating_sub(1)))
        else {
            return;
        };
        let id = entry.id;
        if let Some(reason) = entry.availability.reason() {
            self.status(format!("{} — {reason}", entry.title), true, cx);
            return;
        }
        // #107 the target is captured now, from the context the palette was opened over;
        // closing the palette first puts focus back where it was before the command runs.
        let action = self.action_context();
        let invocation =
            crate::commands::invoke(&self.registry, id, &self.command_context(&action));
        self.close_palette(window, cx);
        palette::record(&mut self.settings.recent_commands, id, &self.registry);
        self.persist(cx);
        match invocation {
            Ok(invocation) => self.run_invocation(invocation, window, cx),
            Err(reason) => self.refuse(id, reason, cx),
        }
    }
    /// The one handler table every entry point reaches through `run_invocation` (#107):
    /// toolbar, menus, palette and shortcuts. Availability and the target were checked
    /// there; handlers act on `invocation.target`, never on whatever is selected now.
    pub(super) fn dispatch(
        &mut self,
        invocation: Invocation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = invocation.command;
        let target = invocation.target;
        self.resolver.reset();
        match id {
            ids::NEXT => self.move_selection(1, cx),
            ids::PREVIOUS => self.move_selection(-1, cx),
            ids::FIRST | ids::LAST => {
                if let Some(paper) = self.library.edge(id == ids::LAST) {
                    self.select(paper, Default::default(), cx);
                }
            }
            ids::OPEN => {
                // `verify` checked that the open paper is the one Edit was chosen for. A
                // Paper tab edits in place; elsewhere the list's Inspector is used. #108: the
                // title is edited inline (Tab moves on to the next value).
                if !matches!(self.shell.active(), crate::shell::ObjectRef::Paper(_)) {
                    self.show(Screen::Library, window, cx);
                    self.reveal_inspector(window, cx);
                }
                if let [paper] = target.papers().as_slice() {
                    self.inspector_begin_edit(*paper, crate::inspector::Field::Title, window, cx);
                }
            }
            ids::SEARCH => self.find(&Find, window, cx),
            ids::COPY => self.copy_citations(&target.papers(), cx),
            ids::RESTORE_FOCUS => self.back(&Back, window, cx),
            ids::PALETTE => self.open_palette(window, cx),
            ids::NEW => self.new_paper(&New, window, cx),
            ids::SAVE => {
                if self.screen != Screen::Library {
                    self.show(Screen::Library, window, cx);
                }
                self.save(&Save, window, cx);
            }
            // #92 every way of adding papers opens Add Papers (Universal Add).
            ids::ADD_MENU => self.add_open(window, cx),
            ids::DOI => {
                self.add_open(window, cx);
                self.status(
                    "Paste or type a DOI, then press Fetch metadata (nothing is fetched before)",
                    false,
                    cx,
                );
            }
            ids::IMPORT | ids::IMPORT_RIS => self.add_open_picker(window, cx),
            ids::IMPORT_MENU => {
                let position = self
                    .action_anchor
                    .take()
                    .unwrap_or_else(|| self.add_menu_position(window));
                self.open_menu(menu_ui::MenuKind::Import, position, window, cx);
            }
            ids::TAG => {
                self.menu_papers = target.papers();
                let position = self
                    .action_anchor
                    .take()
                    .unwrap_or_else(|| self.keyboard_menu_position());
                self.open_menu(menu_ui::MenuKind::Tags, position, window, cx);
            }
            wb::RENAME_COLLECTION | wb::NEW_SUBCOLLECTION => {
                let Target::Collection(collection) = target else {
                    return;
                };
                self.edit_collection(collection, id == wb::RENAME_COLLECTION, window, cx);
            }
            pdf::COPY_SELECTION => self.viewer_copy(cx),
            crate::commands::smart_ids::SAVE
            | crate::commands::smart_ids::EDIT_QUERY
            | crate::commands::smart_ids::RENAME
            | crate::commands::smart_ids::DELETE => self.smart_command(id, target, window, cx),
            ids::ACTIONS => {
                self.show(Screen::Library, window, cx);
                let position = self.keyboard_menu_position();
                self.open_menu(menu_ui::MenuKind::Row, position, window, cx);
            }
            ids::COLUMNS => {
                self.show(Screen::Library, window, cx);
                let position = self.keyboard_menu_position();
                self.open_menu(menu_ui::MenuKind::Columns, position, window, cx);
            }
            ids::SELECT_ALL => {
                self.show(Screen::Library, window, cx);
                self.change_selection(cx, |library| library.select_all());
                self.status(
                    format!("{} papers selected", self.library.selected.len()),
                    false,
                    cx,
                );
            }
            ids::SORT_AUTHOR
            | ids::SORT_TITLE
            | ids::SORT_YEAR
            | ids::SORT_JOURNAL
            | ids::SORT_ADDED => {
                self.show(Screen::Library, window, cx);
                self.sort_by(
                    match id {
                        ids::SORT_AUTHOR => SortField::Author,
                        ids::SORT_TITLE => SortField::Title,
                        ids::SORT_YEAR => SortField::Year,
                        ids::SORT_JOURNAL => SortField::Journal,
                        _ => SortField::CreatedAt,
                    },
                    cx,
                );
            }
            wb::VIEW_LIBRARY => self.navigate(crate::shell::Scope::Library, cx),
            wb::VIEW_IMPORT_REVIEW => self.show(Screen::Import, window, cx),
            wb::VIEW_PDFS => self.open_pdfs(cx),
            wb::VIEW_ORGANIZE => self.show(Screen::Settings, window, cx),
            wb::RELOAD => self.reload(cx),
            wb::CLEAR_FILTERS => self.clear_filters(cx),
            wb::SHOW_TRASH => self.navigate(crate::shell::Scope::Trash, cx),
            wb::SHOW_ALL => self.navigate(crate::shell::Scope::Library, cx),
            sh::BACK => self.history_step(false, window, cx),
            sh::FORWARD => self.history_step(true, window, cx),
            sh::VIEW_SEARCH => self.go_search(window, cx),
            sh::VIEW_RECENTS | sh::VIEW_FAVORITES => {
                let (row, kind) = if id == sh::VIEW_RECENTS {
                    (2, menu_ui::MenuKind::Recents)
                } else {
                    (3, menu_ui::MenuKind::Favorites)
                };
                let at = self.nav_menu_position(row, window);
                self.open_menu(kind, at, window, cx);
            }
            sh::SEARCH_ALL => {
                if !self.shell.search_scope.all {
                    self.toggle_search_all(window, cx);
                } else {
                    self.search.focus_handle(cx).focus(window, cx);
                }
            }
            // #90 the unified search component.
            sid::RUN => {
                self.search.focus_handle(cx).focus(window, cx);
                self.header_search(cx);
            }
            sid::TARGET_ALL | sid::TARGET_PAPERS | sid::TARGET_PDF_TEXT | sid::TARGET_NOTES => {
                use crate::search::unified::Target as T;
                let target = match id {
                    sid::TARGET_ALL => T::All,
                    sid::TARGET_PAPERS => T::Papers,
                    sid::TARGET_PDF_TEXT => T::PdfText,
                    _ => T::Notes,
                };
                if self.find_search.spec.target == target {
                    self.search.focus_handle(cx).focus(window, cx);
                }
                self.find_search.spec.text = self.search.read(cx).content.to_string();
                self.set_search_target(target, cx);
            }
            sid::ADD_FILTER => {
                if !matches!(self.shell.active(), crate::shell::ObjectRef::Search(_)) {
                    self.find_search.spec.text = self.search.read(cx).content.to_string();
                    self.run_search(cx);
                }
                let at = point(px(320.), px(dims().toolbar_height * 3.));
                self.open_menu(menu_ui::MenuKind::SearchFilter, at, window, cx);
            }
            sid::HISTORY => {
                let at = point(
                    window.viewport_size().width / 2. - px(120.),
                    px(dims().toolbar_height + 4.),
                );
                self.open_menu(menu_ui::MenuKind::SearchHistory, at, window, cx);
            }
            sid::CLEAR_HISTORY => self.clear_search_history(cx),
            sid::NEXT_HIT | sid::PREVIOUS_HIT => self.search_step(id == sid::NEXT_HIT, window, cx),
            sid::OPEN_HIT => self.search_open_cursor(cx),
            sid::EXPAND_HIT | sid::COLLAPSE_HIT => self.search_expand(id == sid::EXPAND_HIT, cx),
            sh::CLOSE_TAB => self.close_active_tab(cx),
            sh::REOPEN_TAB => self.reopen_tab(cx),
            sh::NEXT_TAB | sh::PREVIOUS_TAB => {
                self.shell_go(cx, |w| w.cycle(id == sh::PREVIOUS_TAB));
            }
            sh::PIN_TAB => {
                let tab = self.shell.workspace.active().clone();
                self.run_shell_menu_action(menu_ui::MenuAction::Pin(tab.id, !tab.pinned), cx);
            }
            sh::DUPLICATE_TAB => {
                let tab = self.shell.workspace.active().id;
                self.run_shell_menu_action(menu_ui::MenuAction::Duplicate(tab), cx);
            }
            sh::MOVE_TAB_LEFT | sh::MOVE_TAB_RIGHT => {
                let tab = self.shell.workspace.active().id;
                self.move_tab_step(tab, id == sh::MOVE_TAB_RIGHT, cx);
            }
            sh::TOGGLE_NAVIGATION => self.toggle_navigation(cx),
            sh::TOGGLE_INSPECTOR => self.toggle_inspector(window, cx),
            sh::NEXT_REGION | sh::PREVIOUS_REGION => {
                self.cycle_region(id == sh::PREVIOUS_REGION, window, cx)
            }
            sh::OPEN_PAPER_TAB => {
                if let [paper] = target.papers().as_slice() {
                    self.open_paper_tab_for(*paper, cx);
                }
            }
            sh::TOGGLE_FAVORITE => self.toggle_favorite(None, cx),
            sh::CLEAR_RECENTS => self.clear_recents(cx),
            sh::CLEAR_FAVORITES => self.clear_favorites(cx),
            wb::TRASH => self.trash_papers(target.papers(), cx),
            wb::DISCARD => self.discard_edits(cx),
            // #89 the draft actions act on the one paper they captured (open or not).
            crate::commands::draft_ids::SAVE
            | crate::commands::draft_ids::DISCARD
            | crate::commands::draft_ids::RESOLVE => {
                use crate::commands::draft_ids as draft;
                if let [paper] = target.papers().as_slice() {
                    match id {
                        draft::SAVE => self.draft_check(*paper, drafts_ui::Intent::Preview, cx),
                        draft::RESOLVE => self.draft_check(*paper, drafts_ui::Intent::Resolve, cx),
                        _ => self.draft_discard(*paper, cx),
                    }
                }
            }
            crate::commands::draft_ids::LIST => {
                let position = self
                    .action_anchor
                    .take()
                    .unwrap_or_else(|| self.keyboard_menu_position());
                self.open_menu(menu_ui::MenuKind::Drafts, position, window, cx);
            }
            wb::READING => {
                self.settings.reading = !self.settings.reading;
                self.persist(cx);
            }
            // #107 with papers selected, Export writes exactly those (the IDs captured when
            // it was chosen); with none it opens the Settings card as before.
            wb::EXPORT if !target.papers().is_empty() => {
                self.menu_papers = target.papers();
                let position = self
                    .action_anchor
                    .take()
                    .unwrap_or_else(|| self.keyboard_menu_position());
                self.open_menu(menu_ui::MenuKind::Export, position, window, cx);
            }
            wb::EXPORT => {
                self.show(Screen::Settings, window, cx);
                self.status(
                    "Choose format and papers under Export bibliography, then Export",
                    false,
                    cx,
                );
            }
            wb::CYCLE_THEME => {
                self.settings.theme = crate::ui::theme::next_theme(self.settings.theme);
                self.persist(cx);
                self.status(format!("Theme: {}", self.settings.theme.label()), false, cx);
            }
            wb::TOGGLE_DENSITY => {
                self.settings.density = crate::ui::theme::other_density(self.settings.density);
                self.persist(cx);
                self.status(
                    format!("Density: {}", self.settings.density.label()),
                    false,
                    cx,
                );
            }
            wb::TOGGLE_VIM => {
                self.settings.vim = !self.settings.vim;
                self.persist(cx);
                self.status(
                    if self.settings.vim {
                        "Vim keys on: j/k move, gg/G jump, y copies a citation, / searches"
                    } else {
                        "Vim keys off: use arrows, ↩ and the shortcuts shown in the palette"
                    },
                    false,
                    cx,
                );
            }
            wb::RELOAD_KEYMAP => {
                self.call(Lane::LoadSettings, Event::LoadSettings, |c, done| {
                    c.load_settings(done)
                });
                self.status("Reloading settings and keymap…", false, cx);
            }
            wb::COPY_DEFAULT_KEYMAP => {
                cx.write_to_clipboard(ClipboardItem::new_string(
                    String::from_utf8_lossy(keymap::DEFAULT_JSON).into_owned(),
                ));
                let target = self
                    .keymap_path
                    .clone()
                    .unwrap_or_else(|| "keymap.json".into());
                self.status(
                    format!(
                        "Default keymap copied. Save it as {target} (mode 0600), then Reload Keymap"
                    ),
                    false,
                    cx,
                );
            }
            // #94 on the PDF tab shown, or the open paper's PDF in its tab first.
            pdf::NEXT_PAGE | pdf::PREVIOUS_PAGE | pdf::FIRST_PAGE | pdf::LAST_PAGE => {
                if !self.show_pdf_tab(cx) {
                    return;
                }
                match (self.pdf_shown(), id) {
                    (true, pdf::FIRST_PAGE) => self.viewer_jump_recorded(0, cx),
                    (true, pdf::LAST_PAGE) => self.viewer_jump_recorded(u32::MAX, cx),
                    (true, _) => self.viewer_turn(id == pdf::NEXT_PAGE, cx),
                    // Just opened: first / last once its pages are known.
                    (false, pdf::FIRST_PAGE | pdf::LAST_PAGE) => {
                        if let Some((_, p)) = self.active_pdf() {
                            let page = if id == pdf::FIRST_PAGE { 0 } else { u32::MAX };
                            self.request_jump(p.attachment, page);
                        }
                    }
                    _ => {}
                }
            }
            pdf::FIND => {
                if !self.show_pdf_tab(cx) {
                    return;
                }
                self.focus_layout = (self.screen, self.settings.details_tab.clone());
                self.find.open = true;
                self.find.input.focus_handle(cx).focus(window, cx);
            }
            pdf::FIND_NEXT | pdf::FIND_PREVIOUS => self.find_step(id == pdf::FIND_NEXT, cx),
            pdf::ZOOM_IN | pdf::ZOOM_OUT | pdf::FIT_WIDTH | pdf::ROTATE => {
                if self.show_pdf_tab(cx) {
                    self.viewer_command(id, cx);
                }
            }
            pdf::HIGHLIGHT => self.highlight_selection_command(cx),
            // #94 the PDF tab's page history, outline and Focus mode.
            pdf::PAGE_BACK | pdf::PAGE_FORWARD => {
                self.page_history_step(id == pdf::PAGE_FORWARD, cx)
            }
            pdf::TOGGLE_OUTLINE => self.toggle_outline(cx),
            pdf::FOCUS_MODE => self.toggle_focus_mode(window, cx),
            // #95 Split View.
            pdf::SPLIT | pdf::SPLIT_SAME => self.open_split(id == pdf::SPLIT_SAME, cx),
            pdf::SPLIT_SYNC => self.toggle_split_sync(cx),
            pdf::SPLIT_OTHER_PANE => self.focus_other_pane(window, cx),
            pdf::SPLIT_SWAP => self.swap_split_sides(cx),
            pdf::SPLIT_CLOSE => self.close_split(window, cx),
            pdf::ADD_NOTE => {
                if !self.show_pdf_tab(cx) {
                    return;
                }
                self.focus_layout = (self.screen, self.settings.details_tab.clone());
                self.ann.note_open = true;
                self.ann.note.focus_handle(cx).focus(window, cx);
            }
            pdf::PLACE_NOTE => self.ann_place_selected(window, cx),
            pdf::SHOW_ANNOTATIONS => {
                // #94 in a PDF tab: its annotation sidebar (the Inspector's place).
                if self.active_pdf().is_some() {
                    self.shell.pdf.focus.exit();
                    self.reveal_inspector(window, cx);
                    self.shell.inspector_focus.focus(window, cx);
                } else {
                    self.show(Screen::Library, window, cx);
                    self.inspector_show(crate::inspector::Section::Notes, window, cx);
                }
            }
            pdf::FULL_TEXT => {
                // #90 one search box for everything: it searches papers, PDF text and notes.
                self.find_search.spec.text = self.search.read(cx).content.to_string();
                if self.find_search.spec.target != crate::search::unified::Target::All {
                    self.set_search_target(crate::search::unified::Target::All, cx);
                }
                self.focus_layout = (self.screen, self.settings.details_tab.clone());
                self.search.focus_handle(cx).focus(window, cx);
                self.status(
                    "Search papers, PDF text and notes: type, ↩ for short terms",
                    false,
                    cx,
                );
            }
            pdf::COPY_LINK => self.copy_link(cx),
            pdf::OPEN_LINK => {
                let text = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .unwrap_or_default();
                self.open_link(&text, cx);
            }
            api_ids::OPEN_SETTINGS => self.open_api(api_ui::ApiFocus::Settings, window, cx),
            api_ids::NEW_TOKEN => self.open_api(api_ui::ApiFocus::NewToken, window, cx),
            api_ids::NEW_MCP_PROFILE => self.open_api(api_ui::ApiFocus::NewMcpProfile, window, cx),
            pdf_export_ui::SAVE_PDF => self.save_current_pdf(cx),
            id if list_view_ui::handles(id) => self.list_command(id, window, cx),
            // #108 Open PDF, the Inspector's sections and its section menu.
            id if id.starts_with("inspector.")
                || id == crate::commands::inspector_ids::OPEN_PDF =>
            {
                self.inspector_command(id, target, window, cx)
            }
            _ => self.status(format!("{id} is not connected"), true, cx),
        }
        cx.notify();
    }
    /// One citation per paper the invocation captured, in that (table) order. Stored
    /// values only: unsaved edits are not cited. A paper that is no longer loaded stops
    /// the copy instead of citing a different one (#107).
    pub(super) fn copy_citations(&mut self, ids: &[PaperId], cx: &mut Context<Self>) {
        let papers: Vec<&Paper> = ids
            .iter()
            .filter_map(|id| {
                self.editor
                    .as_ref()
                    .filter(|p| p.id == *id)
                    .or_else(|| self.library.papers.iter().find(|p| p.id == *id))
            })
            .collect();
        if papers.is_empty() {
            self.status("Select a paper to copy its citation", true, cx);
            return;
        }
        if papers.len() != ids.len() {
            self.status(
                "Some of those papers are no longer shown; nothing was copied",
                true,
                cx,
            );
            return;
        }
        let lines: Vec<String> = papers
            .iter()
            .map(|p| crate::details::citation_text(&p.title, &p.bibliography))
            .collect();
        cx.write_to_clipboard(ClipboardItem::new_string(lines.join("\n")));
        if let [line] = lines.as_slice() {
            self.toast(ToastKind::Success, "Copied citation", None, cx);
            self.status(format!("Copied: {line}"), false, cx);
        } else {
            let text = format!("Copied {} citations", lines.len());
            self.toast(ToastKind::Success, text.clone(), None, cx);
            self.status(text, false, cx);
        }
    }
    /// Keys the table's GPUI bindings did not consume go through the user keymap
    /// (Vim Normal mode, or VimOff bindings). Text fields never reach this handler.
    pub(super) fn table_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.palette_open || self.screen != Screen::Library {
            return;
        }
        let m = &event.keystroke.modifiers;
        // Super/Windows (and Fn) are not part of the keymap vocabulary off macOS; never
        // let Super+j act as a bare j.
        if m.function || (!cfg!(target_os = "macos") && m.platform) {
            self.resolver.reset();
            return;
        }
        let (primary, control) = if cfg!(target_os = "macos") {
            (m.platform, m.control)
        } else {
            (m.control, false)
        };
        let Some(key) = KeyStroke::from_platform(
            &event.keystroke.key,
            event.keystroke.key_char.as_deref(),
            primary,
            control,
            m.alt,
            m.shift,
        ) else {
            self.resolver.reset();
            return;
        };
        let input = InputState {
            context: keymap::Context::Library,
            mode: self.key_mode(),
            editing: false,
            composing: false,
        };
        let now = self.started.elapsed().as_millis() as u64;
        let action = self.action_context();
        let context = self.command_context(&action);
        match self
            .resolver
            .resolve(&key, input, now, &self.registry, &context)
        {
            Resolution::PassThrough => {}
            Resolution::Pending | Resolution::Cancelled => cx.stop_propagation(),
            Resolution::Command { id, .. } => {
                cx.stop_propagation();
                self.run_command(&id, window, cx);
            }
        }
    }
    pub(super) fn palette_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let entries = self.palette_entries(cx);
        let selected = self.palette_index.min(entries.len().saturating_sub(1));
        dialog_scrim("palette-backdrop")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_palette(window, cx)),
            )
            .child(
                dialog_panel("palette", "Command Palette", px(620.))
                    .key_context("Palette")
                    .on_action(cx.listener(|this, _: &PaletteNext, _, cx| this.palette_move(1, cx)))
                    .on_action(
                        cx.listener(|this, _: &PalettePrevious, _, cx| this.palette_move(-1, cx)),
                    )
                    .on_action(cx.listener(|this, _: &PaletteClose, window, cx| {
                        this.close_palette(window, cx)
                    }))
                    .child(
                        div()
                            .p_2()
                            .border_b_1()
                            .border_color(rgb(tok().border))
                            .child(self.palette_query.clone()),
                    )
                    .child(
                        div()
                            .id("palette-results")
                            .track_scroll(&self.palette_scroll)
                            .max_h(px(420.))
                            .overflow_y_scroll()
                            .py_1()
                            .when(entries.is_empty(), |el| {
                                el.child(div().p_3().child(hint("No matching commands")))
                            })
                            .children(entries.into_iter().enumerate().map(|(i, entry)| {
                                let disabled = entry.availability.reason();
                                let shortcut = self.shortcut_label(entry.id);
                                let id = entry.id;
                                div()
                                    .id(("palette-row", i))
                                    .role(Role::ListBoxOption)
                                    .aria_label(entry.title)
                                    .aria_selected(i == selected)
                                    .mx_1()
                                    .px_3()
                                    .py_1()
                                    .rounded(px(RADIUS.md))
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .cursor_pointer()
                                    .when(i == selected, |el| el.bg(rgb(tok().accent_soft)))
                                    .when(i != selected, |el| el.hover(|s| s.bg(rgb(tok().hover))))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_color(rgb(if disabled.is_some() {
                                                        tok().disabled_text
                                                    } else {
                                                        tok().text
                                                    }))
                                                    .font_weight(if i == selected {
                                                        FontWeight::SEMIBOLD
                                                    } else {
                                                        FontWeight::NORMAL
                                                    })
                                                    .child(entry.title),
                                            )
                                            .child(
                                                hint(disabled.unwrap_or_else(|| {
                                                    entry.description.to_owned()
                                                }))
                                                .whitespace_nowrap()
                                                .overflow_hidden()
                                                .text_ellipsis(),
                                            ),
                                    )
                                    .when_some(shortcut, |el, keys| el.child(kbd(keys)))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if let Some(index) =
                                            this.palette_entries(cx).iter().position(|e| e.id == id)
                                        {
                                            this.palette_index = index;
                                        }
                                        this.palette_confirm(window, cx);
                                    }))
                            })),
                    )
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .border_t_1()
                            .border_color(rgb(tok().border))
                            .child(hint(format!(
                                "{}{} choose · {} run · {} close · recent commands first",
                                keys_of(Bound::PalettePrevious),
                                keys_of(Bound::PaletteNext),
                                display("Enter"),
                                keys_of(Bound::PaletteClose),
                            ))),
                    ),
            )
    }
}
