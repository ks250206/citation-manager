//! #87 GPUI-free design system: tokens, contrast checks and the icon set; #88 the shortcut
//! table, the toast queue and (with `native-gpui`) the shared GPUI components.
#[cfg(all(feature = "native-gpui", any(target_os = "macos", target_os = "linux")))]
pub(crate) mod components;
pub mod icons;
pub mod shortcuts;
pub mod theme;
pub mod toast;
