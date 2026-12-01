//! #88 Shared GPUI components. Screens (`native/`) build their controls from these instead
//! of styling `div`s themselves, so colour, size, focus and accessibility stay the same
//! everywhere and follow the #87 tokens and the #105 shell dimensions.
//!
//! The contract every component keeps:
//! - **Tokens only:** colours come from [`tok`] (the active Light / Dark palette) and sizes
//!   from [`dims`] (the active Compact / Comfortable metrics). No colour literal appears here
//!   or in `native/` (`scripts/check_architecture.py`).
//! - **Focus:** interactive parts are GPUI tab stops and draw a focus ring when focused from
//!   the keyboard (`focus_visible`); a focused button, tab, tree item or menu row runs on
//!   Enter / Space (GPUI synthesises the click).
//! - **Keyboard:** tab lists move with ←/→, trees with ↑/↓, menus with ↑/↓/←/→/Enter/Esc,
//!   toasts and dialogs close with Esc ([`crate::ui::shortcuts::FIXED`]).
//! - **Accessibility:** each interactive element has an AccessKit role and label, its
//!   selected / expanded / toggled state, and the shortcut of its command.
//! - **States:** normal, hover, pressed, selected, disabled, focus and error look the same in
//!   every screen; [`Look`] forces one of them so the Component Gallery can show all states
//!   side by side without a pointer.
pub mod badge;
pub mod breadcrumb;
pub mod button;
pub mod chip;
pub mod combobox;
pub mod context_menu;
pub mod dialog;
pub mod disclosure;
pub mod empty_state;
pub mod icon;
pub mod loading_state;
pub mod menu;
pub mod popover;
pub mod section_header;
pub mod splitter;
pub mod tabs;
pub mod text_input;
pub mod toast;
pub mod toolbar;
pub mod tooltip;
pub mod tree_item;

pub use badge::{Tone, badge};
pub use breadcrumb::{Crumb, breadcrumb};
pub use button::{Button, Variant, button, checkbox, icon_button, primary_button};
pub use chip::filter_chip;
pub use combobox::combobox;
pub use context_menu::{MenuKey, context_menu};
pub use dialog::{Dialog, dialog_panel, dialog_scrim};
pub use disclosure::disclosure;
pub use empty_state::empty_state;
pub use icon::{IconAssets, chrome_icon, icon};
pub use loading_state::{loading_inline, loading_state};
pub use menu::{MenuEvent, MenuHandler, entry_height_sum, menu_panel};
pub use popover::{floating_panel, popover};
pub use section_header::section_header;
pub use splitter::{SplitterDrag, splitter};
pub use tabs::{segmented, tab, tab_list};
pub use text_input::text_field;
pub use toast::{ToastEvent, ToastHandler, toast_stack};
pub use toolbar::{Edge, toolbar, toolbar_separator};
pub use tooltip::{Tip, WithTip, kbd, set_key_hints, with_key_hints};
pub use tree_item::{list_icon_item, list_item, tree, tree_item};

use crate::ui::theme::{self, Density, Elevation, Metrics, Palette, Scheme};
use gpui::{
    BoxShadow, Div, FontWeight, ParentElement, SharedString, StyleRefinement, Styled, actions, div,
    point, px, rgb, rgba,
};

// Focus traversal and dismissal used by several components; bound in
// `crate::ui::shortcuts::FIXED` (tab lists, trees, toasts, dialogs).
actions!(components, [FocusNext, FocusPrevious, Dismiss]);

/// A state the Component Gallery forces so it can be seen without a pointer or keyboard.
/// Screens always use `Look::Live`, where GPUI applies hover / pressed / focus itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Look {
    #[default]
    Live,
    Hover,
    Pressed,
    Focus,
}

// #87 design tokens. The scheme and density are chosen once per frame (from the settings
// and the window appearance) and read by every component, so a theme switch is one
// re-render. GPUI renders on the main thread only.
thread_local! {
    static ACTIVE_THEME: std::cell::Cell<(Scheme, Density)> =
        const { std::cell::Cell::new((Scheme::Light, Density::Comfortable)) };
}

/// Colour tokens of the active scheme.
pub fn tok() -> &'static Palette {
    ACTIVE_THEME.with(|t| t.get().0.palette())
}

/// Spacing and font-size tokens of the active density.
pub fn dims() -> Metrics {
    theme::metrics(ACTIVE_THEME.with(|t| t.get().1))
}

/// The scheme being drawn.
pub fn scheme() -> Scheme {
    ACTIVE_THEME.with(|t| t.get().0)
}

/// Select the scheme and density for the frame being rendered.
pub fn set_theme(scheme: Scheme, density: Density) {
    ACTIVE_THEME.with(|t| t.set((scheme, density)));
}

/// Shadow of a raised (PDF page) or floating (menu, palette, popover, toast) surface.
pub fn shadow_of(elevation: Elevation) -> Vec<BoxShadow> {
    let s = theme::shadow(scheme(), elevation);
    vec![BoxShadow {
        color: rgba(s.color_rgba).into(),
        offset: point(px(0.), px(s.offset_y)),
        blur_radius: px(s.blur),
        spread_radius: px(0.),
        inset: false,
    }]
}

/// A 2 px ring just inside the element's edge in `color` (focus: `accent`; on an accent
/// fill: `on_accent`). Drawn inside so it shows on transparent items (tabs, tree and list
/// items) and never changes layout.
pub fn ring(color: u32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: rgb(color).into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(2.),
        inset: true,
    }]
}

/// A 2 px ring outside an element whose own children paint its inside (text fields: the
/// error ring around the editor).
pub fn outer_ring(color: u32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: rgb(color).into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(2.),
        inset: false,
    }]
}

/// The keyboard focus indicator (WCAG 2.4.7): accent border and inner ring, 3:1 on every
/// surface it is drawn on (`accent on surface` in `theme::PAIRINGS`).
pub fn focus_style(style: StyleRefinement) -> StyleRefinement {
    style
        .border_color(rgb(tok().accent))
        .shadow(ring(tok().accent))
}

/// The focus indicator on an accent fill (primary buttons): an inner `on_accent` ring.
pub fn focus_on_accent_style(style: StyleRefinement) -> StyleRefinement {
    style.shadow(ring(tok().on_accent))
}

/// Secondary explanatory text.
pub fn hint(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(dims().font_small))
        .text_color(rgb(tok().muted))
        .child(text.into())
}

/// A paragraph line of a report.
pub fn line(text: impl Into<SharedString>) -> Div {
    div().mb_2().child(text.into())
}

/// Title text of a card, pane or dialog.
pub fn title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(dims().font_title))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}
