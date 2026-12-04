//! Desktop views depend only on the replaceable protocol client.
/// #84 actions on several selected papers, sent one request at a time.
pub mod bulk;
/// #97 (M6-14) quick copy of citations: labels and reply binding (framework-free).
pub mod citation;
/// #84 library table columns, header sorting and cell text.
pub mod columns;
pub mod commands;
pub mod deep_links;
/// #109 (M6-19) direct manipulation: drag payloads, drop resolution and the drag's life.
pub mod dnd;
/// #86 Opt-in frame-time/span recorder (disabled unless `CM_FRAME_TIMING` is set).
pub mod frame_timing;
pub mod keymap;
/// #84 popup menus (row context menu, Import, settings) and their keyboard navigation.
pub mod menu;
pub mod palette;
pub mod pdf_viewer;
#[cfg(any(
    test,
    all(feature = "native-gpui", any(target_os = "macos", target_os = "linux"))
))]
mod request_policy;
pub mod search;
pub mod service_client;
/// #105 Application Shell contract: object IDs, tabs, history, restore and pane layout.
pub mod shell;
/// #96 (M6-13) smart collections: saved searches, without GPUI.
pub mod smart;
#[cfg(all(
    feature = "native-gpui",
    not(any(target_os = "macos", target_os = "linux"))
))]
compile_error!("native-gpui supports macOS and Linux; use the default contract lane elsewhere");
#[cfg(all(feature = "native-gpui", any(target_os = "macos", target_os = "linux")))]
mod native;
#[cfg(all(feature = "native-gpui", any(target_os = "macos", target_os = "linux")))]
pub use native::run;
/// #88 Component Gallery (dev binary `component-gallery`).
#[cfg(all(feature = "native-gpui", any(target_os = "macos", target_os = "linux")))]
pub mod gallery;

pub mod annotations;
pub mod api_settings;
pub mod attachments;
pub mod details;
/// #89 per-paper editing drafts, conflicts with newer stored versions, and their file.
pub mod drafts;
pub mod import_dialogs;
/// #108 the Inspector: sections, inline editing and the summary of a multiple selection.
pub mod inspector;
pub mod library;
/// #93 list forms (table, compact rows, cards), column layout, pane drag and keyset prefetch.
pub mod list_layout;
/// #20 Save Current PDF: request/status logic shared by the native host and tests.
pub mod pdf_export;
pub mod settings;
/// #87 design tokens (colour, spacing, radius, font size, shadow), contrast checks and icons.
pub mod ui;
/// #92 Universal Add: classify a paste or drop, route it, and settle its preview.
pub mod universal_add;
/// #110 (M6-20) opt-in visual regression capture mode (disabled unless `CM_VISUAL_SCENE` is
/// set): scene steps through the app's own key and command paths, then a ready file.
pub mod visual;
