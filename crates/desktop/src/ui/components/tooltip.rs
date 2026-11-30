//! Tooltips: what a control does and its shortcut. The shortcut is never written by the
//! caller; it is read from the active keymap and the bindings table
//! ([`crate::ui::shortcuts`]) through the key hints the host installs each frame.
use super::{dims, shadow_of, tok};
use crate::ui::shortcuts::{Bound, KeyHints, action_keys, display};
use crate::ui::theme::{Elevation, RADIUS};
use gpui::{
    AppContext, Context, Div, FontWeight, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, rgb,
};
use std::{cell::RefCell, rc::Rc};

thread_local! {
    static HINTS: RefCell<Option<Rc<KeyHints>>> = const { RefCell::new(None) };
}

/// Install the key hints (the user's keymap and key mode) the components read this frame.
pub fn set_key_hints(hints: Rc<KeyHints>) {
    HINTS.with(|h| *h.borrow_mut() = Some(hints));
}

/// Run `f` with the installed key hints (the built-in keymap until a host installs one).
pub fn with_key_hints<R>(f: impl FnOnce(&KeyHints) -> R) -> R {
    HINTS.with(|h| {
        let mut slot = h.borrow_mut();
        let hints = slot
            .get_or_insert_with(|| Rc::new(KeyHints::defaults()))
            .clone();
        drop(slot);
        f(&hints)
    })
}

/// What a tooltip says. Built from a command ID (title, description and shortcut from the
/// command registry and keymap) or from plain text.
#[derive(Debug, Clone, PartialEq)]
pub struct Tip {
    title: Option<SharedString>,
    description: Option<SharedString>,
    command: Option<&'static str>,
    action: Option<Bound>,
}

/// A tip with its text and shortcut looked up.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub title: SharedString,
    pub description: Option<SharedString>,
    pub shortcut: Option<String>,
}

impl Tip {
    /// A palette command: its title, description and shortcut.
    pub fn command(id: &'static str) -> Self {
        Self {
            title: None,
            description: None,
            command: Some(id),
            action: None,
        }
    }
    /// Plain text for a control that is not a command.
    pub fn text(title: impl Into<SharedString>) -> Self {
        Self {
            title: Some(title.into()),
            description: None,
            command: None,
            action: None,
        }
    }
    /// Replace the command title (e.g. "Restore" for the trash command in Trash).
    pub fn titled(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }
    pub fn describe(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }
    /// Show the keys of a binding that is not a palette command (e.g. Esc → Back).
    pub fn action(mut self, action: Bound) -> Self {
        self.action = Some(action);
        self
    }
    pub fn command_id(&self) -> Option<&'static str> {
        self.command
    }
    pub fn resolved(&self) -> Resolved {
        with_key_hints(|hints| {
            let command_title = self.command.and_then(|id| hints.title(id));
            let title = self
                .title
                .clone()
                .or_else(|| command_title.map(SharedString::from))
                .unwrap_or_default();
            let description = self.description.clone().or_else(|| {
                self.command
                    .and_then(|id| hints.description(id))
                    .map(SharedString::from)
            });
            let shortcut = self
                .command
                .and_then(|id| hints.menu_label(id))
                .or_else(|| self.action.and_then(action_keys).map(display));
            Resolved {
                title,
                description,
                shortcut,
            }
        })
    }
}

/// The tooltip's floating view.
pub struct TooltipView(pub Resolved);

impl Render for TooltipView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        tooltip_card(&self.0)
    }
}

/// The tooltip surface (also drawn statically in the Component Gallery).
pub fn tooltip_card(tip: &Resolved) -> Div {
    let m = dims();
    div()
        .max_w(px(320.))
        .px_2()
        .py_1()
        .flex()
        .flex_col()
        .gap(px(2.))
        .rounded(px(RADIUS.md))
        .border_1()
        .border_color(rgb(tok().border))
        .bg(rgb(tok().surface))
        .text_color(rgb(tok().text))
        .text_size(px(m.font_small))
        .shadow(shadow_of(Elevation::Floating))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tip.title.clone()),
                )
                .children(tip.shortcut.clone().map(kbd)),
        )
        .children(
            tip.description
                .clone()
                .map(|d| div().text_color(rgb(tok().muted)).child(d)),
        )
}

/// A key chip (`⌘K`, `Ctrl+Shift+C`) in tooltips, menus and the Command Palette.
pub fn kbd(keys: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .px_2()
        .rounded(px(RADIUS.md))
        .bg(rgb(tok().sidebar))
        .text_size(px(dims().font_caption))
        .text_color(rgb(tok().muted))
        .whitespace_nowrap()
        .child(keys.into())
}

/// Attach a tooltip; also tells assistive technology the control's shortcut.
pub trait WithTip: StatefulInteractiveElement {
    fn tip(self, tip: Tip) -> Self {
        let resolved = tip.resolved();
        let el = match &resolved.shortcut {
            Some(keys) => self.aria_keyshortcuts(keys.clone()),
            None => self,
        };
        let el = match &resolved.description {
            Some(d) => el.aria_description(d.clone()),
            None => el,
        };
        el.tooltip(move |_, cx| cx.new(|_| TooltipView(resolved.clone())).into())
    }
}

impl<E: StatefulInteractiveElement> WithTip for E {}
