//! #107 (M6-17) contextual actions in the native host. This file builds the Action Context
//! from the window's state, draws the context toolbar's actions from the Command Registry
//! and is the single way any entry point runs a command: the toolbar, the menus, the
//! palette and the shortcuts all reach `dispatch` through `run_invocation`, which rechecks
//! availability and the captured target first (`commands::verify`).
use super::*;
use crate::commands::{
    self, ActionContext, CommandContext, DisabledReason, Focus, Group, Invocation, OpenPdf, Target,
    ids, workbench_ids as wb,
};
use crate::shell::{ObjectRef, Scope};

impl LibraryView {
    /// What the selection and focus point at now (IDs only).
    pub(super) fn action_context(&self) -> ActionContext {
        let open_paper = self.editor.as_ref().map(|p| p.id);
        let browsing = self.shell.browsing();
        let papers = match self.shell.active() {
            ObjectRef::Paper(p) if self.shell.route.is_none() => vec![*p],
            // #94 a PDF tab acts on its paper (Cite, Open) whatever the list selects.
            ObjectRef::Pdf(pdf) if self.shell.route.is_none() => vec![pdf.paper],
            // #95 a Split View acts on its focused side's paper.
            ObjectRef::Split { .. } if self.shell.route.is_none() => self
                .active_pdf()
                .map(|(_, pdf)| pdf.paper)
                .into_iter()
                .collect(),
            _ if browsing => {
                let selected = self.library.selected_in_order();
                if selected.is_empty() {
                    open_paper.into_iter().collect()
                } else {
                    selected
                }
            }
            _ => Vec::new(),
        };
        let collection = match self.shell.active().search_scope() {
            Scope::Collection(c) if browsing => Some(c),
            _ => None,
        };
        // #96 the smart collection the list shows (its tab, not a search started from it).
        let smart = match self.shell.active() {
            ObjectRef::List(Scope::Smart(s)) if browsing => Some(*s),
            _ => None,
        };
        let (smart_valid, smart_editable) = self.smart_facts(smart);
        let search_save = if self.shell.route.is_none() {
            crate::smart::search_save(self.shell.active(), &self.find_search.spec)
        } else {
            crate::smart::SearchSave::NoSearch
        };
        // #94 the PDF tab shown, once its paper is the one loaded (annotations and notes go to
        // that paper's list; while it loads, PDF actions are unavailable rather than aimed at
        // the paper shown before).
        let pdf = self
            .viewer
            .as_ref()
            .zip(self.active_pdf())
            .filter(|(viewer, (_, pdf))| {
                // Highlight, Add note, Find, Annotate: only once the tab's paper is loaded
                // (PR #121 review); Copy Link and Cite take the tab's paper directly.
                self.pdf_shown()
                    && viewer.attachment_id() == pdf.attachment
                    && open_paper == Some(pdf.paper)
                    && self.pdf_tab_writable()
            })
            .map(|(viewer, (_, pdf))| OpenPdf {
                paper: pdf.paper,
                attachment: pdf.attachment,
                text: viewer.text_span(),
            });
        let (drafts, conflicts) = self.draft_facts(&papers);
        // #94 Previous / Next Location only with a page on that side (PR #121 review).
        let (page_back, page_forward) = self
            .viewer
            .as_ref()
            .filter(|_| pdf.is_some())
            .map_or((false, false), |v| v.history_sides());
        ActionContext {
            focus: self.action_focus,
            drafts,
            conflicts,
            papers,
            open_paper,
            collection,
            pdf,
            trash: browsing && self.library.query.filter.visibility == PaperVisibility::Deleted,
            page_back,
            page_forward,
            split: self.active_split().is_some(),
            smart,
            smart_valid,
            smart_editable,
            search_save,
        }
    }
    /// #96 whether `smart`'s stored query evaluates and whether the Search tab can show it.
    pub(super) fn smart_facts(&self, smart: Option<SmartCollectionId>) -> (bool, bool) {
        let Some(found) = smart.and_then(|id| {
            self.organization
                .smart_collections
                .iter()
                .find(|s| s.id == id)
        }) else {
            return (false, false);
        };
        (
            found.error.is_none(),
            crate::smart::edit(found, &self.organization).is_ok(),
        )
    }
    /// The facts every availability check reads, with `action` as the Action Context.
    pub(super) fn command_context<'a>(&self, action: &'a ActionContext) -> CommandContext<'a> {
        CommandContext {
            connected_handlers: palette_ui::CONNECTED,
            library_ready: true,
            has_selection: self.editor.is_some(),
            busy: self.locked(),
            action,
        }
    }
    /// Follow keyboard focus into the content regions. The toolbar, menus, the palette and
    /// the header keep the region that had it, so their actions stay those of the list,
    /// the tree or the PDF the person was working in. A region frame that F6 only passes
    /// through (the Inspector or tree container itself) does not count: F6 from the list
    /// to the toolbar must not turn the toolbar into the tree's.
    pub(super) fn update_action_focus(&mut self, window: &Window, cx: &App) {
        let pdf_shown = self.pdf_shown();
        let focused = window.focused(cx);
        let inside = |handle: &FocusHandle| {
            handle.contains_focused(window, cx) && focused.as_ref() != Some(handle)
        };
        let in_inspector = inside(&self.shell.inspector_focus);
        // The pages, the viewer's own toolbar or its find / note fields: the PDF.
        let region =
            if pdf_shown && (in_inspector || self.viewer_focus.contains_focused(window, cx)) {
                Some(Focus::Pdf)
            } else if self.table_focus.contains_focused(window, cx) || in_inspector {
                Some(Focus::List)
            } else if inside(&self.shell.tree_focus) {
                Some(Focus::Collections)
            } else {
                None
            };
        if let Some(region) = region {
            self.action_focus = region;
            self.content_focus = window.focused(cx);
        } else if self.action_focus == Focus::Pdf && !pdf_shown {
            self.action_focus = Focus::List;
        }
    }
    /// Capture `id`'s target now and run it (shortcuts, keymap, buttons that name a command).
    pub(super) fn run_command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(reason) = self.try_command(id, window, cx) {
            self.refuse(id, reason, cx);
        }
    }
    /// `run_command` without the status-bar refusal: the caller (#110 capture mode) reports
    /// why a command could not run.
    pub(super) fn try_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), DisabledReason> {
        let action = self.action_context();
        let invocation = commands::invoke(&self.registry, id, &self.command_context(&action))?;
        self.run_invocation(invocation, window, cx);
        Ok(())
    }
    /// Run an invocation captured earlier (a menu row, a toolbar button, the palette):
    /// recheck it against the window as it is now, then dispatch it with its own target.
    pub(super) fn run_invocation(
        &mut self,
        invocation: Invocation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let action = self.action_context();
        if let Err(reason) =
            commands::verify(&self.registry, &invocation, &self.command_context(&action))
        {
            return self.refuse(invocation.command, reason, cx);
        }
        if let Target::Collection(c) = &invocation.target
            && !self.organization.collections.iter().any(|x| x.id == *c)
        {
            return self.refuse(invocation.command, DisabledReason::TargetChanged, cx);
        }
        self.dispatch(invocation, window, cx);
    }
    /// Say why a command did not run (the same text every entry point shows).
    pub(super) fn refuse(&mut self, id: &str, reason: DisabledReason, cx: &mut Context<Self>) {
        let title = self.registry.get(id).map_or(id, |c| c.title).to_owned();
        self.status(format!("{title} — {}", reason.text()), true, cx);
    }
    /// What the toolbar's actions act on when it is not the list selection.
    pub(super) fn context_summary(&self) -> Option<String> {
        let action = self.action_context();
        match action.group() {
            Group::Pdf => Some(format!(
                "PDF · page {}",
                self.viewer.as_ref().map_or(1, |v| v.shown_page() + 1)
            )),
            Group::PdfText => Some("PDF · text selected".into()),
            Group::Smart => action
                .smart
                .and_then(|id| self.smart_by_id(id))
                .map(|s| format!("Smart collection “{}”", s.name)),
            Group::Collection => action.collection.and_then(|id| {
                self.organization
                    .collections
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| format!("Collection “{}”", c.name))
            }),
            _ => None,
        }
    }
    /// ⑥ The contextual actions: one button per registry action for the current group,
    /// enabled or disabled with its reason. ←/→ and Tab move between them; ↩ / Space run
    /// the focused one; Esc returns to the region the actions are for.
    pub(super) fn context_actions(&self, narrow: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let action = self.action_context();
        let hints = self.key_hints();
        let items = commands::toolbar_items(&self.registry, &hints, &self.command_context(&action));
        div()
            .id("context-actions")
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .role(Role::Group)
            .aria_label("Actions for the selection")
            .children(items.into_iter().enumerate().map(|(i, item)| {
                let reason = match item.availability {
                    commands::Availability::Disabled(reason) => Some(reason),
                    commands::Availability::Enabled => None,
                };
                // Menus open from these; the chevron says so.
                let menu = matches!(
                    item.id,
                    ids::IMPORT_MENU | ids::TAG | wb::EXPORT | commands::citation_ids::COPY_AS
                );
                // #97 Cite says what it copies: "Cite (ACS)", "Cite 3 (ACS)".
                let label: SharedString = if item.id == ids::COPY {
                    let (format, n) = self.cite_facts();
                    crate::citation::toolbar_label(format, n).into()
                } else {
                    item.label.into()
                };
                let tip = match reason {
                    Some(reason) => Tip::command(item.id).describe(reason.text()),
                    None => Tip::command(item.id),
                };
                let mut button = Button::new(
                    ("context-action", i),
                    if narrow {
                        SharedString::default()
                    } else {
                        label.clone()
                    },
                )
                .aria_label(label)
                .enabled(item.enabled())
                .reason(reason.is_some())
                .tip(tip);
                if let Some(icon) = item.icon {
                    button = button.icon(icon);
                }
                if menu && !narrow {
                    button = button.trailing(Icon::ChevronDown);
                }
                let id = item.id;
                let invocation = item.invocation;
                button.build().flex_none().on_click(cx.listener(
                    move |this, event: &ClickEvent, window, cx| {
                        // A keyboard click reports the button's bottom-left corner.
                        this.action_anchor = Some(event.position());
                        match (invocation.clone(), reason) {
                            (Some(invocation), _) => this.run_invocation(invocation, window, cx),
                            (None, Some(reason)) => this.refuse(id, reason, cx),
                            (None, None) => {}
                        }
                        this.action_anchor = None;
                        cx.notify();
                    },
                ))
            }))
    }
    /// #107 Rename / New subcollection: the Settings tab's collection form, filled for
    /// `collection` and focused. Saved only with ↩ or the Save / Create button (the
    /// daemon's organization request, unchanged).
    pub(super) fn edit_collection(
        &mut self,
        collection: CollectionId,
        rename: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(c) = self
            .organization
            .collections
            .iter()
            .find(|c| c.id == collection)
            .cloned()
        else {
            let id = if rename {
                wb::RENAME_COLLECTION
            } else {
                wb::NEW_SUBCOLLECTION
            };
            return self.refuse(id, DisabledReason::TargetChanged, cx);
        };
        self.show(Screen::Settings, window, cx);
        self.editing_tag = None;
        let (name, status) = if rename {
            self.editing_collection = Some(c.id);
            self.parent = c.parent;
            (
                c.name.clone(),
                format!(
                    "Rename “{}”: edit the name, then ↩ or Save collection",
                    c.name
                ),
            )
        } else {
            self.editing_collection = None;
            self.parent = Some(c.id);
            (
                String::new(),
                format!(
                    "New collection inside “{}”: type a name, then ↩ or Create collection",
                    c.name
                ),
            )
        };
        self.name.update(cx, |f, cx| f.set_text(name, cx));
        self.focus_layout = (self.screen, self.settings.details_tab.clone());
        self.name.focus_handle(cx).focus(window, cx);
        self.status(status, false, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::super::palette_ui::CONNECTED;
    use crate::commands::{CommandRegistry, Group, Requirement, contextual_actions};

    /// Every contextual action is either connected to this host's dispatch or a deferred
    /// descriptor that is shown disabled with its reason (Split before M6-12).
    #[test]
    fn every_contextual_action_is_connected_or_deferred() {
        let registry = CommandRegistry::m1();
        for group in [
            Group::Nothing,
            Group::OnePaper,
            Group::Papers,
            Group::Collection,
            Group::Pdf,
            Group::PdfText,
            Group::Draft,
            Group::DraftConflict,
            Group::Smart,
        ] {
            for action in contextual_actions(group) {
                let command = registry.get(action.command).expect(action.command);
                let deferred = matches!(command.requirement, Requirement::Deferred { .. });
                assert!(
                    deferred != CONNECTED.contains(&action.command),
                    "{} must be connected or deferred, not both",
                    action.command
                );
            }
        }
    }
}
