//! What a pane shows when it has nothing to list (#105 `states.svg`): an icon, a short
//! title, how to get content, and optionally the action that adds it.
use super::{chrome_icon, dims, hint, tok};
use crate::ui::icons::Icon;
use gpui::{
    AnyElement, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, Role,
    SharedString, Stateful, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
    rgb,
};

pub struct EmptyState {
    id: SharedString,
    icon: Icon,
    title: SharedString,
    hint: Option<SharedString>,
    action: Option<AnyElement>,
    error: bool,
}

/// An empty (or error) state: `empty_state(..).hint(..).action(button(..)).build()`.
pub fn empty_state(
    id: impl Into<SharedString>,
    icon: Icon,
    title: impl Into<SharedString>,
) -> EmptyState {
    EmptyState {
        id: id.into(),
        icon,
        title: title.into(),
        hint: None,
        action: None,
        error: false,
    }
}

impl EmptyState {
    pub fn hint(mut self, text: impl Into<SharedString>) -> Self {
        self.hint = Some(text.into());
        self
    }
    pub fn action(mut self, el: impl IntoElement) -> Self {
        self.action = Some(el.into_any_element());
        self
    }
    /// Draw the title as an error (a failed load) instead of a neutral empty list.
    pub fn error(mut self, on: bool) -> Self {
        self.error = on;
        self
    }
    pub fn build(self) -> Stateful<Div> {
        let color = if self.error {
            tok().danger
        } else {
            tok().muted
        };
        div()
            .id(self.id)
            .p_6()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .text_color(rgb(color))
            .role(Role::Status)
            .aria_label(self.title.clone())
            .child(chrome_icon(self.icon, color))
            .child(
                div()
                    .text_size(px(dims().font_body))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title),
            )
            .when_some(self.hint, |el, text| el.child(hint(text)))
            .when_some(self.action, |el, action| {
                el.child(div().mt_1().child(action))
            })
    }
}
