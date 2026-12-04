//! #96 (M6-13) smart collections in the native host: the tree rows, the smart tab's header,
//! Save as Smart Collection (from a Search tab), Edit Query (in a Search tab), Rename and
//! Delete (dialogs), the refusal of papers dropped on one, and the one routine that brings
//! tabs and kept list state in line after the smart collections changed
//! ([`LibraryView::smart_reconcile`]). The decisions are in `crate::smart` (framework-free).
use super::*;
use crate::commands::{
    ActionContext, Availability, DisabledReason, Focus, Invocation, Target, smart_ids as cmd,
};
use crate::shell::{ObjectRef, OpenMode, Scope, TabId};
use crate::smart::{self, Change, FileTarget};
use crate::{bulk, ui::components::Dialog};

/// What the open dialog does when confirmed.
#[derive(Debug, Clone)]
pub(super) enum SmartDialog {
    /// Save as Smart Collection: the definition captured when the command ran (later
    /// typing in the search box does not change what this dialog saves).
    Save(SmartQuery),
    Rename(SmartCollectionId),
    Delete(SmartCollectionId),
}

/// A smart collection write on the organization lane, bound to the ticket its reply carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Write {
    Create,
    Rename(SmartCollectionId),
    Query(SmartCollectionId),
    Delete(SmartCollectionId),
}

/// Edit Query in progress: the Search tab it uses and the smart collection it saves to.
/// Bound to that tab: closing it, or showing the banner in another tab, ends nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SmartEdit {
    pub id: SmartCollectionId,
    pub tab: TabId,
    /// A deleted tag or collection was left out of the query shown.
    pub dropped: bool,
}

/// A failed member query of one smart collection (the tab shows it instead of rows).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SmartFailure {
    pub id: SmartCollectionId,
    pub text: String,
}

pub(super) struct SmartState {
    pub dialog: Option<SmartDialog>,
    pub name: Entity<TextInput>,
    pub dialog_focus: FocusHandle,
    restore: Option<FocusHandle>,
    pub problem: Option<String>,
    awaiting: Option<(u64, Write)>,
    pub edit: Option<SmartEdit>,
    pub failure: Option<SmartFailure>,
    /// Edit Query was saved: the smart collection's tab is shown once the reply is in.
    open_after: Option<SmartCollectionId>,
}

impl SmartState {
    pub fn new(cx: &mut Context<LibraryView>) -> Self {
        Self {
            dialog: None,
            name: cx.new(|cx| TextInput::new("Smart collection name", cx)),
            dialog_focus: cx.focus_handle(),
            restore: None,
            problem: None,
            awaiting: None,
            edit: None,
            failure: None,
            open_after: None,
        }
    }
    /// A write is on its way (the dialog's buttons wait for it).
    pub fn saving(&self) -> bool {
        self.awaiting.is_some()
    }
}

/// Drag payload of a paper row: the row dragged. The papers moved are resolved on drop
/// (the selection when the row is in it, else the row alone), like the row menu.
#[derive(Debug, Clone, Copy)]
pub(super) struct PaperDrag(pub PaperId);

impl LibraryView {
    pub(super) fn subscribe_smart_inputs(&mut self, cx: &mut Context<Self>) {
        cx.subscribe(
            &self.smart.name,
            |this, _, _: &text_input::Submitted, cx| this.smart_confirm(cx),
        )
        .detach();
    }
    pub(super) fn smart_by_id(&self, id: SmartCollectionId) -> Option<&SmartCollection> {
        self.organization
            .smart_collections
            .iter()
            .find(|s| s.id == id)
    }
    /// The smart collection the active tab lists.
    pub(super) fn active_smart(&self) -> Option<SmartCollectionId> {
        match self.shell.active() {
            ObjectRef::List(Scope::Smart(id)) => Some(*id),
            _ => None,
        }
    }
    /// The Action Context of a smart collection's tree row (its menu, whatever is shown).
    fn smart_row_context(&self, id: SmartCollectionId) -> ActionContext {
        let (smart_valid, smart_editable) = self.smart_facts(Some(id));
        ActionContext {
            focus: Focus::Collections,
            smart: Some(id),
            smart_valid,
            smart_editable,
            ..Default::default()
        }
    }

    // ---- commands ---------------------------------------------------------------------------

    /// The handlers of the smart collection commands (`dispatch`): availability and the
    /// target were checked by `run_invocation`; each handler checks that the captured smart
    /// collection still exists.
    pub(super) fn smart_command(
        &mut self,
        id: &'static str,
        target: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == cmd::SAVE {
            return self.open_save_smart(window, cx);
        }
        let Target::Smart(smart) = target else {
            return self.refuse(id, DisabledReason::SmartRequired, cx);
        };
        let Some(found) = self.smart_by_id(smart).cloned() else {
            return self.refuse(id, DisabledReason::TargetChanged, cx);
        };
        match id {
            cmd::EDIT_QUERY => self.begin_edit_query(&found, window, cx),
            cmd::RENAME => {
                self.smart.name.update(cx, |f, cx| {
                    f.set_text(found.name.clone(), cx);
                    f.caret_to_end(cx);
                });
                self.open_smart_dialog(SmartDialog::Rename(smart), window, cx);
            }
            cmd::DELETE => self.open_smart_dialog(SmartDialog::Delete(smart), window, cx),
            _ => {}
        }
    }
    fn open_smart_dialog(
        &mut self,
        dialog: SmartDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.smart.restore = window.focused(cx);
        self.smart.problem = None;
        let focus = match dialog {
            SmartDialog::Delete(_) => self.smart.dialog_focus.clone(),
            _ => self.smart.name.focus_handle(cx),
        };
        self.smart.dialog = Some(dialog);
        window.defer(cx, move |window, cx| focus.focus(window, cx));
        cx.notify();
    }
    /// Save as Smart Collection…: the active Search tab's query, as it is now.
    fn open_save_smart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ObjectRef::Search(scope) = *self.shell.active() else {
            return self.refuse(cmd::SAVE, DisabledReason::SearchRequired, cx);
        };
        let mut spec = self.find_search.spec.clone();
        spec.text = self.search.read(cx).content.to_string();
        match smart::definition(&spec, scope) {
            Ok(query) => {
                let name = smart::suggested_name(&spec);
                self.smart.name.update(cx, |f, cx| {
                    f.set_text(name, cx);
                    f.caret_to_end(cx);
                });
                self.open_smart_dialog(SmartDialog::Save(query), window, cx);
            }
            Err(reason) => self.status(format!("Cannot save this search: {reason}"), true, cx),
        }
    }
    /// Edit Query: the smart collection's query in a Search tab, with a banner to save it
    /// back (or cancel). The Search tab works as always (chips, target, scope).
    fn begin_edit_query(
        &mut self,
        found: &SmartCollection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edit = match smart::edit(found, &self.organization) {
            Ok(edit) => edit,
            Err(reason) => return self.refuse(cmd::EDIT_QUERY, reason, cx),
        };
        self.find_search.spec = edit.spec.clone();
        self.find_search.confirmed = true;
        let text = edit.spec.text.clone();
        self.search.update(cx, |f, cx| f.set_text(text, cx));
        // The box searches in the collection the query names first (or the library).
        self.shell.search_scope.local = edit.scope;
        self.shell.search_scope.all = false;
        let target = ObjectRef::Search(edit.scope);
        if *self.shell.active() == target {
            // Already shown: showing it again would not search.
            self.find_search.fulltext = !edit.spec.is_blank();
            self.execute_search(cx);
        } else {
            self.open_search_tab(target, cx);
        }
        let tab = self.shell.workspace.active().id;
        self.smart.edit = Some(SmartEdit {
            id: found.id,
            tab,
            dropped: edit.dropped,
        });
        self.search.focus_handle(cx).focus(window, cx);
        self.status(
            format!(
                "Editing the query of “{}”: change the search, then Save query",
                found.name
            ),
            false,
            cx,
        );
        cx.notify();
    }
    /// The edit banner's Save query: the Search tab's query replaces the definition.
    pub(super) fn save_edited_query(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.smart.edit else { return };
        let active = self.shell.workspace.active();
        let ObjectRef::Search(scope) = active.object else {
            return;
        };
        if active.id != edit.tab {
            return;
        }
        let Some(found) = self.smart_by_id(edit.id).cloned() else {
            self.smart.edit = None;
            return self.status(
                "This smart collection was deleted; nothing was saved",
                true,
                cx,
            );
        };
        let mut spec = self.find_search.spec.clone();
        spec.text = self.search.read(cx).content.to_string();
        match smart::definition(&spec, scope) {
            Ok(query) => self.send_smart(
                OrganizationRequest::UpdateSmartCollection(
                    edit.id,
                    SmartCollectionInput {
                        name: found.name.clone(),
                        query,
                        sort_order: found.sort_order,
                    },
                ),
                Write::Query(edit.id),
                cx,
            ),
            Err(reason) => self.status(format!("Query not saved: {reason}"), true, cx),
        }
    }
    pub(super) fn cancel_edited_query(&mut self, cx: &mut Context<Self>) {
        if self.smart.edit.take().is_some() {
            self.status("Query not changed", false, cx);
        }
        cx.notify();
    }
    /// ↩ or the dialog's primary button.
    pub(super) fn smart_confirm(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.smart.dialog.clone() else {
            return;
        };
        if self.smart.saving() {
            return;
        }
        let name = || smart::name_input(&self.smart.name.read(cx).content);
        match dialog {
            SmartDialog::Save(query) => match name() {
                Ok(name) => self.send_smart(
                    OrganizationRequest::CreateSmartCollection(SmartCollectionInput::new(
                        name, query,
                    )),
                    Write::Create,
                    cx,
                ),
                Err(problem) => self.smart.problem = Some(problem.into()),
            },
            SmartDialog::Rename(id) => match (name(), self.smart_by_id(id).cloned()) {
                (_, None) => self.smart.problem = Some("This smart collection was deleted".into()),
                (Err(problem), _) => self.smart.problem = Some(problem.into()),
                (Ok(name), Some(found)) => self.send_smart(
                    OrganizationRequest::UpdateSmartCollection(
                        id,
                        SmartCollectionInput {
                            name,
                            query: found.query.clone(),
                            sort_order: found.sort_order,
                        },
                    ),
                    Write::Rename(id),
                    cx,
                ),
            },
            SmartDialog::Delete(id) => self.send_smart(
                OrganizationRequest::DeleteSmartCollection(id),
                Write::Delete(id),
                cx,
            ),
        }
        cx.notify();
    }
    fn send_smart(&mut self, request: OrganizationRequest, write: Write, cx: &mut Context<Self>) {
        if self.busy(Lane::Organization) || self.active_bulk().is_some() || self.locked() {
            self.smart.problem =
                Some("Wait for the current change to finish, then try again".into());
            cx.notify();
            return;
        }
        self.smart.problem = None;
        self.organize(request, cx);
        self.smart.awaiting = self
            .pending
            .get(&Lane::Organization)
            .map(|ticket| (*ticket, write));
    }
    pub(super) fn dismiss_smart_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.smart.dialog = None;
        self.smart.problem = None;
        match self.smart.restore.take() {
            Some(focus) => focus.focus(window, cx),
            None => self.main_focus().focus(window, cx),
        }
        cx.notify();
    }
    /// From the message pump: a write whose reply was replaced by another organization
    /// request will never be answered here; say so (the reconcile shows what happened).
    pub(super) fn smart_tick(&mut self, cx: &mut Context<Self>) {
        // The reply clears `awaiting` (`smart_reply`); while it is still set, the lane must
        // still wait for this ticket, else another request replaced it and its reply is
        // dropped as stale: say so instead of waiting forever.
        if let Some((ticket, _)) = self.smart.awaiting
            && self.pending.get(&Lane::Organization) != Some(&ticket)
        {
            self.smart.awaiting = None;
            let text = "Another change replaced this one before it was answered; check the list and try again";
            if self.smart.dialog.is_some() {
                self.smart.problem = Some(text.into());
            } else {
                self.status(text, true, cx);
            }
            cx.notify();
        }
        // An Edit Query whose Search tab was closed ends with it.
        if let Some(edit) = self.smart.edit
            && self.shell.workspace.tab(edit.tab).is_none()
        {
            self.smart.edit = None;
            cx.notify();
        }
    }
    /// The reply to the organization lane's current request (`Event::Organization`), before
    /// the organization is replaced. Only a reply to this window's own smart write closes
    /// its dialog.
    pub(super) fn smart_reply(
        &mut self,
        ticket: u64,
        result: &Result<Organization, ServiceError>,
        cx: &mut Context<Self>,
    ) {
        let Some((asked, write)) = self.smart.awaiting else {
            return;
        };
        if asked != ticket {
            return;
        }
        self.smart.awaiting = None;
        match result {
            Err(e) => {
                let text = match e {
                    ServiceError::InvalidInput(reason) => reason.clone(),
                    ServiceError::NotFound => "This smart collection was deleted".into(),
                    other => other.to_string(),
                };
                if matches!(write, Write::Query(_)) {
                    self.status(format!("Query not saved: {text}"), true, cx);
                } else {
                    self.smart.problem = Some(text);
                }
            }
            Ok(org) => {
                let name_of = |id: SmartCollectionId| {
                    org.smart_collections
                        .iter()
                        .find(|s| s.id == id)
                        .map(|s| s.name.clone())
                        .unwrap_or_default()
                };
                let text = match write {
                    Write::Create => match &org.item {
                        Some(OrganizationItem::SmartCollection(s)) => {
                            format!("Saved smart collection “{}”", s.name)
                        }
                        _ => "Saved smart collection".into(),
                    },
                    Write::Rename(id) => format!("Renamed to “{}”", name_of(id)),
                    Write::Query(id) => {
                        self.smart.edit = None;
                        self.smart.open_after = Some(id);
                        format!("Saved the query of “{}”", name_of(id))
                    }
                    Write::Delete(_) => {
                        "Smart collection deleted; no paper was deleted or changed".into()
                    }
                };
                if !matches!(write, Write::Query(_)) {
                    self.smart.dialog = None;
                    self.smart.problem = None;
                    self.smart.restore = None;
                }
                self.toast(ToastKind::Success, text, None, cx);
            }
        }
    }

    /// #96 the one routine that brings what tabs show in line after the smart collections
    /// changed (any organization reply: a save, an edit, a rename, a delete, or a tag or
    /// collection deletion that broke a definition). Keyed by ID: a rename keeps every tab,
    /// Favorite, Recents entry and kept view; an edited definition drops the rows, scroll
    /// position and selection kept for the old one (the active list is reloaded from the top,
    /// replies to its old requests are stale); a deleted one closes its tabs
    /// (`shell_organization`) and forgets its kept view. Papers are never touched.
    pub(super) fn smart_reconcile(&mut self, before: &[SmartCollection], cx: &mut Context<Self>) {
        let after = self.organization.smart_collections.clone();
        for (id, change) in smart::changes(before, &after) {
            let object = ObjectRef::List(Scope::Smart(id));
            let active = *self.shell.active() == object;
            match change {
                Change::Renamed => {}
                Change::Redefined => {
                    self.shell.reset_list_view(&object);
                    if active {
                        self.library.invalidate();
                        self.library.restore_selection(Vec::new());
                    }
                    if self.smart.failure.as_ref().is_some_and(|f| f.id == id) {
                        self.smart.failure = None;
                    }
                }
                Change::Deleted => {
                    self.shell.drop_list_view(&object);
                    if self.smart.edit.is_some_and(|e| e.id == id) {
                        self.smart.edit = None;
                        self.status("The smart collection being edited was deleted", true, cx);
                    }
                    if self.smart.failure.as_ref().is_some_and(|f| f.id == id) {
                        self.smart.failure = None;
                    }
                    if matches!(
                        self.smart.dialog,
                        Some(SmartDialog::Rename(d) | SmartDialog::Delete(d)) if d == id
                    ) && self.smart.awaiting.is_none()
                    {
                        self.smart.problem = Some("This smart collection was deleted".into());
                    }
                }
            }
        }
        // Edit Query saved: show the smart collection with its new members.
        if let Some(id) = self.smart.open_after.take()
            && after.iter().any(|s| s.id == id)
        {
            self.shell_open(ObjectRef::List(Scope::Smart(id)), OpenMode::Reuse, cx);
        }
    }
    /// A member query failed: a smart collection's list shows the reason and no rows (never
    /// the rows of an older definition).
    pub(super) fn smart_query_failed(&mut self, error: &ServiceError) -> Option<String> {
        let Scope::Smart(id) = Scope::of(&self.library.query.filter) else {
            return None;
        };
        self.library.clear_rows();
        let text = match error {
            ServiceError::InvalidInput(reason) => reason.clone(),
            ServiceError::NotFound => "This smart collection was deleted".into(),
            other => other.to_string(),
        };
        self.smart.failure = Some(SmartFailure {
            id,
            text: text.clone(),
        });
        Some(text)
    }
    /// The shown list is a smart collection's: whether it cannot be evaluated (its stored
    /// error or the last listing's failure), for the empty list's text.
    pub(super) fn smart_empty(&self) -> Option<bool> {
        let id = self.active_smart()?;
        let broken = self.smart_by_id(id).is_none_or(|s| s.error.is_some())
            || self.smart.failure.as_ref().is_some_and(|f| f.id == id);
        Some(broken)
    }
    pub(super) fn smart_query_loaded(&mut self) {
        if let Scope::Smart(id) = Scope::of(&self.library.query.filter)
            && self.smart.failure.as_ref().is_some_and(|f| f.id == id)
        {
            self.smart.failure = None;
        }
    }

    // ---- drops and "Add to collection" ----------------------------------------------------

    /// Papers dropped on a tree row (or chosen there): a collection takes them; a smart
    /// collection refuses, saying why.
    pub(super) fn drop_papers(&mut self, target: FileTarget, row: PaperId, cx: &mut Context<Self>) {
        let papers = if self.library.selected.contains(&row) {
            self.library.selected_in_order()
        } else {
            vec![row]
        };
        let trash = self.library.query.filter.visibility == PaperVisibility::Deleted;
        match smart::file_into(target, &papers, trash) {
            Ok(collection) => {
                let name = self
                    .organization
                    .collections
                    .iter()
                    .find(|c| c.id == collection)
                    .map_or_else(String::new, |c| c.name.clone());
                let requests = bulk::collection_requests(&papers, None, collection);
                self.run_bulk(
                    Lane::Organization,
                    format!("Added to {name}:"),
                    requests.into_iter().map(bulk::organization_step).collect(),
                    cx,
                );
            }
            Err(reason) => {
                let text = reason.text();
                self.status(text.clone(), true, cx);
                self.toast(ToastKind::Info, text, None, cx);
            }
        }
    }

    // ---- drawing ------------------------------------------------------------------------------

    /// ③ The SMART COLLECTIONS section of the navigation: a distinct icon (a warning when its
    /// query no longer evaluates), click to open, right-click for its operations; papers
    /// dropped on it are refused with the reason.
    pub(super) fn smart_tree(&self, current: Option<Scope>, cx: &mut Context<Self>) -> Div {
        let rows = self
            .organization
            .smart_collections
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let id = s.id;
                let broken = s.error.is_some();
                let summary = match &s.error {
                    Some(error) => format!("Cannot list its papers: {error}"),
                    None => smart::summary(s, &self.organization),
                };
                list_icon_item(
                    ("smart-collection", i),
                    if broken {
                        Icon::TriangleAlert
                    } else {
                        Icon::FolderSearch
                    },
                    s.name.clone(),
                    current == Some(Scope::Smart(id)),
                )
                .tip(Tip::text(s.name.clone()).describe(summary))
                .drag_over::<PaperDrag>(|style, _, _, _| {
                    style
                        .bg(rgb(tok().danger_soft))
                        .cursor(CursorStyle::OperationNotAllowed)
                })
                .on_drop(cx.listener(move |this, drag: &PaperDrag, _, cx| {
                    this.drop_papers(FileTarget::Smart(id), drag.0, cx)
                }))
                .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    if event.modifiers().secondary(cx) {
                        this.shell_open(ObjectRef::List(Scope::Smart(id)), OpenMode::NewTab, cx);
                    } else {
                        this.navigate(Scope::Smart(id), cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.open_menu(menu_ui::MenuKind::Smart(id), event.position, window, cx)
                    }),
                )
            });
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(section_header("SMART COLLECTIONS"))
            .when(self.organization.smart_collections.is_empty(), |el| {
                el.child(div().px_2().child(hint(
                    "None yet — run a search, then Save as Smart Collection…",
                )))
            })
            .child(
                div()
                    .id("smart-tree")
                    .role(Role::Group)
                    .aria_label("Smart collections")
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(rows),
            )
    }
    /// The tree row menu of a smart collection.
    pub(super) fn smart_entries(
        &self,
        id: SmartCollectionId,
    ) -> Vec<crate::menu::Entry<menu_ui::MenuAction>> {
        use crate::menu::Entry;
        let object = ObjectRef::List(Scope::Smart(id));
        let action = self.smart_row_context(id);
        let starred = self.shell.favorites.contains(&object);
        vec![
            Entry::item("Open", menu_ui::MenuAction::Open(object.clone())),
            Entry::item(
                "Open in New Tab",
                menu_ui::MenuAction::OpenInTab(object.clone()),
            ),
            Entry::item(
                if starred {
                    "Remove from Favorites"
                } else {
                    "Add to Favorites"
                },
                menu_ui::MenuAction::Favorite(object),
            ),
            Entry::Separator,
            self.command_entry_in(&action, "Edit Query…", cmd::EDIT_QUERY),
            self.command_entry_in(&action, "Rename…", cmd::RENAME),
            self.command_entry_in(&action, "Delete…", cmd::DELETE),
        ]
    }
    /// A button for a registry command in `action`, disabled with its reason.
    fn smart_button(
        &self,
        element: impl Into<ElementId>,
        label: &'static str,
        id: &'static str,
        action: &ActionContext,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let item = crate::commands::item(
            &self.registry,
            &self.key_hints(),
            &self.command_context(action),
            id,
            Some(label),
        );
        let reason = match item.availability {
            Availability::Disabled(reason) => Some(reason),
            Availability::Enabled => None,
        };
        let tip = match reason {
            Some(reason) => Tip::command(id).describe(reason.text()),
            None => Tip::command(id),
        };
        let mut button = Button::new(element, label)
            .ghost()
            .enabled(item.enabled())
            .reason(reason.is_some())
            .tip(tip);
        if let Some(icon) = item.icon {
            button = button.icon(icon);
        }
        let invocation: Option<Invocation> = item.invocation;
        button
            .build()
            .flex_none()
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                match (invocation.clone(), reason) {
                    (Some(invocation), _) => this.run_invocation(invocation, window, cx),
                    (None, Some(reason)) => this.refuse(id, reason, cx),
                    (None, None) => {}
                }
            }))
    }
    /// The smart tab's header: what it matches (or why it cannot list anything) and its
    /// explicit operations. It never offers to add papers.
    pub(super) fn smart_header(&self, cx: &mut Context<Self>) -> Option<Div> {
        let id = self.active_smart().filter(|_| self.shell.route.is_none())?;
        let found = self.smart_by_id(id)?;
        let failure = self
            .smart
            .failure
            .as_ref()
            .filter(|f| f.id == id)
            .map(|f| f.text.clone());
        let error = found.error.clone().or(failure);
        let editable = smart::edit(found, &self.organization).is_ok();
        let action = self.action_context();
        let action = ActionContext {
            smart: Some(id),
            ..action
        };
        Some(
            div()
                .px_3()
                .pb_2()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(icon(Icon::FolderSearch, tok().accent_text))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(hint(format!(
                                    "Smart collection · {}",
                                    smart::summary(found, &self.organization)
                                ))),
                        )
                        .child(self.smart_button(
                            "smart-edit",
                            "Edit query",
                            cmd::EDIT_QUERY,
                            &action,
                            cx,
                        ))
                        .child(self.smart_button(
                            "smart-rename",
                            "Rename",
                            cmd::RENAME,
                            &action,
                            cx,
                        ))
                        .child(self.smart_button(
                            "smart-delete",
                            "Delete",
                            cmd::DELETE,
                            &action,
                            cx,
                        )),
                )
                .child(hint(
                    "Papers appear here when they match the query; it cannot be added to by hand.",
                ))
                .when_some(error, |el, error| {
                    el.child(
                        div()
                            .id("smart-error")
                            .px_2()
                            .py_1()
                            .rounded(px(RADIUS.md))
                            .bg(rgb(tok().danger_soft))
                            .text_color(rgb(tok().danger))
                            .child(smart::error_text(&error, editable)),
                    )
                }),
        )
    }
    /// The Search tab's "Save as Smart Collection…" and, while its query is being edited
    /// for a smart collection, the banner to save it back.
    pub(super) fn smart_search_controls(&self, cx: &mut Context<Self>) -> Div {
        let action = self.action_context();
        let editing = self
            .smart
            .edit
            .filter(|e| self.shell.workspace.active().id == e.tab && self.shell.route.is_none());
        let row = div().px_3().pb_2().flex().items_center().gap_2().min_w_0();
        match editing {
            None => row.child(self.smart_button(
                "search-save-smart",
                "Save as Smart Collection…",
                cmd::SAVE,
                &action,
                cx,
            )),
            Some(edit) => {
                let name = self
                    .smart_by_id(edit.id)
                    .map_or_else(String::new, |s| s.name.clone());
                let ready = action.search_save.blocked();
                row.rounded(px(RADIUS.md))
                    .bg(rgb(tok().accent_soft))
                    .mx_3()
                    .px_2()
                    .py_1()
                    .child(icon(Icon::FolderSearch, tok().accent_text))
                    .child(div().flex_1().min_w_0().child(hint(if edit.dropped {
                        format!("Editing the query of “{name}” (a deleted tag or collection was left out)")
                    } else {
                        format!("Editing the query of “{name}”")
                    })))
                    .child(
                        Button::new("smart-edit-cancel", "Cancel")
                            .ghost()
                            .build()
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_edited_query(cx))),
                    )
                    .child(
                        Button::new("smart-edit-save", "Save query")
                            .primary()
                            .enabled(ready.is_none() && !self.smart.saving())
                            .reason(ready.is_some())
                            .tip(match ready {
                                Some(reason) => Tip::text("Save query").describe(reason.text()),
                                None => Tip::text("Save query")
                                    .describe("Replace the smart collection's query with this search"),
                            })
                            .build()
                            .on_click(cx.listener(move |this, _, _, cx| match ready {
                                None => this.save_edited_query(cx),
                                Some(reason) => this.refuse(cmd::SAVE, reason, cx),
                            })),
                    )
            }
        }
    }
    /// The Save / Rename / Delete dialog over the window.
    pub(super) fn smart_dialog_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.smart.dialog.as_ref()?;
        let dismiss =
            cx.listener(|this, _: &ClickEvent, window, cx| this.dismiss_smart_dialog(window, cx));
        let saving = self.smart.saving();
        let confirm = |label: &'static str, danger: bool| {
            let b = Button::new(
                "smart-dialog-confirm",
                if saving { "Saving…" } else { label },
            );
            let b = if danger { b.danger() } else { b.primary() };
            b.enabled(!saving)
                .build()
                .on_click(cx.listener(|this, _, _, cx| this.smart_confirm(cx)))
        };
        let mut d = match dialog {
            SmartDialog::Save(query) => Dialog::new("smart-save", "Save as Smart Collection")
                .body(hint(format!(
                    "Lists the papers matching this search, now and later: {}",
                    if query.query.is_empty() {
                        "its filters".to_string()
                    } else {
                        format!("“{}” and its filters", query.query)
                    }
                )))
                .body(text_field(&self.smart.name).label("Name").build())
                .action(
                    Button::new("smart-dialog-cancel", "Cancel")
                        .build()
                        .on_click(dismiss),
                )
                .action(confirm("Save", false)),
            SmartDialog::Rename(id) => {
                let old = self
                    .smart_by_id(*id)
                    .map_or_else(String::new, |s| s.name.clone());
                Dialog::new("smart-rename", format!("Rename “{old}”"))
                    .body(hint(
                        "Its tab, favorite and list view stay; only the name changes.",
                    ))
                    .body(text_field(&self.smart.name).label("Name").build())
                    .action(
                        Button::new("smart-dialog-cancel", "Cancel")
                            .build()
                            .on_click(dismiss),
                    )
                    .action(confirm("Rename", false))
            }
            SmartDialog::Delete(id) => {
                let name = self
                    .smart_by_id(*id)
                    .map_or_else(String::new, |s| s.name.clone());
                Dialog::new("smart-delete", format!("Delete “{name}”?"))
                    .body(hint(
                        "Only the saved search is deleted. No paper is deleted, moved or changed; its tabs close.",
                    ))
                    .action(Button::new("smart-dialog-cancel", "Cancel").build().on_click(dismiss))
                    .action(confirm("Delete smart collection", true))
            }
        };
        if let Some(problem) = &self.smart.problem {
            d = d.body(div().text_color(rgb(tok().danger)).child(problem.clone()));
        }
        let entity = cx.entity().downgrade();
        Some(
            d.focus(&self.smart.dialog_focus)
                .on_dismiss(move |window, cx| {
                    let _ = entity.update(cx, |this, cx| this.dismiss_smart_dialog(window, cx));
                })
                .build()
                .into_any_element(),
        )
    }
}
