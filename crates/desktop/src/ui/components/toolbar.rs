//! Toolbars (#105 §2 ① ⑥, §8): a fixed-height row of controls. Height is
//! `Metrics::toolbar_height`; controls inside are at most `toolbar_control_height`.
use super::{dims, tok};
use gpui::{
    Div, ElementId, InteractiveElement, Role, SharedString, Stateful, StatefulInteractiveElement,
    Styled, div, px, rgb,
};

/// Which side of the toolbar touches the content it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// Header or contextual toolbar above its content: surface, border below.
    Top,
    /// Footer of a table or list: alternate surface, border above.
    Bottom,
}

pub fn toolbar(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    edge: Edge,
) -> Stateful<Div> {
    let m = dims();
    let el = div()
        .id(id)
        .h(px(m.toolbar_height))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(m.gap))
        .px_3()
        .role(Role::Toolbar)
        .aria_label(name.into());
    match edge {
        Edge::Top => el
            .bg(rgb(tok().surface))
            .border_b_1()
            .border_color(rgb(tok().border)),
        Edge::Bottom => el
            .bg(rgb(tok().surface_alt))
            .border_t_1()
            .border_color(rgb(tok().border)),
    }
}

/// A thin vertical divider between groups of toolbar controls.
pub fn toolbar_separator() -> Div {
    div()
        .w(px(1.))
        .h(px(dims().toolbar_control_height() - 8.))
        .flex_none()
        .bg(rgb(tok().border))
}
