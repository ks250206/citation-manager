use super::*;
impl LibraryView {
    /// The Inspector beside a list (`full` false) or the whole main pane (a Paper tab, or
    /// the reading layout): #108 Details (header, actions, sections) or the PDF view.
    pub(super) fn details_screen(
        &mut self,
        full: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        // #108 the old Notes tab is the Details' Notes section.
        let tab = if self.settings.details_tab == "PDF" {
            "PDF"
        } else {
            "Info"
        };
        // The viewer owns its own scrolling, so the PDF tab is not inside the details scroll.
        let viewer = (tab == "PDF").then(|| self.viewer_panel(window, cx));
        let one_paper = matches!(self.inspector_mode(), crate::inspector::Mode::One(_));
        let pdfs = self.host.attachments.len();
        let details = (tab != "PDF").then(|| self.inspector_details(cx));
        let full_focus = self.inspector.full_focus.clone();
        div()
            .id("details-host")
            .when(full, |el| el.track_focus(&full_focus))
            .when(!full, |el| {
                el.w(px(self.settings.details_width as f32)).flex_shrink_0()
            })
            .when(full, |el| el.flex_1().min_w_0())
            .min_h_0()
            .flex()
            .flex_col()
            .bg(rgb(tok().surface))
            // #93 beside a list its left edge is the splitter's line (the drawer has a shadow).
            .when(full, |el| el.border_l_1().border_color(rgb(tok().border)))
            .child(
                toolbar("details-tabs", "Details", Edge::Top)
                    .px_2()
                    .child(
                        tab_list("details-tab-list", "Details").children(
                            [("Info", "Details"), ("PDF", "PDF")].into_iter().map(
                                |(name, label)| {
                                    let label = match name {
                                        "PDF" if pdfs > 1 => format!("PDF ({pdfs})"),
                                        _ => label.to_string(),
                                    };
                                    crate::ui::components::tab(name, label, tab == name)
                                        .build()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.settings.details_tab = name.into();
                                            this.persist(cx);
                                        }))
                                },
                            ),
                        ),
                    )
                    .child(div().flex_1())
                    // #108 go straight to a section (also the palette's Inspector: … commands).
                    .when(tab == "Info" && one_paper, |el| {
                        el.child(
                            Button::new("inspector-sections", "Sections")
                                .trailing(Icon::ChevronDown)
                                .tip(Tip::command(crate::commands::inspector_ids::SECTIONS))
                                .build()
                                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                                    this.action_anchor = Some(event.position());
                                    this.run_command(
                                        crate::commands::inspector_ids::SECTIONS,
                                        window,
                                        cx,
                                    );
                                    this.action_anchor = None;
                                })),
                        )
                    })
                    // The reading layout belongs to list tabs; a Paper tab is already full.
                    .when(self.shell.browsing(), |el| {
                        el.child(
                            Button::icon_only(
                                "reading",
                                if self.settings.reading {
                                    Icon::Minimize
                                } else {
                                    Icon::Maximize
                                },
                                if self.settings.reading {
                                    "Exit reading"
                                } else {
                                    "Expand"
                                },
                            )
                            .toggle(self.settings.reading)
                            .tip(Tip::command(crate::commands::workbench_ids::READING))
                            .build()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.settings.reading = !this.settings.reading;
                                this.persist(cx);
                            })),
                        )
                    }),
            )
            .when_some(viewer, |el, viewer| {
                el.child(
                    div()
                        .flex_shrink_0()
                        .px_3()
                        .py_2()
                        .border_b_1()
                        .border_color(rgb(tok().border))
                        .child(self.pdf_host(cx)),
                )
                .child(viewer)
            })
            .children(details)
    }
    /// Move the open paper to Trash, or restore it when it is already there.
    pub(super) fn toggle_trash(&mut self, cx: &mut Context<Self>) {
        let Some(paper) = &self.editor else {
            return;
        };
        let (id, deleted) = (paper.id, paper.deleted_at.is_some());
        if self.locked() || !self.can_replace_editor(cx) {
            return;
        }
        self.lifecycle_toast = Some((id, !deleted));
        self.call(Lane::Editor, Event::Editor, |c, done| {
            c.lifecycle(
                id,
                !deleted,
                Box::new(move |result| done(result.map(|p| LibraryReply::Paper(Box::new(p))))),
            )
        });
        cx.notify();
    }
    /// Attachment list above the viewer. The rows come first and have their own bounded
    /// scroll area, so every attachment stays reachable above the viewer toolbar (#84);
    /// the attach button and the two drop targets share one compact row below.
    fn pdf_host(&self, cx: &mut Context<Self>) -> Div {
        let enabled = !self.locked();
        let paper = self.editor.as_ref().map(|p| p.id);
        let count = self.host.attachments.len();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(match count {
                                0 => "PDF attachments".to_string(),
                                n => format!("PDF attachments ({n})"),
                            }),
                    )
                    .when_some(paper, |el, id| {
                        el.child(button("attach-picker", "Attach PDF…", enabled).on_click(
                            cx.listener(move |this, _, _, cx| {
                                if !this.locked() {
                                    this.pick_pdfs(false, PdfIntent::AttachExisting(id), cx);
                                }
                            }),
                        ))
                    }),
            )
            .when(paper.is_none(), |el| {
                el.child(hint("Select a saved paper to attach a PDF."))
            })
            .when(self.busy(Lane::Attachments), |el| {
                el.child(hint("Loading attachment references…"))
            })
            .when(
                paper.is_some() && count == 0 && !self.busy(Lane::Attachments),
                |el| el.child(hint("No attachments yet")),
            )
            .when(count > 0, |el| {
                el.child(
                    div()
                        .id("attachment-list")
                        // About four rows; more scroll inside this list, never under the toolbar.
                        .max_h(px(124.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .children(self.host.attachments.iter().enumerate().map(
                            |(index, (a, status))| {
                                let id = a.id;
                                let selected = self.host.selected == Some(id);
                                let label = format!(
                                    "{} · {} KB{}",
                                    a.original_name,
                                    a.byte_size.div_ceil(1024),
                                    match status {
                                        AttachmentStatus::Present => String::new(),
                                        other => format!(" · {other:?}"),
                                    }
                                );
                                // #108 a list item whose long file name wraps instead of being
                                // cut off (`list_icon_item` keeps one line for navigation).
                                div()
                                    .id(("attachment", index))
                                    .flex_shrink_0()
                                    .w_full()
                                    .flex()
                                    .items_start()
                                    .gap_2()
                                    .px_2()
                                    .py(px(dims().item_py))
                                    .rounded(px(RADIUS.md))
                                    .cursor_pointer()
                                    .tab_index(0)
                                    .role(Role::ListBoxOption)
                                    .aria_selected(selected)
                                    .aria_label(label.clone())
                                    .focus_visible(crate::ui::components::focus_style)
                                    .when(selected, |el| {
                                        el.bg(rgb(tok().accent_soft))
                                            .text_color(rgb(tok().accent_text))
                                            .font_weight(FontWeight::SEMIBOLD)
                                    })
                                    .when(!selected, |el| el.hover(|s| s.bg(rgb(tok().nav_hover))))
                                    .child(div().pt(px(2.)).child(icon(
                                        Icon::FileText,
                                        if selected {
                                            tok().accent_text
                                        } else {
                                            tok().muted
                                        },
                                    )))
                                    .child(div().flex_1().min_w_0().child(label))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.host.selected = Some(id);
                                        cx.notify();
                                    }))
                            },
                        )),
                )
            })
            .child(
                div()
                    .flex()
                    .gap_1()
                    .text_size(px(dims().font_caption))
                    .when_some(paper, |el, id| {
                        el.child(
                            div()
                                .id("attach-drop")
                                .flex_1()
                                .px_2()
                                .py(px(3.))
                                .rounded(px(RADIUS.md))
                                .bg(rgb(tok().info_bg))
                                .min_w_0()
                                .child("Drop PDFs to attach")
                                .on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
                                    if !this.locked() {
                                        this.inspect(
                                            Selection::Files(paths.paths().to_vec()),
                                            PdfIntent::AttachExisting(id),
                                            cx,
                                        );
                                    }
                                })),
                        )
                    })
                    .child(
                        div()
                            .id("register-drop")
                            .flex_1()
                            .px_2()
                            .py(px(3.))
                            .rounded(px(RADIUS.md))
                            .bg(rgb(tok().success_bg))
                            .min_w_0()
                            .child("Drop files to add papers")
                            // #92 into Add Papers (PDFs, a folder, a .bib / .ris file).
                            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                                this.add_open_with_paths(paths.paths().to_vec(), window, cx);
                            })),
                    ),
            )
    }
}
