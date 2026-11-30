//! Dialogs: a modal panel over a scrim (Command Palette, confirmations). The panel takes
//! keyboard focus; Esc and a click on the scrim close it and the host returns focus to where
//! it was (#105 §7, rule 2).
use super::{Dismiss, dims, shadow_of, tok};
use crate::ui::shortcuts::contexts;
use crate::ui::theme::{Elevation, RADIUS};
use gpui::{
    AnyElement, App, Div, ElementId, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, Role, SharedString, Stateful, StatefulInteractiveElement,
    Styled, Window, div, prelude::FluentBuilder, px, rgb, rgba,
};
use std::rc::Rc;

/// The full-window scrim behind a dialog. The caller closes the dialog on a click here.
pub fn dialog_scrim(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .bg(rgba(tok().scrim_rgba))
        .pt(px(72.))
        .flex()
        .justify_center()
        .items_start()
        .occlude()
}

/// The dialog surface, `width` wide (the scrim places it near the top). Clicks inside do not
/// reach the scrim.
pub fn dialog_panel(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    width: Pixels,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Dialog)
        .aria_label(name.into())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .w(width)
        .flex()
        .flex_col()
        .rounded(px(RADIUS.lg))
        .border_1()
        .border_color(rgb(tok().border))
        .bg(rgb(tok().surface))
        .shadow(shadow_of(Elevation::Floating))
        .overflow_hidden()
}

/// A complete dialog: title, body, footer actions (rightmost is the default), Esc / scrim
/// click → `on_dismiss`.
pub struct Dialog {
    id: ElementId,
    title: SharedString,
    width: Pixels,
    body: Vec<AnyElement>,
    footer: Vec<AnyElement>,
    focus: Option<FocusHandle>,
    on_dismiss: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
}

impl Dialog {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            width: px(440.),
            body: vec![],
            footer: vec![],
            focus: None,
            on_dismiss: None,
        }
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }
    pub fn body(mut self, el: impl IntoElement) -> Self {
        self.body.push(el.into_any_element());
        self
    }
    pub fn action(mut self, el: impl IntoElement) -> Self {
        self.footer.push(el.into_any_element());
        self
    }
    /// The focus the dialog holds while open (Esc is handled there).
    pub fn focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }
    pub fn on_dismiss(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(f));
        self
    }
    /// The panel alone (the gallery draws it without a scrim).
    pub fn panel(self) -> Stateful<Div> {
        let m = dims();
        let dismiss = self.on_dismiss.clone();
        dialog_panel(self.id, self.title.clone(), self.width)
            .key_context(contexts::DIALOG)
            .when_some(self.focus, |el, focus| el.track_focus(&focus))
            .when_some(dismiss, |el, f| {
                el.on_action(move |_: &Dismiss, window, cx| f(window, cx))
            })
            .child(
                div()
                    .px_4()
                    .pt_3()
                    .pb_2()
                    .text_size(px(m.font_title))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title),
            )
            .child(
                div()
                    .px_4()
                    .pb_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(self.body),
            )
            .when(!self.footer.is_empty(), |el| {
                el.child(
                    div()
                        .px_4()
                        .py_2()
                        .flex()
                        .justify_end()
                        .gap(px(m.gap))
                        .border_t_1()
                        .border_color(rgb(tok().border))
                        .bg(rgb(tok().surface_alt))
                        .children(self.footer),
                )
            })
    }
    /// Scrim and panel, for a modal over the whole window.
    pub fn build(self) -> Stateful<Div> {
        let dismiss = self.on_dismiss.clone();
        let id: SharedString = format!("{}-scrim", self.title).into();
        dialog_scrim(id)
            .when_some(dismiss, |el, f| {
                el.on_mouse_down(MouseButton::Left, move |_, window, cx| f(window, cx))
            })
            .child(self.panel())
    }
}
