//! #88 Component Gallery: every shared component (`ui::components`) in every state, one
//! screen per group, in Light and Dark and both densities. A development tool:
//!
//! ```text
//! cargo run -p cm-desktop --features native-gpui --bin component-gallery
//! cargo run -p cm-desktop --features native-gpui --bin component-gallery -- \
//!     --group menus --scheme dark --density compact --size 1280x900 --ready-file /tmp/ready
//! ```
//!
//! Rendering is reproducible for screenshots (`scripts/gallery_screenshots.py`, CI): fixed
//! window size at the screen origin, the app's font (`.SystemUIFont`, IBM Plex Sans on
//! Linux), no animation, no clock, and no state that depends on the pointer. Hover, pressed
//! and focus are drawn with `Look`, the same styling GPUI applies live; the controls also
//! work live (Tab / Shift+Tab move focus, buttons, tabs, the combobox, the splitter, toasts).
use crate::commands::{ids, pdf_ids, workbench_ids as wb};
use crate::menu::{Entry, Menu};
use crate::native::text_input::{self, TextInput};
use crate::ui::components::{
    self as c, Button, Crumb, Edge, Look, MenuEvent, MenuKey, SplitterDrag, Tip, ToastEvent,
    Variant, button::checkbox, dims, hint, tok,
};
use crate::ui::icons::Icon;
use crate::ui::theme::{self, Density, Scheme};
use crate::ui::toast::{Toast, ToastKind};
use gpui::{prelude::*, *};
use std::{path::PathBuf, rc::Rc};

/// One screen of the gallery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Buttons,
    Navigation,
    Menus,
    Inputs,
    Feedback,
    Layout,
}

impl Group {
    pub const ALL: [Group; 6] = [
        Group::Buttons,
        Group::Navigation,
        Group::Menus,
        Group::Inputs,
        Group::Feedback,
        Group::Layout,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Group::Buttons => "buttons",
            Group::Navigation => "navigation",
            Group::Menus => "menus",
            Group::Inputs => "inputs",
            Group::Feedback => "feedback",
            Group::Layout => "layout",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Group::Buttons => "Buttons & icons",
            Group::Navigation => "Navigation",
            Group::Menus => "Menus & tooltips",
            Group::Inputs => "Inputs",
            Group::Feedback => "Feedback",
            Group::Layout => "Layout",
        }
    }
    fn components(self) -> &'static str {
        match self {
            Group::Buttons => "button · icon · checkbox",
            Group::Navigation => {
                "tabs · tree_item · breadcrumb · section_header · disclosure · toolbar"
            }
            Group::Menus => "menu · context_menu · combobox · popover · tooltip",
            Group::Inputs => "text_input · combobox · filter_chip",
            Group::Feedback => "toast · badge · dialog · empty_state · loading_state",
            Group::Layout => "splitter · toolbar",
        }
    }
    pub fn parse(name: &str) -> Option<Group> {
        Group::ALL.into_iter().find(|g| g.name() == name)
    }
}

#[derive(Debug, Clone)]
pub struct Options {
    pub group: Group,
    pub scheme: Scheme,
    pub density: Density,
    pub width: f32,
    pub height: f32,
    /// Written once the first frame has been drawn (screenshot harness).
    pub ready_file: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            group: Group::Buttons,
            scheme: Scheme::Light,
            density: Density::Comfortable,
            width: 1280.,
            height: 900.,
            ready_file: None,
        }
    }
}

/// Parse `--group G --scheme light|dark --density compact|comfortable --size WxH
/// --ready-file PATH`.
pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args.into_iter();
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--group" => {
                let v = value()?;
                options.group = Group::parse(&v).ok_or_else(|| format!("unknown group {v}"))?;
            }
            "--scheme" => {
                options.scheme = match value()?.as_str() {
                    "light" => Scheme::Light,
                    "dark" => Scheme::Dark,
                    other => return Err(format!("unknown scheme {other}")),
                }
            }
            "--density" => {
                let v = value()?;
                options.density =
                    theme::parse_density(&v).ok_or_else(|| format!("unknown density {v}"))?;
            }
            "--size" => {
                let v = value()?;
                let (w, h) = v
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                    .ok_or_else(|| format!("--size wants WxH, got {v}"))?;
                options.width = w;
                options.height = h;
            }
            "--ready-file" => options.ready_file = Some(PathBuf::from(value()?)),
            "--help" | "-h" => {
                return Err(format!(
                    "usage: component-gallery [--group {}] [--scheme light|dark] [--density compact|comfortable] [--size WxH] [--ready-file PATH]",
                    Group::ALL.map(Group::name).join("|")
                ));
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(options)
}

actions!(gallery, [GalleryFocusNext, GalleryFocusPrevious]);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Choice {
    Any,
    Attached,
    None,
}

struct Gallery {
    group: Group,
    scheme: Scheme,
    density: Density,
    ready_file: Option<PathBuf>,
    drawn: bool,
    field_empty: Entity<TextInput>,
    field_value: Entity<TextInput>,
    field_focus: Entity<TextInput>,
    field_error: Entity<TextInput>,
    field_disabled: Entity<TextInput>,
    tab: usize,
    tree_selected: usize,
    choice: Choice,
    choice_menu: Option<Menu<Choice>>,
    menu_focus: FocusHandle,
    split: f32,
    toasts: Vec<Toast<()>>,
    clicks: usize,
    dialog_open: bool,
    dialog_focus: FocusHandle,
    /// The window's own focus, so Tab and the component keys have a key context to start from.
    root_focus: FocusHandle,
}

impl Gallery {
    fn new(options: Options, cx: &mut Context<Self>) -> Self {
        let input = |cx: &mut Context<Self>, placeholder: &str, text: &str, enabled: bool| {
            let text = text.to_owned();
            cx.new(|cx| {
                let mut i = TextInput::new(placeholder, cx);
                i.set_text(text, cx);
                i.enabled = enabled;
                i
            })
        };
        Self {
            group: options.group,
            scheme: options.scheme,
            density: options.density,
            ready_file: options.ready_file,
            drawn: false,
            field_empty: input(cx, "Author", "", true),
            field_value: input(cx, "Title", "Attention Is All You Need", true),
            field_focus: input(cx, "DOI", "10.48550/arXiv.1706.03762", true),
            field_error: input(cx, "From year", "20x4", true),
            field_disabled: input(cx, "Journal", "Locked while saving", false),
            tab: 0,
            tree_selected: 1,
            choice: Choice::Any,
            choice_menu: None,
            menu_focus: cx.focus_handle(),
            split: 260.,
            toasts: sample_toasts(),
            clicks: 0,
            dialog_open: false,
            dialog_focus: cx.focus_handle(),
            root_focus: cx.focus_handle(),
        }
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let groups = c::segmented("gallery-groups", "Component groups").children(
            Group::ALL.into_iter().map(|g| {
                c::tab(("group", g as usize), g.title(), g == self.group)
                    .build()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.group = g;
                        cx.notify();
                    }))
            }),
        );
        c::toolbar("gallery-header", "Component Gallery", Edge::Top)
            .child(c::title("Component Gallery"))
            .child(groups)
            .child(div().flex_1())
            .child(
                Button::new("scheme", self.scheme_name())
                    .icon(Icon::CircleDot)
                    .tip(Tip::command(wb::CYCLE_THEME))
                    .build()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.scheme = match this.scheme {
                            Scheme::Light => Scheme::Dark,
                            Scheme::Dark => Scheme::Light,
                        };
                        cx.notify();
                    })),
            )
            .child(
                Button::new("density", self.density.label())
                    .tip(Tip::command(wb::TOGGLE_DENSITY))
                    .build()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.density = theme::other_density(this.density);
                        cx.notify();
                    })),
            )
    }

    fn scheme_name(&self) -> &'static str {
        match self.scheme {
            Scheme::Light => "Light",
            Scheme::Dark => "Dark",
        }
    }

    fn buttons(&self, cx: &mut Context<Self>) -> Div {
        let mut rows = div().flex().flex_col().gap_3();
        rows = rows.child(state_header(&[
            "Normal", "Hover", "Pressed", "Selected", "Disabled", "Focus",
        ]));
        for variant in Variant::ALL {
            let b = |state: &str| {
                Button::new(
                    SharedString::from(format!("{}-{state}", variant.name())),
                    variant.name(),
                )
                .icon(Icon::Plus)
                .variant(variant)
            };
            rows = rows.child(specimen_row(
                variant.name(),
                vec![
                    b("n")
                        .build()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.clicks += 1;
                            cx.notify();
                        }))
                        .into_any_element(),
                    b("h").look(Look::Hover).build().into_any_element(),
                    b("p").look(Look::Pressed).build().into_any_element(),
                    b("s").selected(true).build().into_any_element(),
                    b("d").enabled(false).build().into_any_element(),
                    b("f").look(Look::Focus).build().into_any_element(),
                ],
            ));
        }
        let icon_only = |id: &'static str, which, look, enabled| {
            Button::icon_only(id, which, "Reload library")
                .ghost()
                .look(look)
                .enabled(enabled)
                .tip(Tip::command(wb::RELOAD))
                .build()
                .into_any_element()
        };
        rows = rows.child(specimen_row(
            "Icon only",
            vec![
                icon_only("io-n", Icon::Refresh, Look::Live, true),
                icon_only("io-h", Icon::Refresh, Look::Hover, true),
                icon_only("io-p", Icon::Refresh, Look::Pressed, true),
                Button::icon_only("io-s", Icon::Settings, "Settings")
                    .selected(true)
                    .trailing(Icon::ChevronDown)
                    .build()
                    .into_any_element(),
                icon_only("io-d", Icon::Refresh, Look::Live, false),
                icon_only("io-f", Icon::Refresh, Look::Focus, true),
            ],
        ));
        rows = rows.child(specimen_row(
            "Check box",
            vec![
                checkbox("cb-off", false, "Year").into_any_element(),
                checkbox("cb-hover", false, "Journal")
                    .bg(rgb(tok().nav_hover))
                    .into_any_element(),
                div().into_any_element(),
                checkbox("cb-on", true, "Authors").into_any_element(),
                div().into_any_element(),
                checkbox("cb-focus", true, "Title")
                    .shadow(c::ring(tok().accent))
                    .into_any_element(),
            ],
        ));
        rows = rows.child(div().h(px(8.)));
        rows = rows.child(label(
            "icon (Metrics::icon) and chrome_icon (Metrics::chrome_icon)",
        ));
        rows.child(
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .children(Icon::ALL.iter().map(|&which| {
                    div()
                        .w(px(150.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(c::icon(which, tok().text))
                        .child(c::chrome_icon(which, tok().accent_text))
                        .child(hint(which.name()))
                })),
        )
        .child(hint(format!(
            "Live: click the Normal buttons (clicked {} times); Tab / Shift+Tab move the focus ring; Enter or Space presses the focused button.",
            self.clicks
        )))
    }

    fn navigation(&self, cx: &mut Context<Self>) -> Div {
        let tabs = |look_on: Option<(usize, Look)>, selected: usize, prefix: &'static str| {
            c::tab_list(SharedString::from(format!("{prefix}-list")), "Details").children(
                ["Info", "Notes", "PDF"]
                    .into_iter()
                    .enumerate()
                    .map(move |(i, name)| {
                        let look = match look_on {
                            Some((at, look)) if at == i => look,
                            _ => Look::Live,
                        };
                        c::tab((prefix, i), name, i == selected).look(look).build()
                    }),
            )
        };
        let live_tabs = c::segmented("live-tabs", "Screens").children(
            ["Library", "Import review", "PDFs"]
                .into_iter()
                .enumerate()
                .map(|(i, name)| {
                    c::tab(("live-tab", i), name, i == self.tab)
                        .icon(match i {
                            0 => Icon::Library,
                            1 => Icon::FileText,
                            _ => Icon::Folder,
                        })
                        .build()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.tab = i;
                            cx.notify();
                        }))
                }),
        );
        let tree_rows = [
            ("All papers", Icon::Library, 0usize, None),
            ("Reading list", Icon::Folder, 0, Some(true)),
            ("Transformers", Icon::Folder, 1, Some(false)),
            ("Thesis", Icon::Folder, 1, None),
            ("Trash", Icon::Trash, 0, None),
        ];
        let tree = c::tree("gallery-tree", "Collections")
            .w(px(260.))
            .p_2()
            .flex()
            .flex_col()
            .gap(px(2.))
            .bg(rgb(tok().sidebar))
            .rounded(px(theme::RADIUS.md))
            .child(c::section_header("COLLECTIONS"))
            .children(tree_rows.into_iter().enumerate().map(
                |(i, (name, which, depth, expanded))| {
                    c::tree_item(
                        ("tree", i),
                        which,
                        name,
                        i == self.tree_selected,
                        depth,
                        expanded,
                    )
                    .look(match i {
                        3 => Look::Hover,
                        4 => Look::Focus,
                        _ => Look::Live,
                    })
                    .build()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tree_selected = i;
                        cx.notify();
                    }))
                },
            ));
        let crumbs = c::breadcrumb(
            "crumbs",
            vec![
                Crumb::new("Library")
                    .icon(Icon::Library)
                    .on_click(|_, _, _| {}),
                Crumb::new("Reading list").on_click(|_, _, _| {}),
                Crumb::new("Transformers"),
            ],
        );
        let bar = c::toolbar("nav-toolbar", "Context toolbar", Edge::Top)
            .rounded(px(theme::RADIUS.md))
            .border_1()
            .child(crumbs)
            .child(div().flex_1())
            .child(hint("1 selected"))
            .child(c::toolbar_separator())
            .child(
                Button::new("tb-open", "Open")
                    .tip(Tip::command(ids::OPEN))
                    .build(),
            )
            .child(
                Button::new("tb-cite", "Cite")
                    .tip(Tip::command(ids::COPY))
                    .build(),
            )
            .child(
                Button::icon_only("tb-trash", Icon::Trash, "Move to Trash")
                    .ghost()
                    .tip(Tip::command(wb::TRASH))
                    .build(),
            );
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(label("tabs: segmented (live: click or ←/→ when focused)"))
            .child(div().flex().child(live_tabs))
            .child(
                div()
                    .flex()
                    .gap_6()
                    .child(cell(label("Selected (Info) + normal")).child(tabs(None, 0, "t-n")))
                    .child(cell(label("Hover (Notes)")).child(tabs(Some((1, Look::Hover)), 0, "t-h")))
                    .child(cell(label("Focus (PDF)")).child(tabs(Some((2, Look::Focus)), 0, "t-f"))),
            )
            .child(label("toolbar · breadcrumb (ancestors are links; the last item is current)"))
            .child(bar)
            .child(
                div()
                    .flex()
                    .gap_6()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(label(
                                "section_header · tree_item (selected, expanded, collapsed, hover, focus)",
                            ))
                            .child(tree),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .w(px(260.))
                            .child(label("list items (navigation, choices)"))
                            .child(c::list_icon_item("li-1", Icon::Library, "All papers", true))
                            .child(c::list_icon_item("li-2", Icon::Trash, "Trash", false))
                            .child(c::list_item("li-3", "match all", false))
                            .child(
                                c::list_item("li-4", "Hover", false).bg(rgb(tok().nav_hover)),
                            )
                            .child(
                                c::list_item("li-5", "Focus", false)
                                    .shadow(c::ring(tok().accent)),
                            ),
                    )
                    // #108 the Inspector's collapsible section headings.
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .w(px(300.))
                            .child(label("disclosure (open + count, closed, hover, focus)"))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .bg(rgb(tok().surface))
                                    .rounded(px(theme::RADIUS.md))
                                    .border_1()
                                    .border_color(rgb(tok().border))
                                    .child(c::disclosure("dc-1", "Attachments", true).count("2").build())
                                    .child(c::disclosure("dc-2", "Abstract", false).build())
                                    .child(
                                        c::disclosure("dc-3", "Tags", true)
                                            .count("3")
                                            .look(Look::Hover)
                                            .build(),
                                    )
                                    .child(
                                        c::disclosure("dc-4", "Notes & annotations", false)
                                            .count("12")
                                            .look(Look::Focus)
                                            .build(),
                                    ),
                            ),
                    ),
            )
    }

    fn menus(&self, cx: &mut Context<Self>) -> Div {
        let entries = sample_menu();
        let sub = match &entries[3] {
            Entry::Submenu { entries, .. } => entries.clone(),
            _ => vec![],
        };
        let open = self.choice_menu.is_some();
        let tips = [
            Tip::command(ids::SAVE),
            Tip::command(ids::PALETTE),
            Tip::command(wb::TRASH),
            Tip::command(pdf_ids::NEXT_PAGE),
        ];
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(label(
                "menu / context_menu: highlighted row (hover or ↑↓), checked, shortcut, disabled, separator, note, open submenu",
            ))
            .child(
                div()
                    .flex()
                    .items_start()
                    .child(c::menu_panel(&entries, 3, None, None))
                    .child(
                        div()
                            .mt(px(c::entry_height_sum(&entries[..3])))
                            .child(c::menu_panel(&sub, 1, Some(3), None)),
                    ),
            )
            .child(label("combobox: closed, open, disabled, error (live: click the first one)"))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        c::combobox("cb-live", "PDF", choice_name(self.choice), open, true)
                            .build()
                            .on_click(cx.listener(|this, e: &ClickEvent, window, cx| {
                                let mut menu = Menu::new(choice_entries(this.choice));
                                menu.index = [Choice::Any, Choice::Attached, Choice::None]
                                    .iter()
                                    .position(|c| *c == this.choice)
                                    .unwrap_or(0);
                                this.choice_menu = Some(menu);
                                let _ = e;
                                let focus = this.menu_focus.clone();
                                window.defer(cx, move |w, cx| focus.focus(w, cx));
                                cx.notify();
                            })),
                    )
                    .child(c::combobox("cb-open", "Format", "BibTeX", true, true).build())
                    .child(c::combobox("cb-off", "Scope", "Selected", false, false).build())
                    .child(
                        c::combobox("cb-err", "Collection", "(deleted)", false, true)
                            .error(true)
                            .build(),
                    )
                    .child(
                        c::combobox("cb-focus", "Theme", "System", false, true)
                            .look(Look::Focus)
                            .build(),
                    ),
            )
            .child(label(
                "tooltip: the command's title, description and shortcut, read from the keymap (none is written by hand)",
            ))
            .child(
                div().flex().flex_wrap().gap_3().children(
                    tips.iter()
                        .map(|t| c::tooltip::tooltip_card(&t.resolved()).w(px(300.))),
                ),
            )
            .child(label("popover (floating panel)"))
            .child(
                c::floating_panel()
                    .w(px(300.))
                    .p_3()
                    .gap_2()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Note"))
                    .child(hint("Popovers float above the content with the Floating shadow."))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .child(c::primary_button("pop-ok", "Done", true)),
                    ),
            )
    }

    fn inputs(&self, cx: &mut Context<Self>) -> Div {
        let _ = cx;
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(label(
                "text_input: wraps the existing IME-capable editor (#100) with label, error and hint",
            ))
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(
                        div().w(px(260.)).child(
                            c::text_field(&self.field_empty)
                                .label("Empty")
                                .hint("Placeholder shown until typed")
                                .build(),
                        ),
                    )
                    .child(
                        div().w(px(260.)).child(
                            c::text_field(&self.field_value)
                                .label("With value")
                                .build(),
                        ),
                    )
                    .child(
                        div().w(px(260.)).child(
                            c::text_field(&self.field_focus)
                                .label("Focus")
                                .look(Look::Focus)
                                .build(),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(
                        div().w(px(260.)).child(
                            c::text_field(&self.field_error)
                                .label("Error")
                                .error(Some("Year filters require numbers"))
                                .build(),
                        ),
                    )
                    .child(
                        div().w(px(260.)).child(
                            c::text_field(&self.field_disabled)
                                .label("Disabled")
                                .build(),
                        ),
                    ),
            )
            .child(label("combobox next to fields"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(260.)).child(c::text_field(&self.field_empty).build()))
                    .child(c::combobox("cb-type", "Type", "Article", false, true).build())
                    .child(c::primary_button("in-search", "Search", true)),
            )
            .child(label("filter_chip (#90): normal, focus; the label edits it, × removes it"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(c::filter_chip("chip-year", "2020–2024").build(|_, _, _| {}, |_, _, _| {}))
                    .child(c::filter_chip("chip-pdf", "Has PDF").build(|_, _, _| {}, |_, _, _| {}))
                    .child(
                        c::filter_chip("chip-tag", "#battery")
                            .look(Look::Focus)
                            .build(|_, _, _| {}, |_, _, _| {}),
                    ),
            )
    }

    fn feedback(&self, cx: &mut Context<Self>) -> Div {
        let on_toast: c::ToastHandler = Rc::new(cx.listener(|this, e: &ToastEvent, _, cx| {
            let id = match *e {
                ToastEvent::Undo(id) | ToastEvent::Dismiss(id) => id,
            };
            this.toasts.retain(|t| t.id != id);
            cx.notify();
        }));
        let dialog = c::Dialog::new("dialog", "Delete collection “Thesis”?")
            .width(px(420.))
            .body(hint(
                "Papers stay in the library; only the collection and its memberships go.",
            ))
            .action(Button::new("dlg-cancel", "Cancel").build())
            .action(Button::new("dlg-delete", "Delete").danger().build())
            .panel();
        div()
            .flex()
            .gap_6()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(label(
                        "toast: success, info with Undo, error (live: Undo and Close remove it)",
                    ))
                    .child(
                        div().flex().flex_col().gap_2().children(
                            self.toasts
                                .iter()
                                .map(|t| c::toast::toast_card(t, Some(on_toast.clone()))),
                        ),
                    )
                    .child(label(
                        "badge: neutral, accent, warn (a draft), danger (a conflict)",
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(c::badge("3 papers", c::Tone::Neutral))
                            .child(c::badge("New", c::Tone::Accent))
                            .child(c::badge("Draft", c::Tone::Warn))
                            .child(c::badge("Conflict", c::Tone::Danger)),
                    )
                    .child(label(
                        "dialog (live: open it; Esc or a click outside closes it)",
                    ))
                    .child(dialog)
                    .child(
                        div().flex().child(
                            Button::new("dlg-open", "Open dialog")
                                .build()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.dialog_open = true;
                                    let focus = this.dialog_focus.clone();
                                    window.defer(cx, move |w, cx| focus.focus(w, cx));
                                    cx.notify();
                                })),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .w(px(420.))
                    .child(label("empty_state"))
                    .child(card(
                        c::empty_state("empty", Icon::Library, "No matching papers")
                            .hint("Add papers with Add, or clear filters.")
                            .action(c::button("empty-clear", "Clear filters", true))
                            .build(),
                    ))
                    .child(label("empty_state (error)"))
                    .child(card(
                        c::empty_state("error", Icon::TriangleAlert, "Library query failed")
                            .hint("The daemon is not running. Retry, or Reload.")
                            .error(true)
                            .action(c::button("error-retry", "Retry", true))
                            .build(),
                    ))
                    .child(label("loading_state"))
                    .child(card(c::loading_state("loading", "Loading library…")))
                    .child(card(div().p_3().child(c::loading_inline("Searching…")))),
            )
    }

    fn layout(&self, cx: &mut Context<Self>) -> Div {
        let step: c::splitter::StepHandler = Rc::new(cx.listener(|this, delta: &f32, _, cx| {
            this.split = (this.split + delta).clamp(160., 520.);
            cx.notify();
        }));
        let pane = |text: &'static str| {
            div()
                .h_full()
                .p_3()
                .bg(rgb(tok().surface))
                .child(hint(text))
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(label("splitter: normal, hover / dragging, focus"))
            .child(
                div().flex().gap_6().children(
                    [
                        ("normal", Look::Live),
                        ("hover", Look::Hover),
                        ("focus", Look::Focus),
                    ]
                    .into_iter()
                    .map(|(name, look)| {
                        div()
                            .h(px(60.))
                            .w(px(120.))
                            .flex()
                            .justify_center()
                            .rounded(px(theme::RADIUS.md))
                            .bg(rgb(tok().surface))
                            .border_1()
                            .border_color(rgb(tok().border))
                            .child(c::splitter(name, None, look))
                    }),
                ),
            )
            .child(label(format!(
                "Live: drag the handle, or focus it (Tab) and press ←/→ ({} px)",
                self.split as i32
            )))
            .child(
                div()
                    .id("split-demo")
                    .h(px(220.))
                    .flex()
                    .rounded(px(theme::RADIUS.md))
                    .border_1()
                    .border_color(rgb(tok().border))
                    .overflow_hidden()
                    .on_drag_move(cx.listener(|this, e: &DragMoveEvent<SplitterDrag>, _, cx| {
                        let x = e.event.position.x - e.bounds.origin.x;
                        this.split = f32::from(x).clamp(160., 520.);
                        cx.notify();
                    }))
                    .child(pane("Navigation").w(px(self.split)).flex_none())
                    .child(c::splitter("Navigation width", Some(step), Look::Live))
                    .child(pane("Main pane").flex_1()),
            )
            .child(label(
                "toolbar: header (top) and footer (bottom), Metrics::toolbar_height",
            ))
            .child(
                c::toolbar("tb-top", "Header", Edge::Top)
                    .border_1()
                    .child(c::title("Citation Manager"))
                    .child(div().flex_1())
                    .child(
                        Button::new("tb-add", "Add")
                            .icon(Icon::Plus)
                            .primary()
                            .tip(Tip::command(ids::ADD_MENU))
                            .build(),
                    )
                    .child(
                        Button::icon_only("tb-reload", Icon::Refresh, "Reload library")
                            .tip(Tip::command(wb::RELOAD))
                            .build(),
                    ),
            )
            .child(
                c::toolbar("tb-bottom", "Table footer", Edge::Bottom)
                    .border_1()
                    .child(hint("24 papers · 1 selected · Title ↑").flex_1())
                    .child(c::button("tb-prev", "‹ Previous", false))
                    .child(c::button("tb-next", "Next ›", true)),
            )
    }

    fn choice_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.choice_menu.as_ref()?;
        let on_key = cx.listener(|this, key: &MenuKey, window, cx| {
            let Some(menu) = this.choice_menu.as_mut() else {
                return;
            };
            let outcome = match key {
                MenuKey::Next => {
                    menu.step(1);
                    None
                }
                MenuKey::Previous => {
                    menu.step(-1);
                    None
                }
                MenuKey::Confirm => Some(menu.confirm()),
                MenuKey::Close | MenuKey::Dismiss => Some(crate::menu::Outcome::Closed),
                MenuKey::OpenSubmenu | MenuKey::CloseSubmenu => None,
            };
            this.choice_outcome(outcome, window, cx);
        });
        let on_event = cx.listener(|this, e: &MenuEvent, window, cx| {
            let Some(menu) = this.choice_menu.as_mut() else {
                return;
            };
            match *e {
                MenuEvent::Hover { top, sub } => {
                    menu.hover(top, sub);
                    cx.notify();
                }
                MenuEvent::Activate { top, sub } => {
                    let outcome = menu.activate(top, sub);
                    this.choice_outcome(Some(outcome), window, cx);
                }
            }
        });
        Some(c::context_menu(
            menu,
            point(px(32.), px(330.)),
            &self.menu_focus,
            Rc::new(on_key),
            Rc::new(on_event),
        ))
    }

    fn choice_outcome(
        &mut self,
        outcome: Option<crate::menu::Outcome<Choice>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            Some(crate::menu::Outcome::Run(choice)) => {
                self.choice = choice;
                self.choice_menu = None;
            }
            Some(crate::menu::Outcome::Closed) => self.choice_menu = None,
            _ => {}
        }
        cx.notify();
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        c::set_theme(self.scheme, self.density);
        if !self.drawn {
            self.drawn = true;
            if let Some(path) = self.ready_file.clone() {
                // Two frames: the first lays out and loads fonts and icons, the second is
                // the one the screenshot harness should see.
                window.on_next_frame(move |window, _| {
                    window.on_next_frame(move |_, _| {
                        let _ = std::fs::write(&path, b"ready\n");
                    });
                    window.refresh();
                });
            }
        }
        let body = match self.group {
            Group::Buttons => self.buttons(cx),
            Group::Navigation => self.navigation(cx),
            Group::Menus => self.menus(cx),
            Group::Inputs => self.inputs(cx),
            Group::Feedback => self.feedback(cx),
            Group::Layout => self.layout(cx),
        };
        let overlay = self.choice_overlay(cx);
        let modal = self.dialog_open.then(|| {
            let close = cx.listener(|this, _: &(), _, cx| {
                this.dialog_open = false;
                cx.notify();
            });
            let close = Rc::new(close);
            let (a, b) = (close.clone(), close.clone());
            c::Dialog::new("live-dialog", "Discard unsaved edits?")
                .body(hint(
                    "The form returns to the stored values. This cannot be undone.",
                ))
                .action(
                    Button::new("live-cancel", "Keep editing")
                        .build()
                        .on_click(move |_, w, cx| a(&(), w, cx)),
                )
                .action(
                    Button::new("live-discard", "Discard")
                        .danger()
                        .build()
                        .on_click(move |_, w, cx| b(&(), w, cx)),
                )
                .focus(&self.dialog_focus)
                .on_dismiss(move |w, cx| close(&(), w, cx))
                .build()
        });
        let m = dims();
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(rgb(tok().canvas))
            .text_color(rgb(tok().text))
            .font_family(".SystemUIFont")
            .text_size(px(m.font_body))
            .track_focus(&self.root_focus)
            .key_context("Gallery")
            .on_action(|_: &GalleryFocusNext, window, cx| window.focus_next(cx))
            .on_action(|_: &GalleryFocusPrevious, window, cx| window.focus_prev(cx))
            .child(self.header(cx))
            .child(
                div()
                    .id("gallery-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap_3()
                            .child(c::title(self.group.title()))
                            .child(hint(format!(
                                "{} — {} · {}",
                                self.group.components(),
                                self.scheme_name(),
                                self.density.label()
                            ))),
                    )
                    .child(body),
            )
            .children(overlay)
            .children(modal)
    }
}

fn sample_toasts() -> Vec<Toast<()>> {
    vec![
        Toast {
            id: 1,
            kind: ToastKind::Success,
            text: "Saved locally".into(),
            undo: None,
            expires_at_ms: u64::MAX,
        },
        Toast {
            id: 2,
            kind: ToastKind::Info,
            text: "Moved 3 papers to Trash".into(),
            undo: Some(()),
            expires_at_ms: u64::MAX,
        },
        Toast {
            id: 3,
            kind: ToastKind::Error,
            text: "Export failed: disk full".into(),
            undo: None,
            expires_at_ms: u64::MAX,
        },
    ]
}

fn sample_menu() -> Vec<Entry<()>> {
    let shortcut = |id: &str| c::with_key_hints(|h| h.menu_label(id));
    vec![
        Entry::item("Open", ()).shortcut(shortcut(ids::OPEN)),
        Entry::item("Copy citation", ()).shortcut(shortcut(ids::COPY)),
        Entry::Separator,
        Entry::submenu(
            "Tags",
            vec![
                Entry::item("#method", ()).checked(true),
                Entry::item("#survey", ()).checked(false),
                Entry::item("#todo (loading…)", ()).enabled(false),
            ],
        ),
        Entry::item("Reading layout", ()).checked(true),
        Entry::item("Export (no selection)", ())
            .shortcut(shortcut(wb::EXPORT))
            .enabled(false),
        Entry::Note("Restore papers to file them".into()),
        Entry::Separator,
        Entry::item("Move to Trash", ()).shortcut(shortcut(wb::TRASH)),
    ]
}

fn choice_name(choice: Choice) -> &'static str {
    match choice {
        Choice::Any => "any",
        Choice::Attached => "attached",
        Choice::None => "none",
    }
}

fn choice_entries(current: Choice) -> Vec<Entry<Choice>> {
    [Choice::Any, Choice::Attached, Choice::None]
        .into_iter()
        .map(|c| Entry::item(choice_name(c), c).checked(c == current))
        .collect()
}

fn label(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(dims().font_caption))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(tok().muted))
        .child(text.into())
}

const CELL_W: f32 = 150.;

fn state_header(names: &[&'static str]) -> Div {
    div()
        .flex()
        .gap_3()
        .child(div().w(px(110.)))
        .children(names.iter().map(|n| label(*n).w(px(CELL_W))))
}

fn specimen_row(name: &'static str, cells: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .child(label(name).w(px(110.)))
        .children(
            cells
                .into_iter()
                .map(|el| div().w(px(CELL_W)).flex().items_center().child(el)),
        )
}

fn cell(el: impl IntoElement) -> Div {
    div().p_2().flex().flex_col().gap_1().child(el)
}

fn card(el: impl IntoElement) -> Div {
    div()
        .rounded(px(theme::RADIUS.md))
        .border_1()
        .border_color(rgb(tok().border))
        .bg(rgb(tok().surface))
        .child(el)
}

/// Open the gallery window and run until it is closed.
pub fn run(options: Options) {
    gpui_platform::application()
        .with_assets(c::IconAssets)
        .run(move |cx: &mut App| {
            cx.bind_keys(text_input::key_bindings());
            cx.bind_keys(crate::native::key_bindings());
            cx.bind_keys([
                KeyBinding::new("tab", GalleryFocusNext, Some("Gallery")),
                KeyBinding::new("shift-tab", GalleryFocusPrevious, Some("Gallery")),
            ]);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            // Fixed size at the screen origin, so screenshots of the whole screen match.
            let bounds = Bounds::new(
                point(px(0.), px(0.)),
                size(px(options.width), px(options.height)),
            );
            let options = options.clone();
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Component Gallery".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |window, cx| {
                    let view = cx.new(|cx| Gallery::new(options, cx));
                    let focus = view.read(cx).root_focus.clone();
                    focus.focus(window, cx);
                    view
                },
            )
            .expect("open gallery window");
            cx.activate(true);
        });
}
