//! Popovers: a floating surface anchored to a point, over a transparent backdrop that closes
//! it on any click outside (menus, comboboxes, small pickers).
use super::{shadow_of, tok};
use crate::ui::theme::{Elevation, RADIUS};
use gpui::{
    App, Div, ElementId, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    Point, Stateful, Styled, Window, anchored, div, px, rgb,
};
use std::rc::Rc;

/// What closes a popover or dialog.
pub type OnDismiss = Rc<dyn Fn(&mut Window, &mut App)>;

/// The floating surface of menus, popovers and combobox lists.
pub fn floating_panel() -> Div {
    div()
        .p_1()
        .flex()
        .flex_col()
        .rounded(px(RADIUS.md))
        .border_1()
        .border_color(rgb(tok().border))
        .bg(rgb(tok().surface))
        .shadow(shadow_of(Elevation::Floating))
}

/// `content` anchored at `position` (kept inside the window); a click outside calls
/// `on_dismiss`. Clicks inside do not reach the backdrop.
pub fn popover(
    id: impl Into<ElementId>,
    position: Point<Pixels>,
    on_dismiss: OnDismiss,
    content: impl IntoElement,
) -> Stateful<Div> {
    let right = on_dismiss.clone();
    div()
        .id(id)
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .occlude()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            on_dismiss(window, cx)
        })
        .on_mouse_down(MouseButton::Right, move |_, window, cx| right(window, cx))
        .child(
            anchored()
                .position(position)
                .snap_to_window_with_margin(px(8.))
                .child(
                    div()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                        .child(content),
                ),
        )
}
