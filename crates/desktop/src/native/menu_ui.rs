//! #84 popup menus: the row context menu, the ⚙ settings menu and the table
//! column toggles. Entries and keyboard navigation live in `crate::menu`; this file only
//! builds entries from the current state, draws them and runs the chosen action.
//!
//! #107: a command row is built from the Command Registry and the Action Context
//! (`commands::item`), so its label, shortcut, enabled state and disabled reason are the
//! toolbar's and the palette's; it carries the invocation (with its target IDs) captured
//! when the menu was built. Filing rows carry the papers they were built for.
use super::*;
use crate::{
    bulk,
    columns::{self, ColumnKind},
    commands::{ActionContext, Invocation, api_ids, ids, workbench_ids as wb},
    menu::{Entry, Menu, Outcome},
};

#[derive(Debug, Clone, PartialEq)]
pub(super) enum MenuAction {
    /// A registry command with the target captured when the menu was built (same
    /// availability checks and handler as every other entry point).
    Command(Invocation),
    /// Add the papers to (or, from the collection being viewed, move them to) a collection.
    Collection {
        target: CollectionId,
        papers: Vec<PaperId>,
        from: Option<CollectionId>,
    },
    /// Add (true) or remove a tag on exactly these papers.
    Tag(TagId, bool, Vec<PaperId>),
    /// #107 write these papers to a new file in this format (after the file picker).
    Export(Format, Vec<PaperId>),
    Column(ColumnKind),
    /// #93 move a visible column one place left (-1) or right (1): the keyboard way to
    /// reorder what a header drag does.
    ShiftColumn(ColumnKind, isize),
    /// #88 the PDF filter combobox: any / attached / none.
    HasPdf(Option<bool>),
    /// #106 shell: show an object (Recents, Favorites, tree menu) …
    Open(crate::shell::ObjectRef),
    /// … in a new tab where the kind allows one.
    OpenInTab(crate::shell::ObjectRef),
    /// Add or remove a favorite.
    Favorite(crate::shell::ObjectRef),
    Pin(crate::shell::TabId, bool),
    Duplicate(crate::shell::TabId),
    Close(crate::shell::TabId),
    /// #95 the active PDF tab beside this tab's PDF in a new Split View …
    SplitWith(crate::shell::TabId),
    /// … or this tab's PDF into one side of the split shown (M6-19's drop does the same).
    PlaceInSplit(crate::shell::TabId, crate::shell::split::Side),
    /// #109 move a tab one place left (false) or right (true) within its group.
    MoveTab(crate::shell::TabId, bool),
    /// #90 add a picked filter chip to the search (a picked tag again removes it).
    SearchChip(crate::search::unified::Chip),
    /// #90 open the editor of a typed chip (Year, Type, Author).
    SearchEditChip(crate::search::unified::ChipKind),
    /// #90 run a search from the history again.
    SearchRecall(crate::search::unified::SearchSpec),
    /// #92 Add Papers: the collection the papers go to (None: the library only) …
    AddCollection(Option<CollectionId>),
    /// … and a tag added to / removed from the tags they get.
    AddTag(TagId),
    /// #108 the Inspector's Collections… menu: add (or remove) exactly this paper.
    Member {
        paper: PaperId,
        collection: CollectionId,
        add: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MenuKind {
    Row,
    Settings,
    Columns,
    /// #88 the list of the "PDF" filter combobox.
    HasPdf,
    /// #106 the global navigation's Recents and Favorites lists.
    Recents,
    Favorites,
    /// #106 a collection's menu in the tree, and a tab's menu in the strip.
    Collection(CollectionId),
    /// #96 a smart collection's menu in the tree.
    Smart(SmartCollectionId),
    Tab(crate::shell::TabId),
    /// #107 the toolbar's Import (BibTeX / RIS), Tag and Export menus; Tag and Export act
    /// on `LibraryView::menu_papers`, captured when the action was chosen.
    Import,
    Tags,
    Export,
    /// #90 the search's "+ Filter" list and the search history.
    SearchFilter,
    SearchHistory,
    /// #89 one paper's draft actions (its list badge) and the list of every draft.
    Draft(PaperId),
    Drafts,
    /// #92 Add Papers' Collection list and Tag list.
    AddCollection,
    AddTags,
    /// #108 the Inspector's section menu and one paper's collection memberships.
    InspectorSections,
    Memberships(PaperId),
    /// #97 Copy Citation As: one row per format for the selection.
    CiteAs,
}

pub(super) struct OpenMenu {
    pub kind: MenuKind,
    pub menu: Menu<MenuAction>,
    pub position: Point<Pixels>,
    /// #88 / #105 §7: where focus goes back when the menu closes (the button, field or
    /// table that had it). If that element is gone, the focus-lost fallback takes over.
    pub restore: Option<FocusHandle>,
}

impl LibraryView {
    /// A command row for the current Action Context.
    pub(super) fn command_entry(
        &self,
        label: impl Into<String>,
        id: &'static str,
    ) -> Entry<MenuAction> {
        self.command_entry_in(&self.action_context(), label, id)
    }
    /// A command row for `action` (e.g. a tree row's collection rather than the open one).
    pub(super) fn command_entry_in(
        &self,
        action: &ActionContext,
        label: impl Into<String>,
        id: &'static str,
    ) -> Entry<MenuAction> {
        let item = crate::commands::item(
            &self.registry,
            &self.key_hints(),
            &self.command_context(action),
            id,
            None,
        );
        let invocation = item
            .invocation
            .clone()
            .unwrap_or_else(|| Invocation::plain(id));
        item.menu_entry(label, MenuAction::Command(invocation))
    }
    fn column_entries(&self) -> Vec<Entry<MenuAction>> {
        let mut entries: Vec<Entry<MenuAction>> = self
            .settings
            .columns
            .iter()
            .filter_map(|c| ColumnKind::from_name(&c.name).map(|k| (k, c.visible)))
            .map(|(kind, visible)| {
                Entry::item(kind.name(), MenuAction::Column(kind))
                    .checked(visible)
                    .enabled(kind.can_hide())
            })
            .collect();
        // #93 the columns are in their current order; drag headers to move them, or use
        // these lists from the keyboard.
        let visible: Vec<ColumnKind> = columns::visible(&self.settings.columns)
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        let moves = |delta: isize| -> Vec<Entry<MenuAction>> {
            visible
                .iter()
                .enumerate()
                .filter(|(i, _)| {
                    i.checked_add_signed(delta)
                        .is_some_and(|j| j < visible.len())
                })
                .map(|(_, &k)| Entry::item(k.name(), MenuAction::ShiftColumn(k, delta)))
                .collect()
        };
        entries.push(Entry::Separator);
        entries.push(Entry::submenu("Move left", moves(-1)));
        entries.push(Entry::submenu("Move right", moves(1)));
        entries.push(self.command_entry(
            "Reset order and widths",
            crate::commands::view_ids::RESET_COLUMNS,
        ));
        entries
    }
    /// #93 Table / Compact / Cards, the current one checked.
    fn list_form_entries(&self) -> Vec<Entry<MenuAction>> {
        use crate::commands::view_ids as view;
        use cm_protocol::settings::ListLayout;
        [
            (ListLayout::Table, view::TABLE),
            (ListLayout::Compact, view::COMPACT),
            (ListLayout::Cards, view::CARDS),
        ]
        .into_iter()
        .map(|(form, id)| {
            self.command_entry(form.label(), id)
                .checked(self.settings.list_layout == form)
        })
        .collect()
    }
    fn menu_entries(&self, kind: MenuKind) -> Vec<Entry<MenuAction>> {
        match kind {
            MenuKind::Settings => vec![
                self.command_entry("Organize & export", wb::VIEW_ORGANIZE),
                self.command_entry("API & integrations", api_ids::OPEN_SETTINGS),
                Entry::Separator,
                // #93 the list form, columns and panes.
                Entry::submenu("List view", self.list_form_entries()),
                Entry::submenu("Table columns", self.column_entries()),
                Entry::submenu(
                    "Panes",
                    vec![
                        self.command_entry(
                            "Navigation",
                            crate::commands::shell_ids::TOGGLE_NAVIGATION,
                        )
                        .checked(self.shell.panes.navigation_open),
                        self.command_entry(
                            "Inspector",
                            crate::commands::shell_ids::TOGGLE_INSPECTOR,
                        )
                        .checked(self.shell.panes.inspector_open),
                        Entry::Separator,
                        self.command_entry(
                            "Widen navigation",
                            crate::commands::view_ids::WIDEN_NAVIGATION,
                        ),
                        self.command_entry(
                            "Narrow navigation",
                            crate::commands::view_ids::NARROW_NAVIGATION,
                        ),
                        self.command_entry(
                            "Widen Inspector",
                            crate::commands::view_ids::WIDEN_INSPECTOR,
                        ),
                        self.command_entry(
                            "Narrow Inspector",
                            crate::commands::view_ids::NARROW_INSPECTOR,
                        ),
                        self.command_entry(
                            "Reset pane widths",
                            crate::commands::view_ids::RESET_PANES,
                        ),
                    ],
                ),
                self.command_entry("Vim keys in the table", wb::TOGGLE_VIM)
                    .checked(self.settings.vim),
                self.command_entry("Reading layout", wb::READING)
                    .checked(self.settings.reading),
                Entry::Separator,
                self.command_entry("Command Palette…", ids::PALETTE),
            ],
            MenuKind::Columns => self.column_entries(),
            MenuKind::HasPdf => [None, Some(true), Some(false)]
                .into_iter()
                .map(|choice| {
                    Entry::item(
                        library_ui::has_pdf_label(choice),
                        MenuAction::HasPdf(choice),
                    )
                    .checked(self.library.query.filter.has_pdf == choice)
                })
                .collect(),
            MenuKind::SearchFilter => self.search_filter_entries(),
            MenuKind::SearchHistory => self.search_history_entries(),
            MenuKind::Row => self.row_entries(),
            MenuKind::Draft(paper) => self.draft_entries_for(paper),
            MenuKind::Drafts => self.drafts_menu_entries(),
            MenuKind::AddCollection => self.add_collection_entries(),
            MenuKind::AddTags => self.add_tag_entries(),
            MenuKind::InspectorSections => self.inspector_section_entries(),
            MenuKind::Memberships(paper) => self.membership_entries(paper),
            MenuKind::CiteAs => self.cite_entries(),
            MenuKind::Recents => self.recents_entries(),
            MenuKind::Favorites => self.favorites_entries(),
            MenuKind::Collection(id) => self.collection_entries(id),
            MenuKind::Smart(id) => self.smart_entries(id),
            MenuKind::Tab(id) => self.tab_entries(id),
            MenuKind::Import => vec![
                self.command_entry("Import BibTeX…", ids::IMPORT),
                self.command_entry("Import RIS…", ids::IMPORT_RIS),
            ],
            MenuKind::Tags => {
                let tags = self.tag_entries(&self.menu_papers);
                if tags.is_empty() {
                    vec![Entry::Note(
                        "No tags yet: create one in Settings › Collections & tags".into(),
                    )]
                } else {
                    tags
                }
            }
            MenuKind::Export => {
                let n = self.menu_papers.len();
                let papers = if n == 1 {
                    "1 paper".to_string()
                } else {
                    format!("{n} papers")
                };
                [(Format::Bibtex, "BibTeX"), (Format::Ris, "RIS")]
                    .into_iter()
                    .map(|(format, name)| {
                        Entry::item(
                            format!("Export {papers} as {name}…"),
                            MenuAction::Export(format, self.menu_papers.clone()),
                        )
                        .enabled(!self.busy(Lane::Export))
                        .reason(Some("An export is running".into()))
                    })
                    .collect()
            }
        }
    }
    /// One row per tag for `papers`. One paper: check boxes from its loaded memberships
    /// (disabled until they arrive; the open menu is rebuilt then). Several papers: a tag
    /// is added to all of them.
    fn tag_entries(&self, papers: &[PaperId]) -> Vec<Entry<MenuAction>> {
        let member_tags: Vec<TagId> = self.membership.tags.iter().map(|t| t.id).collect();
        let membership = self.membership_for.map(|p| (p, member_tags.as_slice()));
        let payload = self.menu_payload(papers);
        self.organization
            .tags
            .iter()
            .map(|t| match bulk::tag_choice(t.id, papers, membership) {
                bulk::TagChoice::Toggle { present } => Entry::item(
                    format!("#{}", t.name),
                    MenuAction::Tag(t.id, !present, papers.to_vec()),
                )
                .checked(present),
                bulk::TagChoice::AddToAll => {
                    // #109 the tag drop's resolution: disabled when every paper has it.
                    let refused = match self
                        .resolve_menu_filing(&payload, crate::dnd::PaperTarget::Tag(t.id))
                    {
                        crate::dnd::Resolution::Refused(r) => Some(r.menu_text()),
                        crate::dnd::Resolution::Allowed(_) => None,
                    };
                    Entry::item(
                        format!("Add #{}", t.name),
                        MenuAction::Tag(t.id, true, papers.to_vec()),
                    )
                    .enabled(refused.is_none())
                    .reason(refused)
                }
                bulk::TagChoice::Loading => Entry::item(
                    format!("#{} (loading…)", t.name),
                    MenuAction::Tag(t.id, true, papers.to_vec()),
                )
                .enabled(false),
            })
            .collect()
    }
    fn row_entries(&self) -> Vec<Entry<MenuAction>> {
        let selected = self.library.selected_in_order();
        let n = selected.len();
        let filter = &self.library.query.filter;
        let trash = filter.visibility == PaperVisibility::Deleted;
        let many = |one: &str, more: String| if n > 1 { more } else { one.to_string() };
        let viewing = filter.collection;
        // #109 "Add to collection" is the paper drop's command: the same resolution (a
        // collection every selected paper is known to be in is disabled with the reason) and
        // the same run. Viewing a collection also offers the #84 move.
        let payload = self.menu_payload(&selected);
        let add: Vec<Entry<MenuAction>> = self
            .organization
            .collections
            .iter()
            .map(|c| {
                let target = crate::dnd::PaperTarget::Collection(c.id);
                let refused = match self.resolve_menu_filing(&payload, target) {
                    crate::dnd::Resolution::Refused(r) => Some(r.menu_text()),
                    crate::dnd::Resolution::Allowed(_) => None,
                };
                Entry::item(
                    c.name.clone(),
                    MenuAction::Collection {
                        target: c.id,
                        papers: selected.clone(),
                        from: None,
                    },
                )
                .enabled(refused.is_none())
                .reason(refused)
            })
            .collect();
        let moves: Vec<Entry<MenuAction>> = self
            .organization
            .collections
            .iter()
            .filter(|c| Some(c.id) != viewing)
            .map(|c| {
                Entry::item(
                    c.name.clone(),
                    MenuAction::Collection {
                        target: c.id,
                        papers: selected.clone(),
                        from: viewing,
                    },
                )
            })
            .collect();
        // #96 smart collections are listed, disabled with the reason: their members are the
        // papers matching their query, never papers added by hand.
        let smart: Vec<Entry<MenuAction>> = self
            .organization
            .smart_collections
            .iter()
            .map(|s| {
                let target = crate::dnd::PaperTarget::Smart(s.id);
                let refused = match self.resolve_menu_filing(&payload, target) {
                    crate::dnd::Resolution::Refused(r) => Some(r.menu_text()),
                    crate::dnd::Resolution::Allowed(_) => None,
                };
                Entry::item(
                    format!("{} (smart)", s.name),
                    MenuAction::Open(crate::shell::ObjectRef::List(crate::shell::Scope::Smart(
                        s.id,
                    ))),
                )
                .enabled(refused.is_none())
                .reason(refused)
            })
            .collect();
        let mut collections = add;
        if !smart.is_empty() {
            if !collections.is_empty() {
                collections.push(Entry::Separator);
            }
            collections.extend(smart);
        }
        let tags = self.tag_entries(&selected);
        let focused = self.library.focused().map(crate::shell::ObjectRef::Paper);
        let starred = focused
            .as_ref()
            .is_some_and(|o| self.shell.favorites.contains(o));
        // #107 the same rows the toolbar offers, with the same availability and reasons
        // (Edit and Open are for one paper: with several selected they say so).
        let mut entries = vec![
            self.command_entry("Open in Tab", crate::commands::shell_ids::OPEN_PAPER_TAB),
            self.command_entry("Edit", ids::OPEN),
            match focused {
                Some(o) => Entry::item(
                    if starred {
                        "Remove from Favorites"
                    } else {
                        "Add to Favorites"
                    },
                    MenuAction::Favorite(o),
                ),
                None => Entry::item(
                    "Add to Favorites",
                    MenuAction::Favorite(crate::shell::ObjectRef::List(
                        crate::shell::Scope::Library,
                    )),
                )
                .enabled(false),
            },
            // #97 the copy in the format chosen last, and every format.
            self.command_entry(self.cite_label(ids::COPY).unwrap_or_default(), ids::COPY),
            Entry::submenu("Copy Citation As", self.cite_entries()),
            self.command_entry(many("Export…", format!("Export {n} papers…")), wb::EXPORT),
            Entry::Separator,
        ];
        // #89 a paper with unsaved edits: Save (preview) / Resolve and Discard in place.
        if n == 1
            && let Some(&paper) = selected.first()
            && self.drafts.store.contains(paper)
        {
            entries.extend(self.draft_entries_for(paper));
            entries.push(Entry::Separator);
        }
        if trash {
            entries.push(Entry::Note("Restore papers to file them".into()));
        } else {
            entries.push(if self.organization.collections.is_empty() {
                Entry::submenu("Add to collection (none yet)", vec![])
            } else {
                Entry::submenu("Add to collection", collections)
            });
            if viewing.is_some() && !moves.is_empty() {
                entries.push(Entry::submenu("Move to collection", moves));
            }
            entries.push(if tags.is_empty() {
                Entry::submenu("Tags (none yet)", vec![])
            } else {
                Entry::submenu("Tags", tags)
            });
        }
        entries.push(Entry::Separator);
        entries.push(self.command_entry(
            match (trash, n > 1) {
                (false, false) => "Move to Trash".to_string(),
                (false, true) => format!("Move {n} papers to Trash"),
                (true, false) => "Restore from Trash".to_string(),
                (true, true) => format!("Restore {n} papers"),
            },
            wb::TRASH,
        ));
        entries
    }
    /// Rebuild an open menu from the current state (e.g. memberships arrived), keeping the
    /// highlighted row when it is still selectable.
    pub(super) fn refresh_open_menu(&mut self, cx: &mut Context<Self>) {
        let Some(kind) = self.menu.as_ref().map(|m| m.kind) else {
            return;
        };
        let entries = self.menu_entries(kind);
        if let Some(open) = &mut self.menu {
            let (index, sub) = (open.menu.index, open.menu.sub);
            let mut menu = Menu::new(entries);
            if menu.entries.get(index).is_some_and(Entry::selectable) {
                menu.index = index;
                if sub.is_some() && menu.open_submenu() {
                    menu.sub = sub
                        .filter(|s| match &menu.entries[index] {
                            Entry::Submenu { entries, .. } => {
                                entries.get(*s).is_some_and(Entry::selectable)
                            }
                            _ => false,
                        })
                        .or(menu.sub);
                }
            }
            open.menu = menu;
        }
        cx.notify();
    }
    pub(super) fn open_menu(
        &mut self,
        kind: MenuKind,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.resolver.reset();
        let mut menu = Menu::new(self.menu_entries(kind));
        // A combobox list opens on the current choice.
        if matches!(
            kind,
            MenuKind::HasPdf | MenuKind::AddCollection | MenuKind::CiteAs
        ) && let Some(i) = menu.entries.iter().position(|e| {
            matches!(
                e,
                Entry::Item {
                    checked: Some(true),
                    ..
                }
            )
        }) {
            menu.index = i;
        }
        let restore = window
            .focused(cx)
            .filter(|f| *f != self.menu_focus)
            .or_else(|| self.menu.as_ref().and_then(|m| m.restore.clone()));
        self.menu = Some(OpenMenu {
            kind,
            menu,
            position,
            restore,
        });
        // Deferred: a right-click opens the menu during mouse-down, and the table under the
        // pointer would otherwise take focus back after this handler.
        let focus = self.menu_focus.clone();
        window.defer(cx, move |window, cx| focus.focus(window, cx));
        cx.notify();
    }
    /// Keyboard-opened menus have no pointer position: open just below the focused row
    /// (or at the top of the list), a little in from its left edge.
    pub(super) fn keyboard_menu_position(&self) -> Point<Pixels> {
        let state = self.rows.0.borrow();
        let bounds = state.base_handle.bounds();
        let offset = state.base_handle.offset();
        let row = self
            .library
            .focused()
            .and_then(|id| self.library.index_of(id))
            .map_or(0., |i| (i + 1) as f32 * dims().row_height);
        let y = (bounds.origin.y + offset.y + px(row))
            .clamp(bounds.origin.y, bounds.origin.y + bounds.size.height);
        point(bounds.origin.x + px(160.), y)
    }
    pub(super) fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.menu.take() else {
            return;
        };
        if let Some(previous) = open.restore {
            previous.focus(window, cx);
        } else {
            self.main_focus().focus(window, cx);
        }
        cx.notify();
    }
    fn menu_outcome(
        &mut self,
        outcome: Outcome<MenuAction>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            Outcome::Open => cx.notify(),
            Outcome::Closed => self.close_menu(window, cx),
            Outcome::Run(action) => {
                let Some(open) = self.menu.as_ref() else {
                    return;
                };
                let (kind, position, index, sub) =
                    (open.kind, open.position, open.menu.index, open.menu.sub);
                self.close_menu(window, cx);
                // Column toggles and Add Papers' tags keep their menu open, so several can
                // be changed in a row.
                let column = matches!(action, MenuAction::Column(_) | MenuAction::AddTag(_));
                self.run_menu_action(action, window, cx);
                // Column toggles keep their menu open so several can be changed in a row.
                if column {
                    self.open_menu(kind, position, window, cx);
                    if let Some(open) = &mut self.menu {
                        open.menu.index = index;
                        open.menu.sub = sub;
                    }
                }
            }
        }
    }
    fn run_menu_action(&mut self, action: MenuAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            MenuAction::Command(invocation) => self.run_invocation(invocation, window, cx),
            MenuAction::Export(format, papers) => {
                self.export_to_new_file(ExportSelection::Ids(papers), format, cx)
            }
            MenuAction::Open(_)
            | MenuAction::OpenInTab(_)
            | MenuAction::Favorite(_)
            | MenuAction::Pin(..)
            | MenuAction::Duplicate(_)
            | MenuAction::Close(_)
            | MenuAction::SplitWith(_)
            | MenuAction::PlaceInSplit(..)
            | MenuAction::MoveTab(..) => self.run_shell_menu_action(action, cx),
            MenuAction::SearchChip(chip) => self.add_search_chip(chip, cx),
            MenuAction::SearchEditChip(kind) => self.edit_search_chip(kind, window, cx),
            MenuAction::SearchRecall(spec) => self.recall_search(spec, cx),
            MenuAction::AddCollection(collection) => {
                if !self.add_destination_locked() {
                    self.add.destination.collection = collection;
                    cx.notify();
                }
            }
            MenuAction::AddTag(tag) => self.add_toggle_tag(tag, cx),
            // The paper captured when the menu was built, whatever is shown now.
            MenuAction::Member {
                paper,
                collection,
                add,
            } => self.organize(
                OrganizationRequest::CollectionMember(paper, collection, add),
                cx,
            ),
            MenuAction::HasPdf(choice) => {
                self.library.query.filter.has_pdf = choice;
                self.reload(cx);
            }
            MenuAction::Column(kind) => {
                if columns::toggle(&mut self.settings.columns, kind) {
                    self.persist(cx);
                }
            }
            MenuAction::ShiftColumn(kind, delta) => {
                if crate::list_layout::shift_column(&mut self.settings.columns, kind, delta) {
                    self.persist(cx);
                }
            }
            MenuAction::Collection {
                target,
                papers,
                from: None,
            } => {
                // #109 the paper drop's command, on the papers the menu was built for.
                let payload = self.menu_payload(&papers);
                self.file_papers(&payload, crate::dnd::PaperTarget::Collection(target), cx);
            }
            MenuAction::Collection {
                target,
                papers,
                from,
            } => {
                // #107 the papers and source collection the menu was built for, never the
                // selection at the time the row is chosen.
                let requests = bulk::collection_requests(&papers, from, target);
                let name = self
                    .organization
                    .collections
                    .iter()
                    .find(|c| c.id == target)
                    .map_or_else(String::new, |c| c.name.clone());
                self.run_bulk(
                    Lane::Organization,
                    format!("Moved to {name}:"),
                    requests.into_iter().map(bulk::organization_step).collect(),
                    cx,
                );
            }
            MenuAction::Tag(tag, true, papers) => {
                // #109 the tag drop's command: adds only where missing, Undo removes those.
                let payload = self.menu_payload(&papers);
                self.file_papers(&payload, crate::dnd::PaperTarget::Tag(tag), cx);
            }
            MenuAction::Tag(tag, false, papers) => {
                let name = self
                    .organization
                    .tags
                    .iter()
                    .find(|t| t.id == tag)
                    .map_or_else(String::new, |t| t.name.clone());
                self.run_bulk(
                    Lane::Organization,
                    format!("Removed #{name} from"),
                    bulk::tag_requests(&papers, tag, false)
                        .into_iter()
                        .map(bulk::organization_step)
                        .collect(),
                    cx,
                );
            }
        }
    }
    /// Send single-paper requests one after another; one status line reports the result.
    pub(super) fn run_bulk(
        &mut self,
        lane: Lane,
        verb: String,
        steps: Vec<bulk::Step>,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        self.run_bulk_undoable(lane, verb, steps, None, cx)
    }
    /// `run_bulk` whose toast can undo it: `undo` goes with this run's lane and ticket.
    pub(super) fn run_bulk_undoable(
        &mut self,
        lane: Lane,
        verb: String,
        steps: Vec<bulk::Step>,
        undo: Option<bulk::RunUndo>,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        if steps.is_empty() {
            self.status("Nothing to change", false, cx);
            return None;
        }
        // One bulk run at a time, whatever its lane: runs share the status line and the
        // follow-up reads, and a second run must never replace another run's ticket.
        if let Some(running) = self.active_bulk() {
            let text = format!(
                "Wait until “{}” finishes",
                running.verb.trim_end_matches(':')
            );
            self.status(text, true, cx);
            return None;
        }
        if self.locked() || self.busy(lane) {
            self.status("Wait for the current operation", true, cx);
            return None;
        }
        self.call(lane, Event::Bulk, |client, done| {
            bulk::run(client, steps, done);
            Ok(())
        });
        let started = self.pending.get(&lane).copied();
        if let Some(ticket) = started {
            self.bulk.start(
                lane,
                ticket,
                bulk::BulkRun {
                    verb,
                    // Trash / restore changes the open paper itself; memberships do not.
                    refetch: lane == Lane::Editor,
                    undo,
                },
            );
        }
        cx.notify();
        started
    }
    /// The bulk run still in progress, if any.
    pub(super) fn active_bulk(&self) -> Option<&bulk::BulkRun> {
        self.bulk.active(|lane| self.pending.get(&lane).copied())
    }
    pub(super) fn bulk_reply(
        &mut self,
        lane: Lane,
        ticket: u64,
        result: Result<bulk::BulkReport, ServiceError>,
        cx: &mut Context<Self>,
    ) {
        // The verb and follow-up belong to this run, never to another one.
        let run = self.bulk.finish(lane, ticket).unwrap_or(bulk::BulkRun {
            verb: "Bulk change:".into(),
            refetch: lane == Lane::Editor,
            undo: None,
        });
        // #88 Trash / Restore of several papers: the papers that changed (the first `done`;
        // steps stop at the first failure) can be moved back from the toast. #109 a filing run
        // reports what it added and what already had it; its Undo removes only what it added.
        match result {
            Ok(report) => {
                let failed = report.error.is_some();
                let (summary, undo) = match run.undo.clone() {
                    Some(bulk::RunUndo::Filing(plan)) => (
                        crate::dnd::filing_summary(&plan, &report),
                        crate::dnd::filing_undo(&plan, &report).map(|papers| Undo::Filing {
                            op: plan.op,
                            name: plan.name.clone(),
                            papers,
                        }),
                    ),
                    Some(bulk::RunUndo::Lifecycle {
                        mut papers,
                        to_trash,
                    }) => {
                        papers.truncate(report.done);
                        (
                            report.summary(&run.verb),
                            (!papers.is_empty()).then_some(Undo::Lifecycle {
                                papers,
                                restore: to_trash,
                            }),
                        )
                    }
                    None => (report.summary(&run.verb), None),
                };
                let kind = if failed {
                    ToastKind::Error
                } else if undo.is_some() || report.changed_count() == 0 {
                    ToastKind::Info
                } else {
                    ToastKind::Success
                };
                self.toast(kind, summary.clone(), undo, cx);
                self.status(summary, failed, cx);
            }
            Err(e) => self.status(
                format!("{} failed: {e}", run.verb.trim_end_matches(':')),
                true,
                cx,
            ),
        }
        self.reload(cx);
        self.load_membership();
        // The open paper may have moved to or from Trash: show its stored state. (This makes
        // it the whole selection; after a collection or tag change the selection is kept.)
        if let Some(id) = self.editor.as_ref().map(|p| p.id)
            && run.refetch
            && !self.dirty
        {
            self.load_paper(id);
        }
    }
    /// Trash (or restore, in the Trash view) exactly `papers` (#107: the invocation's
    /// target). One paper keeps the details pane's own path, which also shows the result
    /// in the editor.
    pub(super) fn trash_papers(&mut self, papers: Vec<PaperId>, cx: &mut Context<Self>) {
        if papers.len() <= 1 {
            if let Some(&id) = papers.first()
                && self.editor.as_ref().map(|p| p.id) != Some(id)
            {
                return self.status("Open the paper first", true, cx);
            }
            return self.toggle_trash(cx);
        }
        if !self.can_replace_editor(cx) {
            return;
        }
        let restore = self.library.query.filter.visibility == PaperVisibility::Deleted;
        self.run_lifecycle(papers, !restore, cx);
    }
    pub(super) fn menu_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(open) = &self.menu else {
            return div().into_any_element();
        };
        let on_key = cx.listener(|this, key: &MenuKey, window, cx| {
            let Some(m) = this.menu.as_mut() else {
                return;
            };
            match key {
                MenuKey::Next => m.menu.step(1),
                MenuKey::Previous => m.menu.step(-1),
                MenuKey::OpenSubmenu => {
                    m.menu.open_submenu();
                }
                MenuKey::CloseSubmenu => {
                    m.menu.close_submenu();
                }
                MenuKey::Confirm => {
                    let outcome = m.menu.confirm();
                    return this.menu_outcome(outcome, window, cx);
                }
                MenuKey::Close => {
                    let outcome = m.menu.escape();
                    return this.menu_outcome(outcome, window, cx);
                }
                MenuKey::Dismiss => return this.close_menu(window, cx),
            }
            cx.notify();
        });
        let on_event = cx.listener(|this, event: &MenuEvent, window, cx| {
            let Some(m) = this.menu.as_mut() else {
                return;
            };
            match *event {
                MenuEvent::Hover { top, sub } => {
                    if m.menu.index != top || m.menu.sub != sub {
                        m.menu.hover(top, sub);
                        cx.notify();
                    }
                }
                MenuEvent::Activate { top, sub } => {
                    let outcome = m.menu.activate(top, sub);
                    this.menu_outcome(outcome, window, cx);
                }
            }
        });
        context_menu(
            &open.menu,
            open.position,
            &self.menu_focus,
            std::rc::Rc::new(on_key),
            std::rc::Rc::new(on_event),
        )
    }
}
