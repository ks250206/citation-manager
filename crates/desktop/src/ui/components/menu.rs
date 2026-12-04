//! Menu panels: the rows of a [`crate::menu::Menu`] (items with check marks, shortcuts and
//! submenu chevrons, separators, notes). Keyboard navigation and the open/closed state live
//! in `crate::menu` and [`super::context_menu`]; this draws one level.
use super::{dims, floating_panel, hint, icon, tok};
use crate::menu::Entry;
use crate::ui::icons::Icon;
use crate::ui::theme::RADIUS;
use gpui::{
    App, Div, InteractiveElement, ParentElement, Role, Stateful, StatefulInteractiveElement,
    Styled, Toggled, Window, div, prelude::FluentBuilder, px, rgb,
};
use std::rc::Rc;

/// Pointer interaction with a row: `top` is the top-level row, `sub` the submenu row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuEvent {
    Hover { top: usize, sub: Option<usize> },
    Activate { top: usize, sub: Option<usize> },
}

pub type MenuHandler = Rc<dyn Fn(&MenuEvent, &mut Window, &mut App)>;

/// Height of an item row: one text-field height minus the panel padding, so Compact menus
/// are as dense as Compact forms.
pub fn item_height() -> f32 {
    dims().field_height - 6.
}
const SEPARATOR_H: f32 = 9.;
fn note_height() -> f32 {
    item_height() - 2.
}

/// Height of one entry (to place a submenu next to its parent row).
pub fn entry_height<A>(entry: &Entry<A>) -> f32 {
    match entry {
        Entry::Separator => SEPARATOR_H,
        Entry::Note(_) => note_height(),
        _ => item_height(),
    }
}

/// The narrowest a row's label gets beside a long trailing text.
const LABEL_MIN_W: f32 = 120.;

/// Total height of `entries` (where a submenu of the next row starts).
pub fn entry_height_sum<A>(entries: &[Entry<A>]) -> f32 {
    entries.iter().map(entry_height).sum()
}

/// One level of a menu. `parent` is the top-level row a submenu belongs to; `on` receives
/// hover and click (None draws a static menu, as in the Component Gallery). The pointer and
/// the arrow keys move the same highlight, so hover and keyboard focus look alike.
pub fn menu_panel<A>(
    entries: &[Entry<A>],
    highlighted: usize,
    parent: Option<usize>,
    on: Option<MenuHandler>,
) -> Stateful<Div> {
    let any_checks = entries.iter().any(|e| {
        matches!(
            e,
            Entry::Item {
                checked: Some(_),
                ..
            }
        )
    });
    floating_panel()
        .id(("menu-panel", parent.map_or(0, |p| p + 1)))
        .min_w(px(220.))
        .max_w(px(360.))
        .role(Role::Menu)
        .children(entries.iter().enumerate().map(|(i, entry)| {
            let (top, sub) = match parent {
                Some(p) => (p, Some(i)),
                None => (i, None),
            };
            let row = div()
                .id(("menu-row", top * 1000 + sub.unwrap_or(999)))
                .flex_shrink_0();
            match entry {
                Entry::Separator => row
                    .h(px(SEPARATOR_H))
                    .flex()
                    .items_center()
                    .role(Role::Splitter)
                    .child(div().h(px(1.)).w_full().bg(rgb(tok().border))),
                Entry::Note(text) => row
                    .h(px(note_height()))
                    .px_3()
                    .flex()
                    .items_center()
                    .child(hint(text.clone())),
                Entry::Item { .. } | Entry::Submenu { .. } => {
                    let (label, shortcut, enabled, checked, submenu, reason) = match entry {
                        Entry::Item {
                            label,
                            shortcut,
                            enabled,
                            checked,
                            reason,
                            ..
                        } => (
                            label,
                            shortcut.clone(),
                            *enabled,
                            *checked,
                            false,
                            reason.clone().filter(|_| !*enabled),
                        ),
                        Entry::Submenu { label, enabled, .. } => {
                            (label, None, *enabled, None, true, None)
                        }
                        _ => unreachable!(),
                    };
                    // #107 a disabled item says why in place of its shortcut.
                    let trailing = reason.clone().or(shortcut.clone());
                    let active = i == highlighted && enabled;
                    let color = if enabled {
                        tok().text
                    } else {
                        tok().disabled_text
                    };
                    row.h(px(item_height()))
                        .px_2()
                        .rounded(px(RADIUS.sm))
                        .flex()
                        .items_center()
                        .gap_2()
                        .role(if checked.is_some() {
                            Role::MenuItemCheckBox
                        } else {
                            Role::MenuItem
                        })
                        .aria_label(label.clone())
                        .when_some(checked, |el, on| {
                            el.aria_toggled(if on { Toggled::True } else { Toggled::False })
                        })
                        .when(submenu, |el| el.aria_expanded(false))
                        .when_some(shortcut.clone(), |el, keys| el.aria_keyshortcuts(keys))
                        .when_some(reason, |el, why| el.aria_description(why))
                        // The menu keeps keyboard focus; the highlighted row is announced.
                        .when(active, |el| el.aria_active_descendant())
                        .when(active, |el| el.bg(rgb(tok().accent_soft)))
                        .text_color(rgb(color))
                        .when(any_checks, |el| {
                            el.child(
                                div()
                                    .w(px(dims().icon))
                                    .flex()
                                    .items_center()
                                    .when(checked == Some(true), |el| {
                                        el.child(icon(Icon::Check, color))
                                    }),
                            )
                        })
                        // A long trailing reason is cut, never the label (#96).
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(LABEL_MIN_W))
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(label.clone()),
                        )
                        .when_some(trailing, |el, keys| {
                            el.child(
                                div()
                                    .pl_3()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_size(px(dims().font_caption))
                                    .text_color(rgb(tok().muted))
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(keys),
                            )
                        })
                        .when(submenu, |el| {
                            el.child(icon(Icon::ChevronRight, tok().muted))
                        })
                        .when(enabled, |el| {
                            let (hover, click) = (on.clone(), on.clone());
                            el.cursor_pointer()
                                .when_some(hover, |el, on| {
                                    el.on_mouse_move(move |_, window, cx| {
                                        on(&MenuEvent::Hover { top, sub }, window, cx)
                                    })
                                })
                                .when_some(click, |el, on| {
                                    el.on_click(move |_, window, cx| {
                                        on(&MenuEvent::Activate { top, sub }, window, cx)
                                    })
                                })
                        })
                }
            }
        }))
}
