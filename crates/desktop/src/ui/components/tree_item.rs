//! Selectable list items (navigation, choices) and tree items (collections, #105 §3.1 ③).
//! Flat until hovered, filled when selected; ↑/↓ inside a [`tree`] move between items.
use super::{FocusNext, FocusPrevious, Look, dims, focus_style, icon, ring, tok};
use crate::ui::icons::Icon;
use crate::ui::shortcuts::contexts;
use crate::ui::theme::RADIUS;
use gpui::{
    App, ClickEvent, Div, ElementId, FontWeight, InteractiveElement, MouseButton, ParentElement,
    Role, SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px, rgb,
};
use std::rc::Rc;

type OnToggle = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

fn base(id: impl Into<ElementId>, selected: bool, look: Look) -> Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .py(px(dims().item_py))
        .rounded(px(RADIUS.md))
        .cursor_pointer()
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .tab_index(0)
        .aria_selected(selected)
        .focus_visible(focus_style)
        .when(selected, |b| {
            b.bg(rgb(tok().accent_soft))
                .text_color(rgb(tok().accent_text))
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(!selected, |b| b.hover(|s| s.bg(rgb(tok().nav_hover))))
        .when(look == Look::Hover && !selected, |b| {
            b.bg(rgb(tok().nav_hover))
        })
        .when(look == Look::Focus, |b| b.shadow(ring(tok().accent)))
}

/// A selectable item of a list or a choice in a row of options.
pub fn list_item(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    base(id, selected, Look::Live)
        .role(Role::ListBoxOption)
        .aria_label(label.clone())
        .child(label)
}

/// A list item led by an icon (navigation entries, tag filters).
pub fn list_icon_item(
    id: impl Into<ElementId>,
    which: Icon,
    label: impl Into<SharedString>,
    selected: bool,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let color = if selected {
        tok().accent_text
    } else {
        tok().muted
    };
    base(id, selected, Look::Live)
        .role(Role::ListBoxOption)
        .aria_label(label.clone())
        .flex()
        .items_center()
        .gap_2()
        .child(icon(which, color))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .child(label),
        )
}

/// A tree (collection hierarchy): ↑/↓ move focus between its items.
pub fn tree(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Tree)
        .aria_label(name.into())
        .key_context(contexts::TREE)
        .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
        .on_action(|_: &FocusPrevious, window, cx| window.focus_prev(cx))
}

/// A tree item: indented by `depth`, with a chevron when it can expand (`Some(expanded)`),
/// its icon and label. The caller adds `on_click`.
pub fn tree_item(
    id: impl Into<ElementId>,
    which: Icon,
    label: impl Into<SharedString>,
    selected: bool,
    depth: usize,
    expanded: Option<bool>,
) -> TreeItem {
    TreeItem {
        id: id.into(),
        which,
        label: label.into(),
        selected,
        depth,
        expanded,
        look: Look::Live,
        on_toggle: None,
    }
}

pub struct TreeItem {
    id: ElementId,
    which: Icon,
    label: SharedString,
    selected: bool,
    depth: usize,
    expanded: Option<bool>,
    look: Look,
    on_toggle: Option<OnToggle>,
}

impl TreeItem {
    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }
    /// #106 a click on the chevron expands or collapses the item instead of selecting it.
    pub fn on_toggle(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(f));
        self
    }
    pub fn build(self) -> Stateful<Div> {
        let color = if self.selected {
            tok().accent_text
        } else {
            tok().muted
        };
        // Items without children keep the chevron's width so labels line up.
        let chevron = div()
            .id("toggle")
            .w(px(dims().icon))
            .flex_none()
            .when_some(self.on_toggle, |el, f| {
                el.cursor_pointer()
                    .rounded(px(RADIUS.sm))
                    .hover(|s| s.bg(rgb(tok().hover)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |e, w, cx| {
                        cx.stop_propagation();
                        f(e, w, cx)
                    })
            })
            .when_some(self.expanded, |el, open| {
                el.child(icon(
                    if open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    },
                    tok().muted,
                ))
            });
        base(self.id, self.selected, self.look)
            .role(Role::TreeItem)
            .aria_label(self.label.clone())
            .aria_level(self.depth + 1)
            .when_some(self.expanded, |el, open| el.aria_expanded(open))
            .pl(px(8. + self.depth as f32 * 14.))
            .flex()
            .items_center()
            .gap_2()
            .when(self.expanded.is_some(), |el| el.child(chevron))
            .child(icon(self.which, color))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(self.label),
            )
    }
}
