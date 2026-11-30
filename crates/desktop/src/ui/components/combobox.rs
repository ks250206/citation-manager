//! Combobox: a button showing the current choice that opens a list of the choices (drawn
//! by [`super::context_menu`] with the current one checked). ↑/↓/Enter choose, Esc closes.
use super::{Button, Look};
use crate::ui::icons::Icon;
use gpui::{
    Div, ElementId, Role, SharedString, Stateful, StatefulInteractiveElement,
    prelude::FluentBuilder,
};

/// `name` is what the choice is about ("PDF", "Format"); `value` the current choice.
/// The caller opens the list on click.
pub fn combobox(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    value: impl Into<SharedString>,
    open: bool,
    enabled: bool,
) -> Combobox {
    Combobox {
        id: id.into(),
        name: name.into(),
        value: value.into(),
        open,
        enabled,
        error: false,
        look: Look::Live,
    }
}

pub struct Combobox {
    id: ElementId,
    name: SharedString,
    value: SharedString,
    open: bool,
    enabled: bool,
    error: bool,
    look: Look,
}

impl Combobox {
    /// The current value is invalid (drawn as a danger button).
    pub fn error(mut self, on: bool) -> Self {
        self.error = on;
        self
    }
    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }
    pub fn build(self) -> Stateful<Div> {
        let label = format!("{}: {}", self.name, self.value);
        Button::new(self.id, label)
            .trailing(Icon::ChevronDown)
            .enabled(self.enabled)
            .selected(self.open)
            .look(self.look)
            .when(self.error, |b| b.danger())
            .aria_label(self.name)
            .build()
            .role(Role::ComboBox)
            .aria_expanded(self.open)
            .aria_value(self.value)
    }
}

impl FluentBuilder for Button {}
