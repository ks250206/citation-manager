//! Tabs: a tab list (←/→ move between tabs, Enter / Space selects) and its tabs, sized by
//! `Metrics::tab_height` (#105 §8). `segmented` draws the list as one sunken control.
use super::{FocusNext, FocusPrevious, Look, dims, focus_style, icon, ring, tok};
use crate::ui::icons::Icon;
use crate::ui::shortcuts::contexts;
use crate::ui::theme::RADIUS;
use gpui::{
    Div, ElementId, FontWeight, InteractiveElement, ParentElement, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px, rgb,
};

/// A row of tabs named `name` for assistive technology.
pub fn tab_list(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_1()
        .role(Role::TabList)
        .aria_label(name.into())
        .key_context(contexts::TAB_LIST)
        .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
        .on_action(|_: &FocusPrevious, window, cx| window.focus_prev(cx))
}

/// A tab list drawn as one segmented control (top bar screens).
pub fn segmented(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Stateful<Div> {
    tab_list(id, name)
        .h(px(dims().tab_height))
        .p(px(2.))
        .rounded(px(RADIUS.md))
        .bg(rgb(tok().sidebar))
}

/// One tab. The caller adds `on_click`.
pub fn tab(id: impl Into<ElementId>, label: impl Into<SharedString>, selected: bool) -> Tab {
    Tab {
        id: id.into(),
        label: label.into(),
        icon: None,
        selected,
        look: Look::Live,
    }
}

pub struct Tab {
    id: ElementId,
    label: SharedString,
    icon: Option<Icon>,
    selected: bool,
    look: Look,
}

impl Tab {
    pub fn icon(mut self, which: Icon) -> Self {
        self.icon = Some(which);
        self
    }
    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }
    pub fn build(self) -> Stateful<Div> {
        let selected = self.selected;
        let color = if selected {
            tok().accent_text
        } else {
            tok().muted
        };
        div()
            .id(self.id)
            .h(px(dims().tab_height - 4.))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(RADIUS.md))
            .cursor_pointer()
            .whitespace_nowrap()
            .overflow_hidden()
            .role(Role::Tab)
            .aria_label(self.label.clone())
            .aria_selected(selected)
            .tab_index(0)
            .focus_visible(focus_style)
            .when(selected, |b| {
                b.bg(rgb(tok().accent_soft))
                    .text_color(rgb(tok().accent_text))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!selected, |b| b.hover(|s| s.bg(rgb(tok().nav_hover))))
            .when(self.look == Look::Hover && !selected, |b| {
                b.bg(rgb(tok().nav_hover))
            })
            .when(self.look == Look::Focus, |b| b.shadow(ring(tok().accent)))
            .when_some(self.icon, |el, which| el.child(icon(which, color)))
            .child(self.label)
    }
}
