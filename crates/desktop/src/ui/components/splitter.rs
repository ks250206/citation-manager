//! Splitter: the handle between two panes. Drag it, or focus it (Tab) and press ←/→, to
//! resize the pane on its left. The owner keeps the width (and its range); it receives the
//! drag through `on_drag_move::<SplitterDrag>` on the container and the keyboard steps
//! through `on_step`. Pane resizing in the shell itself is M6-10's (#93); this is the
//! shared handle it uses.
use super::{Look, focus_style, ring, tok};
use gpui::{
    App, AppContext, CursorStyle, Div, ElementId, EmptyView, InteractiveElement, KeyDownEvent,
    Orientation, ParentElement, Role, SharedString, Stateful, StatefulInteractiveElement, Styled,
    Window, div, prelude::FluentBuilder, px, rgb,
};
use std::rc::Rc;

/// Drag payload: which splitter is being dragged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitterDrag(pub SharedString);

/// Keyboard step in logical px.
pub const STEP: f32 = 16.;
/// Width of the grab area; the visible line is 1 px in its middle.
pub const HANDLE: f32 = 6.;

pub type StepHandler = Rc<dyn Fn(&f32, &mut Window, &mut App)>;

/// A vertical splitter named `name` (dragged as `SplitterDrag(name)`).
pub fn splitter(
    name: impl Into<SharedString>,
    on_step: Option<StepHandler>,
    look: Look,
) -> Stateful<Div> {
    let name: SharedString = name.into();
    let active = matches!(look, Look::Hover | Look::Pressed);
    let id: ElementId = ElementId::Name(format!("splitter-{name}").into());
    let line = div()
        .w(px(1.))
        .h_full()
        .bg(rgb(if active { tok().accent } else { tok().border }));
    div()
        .id(id)
        .w(px(HANDLE))
        .h_full()
        .flex_none()
        .flex()
        .justify_center()
        .cursor(CursorStyle::ResizeLeftRight)
        .role(Role::Splitter)
        .aria_orientation(Orientation::Vertical)
        .aria_label(name.clone())
        .tab_index(0)
        .focus_visible(focus_style)
        .when(look == Look::Focus, |el| el.shadow(ring(tok().accent)))
        .hover(|s| s.bg(rgb(tok().accent_soft)))
        .when(active, |el| el.bg(rgb(tok().accent_soft)))
        .child(line)
        .on_drag(SplitterDrag(name), |_, _, _, cx| cx.new(|_| EmptyView))
        .when_some(on_step, |el, on| {
            el.on_key_down(move |event: &KeyDownEvent, window, cx| {
                let delta = match event.keystroke.key.as_str() {
                    "left" => -STEP,
                    "right" => STEP,
                    _ => return,
                };
                cx.stop_propagation();
                on(&delta, window, cx);
            })
        })
}
