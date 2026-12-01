use super::*;
impl LibraryView {
    /// The Inspector beside a list (`full` false) or the whole main pane (a Paper tab, or
    /// the reading layout): #108 Details (header, actions, sections). #94 the PDF view that
    /// was the Inspector's second tab is the PDF tab now (`pdf_tab_ui`).
    pub(super) fn details_screen(
        &mut self,
        full: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let one_paper = matches!(self.inspector_mode(), crate::inspector::Mode::One(_));
        let details = self.inspector_details(cx);
        let full_focus = self.inspector.full_focus.clone();
        // #94 a paper without a PDF said so when "Open PDF" brought its page up.
        let no_pdf = full
            && self.editor.as_ref().map(|p| p.id).is_some_and(|id| {
                self.host.paper == Some(id)
                    && self.host.attachments.is_empty()
                    && !self.busy(Lane::Attachments)
            });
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
                        div()
                            .px_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Details"),
                    )
                    .child(div().flex_1())
                    // #108 go straight to a section (also the palette's Inspector: … commands).
                    .when(one_paper, |el| {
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
            .when(no_pdf, |el| {
                el.child(
                    div()
                        .id("paper-no-pdf")
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .bg(rgb(tok().info_bg))
                        .border_b_1()
                        .border_color(rgb(tok().border))
                        .role(Role::Status)
                        .child(icon(Icon::FileText, tok().muted))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child("No PDF is attached to this paper."),
                        )
                        .child(hint("Attachments › Attach PDF… or drop a PDF there")),
                )
            })
            .child(details)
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
}
