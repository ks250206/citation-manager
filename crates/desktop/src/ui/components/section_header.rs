//! Small uppercase group heading (sidebar groups, settings sections, Inspector sections).
use super::{dims, tok};
use gpui::{
    Div, FontWeight, InteractiveElement, ParentElement, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled, div, px, rgb,
};

/// A heading; the caller may add a trailing action (e.g. "match all") next to it.
pub fn section_header(text: impl Into<SharedString>) -> Stateful<Div> {
    let text: SharedString = text.into();
    div()
        .id(text.clone())
        .mt_3()
        .mb_1()
        .px_2()
        .text_size(px(dims().font_caption))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(tok().muted))
        .role(Role::Heading)
        .aria_level(2)
        .aria_label(text.clone())
        .child(text)
}
