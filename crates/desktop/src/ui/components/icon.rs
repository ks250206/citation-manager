//! Icons: the vendored Lucide set (#87), tinted with a colour token.
use super::dims;
use crate::ui::icons::Icon;
use gpui::{AssetSource, Result, SharedString, Styled, Svg, px, rgb, svg};

/// The vendored SVG icons, compiled in and served to GPUI's `svg()` element.
pub struct IconAssets;

impl AssetSource for IconAssets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        Ok(crate::ui::icons::load(path).map(std::borrow::Cow::Borrowed))
    }
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(Icon::ALL
            .iter()
            .map(|i| i.path())
            .filter(|p| p.starts_with(path))
            .map(SharedString::from)
            .collect())
    }
}

/// An icon next to text (rows, buttons, menus), tinted with `color` (an opaque token) and
/// sized for the active density (`Metrics::icon`).
pub fn icon(which: Icon, color: u32) -> Svg {
    sized(which, color, dims().icon)
}

/// A stand-alone icon in the shell chrome: navigation, toolbars and tabs (#105 §8,
/// `Metrics::chrome_icon`).
pub fn chrome_icon(which: Icon, color: u32) -> Svg {
    sized(which, color, dims().chrome_icon)
}

fn sized(which: Icon, color: u32, edge: f32) -> Svg {
    svg()
        .path(which.path())
        .flex_none()
        .size(px(edge))
        .text_color(rgb(color))
}
