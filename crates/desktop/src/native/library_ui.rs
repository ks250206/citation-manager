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
    /// Where a toolbar menu (Import) opens from the palette: under the toolbar.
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
    pub(super) fn clear_filters(&mut self, cx: &mut Context<Self>) {
        // #90 a Search tab's filters are its chips (its text stays).
        if matches!(self.shell.active(), crate::shell::ObjectRef::Search(_))
            && self.shell.route.is_none()
        {
            self.clear_search_chips(cx);
            return;
        }
        // The list's scope (Library, Trash, collection) is where it is, not a filter.
        let scope = crate::shell::Scope::of(&self.library.query.filter);
        self.library.query.filter = LibraryFilter::default();
        scope.apply(&mut self.library.query.filter);
        self.reload(cx);
    }
    /// The list is narrowed by more than its scope (keyword, author, year, type, PDF, tags).
    pub(super) fn list_filtered(&self) -> bool {
        let filter = &self.library.query.filter;
        filter.keyword.is_some()
            || filter.author.is_some()
            || filter.year_from.is_some()
            || filter.year_to.is_some()
            || filter.paper_type.is_some()
            || filter.has_pdf.is_some()
            || !filter.tags.is_empty()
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
        let filtered = self.list_filtered();
        let list = (!(search && self.find_search.fulltext)).then(|| self.paper_list(window, cx));
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .pt_2()
            // #90 Search tabs: what the search looks in, its filter chips and its scope.
            .when(search, |el| {
                el.child(self.search_bar(cx))
                    .child(self.search_scope_line(cx))
                    // #96 Save as Smart Collection… (or the Edit Query banner).
                    .child(self.smart_search_controls(cx))
            })
            // #96 a smart collection's tab: what it matches and its operations.
            .children(self.smart_header(cx))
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
            // #93 the list in its form (table, compact rows or cards).
            .children(list)
            .when(search && self.find_search.fulltext, |el| {
                el.child(self.unified_results(cx))
            })
    }
}
