//! #108 Disclosure: the heading of a collapsible section (the Inspector's Metadata,
//! Attachments, …). A full-width row of `row_height` with a divider above, a chevron (down
//! when open), the title and an optional count on the right. A tab stop: ↩ / Space or a
//! click toggles it (the caller adds `on_click`); it reports itself as an expandable button.
use super::{Look, dims, focus_style, icon, ring, tok};
use crate::ui::icons::Icon;
use gpui::{
    Div, ElementId, FontWeight, InteractiveElement, ParentElement, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px, rgb,
};

pub struct Disclosure {
    id: ElementId,
    title: SharedString,
    open: bool,
    count: Option<SharedString>,
    look: Look,
}

/// A section heading: `disclosure(id, "Attachments", open).count("2").build().on_click(..)`.
pub fn disclosure(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    open: bool,
) -> Disclosure {
    Disclosure {
        id: id.into(),
        title: title.into(),
        open,
        count: None,
        look: Look::Live,
    }
}

impl Disclosure {
    /// Right-aligned, muted (a number of items, or "…" while loading).
    pub fn count(mut self, text: impl Into<SharedString>) -> Self {
        self.count = Some(text.into());
        self
    }
    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }
    pub fn build(self) -> Stateful<Div> {
        let t = tok();
        let m = dims();
        let name: SharedString = match &self.count {
            Some(count) => format!("{} ({count})", self.title).into(),
            None => self.title.clone(),
        };
        div()
            .id(self.id)
            .w_full()
            .h(px(m.row_height))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .border_t_1()
            .border_color(rgb(t.divider))
            .cursor_pointer()
            .tab_index(0)
            .role(Role::Button)
            .aria_expanded(self.open)
            .aria_label(name)
            .focus_visible(focus_style)
            .hover(|s| s.bg(rgb(t.nav_hover)))
            .when(self.look == Look::Hover, |el| el.bg(rgb(t.nav_hover)))
            .when(self.look == Look::Focus, |el| el.shadow(ring(t.accent)))
            .child(icon(
                if self.open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                t.muted,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title),
            )
            .when_some(self.count, |el, count| {
                el.child(
                    div()
                        .flex_none()
                        .text_size(px(m.font_small))
                        .text_color(rgb(t.muted))
                        .child(count),
                )
            })
    }
}
