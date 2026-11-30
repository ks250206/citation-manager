//! A pane or list that is waiting for data. Static (no animation), so screenshots are
//! reproducible and nothing moves for people who prefer reduced motion.
use super::{dims, icon, tok};
use crate::ui::icons::Icon;
use gpui::{
    Div, InteractiveElement, ParentElement, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled, div, px, rgb,
};

/// A whole pane waiting for data.
pub fn loading_state(id: impl Into<SharedString>, text: impl Into<SharedString>) -> Stateful<Div> {
    let text: SharedString = text.into();
    div()
        .id(id.into())
        .p_6()
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .text_size(px(dims().font_body))
        .text_color(rgb(tok().muted))
        .role(Role::ProgressIndicator)
        .aria_label(text.clone())
        .child(icon(Icon::Hourglass, tok().muted))
        .child(text)
}

/// The inline variant for a line inside a list ("Searching…").
pub fn loading_inline(text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .text_size(px(dims().font_small))
        .text_color(rgb(tok().muted))
        .child(icon(Icon::Hourglass, tok().muted))
        .child(text.into())
}
