//! Buttons: secondary (default), primary (the main action of a screen), danger and ghost
//! (toolbar icons), with an optional leading icon, a trailing icon (menu chevrons) and a
//! selected state for toggles and buttons whose menu is open.
use super::{Look, Tip, WithTip, dims, focus_on_accent_style, focus_style, icon, ring, tok};
use crate::ui::icons::{self, Icon};
use crate::ui::theme::RADIUS;
use gpui::{
    Div, ElementId, InteractiveElement, ParentElement, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Toggled, div, prelude::FluentBuilder, px, rgb,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Variant {
    #[default]
    Secondary,
    Primary,
    Danger,
    /// No border or fill until hovered: icon buttons in toolbars.
    Ghost,
}

impl Variant {
    pub const ALL: [Variant; 4] = [
        Variant::Primary,
        Variant::Secondary,
        Variant::Danger,
        Variant::Ghost,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Variant::Primary => "Primary",
            Variant::Secondary => "Secondary",
            Variant::Danger => "Danger",
            Variant::Ghost => "Ghost",
        }
    }
}

/// Colours of one variant in one state: background, border, text, hover and pressed fills.
struct Colors {
    bg: u32,
    border: u32,
    text: u32,
    hover: u32,
    pressed: u32,
}

fn colors(variant: Variant, enabled: bool, selected: bool) -> Colors {
    let t = tok();
    if !enabled {
        return Colors {
            bg: if variant == Variant::Ghost {
                t.surface
            } else {
                t.disabled_bg
            },
            border: if variant == Variant::Ghost {
                t.surface
            } else {
                t.disabled_border
            },
            text: t.disabled_text,
            hover: 0,
            pressed: 0,
        };
    }
    match (variant, selected) {
        (Variant::Primary, false) => Colors {
            bg: t.accent,
            border: t.accent,
            text: t.on_accent,
            hover: t.accent_hover,
            pressed: t.accent_pressed,
        },
        (Variant::Primary, true) => Colors {
            bg: t.accent_pressed,
            border: t.accent_pressed,
            text: t.on_accent,
            hover: t.accent_pressed,
            pressed: t.accent_pressed,
        },
        (Variant::Secondary, false) => Colors {
            bg: t.surface,
            border: t.button_border,
            text: t.accent_text,
            hover: t.button_hover,
            pressed: t.accent_soft,
        },
        (Variant::Danger, false) => Colors {
            bg: t.surface,
            border: t.danger_border,
            text: t.danger,
            hover: t.danger_soft,
            pressed: t.danger_soft,
        },
        (Variant::Ghost, false) => Colors {
            bg: t.surface,
            border: t.surface,
            text: t.accent_text,
            hover: t.button_hover,
            pressed: t.accent_soft,
        },
        (Variant::Secondary | Variant::Ghost, true) => Colors {
            bg: t.accent_soft,
            border: t.button_border,
            text: t.accent_text,
            hover: t.accent_soft,
            pressed: t.accent_soft,
        },
        (Variant::Danger, true) => Colors {
            bg: t.danger_soft,
            border: t.danger_border,
            text: t.danger,
            hover: t.danger_soft,
            pressed: t.danger_soft,
        },
    }
}

/// A button under construction; [`Button::build`] returns the element so the caller adds
/// `on_click` (and layout tweaks such as `flex_none`).
#[derive(Debug, Clone)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    aria_label: Option<SharedString>,
    icon: Option<Icon>,
    trailing: Option<Icon>,
    variant: Variant,
    enabled: bool,
    selected: bool,
    toggle: Option<bool>,
    look: Look,
    tip: Option<Tip>,
    /// #107 a disabled button that says why stays a tab stop (see [`Button::reason`]).
    reason: bool,
}

impl gpui::prelude::FluentBuilder for Button {}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        let label: SharedString = label.into();
        Self {
            id: id.into(),
            label: (!label.is_empty()).then_some(label),
            aria_label: None,
            icon: None,
            trailing: None,
            variant: Variant::Secondary,
            enabled: true,
            selected: false,
            toggle: None,
            look: Look::Live,
            tip: None,
            reason: false,
        }
    }
    /// An icon-only button; `name` is what assistive technology and the tooltip say.
    pub fn icon_only(id: impl Into<ElementId>, which: Icon, name: impl Into<SharedString>) -> Self {
        let name: SharedString = name.into();
        let mut b = Self::new(id, "");
        b.icon = Some(which);
        b.aria_label = Some(name.clone());
        b.tip = Some(Tip::text(name));
        b
    }
    pub fn icon(mut self, which: Icon) -> Self {
        self.icon = Some(which);
        self
    }
    /// A trailing icon, e.g. the chevron of a button that opens a menu.
    pub fn trailing(mut self, which: Icon) -> Self {
        self.trailing = Some(which);
        self
    }
    pub fn variant(mut self, variant: Variant) -> Self {
        self.variant = variant;
        self
    }
    pub fn primary(self) -> Self {
        self.variant(Variant::Primary)
    }
    pub fn danger(self) -> Self {
        self.variant(Variant::Danger)
    }
    pub fn ghost(self) -> Self {
        self.variant(Variant::Ghost)
    }
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    /// Shown pressed: the menu it opens is open, or the screen it names is shown.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// A toggle button: drawn selected when on and announced as pressed / not pressed.
    pub fn toggle(mut self, on: bool) -> Self {
        self.toggle = Some(on);
        self.selected = on;
        self
    }
    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }
    pub fn tip(mut self, tip: Tip) -> Self {
        self.tip = Some(tip);
        self
    }
    /// #107 a disabled action that explains itself: it stays a tab stop with a focus ring,
    /// so a keyboard user can reach it, and its tooltip (and accessible description, from
    /// `tip`) carries the reason. It still looks disabled and has no hover feedback; the
    /// host reports the reason when it is activated instead of running anything.
    pub fn reason(mut self, explained: bool) -> Self {
        self.reason = explained;
        self
    }
    pub fn aria_label(mut self, name: impl Into<SharedString>) -> Self {
        self.aria_label = Some(name.into());
        self
    }

    pub fn build(self) -> Stateful<Div> {
        let c = colors(self.variant, self.enabled, self.selected);
        let m = dims();
        let enabled = self.enabled;
        let on_accent = self.variant == Variant::Primary;
        let name = self
            .aria_label
            .clone()
            .or_else(|| self.label.clone())
            .unwrap_or_default();
        let (bg, hover, pressed) = (c.bg, c.hover, c.pressed);
        let bg = match self.look {
            Look::Hover if enabled => hover,
            Look::Pressed if enabled => pressed,
            _ => bg,
        };
        let el = div()
            .id(self.id)
            .flex()
            .items_center()
            .gap_1()
            .px(px(if self.label.is_some() {
                m.control_px
            } else {
                m.control_py + 4.
            }))
            .py(px(m.control_py))
            .rounded(px(RADIUS.md))
            .border_1()
            .whitespace_nowrap()
            .border_color(rgb(c.border))
            .bg(rgb(bg))
            .text_color(rgb(c.text))
            .role(Role::Button)
            .aria_label(name)
            .when_some(self.toggle, |el, on| {
                el.aria_toggled(if on { Toggled::True } else { Toggled::False })
            })
            // Disabled buttons look inert, show no pointer and are not tab stops — unless
            // they explain themselves (#107), which keeps them reachable by keyboard.
            .when(enabled || self.reason, |el| {
                el.tab_index(0).focus_visible(if on_accent && enabled {
                    focus_on_accent_style
                } else {
                    focus_style
                })
            })
            .when(enabled, |el| {
                el.cursor_pointer()
                    .hover(move |s| s.bg(rgb(hover)))
                    .active(move |s| s.bg(rgb(pressed)))
            })
            .when(enabled && self.look == Look::Focus, |el| {
                if on_accent {
                    el.shadow(ring(tok().on_accent))
                } else {
                    el.border_color(rgb(tok().accent))
                        .shadow(ring(tok().accent))
                }
            })
            .when_some(self.icon, |el, which| el.child(icon(which, c.text)))
            .children(self.label)
            .when_some(self.trailing, |el, which| el.child(icon(which, c.text)));
        match self.tip {
            Some(tip) => el.tip(tip),
            None => el,
        }
    }
}

/// Secondary action.
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    Button::new(id, label).enabled(enabled).build()
}

/// Secondary action led by an icon (`label` may be empty for an icon-only button, which is
/// then named by its icon's tooltip text where the caller adds one).
pub fn icon_button(
    id: impl Into<ElementId>,
    which: Icon,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    Button::new(id, label).icon(which).enabled(enabled).build()
}

/// The main action of a screen.
pub fn primary_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    Button::new(id, label).primary().enabled(enabled).build()
}

/// A check box with its label: square / checked-square icon, announced as a check box.
pub fn checkbox(
    id: impl Into<ElementId>,
    on: bool,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let color = tok().muted;
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .py(px(dims().item_py))
        .rounded(px(RADIUS.md))
        .cursor_pointer()
        .overflow_hidden()
        .whitespace_nowrap()
        .role(Role::CheckBox)
        .aria_label(label.clone())
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .tab_index(0)
        .hover(|s| s.bg(rgb(tok().nav_hover)))
        .focus_visible(focus_style)
        .child(icon(icons::checkbox(on), color))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .child(label),
        )
}
