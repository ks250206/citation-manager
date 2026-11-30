//! #89 Badges: a short status word beside a row's or a heading's text ("Draft", "Conflict",
//! a count). Tokens only, so they follow Light / Dark and the density's caption size. A
//! badge that opens something is wrapped by the caller (an `id` and a click handler).
use super::{dims, tok};
use crate::ui::theme::RADIUS;
use gpui::{Div, FontWeight, ParentElement, SharedString, Styled, div, px, rgb};

/// The badge's meaning, which decides its colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Accent,
    /// Needs attention (unsaved edits).
    Warn,
    /// Must be resolved (a conflict).
    Danger,
}

pub fn badge(label: impl Into<SharedString>, tone: Tone) -> Div {
    let t = tok();
    let (bg, fg) = match tone {
        Tone::Neutral => (t.surface_alt, t.muted),
        Tone::Accent => (t.accent_soft, t.accent_text),
        Tone::Warn => (t.warn_bg, t.warn_text),
        Tone::Danger => (t.danger_soft, t.danger),
    };
    div()
        .flex_none()
        .px_1()
        .rounded(px(RADIUS.sm))
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .text_size(px(dims().font_caption))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .child(label.into())
}
