//! Breadcrumb (#105 §2 ⑤): where the active object is. Every ancestor is a link to its
//! level; the last item is the current one and is not a link.
use super::{dims, focus_style, icon, tok};
use crate::ui::icons::Icon;
use crate::ui::theme::RADIUS;
use gpui::{
    App, ClickEvent, Div, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Role, SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px, relative, rgb,
};
use std::rc::Rc;

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// One level of the path.
pub struct Crumb {
    pub label: SharedString,
    pub icon: Option<Icon>,
    pub on_click: Option<OnClick>,
}

impl Crumb {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            on_click: None,
        }
    }
    pub fn icon(mut self, which: Icon) -> Self {
        self.icon = Some(which);
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

pub fn breadcrumb(id: impl Into<ElementId>, crumbs: Vec<Crumb>) -> Stateful<Div> {
    let last = crumbs.len().saturating_sub(1);
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_1()
        .min_w_0()
        .overflow_hidden()
        .text_size(px(dims().font_body))
        .role(Role::Navigation)
        .aria_label("Location")
        .children(crumbs.into_iter().enumerate().flat_map(|(i, crumb)| {
            let current = i == last;
            let color = if current {
                tok().text
            } else {
                tok().accent_text
            };
            let item = div()
                .id(("crumb", i))
                .flex()
                .items_center()
                .gap_1()
                .px_1()
                .rounded(px(RADIUS.sm))
                .min_w_0()
                .overflow_hidden()
                // #110 when the path does not fit, the ancestors give way (ending in "…"); the
                // current level keeps its width up to the whole bar.
                .map(|el| {
                    if current {
                        el.flex_shrink_0().max_w(relative(1.))
                    } else {
                        el.flex_shrink(1.)
                    }
                })
                .text_color(rgb(color))
                .aria_label(crumb.label.clone())
                .when(current, |el| el.font_weight(FontWeight::SEMIBOLD))
                .when_some(crumb.icon, |el, which| el.child(icon(which, color)))
                .child(div().min_w_0().truncate().child(crumb.label))
                .when_some(crumb.on_click.filter(|_| !current), |el, f| {
                    el.role(Role::Link)
                        .tab_index(0)
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(tok().hover)))
                        .focus_visible(focus_style)
                        .on_click(move |e, w, cx| f(e, w, cx))
                });
            let separator =
                (i > 0).then(|| icon(Icon::ChevronRight, tok().muted).into_any_element());
            separator
                .into_iter()
                .chain(std::iter::once(item.into_any_element()))
        }))
}
