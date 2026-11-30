//! #90 Filter chip: a condition shown as a pill (`2020–2024`, `Has PDF`, `#battery`) with a
//! `×` that removes it. The label part is a button too (it reopens the chip's editor or its
//! list). Both are tab stops with the focus ring; the `×` is named "Remove <label>".
use super::{Look, dims, focus_style, icon, ring, tok};
use crate::ui::icons::Icon;
use crate::ui::theme::RADIUS;
use gpui::{
    App, ClickEvent, Div, ElementId, InteractiveElement, ParentElement, Role, SharedString,
    Stateful, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, rgb,
};

/// A filter chip under construction; [`FilterChip::build`] takes the two click handlers.
pub struct FilterChip {
    id: SharedString,
    label: SharedString,
    look: Look,
}

/// `id` names the chip's two parts (`<id>-label`, `<id>-remove`).
pub fn filter_chip(id: impl Into<SharedString>, label: impl Into<SharedString>) -> FilterChip {
    FilterChip {
        id: id.into(),
        label: label.into(),
        look: Look::Live,
    }
}

impl FilterChip {
    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }
    pub fn build(
        self,
        on_edit: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        on_remove: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Div {
        let t = tok();
        let m = dims();
        let part = |id: ElementId| {
            div()
                .id(id)
                .flex()
                .items_center()
                .h_full()
                .cursor_pointer()
                .tab_index(0)
                .focus_visible(focus_style)
                .hover(|s| s.bg(rgb(t.button_hover)))
                .active(|s| s.bg(rgb(t.accent_soft)))
        };
        let label: Stateful<Div> = part(ElementId::Name(format!("{}-label", self.id).into()))
            .pl(px(m.control_px))
            .pr_1()
            .rounded_l(px(RADIUS.md))
            .whitespace_nowrap()
            .role(Role::Button)
            .aria_label(self.label.clone())
            .child(self.label.clone())
            .on_click(on_edit);
        let remove = part(ElementId::Name(format!("{}-remove", self.id).into()))
            .px_1()
            .rounded_r(px(RADIUS.md))
            .role(Role::Button)
            .aria_label(SharedString::from(format!("Remove {}", self.label)))
            .child(icon(Icon::X, t.accent_text))
            .on_click(on_remove);
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(m.tab_height - 4.))
            .rounded(px(RADIUS.md))
            .border_1()
            .border_color(rgb(t.button_border))
            .bg(rgb(t.accent_soft))
            .text_color(rgb(t.accent_text))
            .text_size(px(m.font_small))
            .when(self.look == Look::Focus, |el| el.shadow(ring(t.accent)))
            .child(label)
            .child(remove)
    }
}
