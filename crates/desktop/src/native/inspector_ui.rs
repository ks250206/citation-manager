//! #108 (M6-18) the Inspector's Details: a read-first view of the selected paper (header,
//! actions, collapsible sections), inline editing of its values, the summary and bulk actions
//! of a multiple selection, and the empty and New paper states (application-shell §21).
//!
//! The rules (modes, section order and saved state, the edit order, the captured paper of an
//! inline edit, the multiple-selection summary) are `crate::inspector`. Editing still writes
//! the details form's fields, so every keystroke is the paper's draft (#89) and saving goes
//! through the draft preview or ⌘S as before; this file never saves anything itself.
use super::*;
use crate::commands::{draft_ids, ids, inspector_ids as ins, workbench_ids as wb};
use crate::inspector::{self as model, Field, InlineEdit, Mode, Section, Sections};

/// The Inspector's own UI state (the per-paper data is the details form, the drafts store,
/// the attachment host, the memberships and the annotations it already had).
pub(super) struct InspectorState {
    /// Collapsed sections (saved in `ui-session.json`).
    pub(super) sections: Sections,
    /// The value being edited in place, with the paper it was chosen on.
    pub(super) inline: Option<InlineEdit>,
    /// The details form is the New paper form (⌘N, a DOI lookup's manual form), not the
    /// empty state.
    pub(super) new_form: bool,
    pub(super) scroll: ScrollHandle,
    /// A section to scroll to on the next frame (a jump, a search hit's note).
    pub(super) pending_scroll: Option<Section>,
    /// One focus per value (by `Field::index`), so leaving an edit returns to its row.
    value_focus: Vec<FocusHandle>,
    /// The full-width Details (a Paper tab, the reading layout): Tab / ⇧Tab move between its
    /// controls as they do in the docked Inspector (`shell.inspector_focus`).
    pub(super) full_focus: FocusHandle,
}

impl InspectorState {
    pub(super) fn new(cx: &mut Context<LibraryView>) -> Self {
        Self {
            sections: Sections::default(),
            inline: None,
            new_form: false,
            scroll: ScrollHandle::new(),
            pending_scroll: None,
            value_focus: Field::ALL
                .iter()
                .map(|_| cx.focus_handle().tab_stop(true))
                .collect(),
            full_focus: cx.focus_handle(),
        }
    }
}

/// The scroll container's child that starts `section` (child 0 is the header).
fn section_child(section: Section) -> usize {
    1 + Section::ALL
        .iter()
        .position(|s| *s == section)
        .expect("listed")
}

impl LibraryView {
    // ---- state -----------------------------------------------------------------------

    /// What the Details view shows (`inspector::shown`). A Paper tab always shows its paper;
    /// the expanded (reading-layout) Inspector of a List or Search tab is still that tab's
    /// Inspector, whatever its width (a new paper's form, several selected papers and nothing
    /// selected keep their own states).
    pub(super) fn inspector_mode(&self) -> Mode {
        let paper_tab = self.shell.route.is_none()
            && matches!(self.shell.active(), crate::shell::ObjectRef::Paper(_));
        let selected = if self.shell.browsing() {
            self.library.selected_in_order()
        } else {
            Vec::new()
        };
        model::shown(
            paper_tab,
            &selected,
            self.editor.as_ref().map(|p| p.id),
            self.inspector.new_form,
            // Unsaved edits are only still in the form beside another selection when
            // `park_draft` refused to replace them.
            self.dirty,
        )
    }
    fn form_value(&self, field: Field, cx: &App) -> String {
        self.fields[field.index()].read(cx).content.to_string()
    }
    /// Start editing `field` of `paper` in place (a click or ↩ on its value, Edit, Tab from
    /// the previous value). `paper` is the paper the value was drawn for: if the Inspector
    /// shows another one now, nothing is edited (application-shell §4).
    pub(super) fn inspector_begin_edit(
        &mut self,
        paper: PaperId,
        field: Field,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Single-paper editing is refused only while the Inspector shows several papers (a
        // paper held for its unsaved edits beside another selection stays editable).
        let selected = match self.inspector_mode() {
            Mode::Several(n) => n,
            _ => 0,
        };
        let check = model::EditCheck {
            open: self.editor.as_ref().map(|p| p.id),
            selected,
            busy: self.locked(),
        };
        let before = self.form_value(field, cx);
        match model::begin_edit(paper, field, before, check) {
            Ok(edit) => {
                if let Some(section) = field.section()
                    && self.inspector.sections.open(section)
                {
                    self.session_changed();
                }
                if self.settings.details_tab != "Info" {
                    self.settings.details_tab = "Info".into();
                    self.persist(cx);
                }
                self.inspector.inline = Some(edit);
                // The layout changes under focus: keep render from moving it to the list.
                self.focus_layout = (self.screen, self.settings.details_tab.clone());
                let input = self.fields[field.index()].clone();
                input.update(cx, |f, cx| f.caret_to_end(cx));
                input.focus_handle(cx).focus(window, cx);
                self.status(
                    format!(
                        "Editing {}: ↩ done · Esc cancels · Tab next · kept as a draft until you save",
                        field.label()
                    ),
                    false,
                    cx,
                );
            }
            Err(refusal) => self.status(refusal.text(), true, cx),
        }
        cx.notify();
    }
    /// ↩ in the edited value, or focus left it: the value stays (it is already the draft).
    pub(super) fn inspector_commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.inspector.inline.take() else {
            return;
        };
        self.inspector.value_focus[edit.field.index()].focus(window, cx);
        // Only edits the store actually kept are a draft; edits #89 could not keep keep the
        // form's own message (save or discard them).
        if self.dirty
            && self
                .drafts
                .store
                .keeps_form(edit.paper, &self.form_values(cx))
        {
            self.status(
                format!(
                    "{} kept as a draft — Review & save shows the change before saving",
                    edit.field.label()
                ),
                false,
                cx,
            );
        }
        cx.notify();
    }
    /// Esc in the edited value: put back what it held when editing started. Returns false
    /// when no inline edit has focus (Esc then does what it always did).
    pub(super) fn inspector_cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(edit) = self.inspector.inline.clone() else {
            return false;
        };
        let input = self.fields[edit.field.index()].clone();
        if !input.focus_handle(cx).is_focused(window) {
            return false;
        }
        self.inspector.inline = None;
        if edit.still_valid(self.editor.as_ref().map(|p| p.id))
            && input.read(cx).content.as_ref() != edit.before
        {
            // Through the field's own edit event, so the draft follows (and disappears
            // when the form matches the stored paper again).
            input.update(cx, |f, cx| f.replace_text(edit.before.clone(), cx));
        }
        self.inspector.value_focus[edit.field.index()].focus(window, cx);
        self.status(format!("{}: edit cancelled", edit.field.label()), false, cx);
        cx.notify();
        true
    }
    /// Tab / ⇧Tab in the edited value: keep it and edit the next (previous) one. Returns
    /// false when no inline edit is active.
    pub(super) fn inspector_step(
        &mut self,
        back: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(edit) = self.inspector.inline.clone() else {
            return false;
        };
        let next = model::next_field(edit.field, back);
        self.inspector.inline = None;
        self.inspector_begin_edit(edit.paper, next, window, cx);
        true
    }
    /// Keep keystrokes away from fields that are not drawn: when the Inspector shows a
    /// paper's values (not the New paper form) and no value is being edited, focus left in a
    /// form field (another paper was shown, the edit ended) goes to the Inspector. An edit
    /// for a paper that is no longer shown ends.
    pub(super) fn inspector_guard_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.editor.as_ref().map(|p| p.id);
        if self
            .inspector
            .inline
            .as_ref()
            .is_some_and(|e| !e.still_valid(open))
        {
            self.inspector.inline = None;
        }
        if self.editor.is_none() {
            return;
        }
        let editing = self.inspector.inline.as_ref().map(|e| e.field.index());
        let stray = self
            .fields
            .iter()
            .enumerate()
            .any(|(i, f)| Some(i) != editing && f.focus_handle(cx).is_focused(window));
        if stray {
            // The full-width Details (a Paper tab, the reading layout) is not inside the
            // docked Inspector's focus region.
            let full = matches!(self.shell.active(), crate::shell::ObjectRef::Paper(_))
                || (self.settings.reading && self.shell.browsing());
            let target = if full {
                self.inspector.full_focus.clone()
            } else {
                self.shell.inspector_focus.clone()
            };
            self.focus_layout = (self.screen, self.settings.details_tab.clone());
            window.defer(cx, move |window, cx| target.focus(window, cx));
        }
    }
    /// Expand `section`, show the Details and scroll there (the section commands, a jump
    /// from a note or a search hit).
    pub(super) fn inspector_show(
        &mut self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.inspector.sections.open(section) {
            self.session_changed();
        }
        if self.settings.details_tab != "Info" {
            self.settings.details_tab = "Info".into();
            self.persist(cx);
        }
        if self.shell.browsing() {
            self.reveal_inspector(window, cx);
        }
        self.inspector.pending_scroll = Some(section);
        if self.editor.is_none() {
            self.status(
                format!("{}: select a paper to see it", section.title()),
                false,
                cx,
            );
        }
        cx.notify();
    }
    pub(super) fn inspector_toggle(&mut self, section: Section, cx: &mut Context<Self>) {
        self.inspector.sections.toggle(section);
        self.session_changed();
        cx.notify();
    }
    /// #94 Open PDF: `attachment` (or the one chosen under Attachments, or the first) of
    /// `paper` in its PDF tab; a paper without a PDF opens its Paper tab, which says so.
    /// Refused when another paper is shown now (the target the action captured).
    pub(super) fn inspector_open_pdf(
        &mut self,
        paper: PaperId,
        attachment: Option<AttachmentId>,
        cx: &mut Context<Self>,
    ) {
        if self.editor.as_ref().map(|p| p.id) != Some(paper) {
            return self.status(
                crate::commands::DisabledReason::TargetChanged.text(),
                true,
                cx,
            );
        }
        let chosen = attachment
            .or(self
                .host
                .selected
                .filter(|_| self.host.paper == Some(paper)))
            .filter(|id| self.host.attachments.iter().any(|(a, _)| a.id == *id));
        self.open_paper_pdf(paper, chosen, cx);
    }
    /// The Inspector's commands (`commands::inspector`), from `dispatch`.
    pub(super) fn inspector_command(
        &mut self,
        id: &str,
        target: crate::commands::Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            ins::OPEN_PDF => {
                if let [paper] = target.papers().as_slice() {
                    self.inspector_open_pdf(*paper, None, cx);
                }
            }
            ins::EXPAND_ALL | ins::COLLAPSE_ALL => {
                self.inspector.sections.set_all(id == ins::EXPAND_ALL);
                self.session_changed();
                if self.settings.details_tab != "Info" {
                    self.settings.details_tab = "Info".into();
                    self.persist(cx);
                }
                cx.notify();
            }
            ins::SECTIONS => {
                let position = self
                    .action_anchor
                    .take()
                    .unwrap_or_else(|| self.inspector_menu_position(window));
                self.open_menu(menu_ui::MenuKind::InspectorSections, position, window, cx);
            }
            other => {
                if let Some(section) = Section::for_command(other) {
                    self.inspector_show(section, window, cx);
                }
            }
        }
    }
    /// Where a keyboard-opened Inspector menu appears: near the Inspector's top.
    fn inspector_menu_position(&self, window: &Window) -> Point<Pixels> {
        let width: f32 = window.viewport_size().width.into();
        let inspector = match self.current_layout(window).inspector {
            crate::shell::layout::Inspector::Docked(w)
            | crate::shell::layout::Inspector::Overlay(w) => w,
            crate::shell::layout::Inspector::Hidden => 320.,
        };
        point(px((width - inspector + 16.).max(0.)), px(120.))
    }

    // ---- drawing -----------------------------------------------------------------------

    /// The Details content of the Inspector, docked, as a drawer, in the reading layout or in
    /// a Paper tab (`inspector_mode` decides what it shows).
    pub(super) fn inspector_details(&mut self, cx: &mut Context<Self>) -> AnyElement {
        match self.inspector_mode() {
            Mode::Empty => self.inspector_empty().into_any_element(),
            Mode::Loading => div()
                .flex_1()
                .child(loading_state("inspector-loading", "Loading paper…"))
                .into_any_element(),
            Mode::NewPaper => div()
                .id("details-content")
                .flex_1()
                .overflow_y_scroll()
                .p_3()
                .child(self.new_paper_form(cx))
                .into_any_element(),
            Mode::Several(n) => self.inspector_several(n, cx).into_any_element(),
            Mode::One(paper) => match self.editor.clone().filter(|p| p.id == paper) {
                Some(paper) => self.inspector_one(&paper, cx).into_any_element(),
                None => div()
                    .flex_1()
                    .child(loading_state("inspector-loading", "Loading paper…"))
                    .into_any_element(),
            },
        }
    }

    fn inspector_empty(&self) -> Stateful<Div> {
        use crate::commands::shell_ids as sh;
        div().id("inspector-empty").flex_1().pt_16().child(
            empty_state("inspector-none", Icon::PanelRight, "No paper selected")
                .hint("Select a row to see its details here.")
                .action(hint(format!(
                    "{}{} select · {} edit · {} Inspector",
                    keys_for(ids::PREVIOUS),
                    keys_for(ids::NEXT),
                    keys_for(ids::OPEN),
                    keys_for(sh::TOGGLE_INSPECTOR),
                )))
                .build(),
        )
    }

    /// One registry action as a button: label, availability (and its reason) and the target
    /// captured now, run through the same `run_invocation` as the toolbar.
    fn inspector_action(
        &self,
        key: impl Into<ElementId>,
        id: &'static str,
        label: impl Into<SharedString>,
        primary: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let action = self.action_context();
        let item = crate::commands::item(
            &self.registry,
            &self.key_hints(),
            &self.command_context(&action),
            id,
            None,
        );
        let reason = match item.availability {
            crate::commands::Availability::Disabled(r) => Some(r),
            crate::commands::Availability::Enabled => None,
        };
        let mut button = Button::new(key, label)
            .enabled(item.enabled())
            .reason(reason.is_some())
            .tip(match reason {
                Some(r) => Tip::command(id).describe(r.text()),
                None => Tip::command(id),
            });
        if let Some(icon) = item.icon {
            button = button.icon(icon);
        }
        if primary {
            button = button.primary();
        }
        let invocation = item.invocation;
        button.build().flex_none().on_click(cx.listener(
            move |this, event: &ClickEvent, window, cx| {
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
    }

    /// One editable value: a row with its label (or `None` for the header's free text) that
    /// becomes the field's input while it is edited.
    fn value_row(
        &self,
        paper: PaperId,
        field: Field,
        label: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self
            .inspector
            .inline
            .as_ref()
            .is_some_and(|e| e.field == field && e.paper == paper)
        {
            return div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .px_3()
                .py_1()
                .when(label, |el| el.child(hint(field.form_label())))
                .child(self.fields[field.index()].clone())
                .child(hint("↩ done · Esc cancel · Tab next"))
                .into_any_element();
        }
        let value = self.form_value(field, cx);
        let empty = value.trim().is_empty();
        let shown = match field {
            Field::Authors if !label => model::authors_line(&value, 3),
            _ if empty => "—".to_string(),
            _ => value.clone(),
        };
        let name = format!(
            "{}: {}. Edit",
            field.label(),
            if empty { "empty" } else { value.as_str() }
        );
        let (size, weight, color) = match field {
            Field::Title if !label => (dims().font_title, FontWeight::SEMIBOLD, tok().text),
            _ if !label => (dims().font_small, FontWeight::NORMAL, tok().muted),
            _ if empty => (dims().font_small, FontWeight::NORMAL, tok().muted),
            _ => (dims().font_small, FontWeight::NORMAL, tok().text),
        };
        div()
            .id(("ins-value", field.index()))
            .track_focus(&self.inspector.value_focus[field.index()])
            .flex()
            .items_start()
            .gap_2()
            .px_3()
            .py(px(2.))
            .rounded(px(RADIUS.md))
            .cursor_pointer()
            .role(Role::Button)
            .aria_label(name)
            .hover(|s| s.bg(rgb(tok().nav_hover)))
            .focus_visible(crate::ui::components::focus_style)
            .when(label, |el| {
                el.child(
                    div()
                        .w(px(88.))
                        .flex_none()
                        .text_size(px(dims().font_small))
                        .text_color(rgb(tok().muted))
                        .child(field.label()),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(size))
                    .font_weight(weight)
                    .text_color(rgb(color))
                    .child(shown),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.inspector_begin_edit(paper, field, window, cx)
            }))
            .into_any_element()
    }

    /// The year and journal on one line, each its own editable value.
    fn year_journal_row(&self, paper: PaperId, cx: &mut Context<Self>) -> AnyElement {
        let editing = self
            .inspector
            .inline
            .as_ref()
            .filter(|e| e.paper == paper)
            .map(|e| e.field);
        if let Some(field @ (Field::Year | Field::Journal)) = editing {
            return self.value_row(paper, field, false, cx);
        }
        let year = self.form_value(Field::Year, cx);
        let journal = self.form_value(Field::Journal, cx);
        let part = |field: Field, text: String, cx: &mut Context<Self>| {
            div()
                .id(("ins-value", field.index()))
                .track_focus(&self.inspector.value_focus[field.index()])
                .min_w_0()
                .px_1()
                .rounded(px(RADIUS.md))
                .cursor_pointer()
                .role(Role::Button)
                .aria_label(format!("{}: {text}. Edit", field.label()))
                .hover(|s| s.bg(rgb(tok().nav_hover)))
                .focus_visible(crate::ui::components::focus_style)
                .child(text)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.inspector_begin_edit(paper, field, window, cx)
                }))
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .px_2()
            .text_size(px(dims().font_small))
            .text_color(rgb(tok().muted))
            .child(part(
                Field::Year,
                if year.trim().is_empty() {
                    "No year".into()
                } else {
                    year
                },
                cx,
            ))
            .child("·")
            .child(part(
                Field::Journal,
                if journal.trim().is_empty() {
                    "No journal".into()
                } else {
                    journal
                },
                cx,
            ))
            .into_any_element()
    }

    /// A section: its heading (a disclosure) and, when open, its body.
    fn inspector_section(
        &self,
        section: Section,
        count: Option<String>,
        body: impl FnOnce(&Self, &mut Context<Self>) -> AnyElement,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = self.inspector.sections.is_open(section);
        let mut header = crate::ui::components::disclosure(
            ("ins-section", section_child(section)),
            section.title(),
            open,
        );
        if let Some(count) = count {
            header = header.count(count);
        }
        div()
            .flex()
            .flex_col()
            .child(
                header.build().on_click(
                    cx.listener(move |this, _, _, cx| this.inspector_toggle(section, cx)),
                ),
            )
            .when(open, |el| el.child(div().pb_2().child(body(self, cx))))
    }

    fn inspector_one(&mut self, paper: &Paper, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = paper.id;
        if let Some(section) = self.inspector.pending_scroll.take() {
            self.inspector
                .scroll
                .scroll_to_top_of_item(section_child(section));
        }
        let attachments_known = self.host.paper == Some(id) && !self.busy(Lane::Attachments);
        let attachments = if attachments_known {
            Some(self.host.attachments.len())
        } else {
            None
        };
        let members_known = self.membership_for == Some(id);
        let deleted = paper.deleted_at.is_some();
        div()
            .id("details-content")
            .track_scroll(&self.inspector.scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .key_context(crate::ui::shortcuts::contexts::TREE)
            .on_action(|_: &crate::ui::components::FocusNext, window, cx| window.focus_next(cx))
            .on_action(|_: &crate::ui::components::FocusPrevious, window, cx| {
                window.focus_prev(cx)
            })
            .flex()
            .flex_col()
            // 0: the header (draft / conflict banner, title, authors, year · journal, actions).
            .child(self.inspector_header(paper, attachments, cx))
            // 1..=7: the sections, in `Section::ALL` order (`section_child`).
            .child(self.inspector_section(
                Section::Metadata,
                None,
                |this, cx| this.metadata_body(id, cx),
                cx,
            ))
            .child(self.inspector_section(
                Section::Abstract,
                None,
                |this, cx| this.value_block(id, Field::Abstract, "No abstract — select to add one", cx),
                cx,
            ))
            .child(self.inspector_section(
                Section::Attachments,
                Some(attachments.map_or("…".into(), |n| n.to_string())),
                |this, cx| this.attachments_body(id, cx),
                cx,
            ))
            .child(self.inspector_section(
                Section::Collections,
                Some(if deleted {
                    "—".into()
                } else if members_known {
                    self.membership.collections.len().to_string()
                } else {
                    "…".into()
                }),
                |this, cx| this.collections_body(id, deleted, cx),
                cx,
            ))
            .child(self.inspector_section(
                Section::Tags,
                Some(if deleted {
                    "—".into()
                } else if members_known {
                    self.membership.tags.len().to_string()
                } else {
                    "…".into()
                }),
                |this, cx| this.tags_body(id, deleted, cx),
                cx,
            ))
            .child(self.inspector_section(
                Section::Notes,
                Some(if self.ann.loaded {
                    self.ann.list.len().to_string()
                } else {
                    "…".into()
                }),
                |this, cx| div().px_3().child(this.notes_tab(None, cx)).into_any_element(),
                cx,
            ))
            .child(self.inspector_section(
                Section::Related,
                None,
                |_, _| {
                    div()
                        .px_3()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(hint("Not available yet."))
                        .child(hint(
                            "Related papers need citation data this app does not have; nothing is fetched or guessed.",
                        ))
                        .into_any_element()
                },
                cx,
            ))
            // 8: the footer.
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .border_t_1()
                    .border_color(rgb(tok().divider))
                    .child(hint(
                        "Unedited contributor roles, identifiers and extra metadata are preserved.",
                    ))
                    .child(
                        div().flex().child(
                            Button::new(
                                "delete-restore",
                                if deleted {
                                    "Restore paper"
                                } else {
                                    "Move to Trash"
                                },
                            )
                            .enabled(!self.locked())
                            .variant(if deleted {
                                Variant::Secondary
                            } else {
                                Variant::Danger
                            })
                            .tip(
                                Tip::command(wb::TRASH)
                                    .titled(if deleted { "Restore from Trash" } else { "Move to Trash" }),
                            )
                            .build()
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_trash(cx))),
                        ),
                    ),
            )
    }

    fn inspector_header(
        &self,
        paper: &Paper,
        attachments: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = paper.id;
        let deleted = paper.deleted_at.is_some();
        let pdf_reason = match attachments {
            None => Some("Attachments are still loading"),
            Some(0) => Some("No PDF is attached to this paper"),
            Some(_) => None,
        };
        // ⋯ opens the list's row menu, which acts on the list selection: only offered when
        // that selection is this paper.
        // (A Paper tab is not browsing; the reading layout of a list is, and keeps More.)
        let row_menu = self.shell.browsing() && self.library.selected_in_order().as_slice() == [id];
        // Open PDF / Copy citation / Edit act on the Action Context's papers.
        let targets_this = self.action_context().papers.as_slice() == [id];
        let open_pdf = {
            let action = self.action_context();
            let item = crate::commands::item(
                &self.registry,
                &self.key_hints(),
                &self.command_context(&action),
                ins::OPEN_PDF,
                None,
            );
            let reason = pdf_reason.map(str::to_owned).or_else(|| item.reason());
            let invocation = item.invocation.filter(|_| pdf_reason.is_none());
            Button::new("ins-open-pdf", "Open PDF")
                .icon(Icon::FileText)
                .primary()
                .enabled(invocation.is_some())
                .reason(reason.is_some())
                .tip(match &reason {
                    Some(r) => Tip::command(ins::OPEN_PDF).describe(r.clone()),
                    None => Tip::command(ins::OPEN_PDF),
                })
                .build()
                .flex_none()
                .on_click(
                    cx.listener(move |this, _, window, cx| match (&invocation, &reason) {
                        (Some(invocation), _) => {
                            this.run_invocation(invocation.clone(), window, cx)
                        }
                        (None, Some(reason)) => {
                            this.status(format!("Open PDF — {reason}"), true, cx)
                        }
                        (None, None) => {}
                    }),
                )
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .pt_3()
            .pb_3()
            .px_1()
            // The conflict banner's Resolve and the draft banner's Review & save / Discard are
            // registry actions on the Action Context: while this paper is held beside another
            // selection they would act on that paper, so the held form gets the form's own
            // Save (⌘S) / Discard edits instead.
            .children(
                targets_this
                    .then(|| self.open_draft_banner(cx))
                    .flatten()
                    .map(|b| div().px_2().pb_1().child(b)),
            )
            .children(
                self.draft_banner(id, targets_this, cx)
                    .map(|b| div().px_2().pb_1().child(b)),
            )
            .when(deleted, |el| {
                el.child(div().px_3().flex().child(crate::ui::components::badge(
                    "In Trash",
                    crate::ui::components::Tone::Danger,
                )))
            })
            .child(self.value_row(id, Field::Title, false, cx))
            .child(self.value_row(id, Field::Authors, false, cx))
            .child(self.year_journal_row(id, cx))
            // Edits #89 could not keep as a draft hold this paper here while the list selects
            // another (`inspector::shown`): the toolbar actions act on that selection, so they
            // are not offered for this paper until its edits are saved or discarded.
            .when(!targets_this, |el| {
                el.child(
                    div()
                        .px_3()
                        .pt_2()
                        .text_size(px(dims().font_small))
                        .text_color(rgb(tok().muted))
                        .child("The list selects another paper: save or discard these edits to act on it."),
                )
            })
            .when(targets_this, |el| el.child(
                div()
                    .px_3()
                    .pt_2()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(open_pdf)
                    // #97 the copy in the format chosen last, and the format menu.
                    .child(self.inspector_action(
                        "ins-cite",
                        ids::COPY,
                        self.cite_label(ids::COPY).unwrap_or_default(),
                        false,
                        cx,
                    ))
                    .child(self.inspector_action(
                        "ins-cite-as",
                        crate::commands::citation_ids::COPY_AS,
                        "Cite as…",
                        false,
                        cx,
                    ))
                    .child(self.inspector_action("ins-edit", ids::OPEN, "Edit", false, cx))
                    .when(row_menu, |el| {
                        el.child(
                            Button::new("ins-more", "More")
                                .trailing(Icon::ChevronDown)
                                .tip(Tip::command(ids::ACTIONS).describe(
                                    "Open in tab, Favorites, collections, tags and Trash",
                                ))
                                .build()
                                .flex_none()
                                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                                    this.open_menu(
                                        menu_ui::MenuKind::Row,
                                        event.position(),
                                        window,
                                        cx,
                                    )
                                })),
                        )
                    }),
            ))
    }

    /// #89 a kept draft that does not conflict: say so and offer the preview (the conflict
    /// banner, `open_draft_banner`, covers the other case). Edits that could not be kept as
    /// a draft get Save (⌘S) and Discard instead.
    fn draft_banner(
        &self,
        paper: PaperId,
        targets_this: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        // Held beside another selection: the form's own Save / Discard (they act on the
        // shown paper, not on the Action Context), whatever the store holds for it.
        // Kept means the store holds the form's values: after an edit the store could not
        // record (too large), it may still hold an older draft of this paper, and only that
        // older draft would survive a restart.
        let stored = self.drafts.store.get(paper);
        let kept = stored
            .filter(|_| targets_this)
            .filter(|_| self.drafts.store.keeps_form(paper, &self.form_values(cx)));
        if targets_this && kept.is_some_and(|d| self.draft_conflict(d)) {
            return None;
        }
        if kept.is_none() && !self.dirty {
            return None;
        }
        let (title, detail) = if kept.is_some() {
            (
                "Unsaved draft",
                "Kept for this paper; nothing is saved until you review it.",
            )
        } else if stored.is_some() {
            (
                "Unsaved edits",
                "Too large to keep: only an older draft of this paper is kept. Save or discard these edits.",
            )
        } else {
            (
                "Unsaved edits",
                "Not kept as a draft (too large or too many drafts): save or discard them.",
            )
        };
        let actions = if kept.is_some() {
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(self.inspector_action(
                    "ins-draft-save",
                    draft_ids::SAVE,
                    "Review & save…",
                    false,
                    cx,
                ))
                .child(self.inspector_action(
                    "ins-draft-discard",
                    draft_ids::DISCARD,
                    "Discard",
                    false,
                    cx,
                ))
        } else {
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("ins-save", format!("Save  {}", keys_for(ids::SAVE)))
                        .enabled(!self.locked())
                        .tip(Tip::command(ids::SAVE))
                        .build()
                        .on_click(cx.listener(|this, _, w, cx| this.save(&Save, w, cx))),
                )
                .child(
                    button("ins-discard", "Discard", !self.locked())
                        .on_click(cx.listener(|this, _, _, cx| this.discard_edits(cx))),
                )
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .px_2()
                .py_2()
                .rounded(px(RADIUS.md))
                .border_1()
                .border_color(rgb(tok().warn_border))
                .bg(rgb(tok().warn_bg))
                .text_color(rgb(tok().warn_text))
                .text_size(px(dims().font_small))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(icon(Icon::Pencil, tok().warn_text))
                        .child(title),
                )
                .child(detail)
                .child(actions),
        )
    }

    fn metadata_body(&self, paper: PaperId, cx: &mut Context<Self>) -> AnyElement {
        let stored = self.editor.as_ref().filter(|p| p.id == paper);
        let read_only = |label: &'static str, value: String| {
            div()
                .flex()
                .gap_2()
                .px_3()
                .py(px(2.))
                .text_size(px(dims().font_small))
                .child(
                    div()
                        .w(px(88.))
                        .flex_none()
                        .text_color(rgb(tok().muted))
                        .child(label),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(rgb(tok().muted))
                        .child(value),
                )
        };
        let short = |v: &Option<String>| {
            v.as_deref()
                .map(|s| s.get(..10).unwrap_or(s).to_string())
                .unwrap_or_else(|| "—".into())
        };
        let enabled = !self.locked();
        div()
            .flex()
            .flex_col()
            .px_1()
            .children(model::metadata_fields().map(|f| self.value_row(paper, f, true, cx)))
            .child(read_only(
                "Added",
                stored.map_or_else(|| "—".into(), |p| short(&p.created_at)),
            ))
            .child(read_only(
                "Modified",
                stored.map_or_else(|| "—".into(), |p| short(&p.updated_at)),
            ))
            .child(
                div()
                    .px_3()
                    .pt_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(hint("Look up by DOI · opens an import preview"))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(div().flex_1().min_w_0().child(self.doi.clone()))
                            .when(!self.busy(Lane::Doi), |el| {
                                el.child(
                                    button("resolve", "Look up", enabled).on_click(
                                        cx.listener(|this, _, _, cx| this.lookup_doi(cx)),
                                    ),
                                )
                            })
                            .when(self.busy(Lane::Doi), |el| {
                                el.child(button("cancel-doi", "Cancel lookup", true).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.invalidate_doi();
                                        this.status(
                                            "Lookup cancelled. Manual draft retained",
                                            false,
                                            cx,
                                        );
                                    }),
                                ))
                            }),
                    ),
            )
            .into_any_element()
    }

    /// A long value shown as a paragraph (the abstract).
    fn value_block(
        &self,
        paper: PaperId,
        field: Field,
        empty: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self
            .inspector
            .inline
            .as_ref()
            .is_some_and(|e| e.field == field && e.paper == paper)
        {
            return div()
                .px_1()
                .child(self.value_row(paper, field, false, cx))
                .into_any_element();
        }
        let value = self.form_value(field, cx);
        let blank = value.trim().is_empty();
        div()
            .px_1()
            .child(
                div()
                    .id(("ins-value", field.index()))
                    .track_focus(&self.inspector.value_focus[field.index()])
                    .px_3()
                    .py_1()
                    .rounded(px(RADIUS.md))
                    .cursor_pointer()
                    .role(Role::Button)
                    .aria_label(format!("{}. Edit", field.label()))
                    .hover(|s| s.bg(rgb(tok().nav_hover)))
                    .focus_visible(crate::ui::components::focus_style)
                    .text_size(px(dims().font_small))
                    .text_color(rgb(if blank { tok().muted } else { tok().text }))
                    .child(if blank { empty.to_string() } else { value })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.inspector_begin_edit(paper, field, window, cx)
                    })),
            )
            .into_any_element()
    }

    /// Every PDF of the paper, each opened on its own; attach and drop targets below.
    fn attachments_body(&self, paper: PaperId, cx: &mut Context<Self>) -> AnyElement {
        let enabled = !self.locked();
        let loading = self.host.paper != Some(paper) || self.busy(Lane::Attachments);
        div()
            .px_3()
            .flex()
            .flex_col()
            .gap_1()
            .when(loading, |el| {
                el.child(loading_inline("Loading attachments…"))
            })
            .when(!loading && self.host.attachments.is_empty(), |el| {
                el.child(hint("No PDF attached."))
            })
            .when(!loading, |el| {
                el.children(
                    self.host
                        .attachments
                        .iter()
                        .enumerate()
                        .map(|(index, (a, status))| {
                            let attachment = a.id;
                            let chosen = self.host.selected == Some(attachment);
                            let detail = format!(
                                "{} KB{}",
                                a.byte_size.div_ceil(1024),
                                match status {
                                    AttachmentStatus::Present => String::new(),
                                    other => format!(" · {other:?}"),
                                }
                            );
                            div()
                                .flex()
                                .items_start()
                                .gap_2()
                                .py(px(2.))
                                .child(div().pt(px(2.)).child(icon(Icon::FileText, tok().muted)))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_size(px(dims().font_small))
                                                .text_color(rgb(tok().accent_text))
                                                .when(chosen, |el| {
                                                    el.font_weight(FontWeight::SEMIBOLD)
                                                })
                                                .child(a.original_name.clone()),
                                        )
                                        .child(hint(detail)),
                                )
                                .child(
                                    Button::new(("ins-open-attachment", index), "Open")
                                        .tip(
                                            Tip::text(format!("Open {}", a.original_name))
                                                .describe("Read this PDF in its own tab"),
                                        )
                                        .build()
                                        .flex_none()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.inspector_open_pdf(paper, Some(attachment), cx)
                                        })),
                                )
                        }),
                )
            })
            .child(
                div()
                    .pt_1()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        button("attach-picker", "Attach PDF…", enabled).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if !this.locked() {
                                    this.pick_pdfs(false, PdfIntent::AttachExisting(paper), cx);
                                }
                            },
                        )),
                    )
                    .child(
                        div()
                            .id("ins-attach-drop")
                            .flex_1()
                            .min_w(px(120.))
                            .flex()
                            .items_center()
                            .px_2()
                            .py(px(3.))
                            .rounded(px(RADIUS.md))
                            .bg(rgb(tok().info_bg))
                            .text_size(px(dims().font_caption))
                            .child("Drop PDFs to attach")
                            .on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
                                if !this.locked() {
                                    this.inspect(
                                        Selection::Files(paths.paths().to_vec()),
                                        PdfIntent::AttachExisting(paper),
                                        cx,
                                    );
                                }
                            })),
                    )
                    // #92 / #94 the "add papers" drop target that sat under the Inspector's
                    // former PDF view: dropped files open Add Papers.
                    .child(
                        div()
                            .id("ins-register-drop")
                            .flex_1()
                            .min_w(px(120.))
                            .flex()
                            .items_center()
                            .px_2()
                            .py(px(3.))
                            .rounded(px(RADIUS.md))
                            .bg(rgb(tok().success_bg))
                            .text_size(px(dims().font_caption))
                            .child("Drop files to add papers")
                            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                                this.add_open_with_paths(paths.paths().to_vec(), window, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    fn collections_body(
        &self,
        paper: PaperId,
        deleted: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if deleted {
            return div()
                .px_3()
                .child(hint("Restore the paper to file it in collections."))
                .into_any_element();
        }
        let known = self.membership_for == Some(paper);
        let names: Vec<String> = self
            .membership
            .collections
            .iter()
            .map(|c| model::collection_path(c.id, &self.organization.collections))
            .collect();
        div()
            .px_3()
            .flex()
            .flex_col()
            .gap_1()
            .when(!known, |el| {
                el.child(loading_inline("Loading collections…"))
            })
            .when(known && names.is_empty(), |el| {
                el.child(hint("Not in any collection."))
            })
            .when(known, |el| {
                el.children(names.into_iter().map(|name| {
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_size(px(dims().font_small))
                        .child(icon(Icon::Folder, tok().muted))
                        .child(div().flex_1().min_w_0().child(name))
                }))
            })
            .child(
                div().pt_1().flex().child(
                    Button::new("ins-collections", "Collections…")
                        .icon(Icon::FolderPlus)
                        .trailing(Icon::ChevronDown)
                        .enabled(known && !self.locked())
                        .tip(Tip::text("Add to or remove from collections").describe(
                            "Each change is saved at once (the same as the list's row menu)",
                        ))
                        .build()
                        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                            this.open_menu(
                                menu_ui::MenuKind::Memberships(paper),
                                event.position(),
                                window,
                                cx,
                            )
                        })),
                ),
            )
            .into_any_element()
    }

    fn tags_body(&self, paper: PaperId, deleted: bool, cx: &mut Context<Self>) -> AnyElement {
        if deleted {
            return div()
                .px_3()
                .child(hint("Restore the paper to tag it."))
                .into_any_element();
        }
        let known = self.membership_for == Some(paper);
        div()
            .px_3()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .when(!known, |el| el.child(loading_inline("Loading tags…")))
            .when(known && self.membership.tags.is_empty(), |el| {
                el.child(hint("No tags."))
            })
            .when(known, |el| {
                el.children(self.membership.tags.iter().map(|t| {
                    crate::ui::components::badge(
                        format!("#{}", t.name),
                        crate::ui::components::Tone::Accent,
                    )
                }))
            })
            .child(
                Button::new("ins-tags", "Tag")
                    .icon(Icon::Tag)
                    .trailing(Icon::ChevronDown)
                    .enabled(known && !self.locked())
                    .tip(Tip::text("Add or remove tags").describe(
                        "Each change is saved at once (the same as the toolbar's Tag menu)",
                    ))
                    .build()
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        this.menu_papers = vec![paper];
                        this.open_menu(menu_ui::MenuKind::Tags, event.position(), window, cx)
                    })),
            )
            .into_any_element()
    }

    /// Several papers selected: how many, what they share, bulk actions. No single-paper
    /// editor is shown (application-shell §4).
    fn inspector_several(&self, n: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let selected = self.library.selected_in_order();
        let drafts: std::collections::HashSet<PaperId> = selected
            .iter()
            .copied()
            .filter(|p| self.drafts.store.contains(*p))
            .collect();
        let summary = model::summary(
            &selected,
            &self.library.papers,
            &self.library.with_pdf,
            &drafts,
        );
        let kv = |label: &'static str, value: String| {
            div()
                .flex()
                .gap_2()
                .px_3()
                .py(px(2.))
                .text_size(px(dims().font_small))
                .child(
                    div()
                        .w(px(104.))
                        .flex_none()
                        .text_color(rgb(tok().muted))
                        .child(label),
                )
                .child(div().flex_1().min_w_0().child(value))
        };
        const LISTED: usize = 50;
        let rows: Vec<String> = selected
            .iter()
            .take(LISTED)
            .filter_map(|id| self.library.papers.iter().find(|p| p.id == *id))
            .map(|p| {
                let values = crate::details::values(&crate::details::paper_draft(p));
                let author = model::authors_line(&values[Field::Authors.index()], 1);
                let year = p
                    .bibliography
                    .year
                    .map_or_else(|| "n.d.".into(), |y| y.to_string());
                format!("{author} ({year}) {}", p.title)
            })
            .collect();
        div()
            .id("details-content")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .child(
                div()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(crate::ui::components::title(format!("{n} papers selected")))
                    .child(hint("Select one paper to edit its fields."))
                    .child(
                        div()
                            .pt_2()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(self.inspector_action(
                                "ins-bulk-cite",
                                ids::COPY,
                                self.cite_label(ids::COPY).unwrap_or_default(),
                                false,
                                cx,
                            ))
                            .child(self.inspector_action(
                                "ins-bulk-cite-as",
                                crate::commands::citation_ids::COPY_AS,
                                "Cite as…",
                                false,
                                cx,
                            ))
                            .child(self.inspector_action(
                                "ins-bulk-export",
                                wb::EXPORT,
                                "Export…",
                                false,
                                cx,
                            ))
                            .child(self.inspector_action("ins-bulk-tag", ids::TAG, "Tag", false, cx))
                            .child(
                                Button::new("ins-bulk-more", "More")
                                    .trailing(Icon::ChevronDown)
                                    .tip(
                                        Tip::command(ids::ACTIONS)
                                            .describe("Collections, Favorites and Trash for the selected papers"),
                                    )
                                    .build()
                                    .flex_none()
                                    .on_click(cx.listener(
                                        |this, event: &ClickEvent, window, cx| {
                                            this.open_menu(
                                                menu_ui::MenuKind::Row,
                                                event.position(),
                                                window,
                                                cx,
                                            )
                                        },
                                    )),
                            ),
                    ),
            )
            .child(section_header("IN COMMON"))
            .child(kv("Years", summary.years_text()))
            .child(kv("Type", summary.types.text("types")))
            .child(kv("Journal", summary.journals.text("journals")))
            .child(kv("With PDF", format!("{} of {}", summary.with_pdf, summary.count)))
            .child(kv("Unsaved drafts", summary.drafts.to_string()))
            .child(div().px_3().pt_1().child(hint(
                "Collections and tags are shown for one paper at a time (they are not read for every selected paper).",
            )))
            .child(section_header(format!("SELECTION ({n})")))
            .children(rows.into_iter().map(|row| {
                div()
                    .px_3()
                    .py(px(2.))
                    .text_size(px(dims().font_small))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(row)
            }))
            .when(n > LISTED, |el| {
                el.child(div().px_3().child(hint(format!("and {} more", n - LISTED))))
            })
            .when(summary.missing > 0, |el| {
                el.child(div().px_3().child(hint(format!(
                    "{} selected papers are no longer loaded in this list",
                    summary.missing
                ))))
            })
    }

    /// The New paper form: every field as an input, then Preview (nothing is saved before
    /// the preview is confirmed).
    fn new_paper_form(&self, cx: &mut Context<Self>) -> Div {
        let enabled = !self.locked();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(dims().font_title))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("New paper"),
                    )
                    .children(self.open_draft_badge())
                    .child(
                        Button::new("save", format!("Preview  {}", keys_for(ids::SAVE)))
                            .primary()
                            .enabled(enabled)
                            .tip(Tip::command(ids::SAVE))
                            .build()
                            .on_click(cx.listener(|this, _, w, cx| this.save(&Save, w, cx))),
                    ),
            )
            .child(hint(
                "Fill in the fields, then preview. Nothing is saved until you confirm the preview.",
            ))
            .children(
                crate::details::FIELDS
                    .iter()
                    .zip(self.fields.iter())
                    .map(|(name, field)| {
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(hint(*name))
                            .child(field.clone())
                    }),
            )
            .child(section_header("DOI LOOKUP"))
            .child(hint(
                "Read-only lookup. The result opens as an import preview for review before saving.",
            ))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(div().flex_1().child(self.doi.clone()))
                    .when(!self.busy(Lane::Doi), |el| {
                        el.child(
                            button("resolve", "Look up", enabled)
                                .on_click(cx.listener(|this, _, _, cx| this.lookup_doi(cx))),
                        )
                    })
                    .when(self.busy(Lane::Doi), |el| {
                        el.child(
                            button("cancel-doi", "Cancel lookup", true).on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.invalidate_doi();
                                    this.status(
                                        "Lookup cancelled. Manual draft retained",
                                        false,
                                        cx,
                                    );
                                },
                            )),
                        )
                    }),
            )
    }

    /// The jump menu: every section (its command, so the shortcut and the palette agree),
    /// then Expand / Collapse all.
    pub(super) fn inspector_section_entries(&self) -> Vec<crate::menu::Entry<menu_ui::MenuAction>> {
        let mut entries: Vec<_> = Section::ALL
            .into_iter()
            .map(|s| {
                let label = if self.inspector.sections.is_open(s) {
                    s.title().to_string()
                } else {
                    format!("{} (collapsed)", s.title())
                };
                self.command_entry(label, s.command())
            })
            .collect();
        entries.push(crate::menu::Entry::Separator);
        entries.push(self.command_entry("Expand all", ins::EXPAND_ALL));
        entries.push(self.command_entry("Collapse all", ins::COLLAPSE_ALL));
        entries
    }
    /// The Collections… menu of one paper: every collection, checked when the paper is in
    /// it; choosing one adds or removes exactly that paper (captured when the menu opened).
    pub(super) fn membership_entries(
        &self,
        paper: PaperId,
    ) -> Vec<crate::menu::Entry<menu_ui::MenuAction>> {
        use crate::menu::Entry;
        if self.organization.collections.is_empty() {
            return vec![Entry::Note(
                "No collections yet: create one in Settings › Collections & tags".into(),
            )];
        }
        let known = self.membership_for == Some(paper);
        self.organization
            .collections
            .iter()
            .map(|c| {
                let present = self.membership.collections.iter().any(|m| m.id == c.id);
                Entry::item(
                    model::collection_path(c.id, &self.organization.collections),
                    menu_ui::MenuAction::Member {
                        paper,
                        collection: c.id,
                        add: !present,
                    },
                )
                .checked(present)
                .enabled(known)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::palette_ui::CONNECTED;

    /// Every #108 command reaches `dispatch` (`inspector_command`), so none shows as "not
    /// available here" in the palette, the section menu or the Inspector's buttons.
    #[test]
    fn every_inspector_command_is_connected() {
        for command in crate::commands::inspector_commands() {
            assert!(CONNECTED.contains(&command.id), "{}", command.id);
            assert!(
                command.id.starts_with("inspector.")
                    || command.id == crate::commands::inspector_ids::OPEN_PDF,
                "{} must match the dispatch arm",
                command.id
            );
        }
    }
}
