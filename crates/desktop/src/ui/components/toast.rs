//! Toasts: notifications for finished operations, stacked above the status bar at the
//! bottom right, with Undo when the operation can be reversed. They never take focus; Undo
//! and Close are tab stops, and Esc on a focused toast closes it. The queue and its timing
//! live in [`crate::ui::toast`].
use super::{Button, Dismiss, dims, floating_panel, icon, tok};
use crate::ui::icons::Icon;
use crate::ui::shortcuts::contexts;
use crate::ui::toast::{Toast, ToastKind};
use gpui::{
    App, Div, InteractiveElement, ParentElement, Role, Stateful, StatefulInteractiveElement,
    Styled, Window, div, prelude::FluentBuilder, px,
};
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastEvent {
    Undo(u64),
    Dismiss(u64),
}

pub type ToastHandler = Rc<dyn Fn(&ToastEvent, &mut Window, &mut App)>;

/// One toast; `on` None draws it statically (gallery).
pub fn toast_card<U>(toast: &Toast<U>, on: Option<ToastHandler>) -> Stateful<Div> {
    let (which, color) = match toast.kind {
        ToastKind::Success => (Icon::Check, tok().accent_text),
        ToastKind::Info => (Icon::CircleDot, tok().muted),
        ToastKind::Error => (Icon::TriangleAlert, tok().danger),
    };
    let id = toast.id;
    let (undo, close, esc) = (on.clone(), on.clone(), on);
    floating_panel()
        .id(("toast", id as usize))
        .w(px(360.))
        .px_3()
        .py_2()
        .flex_row()
        .items_center()
        .gap_2()
        .text_size(px(dims().font_body))
        .role(if toast.kind == ToastKind::Error {
            Role::Alert
        } else {
            Role::Status
        })
        .aria_label(toast.text.clone())
        .key_context(contexts::TOAST)
        .when_some(esc, |el, on| {
            el.on_action(move |_: &Dismiss, w, cx| on(&ToastEvent::Dismiss(id), w, cx))
        })
        .child(icon(which, color))
        .child(div().flex_1().min_w_0().child(toast.text.clone()))
        .when(toast.undo.is_some(), |el| {
            el.child(
                Button::new(("toast-undo", id as usize), "Undo")
                    .icon(Icon::Undo)
                    .build()
                    .when_some(undo, |b, on| {
                        b.on_click(move |_, w, cx| on(&ToastEvent::Undo(id), w, cx))
                    }),
            )
        })
        .child(
            Button::icon_only(("toast-close", id as usize), Icon::X, "Close notification")
                .ghost()
                .build()
                .when_some(close, |b, on| {
                    b.on_click(move |_, w, cx| on(&ToastEvent::Dismiss(id), w, cx))
                }),
        )
}

/// The stack of visible toasts, oldest on top, `bottom` px above the window's bottom edge.
pub fn toast_stack<U>(toasts: &[Toast<U>], bottom: f32, on: ToastHandler) -> Div {
    div()
        .absolute()
        .right(px(16.))
        .bottom(px(bottom))
        .flex()
        .flex_col()
        .gap_2()
        .children(toasts.iter().map(|t| toast_card(t, Some(on.clone()))))
}

/// The status-bar height plus a gap: where the stack sits in the main window.
pub fn default_bottom() -> f32 {
    dims().bar_height + 12.
}
