use super::*;
/// The PDF filter's choices as the combobox and its list show them.
pub(super) fn has_pdf_label(choice: Option<bool>) -> &'static str {
    match choice {
        None => "any",
        Some(true) => "attached",
        Some(false) => "none",
    }
}
impl LibraryView {
    /// Where the ＋ Add menu opens from the palette: under the toolbar button.
    pub(super) fn add_menu_position(&self, window: &Window) -> Point<Pixels> {
        point(
            window.viewport_size().width - px(330.),
            px(dims().toolbar_height + 4.),
        )
    }
    /// Header click / palette sort command. Keyset paging restarts under the new order.
    pub(super) fn sort_by(&mut self, field: SortField, cx: &mut Context<Self>) {
        let sort = crate::columns::next_sort(self.library.query.sort, field);
        self.library.query.sort = sort;
        self.settings.sort = sort;
        self.persist(cx);
        self.reload(cx);
        self.status(
            format!("Sorted by {}", crate::columns::sort_label(sort)),
            false,
            cx,
        );
    }
    pub(super) fn open_pdfs(&mut self, cx: &mut Context<Self>) {
        if !self.locked() {
            self.invalidate_doi();
            self.load_pdf_form(self.pdf_row, cx);
            self.go_screen(Screen::Pdf, cx);
            cx.notify();
        }
    }
    /// Enter/Search: full-text search when "Full text" is on, else the metadata filter.
    pub(super) fn search_or_filter(&mut self, cx: &mut Context<Self>) {
        if self.find_search.fulltext {
            self.run_fulltext(cx);
        } else {
            self.filter(cx);
        }
    }
    pub(super) fn clear_filters(&mut self, cx: &mut Context<Self>) {
        // The list's scope (Library, Trash, collection) is where it is, not a filter.
        let scope = crate::shell::Scope::of(&self.library.query.filter);
        self.library.query.filter = LibraryFilter::default();
        scope.apply(&mut self.library.query.filter);
        for field in [
            &self.search,
            &self.author,
            &self.year_from,
            &self.year_to,
            &self.paper_type,
        ] {
            field.update(cx, |f, cx| f.set_text(String::new(), cx));
        }
        self.year_error = false;
        self.reload(cx);
    }
    pub(super) fn filter(&mut self, cx: &mut Context<Self>) {
        let text = |field: &Entity<TextInput>| {
            let text = field.read(cx).content.to_string();
            if text.trim().is_empty() {
                None
            } else {
                Some(text)
            }
        };
        let mut filter = self.library.query.filter.clone();
        filter.keyword = text(&self.search);
        filter.author = text(&self.author);
        filter.paper_type = text(&self.paper_type);
        let year = |field: &Entity<TextInput>| -> Result<Option<i32>, ServiceError> {
            text(field)
                .map(|s| {
                    s.parse().map_err(|_| {
                        ServiceError::InvalidInput("Year filters require numbers".into())
                    })
                })
                .transpose()
        };
        match (year(&self.year_from), year(&self.year_to)) {
            (Ok(from), Ok(to)) => {
                filter.year_from = from;
                filter.year_to = to;
            }
            _ => {
                self.year_error = true;
                self.status("Year filters require numbers", true, cx);
                return;
            }
        }
        self.year_error = false;
        let query = LibraryQuery {
            filter: filter.clone(),
            sort: self.library.query.sort,
            after: None,
            limit: 100,
        };
        if let Err(e) = query.validate() {
            self.status(e.to_string(), true, cx);
            return;
        }
        self.library.query = query;
        self.reload(cx);
    }
    /// #106 the content of a List or Search tab (the shell draws the navigation, the
    /// breadcrumb and the Inspector around it). Reading layout shows the details instead.
    pub(super) fn library_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        if self.settings.reading {
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(self.details_screen(true, window, cx));
        }
        let search = matches!(self.shell.active(), crate::shell::ObjectRef::Search(_));
        let filter = &self.library.query.filter;
        let filtered = filter.keyword.is_some()
            || filter.author.is_some()
            || filter.year_from.is_some()
            || filter.year_to.is_some()
            || filter.paper_type.is_some()
            || filter.has_pdf.is_some()
            || !filter.tags.is_empty();
        let scope = crate::shell::Scope::of(filter);
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .pt_2()
            // Search tabs: the conditions besides the header's text (M6-7 replaces these
            // with its filter chips).
            .when(search, |el| {
                el.child(
                    div()
                        .px_3()
                        .pb_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().w(px(130.)).child(self.author.clone()))
                        .child(
                            div().w(px(88.)).child(
                                text_field(&self.year_from)
                                    .error(self.year_error.then_some(""))
                                    .build(),
                            ),
                        )
                        .child(
                            div().w(px(88.)).child(
                                text_field(&self.year_to)
                                    .error(self.year_error.then_some(""))
                                    .build(),
                            ),
                        )
                        .child(div().w(px(100.)).child(self.paper_type.clone()))
                        .child(
                            primary_button("apply", "Search", true)
                                .on_click(cx.listener(|this, _, _, cx| this.search_or_filter(cx))),
                        )
                        .child(
                            list_item("fulltext-mode", "Full text", self.find_search.fulltext)
                                .flex_none()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.find_search.fulltext = !this.find_search.fulltext;
                                    if this.find_search.fulltext {
                                        this.run_fulltext(cx);
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            button("reset-filter", "Clear filters", filtered)
                                .on_click(cx.listener(|this, _, _, cx| this.clear_filters(cx))),
                        ),
                )
                .child(
                    div()
                        .px_3()
                        .pb_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(hint(format!(
                            "Searching in {} · {} found",
                            match scope {
                                crate::shell::Scope::Library => "the whole library".to_string(),
                                other => self.object_title(&crate::shell::ObjectRef::List(other)),
                            },
                            crate::library::papers_count(self.library.papers.len()),
                        )))
                        .when(scope != crate::shell::Scope::Library, |el| {
                            el.child(
                                Button::new("search-whole-library", "Search the whole library instead")
                                    .ghost()
                                    .tip(Tip::command(crate::commands::shell_ids::SEARCH_ALL))
                                    .build()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.shell.search_all = true;
                                        this.header_search(cx);
                                    })),
                            )
                        })
                        .child(
                            div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(hint(
                                if self.find_search.fulltext {
                                    "↩ full text: titles, abstracts, notes, PDF text · \"phrase\" tag: year: doi: collection:"
                                } else {
                                    "↩ to search · metadata only · literal keywords · direct collection membership"
                                },
                            )),
                        ),
                )
            })
            .when(!search && filtered, |el| {
                el.child(
                    div()
                        .px_3()
                        .pb_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(hint("Filtered by tags or PDF"))
                        .child(
                            button("reset-filter", "Clear filters", true)
                                .on_click(cx.listener(|this, _, _, cx| this.clear_filters(cx))),
                        ),
                )
            })
            .when(!self.find_search.fulltext, |el| el.child(self.table(cx)))
            .when(self.find_search.fulltext, |el| el.child(self.search_results(cx)))
    }
    fn table(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        use crate::columns::{self, ColumnKind};
        let visible = columns::visible(&self.settings.columns);
        let sort = self.library.query.sort;
        let focused_table = self.table_focus.clone();
        let cell = |kind: ColumnKind, width: u16| {
            // Title absorbs spare width so rows span the table. When the pane is narrow the
            // text columns give way (down to their minimum), so Year and PDF stay on screen.
            div()
                .flex_basis(px(width as f32))
                .when(kind.flexible(), |el| el.flex_grow_1())
                .map(|el| match kind.min_width() {
                    Some(min) => el.flex_shrink_1().min_w(px(min.min(width) as f32)),
                    None => el.flex_shrink_0(),
                })
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .map(|el| match kind {
                    // Narrow badge column: centred, little padding.
                    ColumnKind::Pdf => el.px_1().flex().justify_center(),
                    _ => el.px_3(),
                })
        };
        div()
            .id("paper-table")
            .track_focus(&self.table_focus)
            .key_context("PaperTable")
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::edit_selected))
            .on_action(cx.listener(|this, _: &ExtendNext, _, cx| this.extend_selection(1, cx)))
            .on_action(cx.listener(|this, _: &ExtendPrevious, _, cx| this.extend_selection(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectAll, window, cx| {
                this.run_command(crate::commands::ids::SELECT_ALL, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowActions, window, cx| {
                this.run_command(crate::commands::ids::ACTIONS, window, cx)
            }))
            .on_action(cx.listener(|this, _: &TrashSelected, window, cx| {
                this.run_command(crate::commands::workbench_ids::TRASH, window, cx)
            }))
            .on_action(cx.listener(|this, _: &CopyCitation, window, cx| {
                this.run_command(crate::commands::ids::COPY, window, cx)
            }))
            .on_key_down(cx.listener(Self::table_key))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .mx_3()
            .mb_2()
            .rounded(px(RADIUS.md))
            .border_1()
            .border_color(rgb(tok().border))
            .bg(rgb(tok().surface))
            .overflow_hidden()
            .child(
                div()
                    .id("columns")
                    .overflow_x_scroll()
                    .flex_shrink_0()
                    .bg(rgb(tok().surface_alt))
                    .border_b_1()
                    .border_color(rgb(tok().border))
                    // Right-click a header for the column toggles.
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            this.open_menu(menu_ui::MenuKind::Columns, event.position, window, cx)
                        }),
                    )
                    .child(div().flex().w_full().children(visible.iter().enumerate().map(
                        |(i, &(kind, width))| {
                            let field = kind.sort_field();
                            let active = field.is_some_and(|f| f == sort.field);
                            cell(kind, width)
                                .id(("column", i))
                                .py_1()
                                .text_size(px(dims().font_small))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(if active { tok().accent_text } else { tok().muted }))
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(kind.name())
                                .when_some(columns::sort_direction(kind, sort), |el, direction| {
                                    el.child(icon(
                                        if direction == SortDirection::Asc {
                                            Icon::ChevronUp
                                        } else {
                                            Icon::ChevronDown
                                        },
                                        tok().accent_text,
                                    ))
                                })
                                .when_some(field, |el, field| {
                                    el.cursor_pointer()
                                        .hover(|s| s.bg(rgb(tok().sidebar)))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.sort_by(field, cx)
                                        }))
                                })
                        },
                    ))),
            )
            .when(self.library.papers.is_empty(), |el| {
                let trash = self.library.query.filter.visibility
                    == cm_protocol::library_query::PaperVisibility::Deleted;
                el.child(if self.busy(Lane::Query) {
                    loading_state("table-loading", "Loading library…")
                } else if trash {
                    empty_state("table-empty", Icon::Trash, "Trash is empty.").build()
                } else {
                    empty_state("table-empty", Icon::Library, "No matching papers.")
                        .hint(format!(
                            "Add one from the Add menu (new paper: {}, DOI, PDFs, BibTeX/RIS), or clear filters.",
                            keys_for(crate::commands::ids::NEW)
                        ))
                        .build()
                })
            })
            .child(
                uniform_list(
                    "paper-rows",
                    self.library.papers.len(),
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        range
                            .map(|index| {
                                let p = &this.library.papers[index];
                                let id = p.id;
                                // #89 "Draft" / "Conflict" before the title; a click opens
                                // the paper's draft actions.
                                let mut draft_badge = this.row_badge_element(p, index, cx);
                                let selected = this.library.selected.contains(&id);
                                let has_pdf = this.library.has_pdf(id);
                                let focus = focused_table.clone();
                                let menu_focus = focused_table.clone();
                                div()
                                    .id(index)
                                    .w_full()
                                    .h(px(dims().row_height))
                                    .flex()
                                    .items_center()
                                    .bg(rgb(if selected {
                                        tok().accent_soft
                                    } else if index % 2 == 1 {
                                        tok().row_alt
                                    } else {
                                        tok().surface
                                    }))
                                    .when(selected, |el| el.text_color(rgb(tok().accent_text)))
                                    .when(!selected, |el| el.hover(|s| s.bg(rgb(tok().hover))))
                                    .overflow_hidden()
                                    .cursor_pointer()
                                    .children(visible.iter().map(|&(kind, width)| {
                                        cell(kind, width)
                                            .when(kind != ColumnKind::Title, |el| {
                                                el.text_color(rgb(if selected {
                                                    tok().accent_text
                                                } else {
                                                    tok().muted
                                                }))
                                            })
                                            .map(|el| match kind {
                                                // A small badge reads better than a glyph.
                                                ColumnKind::Pdf if has_pdf => el.child(
                                                    div()
                                                        .px_1()
                                                        .rounded(px(RADIUS.sm))
                                                        .bg(rgb(tok().danger_soft))
                                                        .text_color(rgb(tok().danger))
                                                        .text_size(px(10.))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .child("PDF"),
                                                ),
                                                ColumnKind::Title => el
                                                    .flex()
                                                    .items_center()
                                                    .children(draft_badge.take())
                                                    .child(
                                                        div()
                                                            .min_w_0()
                                                            .overflow_hidden()
                                                            .text_ellipsis()
                                                            .child(kind.cell(p, has_pdf)),
                                                    ),
                                                _ => el.child(kind.cell(p, has_pdf)),
                                            })
                                    }))
                                    .on_click(cx.listener(
                                        move |this, event: &ClickEvent, window, cx| {
                                            focus.focus(window, cx);
                                            let modifiers = event.modifiers();
                                            this.select(
                                                id,
                                                crate::library::ClickKind {
                                                    toggle: modifiers.secondary(cx),
                                                    range: modifiers.shift,
                                                },
                                                cx,
                                            )
                                        },
                                    ))
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(
                                            move |this, event: &MouseDownEvent, window, cx| {
                                                menu_focus.focus(window, cx);
                                                // Right-clicking outside the selection acts on
                                                // that row alone, like other file lists; inside
                                                // it, the clicked row becomes the focused one.
                                                this.change_selection(cx, |library| {
                                                    library.focus_within(id)
                                                });
                                                if this.library.selected.contains(&id) {
                                                    this.open_menu(
                                                        menu_ui::MenuKind::Row,
                                                        event.position,
                                                        window,
                                                        cx,
                                                    );
                                                }
                                            },
                                        ),
                                    )
                            })
                            .collect()
                    }),
                )
                .track_scroll(&self.rows)
                .flex_1()
                .min_h_0(),
            )
            .child(
                toolbar("table-footer", "Pages and columns", Edge::Bottom)
                    .child(
                        // #98's page summary (paper/papers, selection) plus #84's sort label.
                        hint(format!(
                            "{} · {}{}",
                            self.library.page_summary(false),
                            columns::sort_label(sort),
                            if self.busy(Lane::Query) {
                                " · loading…"
                            } else {
                                ""
                            }
                        ))
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap(),
                    )
                    .child(Button::new("columns-menu", "Columns…").tip(Tip::command(crate::commands::ids::COLUMNS)).build().on_click(cx.listener(
                        |this, event: &ClickEvent, window, cx| {
                            let position = point(event.position().x - px(120.), event.position().y - px(250.));
                            this.open_menu(menu_ui::MenuKind::Columns, position, window, cx)
                        },
                    )))
                    .child(
                        button(
                            "previous",
                            "‹ Previous",
                            !self.library.previous.is_empty() && !self.busy(Lane::Query),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.busy(Lane::Query)
                                && let Some(query) = this.library.previous_page()
                            {
                                this.call(Lane::Query, Event::Query, |c, done| {
                                    c.query(query, done)
                                });
                                cx.notify();
                            }
                        })),
                    )
                    .child(
                        button(
                            "next",
                            "Next ›",
                            self.library.next.is_some() && !self.busy(Lane::Query),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.busy(Lane::Query)
                                && let Some(query) = this.library.next_page()
                            {
                                this.call(Lane::Query, Event::Query, |c, done| {
                                    c.query(query, done)
                                });
                                cx.notify();
                            }
                        })),
                    ),
            )
    }
}
