//! Context menus (row menu, Import, ⚙, column toggles, combobox lists): a [`popover`]
//! holding a menu panel and, when open, its submenu. The menu takes keyboard focus while
//! open: ↑/↓ (and Tab) move, → / ← open and close a submenu, Enter / Space run, Esc closes;
//! the host returns focus where it was when the menu closes (#105 §7, rule 2).
use super::{MenuHandler, entry_height_sum, menu_panel, popover};
use crate::menu::{Entry, Menu};
use crate::ui::shortcuts::contexts;
use gpui::{
    AnyElement, App, FocusHandle, InteractiveElement, IntoElement, ParentElement, Pixels, Point,
    Styled, Window, actions, div, prelude::FluentBuilder, px,
};
use std::rc::Rc;

actions!(
    menu,
    [
        MenuNext,
        MenuPrevious,
        MenuConfirm,
        MenuClose,
        MenuOpenSubmenu,
        MenuCloseSubmenu,
    ]
);

/// A key the open menu received, or a click outside it (`Dismiss`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKey {
    Next,
    Previous,
    OpenSubmenu,
    CloseSubmenu,
    Confirm,
    /// Esc: closes a submenu first, then the menu.
    Close,
    /// Click outside: closes the whole menu.
    Dismiss,
}

pub type KeyHandler = Rc<dyn Fn(&MenuKey, &mut Window, &mut App)>;

pub fn context_menu<A>(
    menu: &Menu<A>,
    position: Point<Pixels>,
    focus: &FocusHandle,
    on_key: KeyHandler,
    on_event: MenuHandler,
) -> AnyElement {
    let sub = match (&menu.entries.get(menu.index), menu.sub) {
        (Some(Entry::Submenu { entries, .. }), Some(_)) => Some(entries),
        _ => None,
    };
    let sub_top = entry_height_sum(&menu.entries[..menu.index.min(menu.entries.len())]);
    let key = |k: MenuKey| {
        let on = on_key.clone();
        move |window: &mut Window, cx: &mut App| on(&k, window, cx)
    };
    let (next, previous, open, close_sub, confirm, close) = (
        key(MenuKey::Next),
        key(MenuKey::Previous),
        key(MenuKey::OpenSubmenu),
        key(MenuKey::CloseSubmenu),
        key(MenuKey::Confirm),
        key(MenuKey::Close),
    );
    let dismiss = key(MenuKey::Dismiss);
    popover(
        "menu-backdrop",
        position,
        Rc::new(dismiss),
        div()
            .id("menu")
            .key_context(contexts::MENU)
            .track_focus(focus)
            .on_action(move |_: &MenuNext, w, cx| next(w, cx))
            .on_action(move |_: &MenuPrevious, w, cx| previous(w, cx))
            .on_action(move |_: &MenuOpenSubmenu, w, cx| open(w, cx))
            .on_action(move |_: &MenuCloseSubmenu, w, cx| close_sub(w, cx))
            .on_action(move |_: &MenuConfirm, w, cx| confirm(w, cx))
            .on_action(move |_: &MenuClose, w, cx| close(w, cx))
            .flex()
            .items_start()
            .child(menu_panel(
                &menu.entries,
                menu.index,
                None,
                Some(on_event.clone()),
            ))
            .when_some(sub, |el, entries| {
                el.child(div().mt(px(sub_top)).child(menu_panel(
                    entries,
                    menu.sub.unwrap_or(0),
                    Some(menu.index),
                    Some(on_event),
                )))
            }),
    )
    .into_any_element()
}
