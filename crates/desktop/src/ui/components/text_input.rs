//! Text fields: the existing single-line editor (`native::text_input::TextInput`, adapted
//! from GPUI's example, with IME composition, #100) wrapped with a label, an error state and
//! message, and a hint. The editor itself is not changed here: it keeps owning focus, text,
//! selection and the IME; this adds what every form field around it needs.
use super::{Look, dims, icon, outer_ring, tok};
use crate::native::text_input::TextInput;
use crate::ui::icons::Icon;
use crate::ui::theme::RADIUS;
use gpui::{
    Div, Entity, FontWeight, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder, px, rgb,
};

pub struct TextField {
    input: Entity<TextInput>,
    label: Option<SharedString>,
    error: Option<SharedString>,
    hint: Option<SharedString>,
    look: Look,
}

/// A form field around `input`.
pub fn text_field(input: &Entity<TextInput>) -> TextField {
    TextField {
        input: input.clone(),
        label: None,
        error: None,
        hint: None,
        look: Look::Live,
    }
}

impl TextField {
    pub fn label(mut self, text: impl Into<SharedString>) -> Self {
        self.label = Some(text.into());
        self
    }
    /// Invalid value: a danger ring around the field and the message under it (an empty
    /// message draws only the ring, for fields in a row whose height must not change).
    pub fn error(mut self, message: Option<impl Into<SharedString>>) -> Self {
        self.error = message.map(Into::into);
        self
    }
    pub fn hint(mut self, text: impl Into<SharedString>) -> Self {
        self.hint = Some(text.into());
        self
    }
    /// Gallery only: draw the focus ring without keyboard focus.
    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }
    pub fn build(self) -> Div {
        let m = dims();
        let ring_color = match (&self.error, self.look) {
            (Some(_), _) => Some(tok().danger),
            (None, Look::Focus) => Some(tok().accent),
            _ => None,
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .min_w_0()
            .when_some(self.label, |el, label| {
                el.child(
                    div()
                        .text_size(px(m.font_small))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(tok().muted))
                        .child(label),
                )
            })
            .child(
                div()
                    .rounded(px(RADIUS.md))
                    .when_some(ring_color, |el, color| el.shadow(outer_ring(color)))
                    .child(self.input.into_any_element()),
            )
            .when_some(self.error.filter(|m| !m.is_empty()), |el, message| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_size(px(m.font_small))
                        .text_color(rgb(tok().danger))
                        .child(icon(Icon::TriangleAlert, tok().danger))
                        .child(message),
                )
            })
            .when_some(self.hint, |el, text| el.child(super::hint(text)))
    }
}
