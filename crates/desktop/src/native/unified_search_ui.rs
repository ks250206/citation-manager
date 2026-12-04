//! #90 (M6-7) the unified search component in the native host: the header box's query
//! (typed incrementally, ↩ to run short terms), the target switch and filter chips of a
//! Search tab, the prefilter for chips the DSL cannot say, the results grouped by kind with
//! keyboard navigation, and the local search history. The rules (plan, debounce, staleness,
//! grouping, rows) are `crate::search::unified`; this file connects them to GPUI.
use super::search_ui::Waiting;
use super::*;
use crate::{
    commands::search_ids as sid,
    deep_links::{DeepLink, Target as LinkTarget},
    search::{
        coverage_notes, snippet_runs, source_label,
        unified::{
            self, Activate, Chip, ChipKind, Narrowed, Plan, Row, RowKey, SearchSpec, Section,
            Target,
        },
    },
    shell::{ObjectRef, Scope},
};
use cm_protocol::search::{DocumentSource, SearchHit, SearchRequest, UnsearchedScope};

impl LibraryView {
    // ---- the query ------------------------------------------------------------------------

    /// The header box was edited (typing, paste, an IME commit). Nothing is sent until the
    /// quiet time has passed (`search_tick`); what was shown for the previous text goes.
    pub(super) fn search_edited(&mut self, cx: &mut Context<Self>) {
        let input = self.search.read(cx);
        if input.is_composing() {
            return;
        }
        let text = input.content.to_string();
        if text == self.find_search.spec.text {
            return;
        }
        self.find_search.spec.text = text;
        self.find_search.confirmed = false;
        let now = self.now_ms();
        self.find_search.inc.typed(now);
        self.find_search.clear_results();
        self.find_search.waiting = Waiting::Typing;
        self.message = "Searching as you type…".into();
        self.error = false;
        if matches!(self.shell.active(), ObjectRef::Search(_)) {
            // The results pane ("Searching as you type…") replaces the table at once.
            self.find_search.fulltext = !self.find_search.spec.is_blank();
        }
        cx.notify();
    }
    /// From the message pump: send the typed query once it has been quiet long enough.
    pub(super) fn search_tick(&mut self, cx: &mut Context<Self>) {
        let now = self.now_ms();
        if self.find_search.inc.poll(now).is_some() {
            self.run_search(cx);
        }
    }
    /// ↩ in the box (or "Search now"): run the query now, 1–2 character terms included, and
    /// remember it.
    pub(super) fn header_search(&mut self, cx: &mut Context<Self>) {
        self.find_search.spec.text = self.search.read(cx).content.to_string();
        self.find_search.confirmed = true;
        self.find_search.inc.now();
        self.remember_search();
        self.run_search(cx);
    }
    /// Keep the query in the local history (↩, or a hit opened from it).
    pub(super) fn remember_search(&mut self) {
        let before = self.find_search.history.clone();
        self.find_search.history.record(&self.find_search.spec);
        if self.find_search.history != before {
            self.session_changed();
        }
    }
    /// Run the box's query in the Search tab of the scope the chip names: the tab is opened
    /// (or reused) with this query, then searched.
    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {
        let target = ObjectRef::Search(self.header_scope());
        if *self.shell.active() == target {
            self.execute_search(cx);
        } else {
            self.open_search_tab(target, cx);
        }
    }
    /// Plan and send the active Search tab's query. Every call is a new generation: replies
    /// to anything sent before are dropped.
    pub(super) fn execute_search(&mut self, cx: &mut Context<Self>) {
        let ObjectRef::Search(scope) = *self.shell.active() else {
            return;
        };
        let generation = self.find_search.inc.now();
        self.find_search.clear_results();
        let spec = self.find_search.spec.clone();
        match unified::plan(&spec, scope, self.find_search.confirmed) {
            Plan::List(filter) => {
                self.find_search.fulltext = false;
                if self.library.query.filter != filter || self.library.papers.is_empty() {
                    self.library.query.filter = filter;
                    self.reload_list(cx);
                }
            }
            Plan::WaitForEnter { short_terms } => {
                self.find_search.fulltext = true;
                self.find_search.waiting = Waiting::ShortTerms(short_terms);
            }
            Plan::Incomplete => {
                self.find_search.fulltext = true;
                self.find_search.waiting = Waiting::Incomplete;
            }
            Plan::Search(prepared) => {
                self.find_search.fulltext = true;
                self.find_search.sent_query = spec.text.trim().to_owned();
                let unified::Prepared { request, prefilter } = *prepared;
                match prefilter {
                    Some(filter) => self.send_prefilter(generation, filter, request),
                    None => self.search_send(request, false),
                }
            }
        }
        cx.notify();
    }
    /// Chips the DSL cannot say: find the papers they allow first (one library page of at
    /// most `MAX_PREFILTER`), then search only those.
    fn send_prefilter(&mut self, generation: u64, filter: LibraryFilter, request: SearchRequest) {
        let query = LibraryQuery {
            filter,
            sort: LibrarySort::default(),
            after: None,
            limit: unified::MAX_PREFILTER,
        };
        self.find_search.loading = true;
        self.find_search.prefilter = Some((generation, request.clone()));
        self.find_search.request = Some(request);
        let sender = self.sender.clone();
        let sent = self.client.query(
            query,
            Box::new(move |result| {
                let _ = sender.send(Message {
                    lane: Lane::Pdf,
                    ticket: 0,
                    event: Event::SearchPrefilter(generation, result),
                });
            }),
        );
        if sent.is_err() {
            self.find_search.loading = false;
            self.find_search.prefilter = None;
            self.message = "Search needs the library service".into();
            self.error = true;
        }
    }
    pub(super) fn prefilter_reply(
        &mut self,
        generation: u64,
        result: Result<LibraryPage, ServiceError>,
        cx: &mut Context<Self>,
    ) {
        let current = self
            .find_search
            .prefilter
            .as_ref()
            .is_some_and(|(g, _)| *g == generation)
            && self.find_search.inc.is_current(generation);
        if !current {
            return;
        }
        let Some((_, mut request)) = self.find_search.prefilter.take() else {
            return;
        };
        match result {
            Ok(page) => {
                let ids = page.papers.iter().map(|p| p.id).collect();
                match unified::narrow(ids, page.next.is_some()) {
                    Narrowed::Nothing => {
                        self.find_search.loading = false;
                        self.find_search.waiting = Waiting::NoPapers;
                    }
                    Narrowed::Papers { papers, truncated } => {
                        if truncated {
                            self.find_search.narrowed = Some(format!(
                                "More than {} papers match the Type / Author / PDF filters: \
                                 only the first {} were searched. Add a filter to narrow it.",
                                unified::MAX_PREFILTER,
                                papers.len()
                            ));
                        }
                        request.papers = papers;
                        self.search_send(request, false);
                    }
                }
            }
            Err(e) => {
                self.find_search.loading = false;
                self.status(format!("Search failed: {e}"), true, cx);
            }
        }
        cx.notify();
    }
    /// The target, a chip or the history changed the query: run it at once (no debounce),
    /// short terms only if it was already run with ↩.
    fn search_changed(&mut self, cx: &mut Context<Self>) {
        self.find_search.chip_edit = None;
        self.find_search.chip_error = None;
        self.find_search.cursor = None;
        self.find_search.expanded.clear();
        self.run_search(cx);
    }
    pub(super) fn set_search_target(&mut self, target: Target, cx: &mut Context<Self>) {
        if self.find_search.spec.target != target {
            self.find_search.spec.target = target;
            self.search_changed(cx);
        }
    }
    pub(super) fn add_search_chip(&mut self, chip: Chip, cx: &mut Context<Self>) {
        // A tag picked again from the list toggles it off.
        if let Chip::Tag { id, name } = &chip
            && self.find_search.spec.chips.contains(&chip)
        {
            self.find_search.spec.toggle_tag(*id, name);
        } else if !self.find_search.spec.set_chip(chip) {
            self.status(
                format!("At most {} filters per search", unified::MAX_CHIPS),
                true,
                cx,
            );
            return;
        }
        self.search_changed(cx);
    }
    pub(super) fn remove_search_chip(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.find_search.spec.remove_chip(index).is_some() {
            self.search_changed(cx);
        }
    }
    /// Open the editor of a typed chip (Year, Type, Author), with its current value.
    pub(super) fn edit_search_chip(
        &mut self,
        kind: ChipKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self
            .find_search
            .spec
            .chip(kind)
            .map(Chip::edit_text)
            .unwrap_or_default();
        self.find_search.chip_edit = Some(kind);
        self.find_search.chip_error = None;
        self.find_search.chip_input.update(cx, |f, cx| {
            f.set_text(text, cx);
        });
        self.find_search
            .chip_input
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }
    pub(super) fn commit_search_chip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.find_search.chip_edit else {
            return;
        };
        let text = self.find_search.chip_input.read(cx).content.to_string();
        match Chip::parse(kind, &text) {
            Ok(chip) => {
                self.add_search_chip(chip, cx);
                self.list_focus().focus(window, cx);
            }
            Err(e) => {
                self.find_search.chip_error = Some(e.into());
                cx.notify();
            }
        }
    }
    pub(super) fn cancel_search_chip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_search.chip_edit = None;
        self.find_search.chip_error = None;
        self.search.focus_handle(cx).focus(window, cx);
        cx.notify();
    }
    /// A search from the history: its text, target and chips, run now.
    pub(super) fn recall_search(&mut self, spec: SearchSpec, cx: &mut Context<Self>) {
        self.search
            .update(cx, |f, cx| f.set_text(spec.text.clone(), cx));
        self.find_search.spec = spec;
        self.find_search.confirmed = true;
        self.remember_search();
        self.search_changed(cx);
    }
    pub(super) fn clear_search_history(&mut self, cx: &mut Context<Self>) {
        self.find_search.history.clear();
        self.session_changed();
        self.status("Search history cleared", false, cx);
    }
    /// Clear filters in a Search tab: the chips go, the text stays.
    pub(super) fn clear_search_chips(&mut self, cx: &mut Context<Self>) {
        if !self.find_search.spec.chips.is_empty() {
            self.find_search.spec.chips.clear();
            self.search_changed(cx);
        }
    }

    // ---- menus ----------------------------------------------------------------------------

    /// "+ Filter": the typed chips open their editor, the others are picked from a list.
    pub(super) fn search_filter_entries(&self) -> Vec<crate::menu::Entry<menu_ui::MenuAction>> {
        use crate::menu::Entry;
        use menu_ui::MenuAction as A;
        let spec = &self.find_search.spec;
        let has = |chip: &Chip| spec.chips.contains(chip);
        let collections: Vec<Entry<A>> = self
            .organization
            .collections
            .iter()
            .map(|c| {
                let chip = Chip::Collection {
                    id: c.id,
                    name: c.name.clone(),
                };
                Entry::item(c.name.clone(), A::SearchChip(chip.clone())).checked(has(&chip))
            })
            .collect();
        let tags: Vec<Entry<A>> = self
            .organization
            .tags
            .iter()
            .map(|t| {
                let chip = Chip::Tag {
                    id: t.id,
                    name: t.name.clone(),
                };
                Entry::item(format!("#{}", t.name), A::SearchChip(chip.clone())).checked(has(&chip))
            })
            .collect();
        vec![
            Entry::item("Year…", A::SearchEditChip(ChipKind::Year)),
            Entry::item("Has PDF", A::SearchChip(Chip::HasPdf(true)))
                .checked(has(&Chip::HasPdf(true))),
            Entry::item("No PDF", A::SearchChip(Chip::HasPdf(false)))
                .checked(has(&Chip::HasPdf(false))),
            Entry::item("Type…", A::SearchEditChip(ChipKind::Type)),
            Entry::item("Author…", A::SearchEditChip(ChipKind::Author)),
            Entry::Separator,
            if collections.is_empty() {
                Entry::Note("No collections yet".into())
            } else {
                Entry::submenu("Collection", collections)
            },
            if tags.is_empty() {
                Entry::Note("No tags yet".into())
            } else {
                Entry::submenu("Tag", tags)
            },
        ]
    }
    /// Recent searches (newest first) and "Clear search history".
    pub(super) fn search_history_entries(&self) -> Vec<crate::menu::Entry<menu_ui::MenuAction>> {
        use crate::menu::Entry;
        let history = self.find_search.history.entries();
        if history.is_empty() {
            return vec![Entry::Note(
                "No searches yet. Searches you run are kept on this computer only.".into(),
            )];
        }
        let mut entries: Vec<Entry<menu_ui::MenuAction>> = history
            .iter()
            .map(|spec| {
                Entry::item(
                    unified::describe(spec),
                    menu_ui::MenuAction::SearchRecall(spec.clone()),
                )
            })
            .collect();
        entries.push(Entry::Separator);
        entries.push(self.command_entry("Clear search history", sid::CLEAR_HISTORY));
        entries
    }

    // ---- keyboard -------------------------------------------------------------------------

    fn result_rows(&self) -> Vec<Row> {
        unified::rows(&self.find_search.grouped, &self.find_search.expanded)
    }
    /// ↓ / ↑ in the results (↓ in the box enters them; ↑ on the first row returns to it).
    pub(super) fn search_step(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.search.read(cx).is_composing() {
            return;
        }
        let in_box = self.search.focus_handle(cx).is_focused(window);
        if !self.find_search.fulltext {
            if in_box && forward {
                self.list_focus().focus(window, cx);
            }
            return;
        }
        let rows = self.result_rows();
        let cursor = if in_box {
            None
        } else {
            self.find_search.cursor.clone()
        };
        let next = unified::step(
            &rows,
            &self.find_search.grouped,
            &self.find_search.hits,
            cursor.as_ref(),
            forward,
        );
        if !forward && cursor.is_some() && next == cursor {
            self.search.focus_handle(cx).focus(window, cx);
            return;
        }
        if let Some(next) = next {
            self.find_search.cursor = Some(next);
            self.scroll_to_cursor(&rows);
        }
        self.find_search.results_focus.focus(window, cx);
        cx.notify();
    }
    fn scroll_to_cursor(&self, rows: &[Row]) {
        let Some(cursor) = &self.find_search.cursor else {
            return;
        };
        let grouped = &self.find_search.grouped;
        let hits = &self.find_search.hits;
        if let Some(i) = rows
            .iter()
            .position(|r| unified::key(*r, grouped, hits).as_ref() == Some(cursor))
        {
            self.find_search
                .scroll
                .scroll_to_item(self.results_prefix_count() + i);
        }
    }
    /// ↩ on a result: open it (a page at its page), or open / close a page group.
    pub(super) fn search_open_cursor(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = self.find_search.cursor.clone() {
            self.activate_row(key, cx);
        }
    }
    fn activate_row(&mut self, key: RowKey, cx: &mut Context<Self>) {
        self.find_search.cursor = Some(key.clone());
        match unified::activate(&key, &self.find_search.grouped, &self.find_search.hits) {
            Some(Activate::Open(i)) => {
                let hit = self.find_search.hits[i].clone();
                self.open_hit(&hit, cx);
            }
            Some(Activate::Toggle(paper)) if !self.find_search.expanded.remove(&paper) => {
                self.find_search.expanded.insert(paper);
            }
            _ => {}
        }
        cx.notify();
    }
    /// → / ← on a page group or one of its pages: show all its pages, or only the first.
    pub(super) fn search_expand(&mut self, open: bool, cx: &mut Context<Self>) {
        if let Some(cursor) = self.find_search.cursor.clone() {
            self.find_search.cursor = Some(unified::expand(
                &cursor,
                open,
                &mut self.find_search.expanded,
            ));
            cx.notify();
        }
    }

    // ---- drawing --------------------------------------------------------------------------

    /// The Search tab's query bar: what it looks in, its filter chips and "+ Filter", the
    /// editor of a typed chip, and where it searches.
    pub(super) fn search_bar(&self, cx: &mut Context<Self>) -> Div {
        let spec = &self.find_search.spec;
        let menu_open = self
            .menu
            .as_ref()
            .is_some_and(|m| m.kind == menu_ui::MenuKind::SearchFilter);
        let mut targets = segmented("search-target", "Search in");
        for (i, target) in Target::ALL.into_iter().enumerate() {
            targets = targets.child(
                tab(("search-target", i), target.label(), spec.target == target)
                    .build()
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.set_search_target(target, cx)),
                    ),
            );
        }
        let mut row = div()
            .px_3()
            .pb_2()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(targets);
        for (i, chip) in spec.chips.iter().enumerate() {
            let kind = chip.kind();
            row = row.child(filter_chip(format!("search-chip-{i}"), chip.label()).build(
                cx.listener(move |this, event: &ClickEvent, window, cx| {
                    if kind.typed() {
                        this.edit_search_chip(kind, window, cx);
                    } else {
                        let at = point(event.position().x - px(8.), event.position().y + px(12.));
                        this.open_menu(menu_ui::MenuKind::SearchFilter, at, window, cx);
                    }
                }),
                cx.listener(move |this, _, _, cx| this.remove_search_chip(i, cx)),
            ));
        }
        row = row.child(
            Button::new("search-add-filter", "Filter")
                .icon(Icon::Plus)
                .ghost()
                .selected(menu_open)
                .when(!menu_open, |b| b.tip(Tip::command(sid::ADD_FILTER)))
                .build()
                .aria_expanded(menu_open)
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    let at = point(event.position().x - px(8.), event.position().y + px(12.));
                    this.open_menu(menu_ui::MenuKind::SearchFilter, at, window, cx);
                })),
        );
        if let Some(kind) = self.find_search.chip_edit {
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(hint(format!("{}:", kind.label())))
                    .child(
                        div().w(px(160.)).child(
                            text_field(&self.find_search.chip_input)
                                .error(self.find_search.chip_error.as_ref().map(|_| ""))
                                .build(),
                        ),
                    )
                    .child(
                        primary_button("search-chip-apply", "Apply", true)
                            .on_click(cx.listener(|this, _, w, cx| this.commit_search_chip(w, cx))),
                    )
                    .child(
                        Button::new("search-chip-cancel", "Cancel")
                            .ghost()
                            .build()
                            .on_click(cx.listener(|this, _, w, cx| this.cancel_search_chip(w, cx))),
                    )
                    .when_some(self.find_search.chip_error.clone(), |el, e| {
                        el.child(
                            div()
                                .text_size(px(dims().font_small))
                                .text_color(rgb(tok().error_text))
                                .child(e),
                        )
                    }),
            );
        }
        row
    }
    /// Where the search looks (never lost in a collection) and how much it found.
    pub(super) fn search_scope_line(&self, cx: &mut Context<Self>) -> Div {
        let scope = self.shell.active().search_scope();
        let chip = self.shell.search_scope;
        let found = if self.find_search.fulltext {
            if self.find_search.hits.is_empty() {
                String::new()
            } else {
                let papers = unified::Grouped::paper_count(&self.find_search.hits);
                let hits = self.find_search.hits.len();
                format!(
                    " · {} · {hits} hit{}{}",
                    crate::library::papers_count(papers),
                    if hits == 1 { "" } else { "s" },
                    if self.find_search.total as usize > hits {
                        format!(" of {}", self.find_search.total)
                    } else {
                        String::new()
                    }
                )
            }
        } else {
            format!(
                " · {} found",
                crate::library::papers_count(self.library.papers.len())
            )
        };
        let place = match scope {
            Scope::Library => "the whole library".to_string(),
            other => self.object_title(&ObjectRef::List(other)),
        };
        div()
            .px_3()
            .pb_2()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .child(hint(format!("Searching in {place}{found}")))
            .when(scope != Scope::Library, |el| {
                el.child(
                    Button::new("search-whole-library", "Search the whole library instead")
                        .ghost()
                        .tip(Tip::command(crate::commands::shell_ids::SEARCH_ALL))
                        .build()
                        .on_click(cx.listener(|this, _, w, cx| this.toggle_search_all(w, cx))),
                )
            })
            .when(scope == Scope::Library && chip.all, |el| {
                let back = self.object_title(&ObjectRef::List(chip.local));
                el.child(
                    Button::new("search-back-to-scope", format!("Back to {back}"))
                        .ghost()
                        .tip(Tip::command(crate::commands::shell_ids::SEARCH_ALL))
                        .build()
                        .on_click(cx.listener(|this, _, w, cx| this.toggle_search_all(w, cx))),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(hint(
                        "As you type · ↩ also runs 1–2 character terms · \"phrase\" tag: year: doi: collection: has:pdf",
                    )),
            )
    }
    /// Children of the results list drawn before the first row (for `scroll_to_item`).
    fn results_prefix_count(&self) -> usize {
        let s = &self.find_search;
        let notes = s.coverage.as_ref().map_or(0, |c| {
            coverage_notes(c).len()
                + usize::from(
                    c.unsearched
                        .contains(&UnsearchedScope::PdfPagesForShortTerms),
                )
        });
        s.errors.len() + notes + usize::from(s.narrowed.is_some()) + 1
    }
    /// The results of the active Search tab, grouped by kind (papers, PDF text by paper,
    /// notes), with the keyboard cursor.
    pub(super) fn unified_results(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let s = &self.find_search;
        let mut list = div()
            .id("search-results")
            .track_focus(&s.results_focus)
            .key_context(crate::ui::shortcuts::contexts::SEARCH_RESULTS)
            .role(Role::List)
            .aria_label("Search results")
            .flex_1()
            .min_h_0()
            .mx_3()
            .mb_2()
            .p_2()
            .rounded(px(RADIUS.md))
            .border_1()
            .border_color(rgb(tok().border))
            .bg(rgb(tok().surface))
            .overflow_y_scroll()
            .track_scroll(&s.scroll)
            .flex()
            .flex_col()
            .gap_1()
            .focus_visible(|st| st.border_color(rgb(tok().accent)));
        // Prefix children (counted by `results_prefix_count`): errors, coverage, the
        // prefilter note and one status line.
        for (i, (message, corrections)) in s.errors.iter().enumerate() {
            list = list.child(
                div()
                    .p_2()
                    .rounded(px(RADIUS.md))
                    .bg(rgb(tok().error_bg))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_color(rgb(tok().error_text))
                            .child(message.clone()),
                    )
                    .children(corrections.iter().enumerate().map(|(j, (st, e, r))| {
                        let (st, e, r) = (*st, *e, r.clone());
                        button(("search-fix", i * 100 + j), format!("Use “{r}”"), true).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.apply_correction(st, e, r.clone(), cx)
                            }),
                        )
                    })),
            );
        }
        if let Some(coverage) = &s.coverage {
            for note in coverage_notes(coverage) {
                list = list.child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded(px(RADIUS.md))
                        .bg(rgb(tok().warn_bg))
                        .text_size(px(dims().font_small))
                        .child(note),
                );
            }
            if coverage
                .unsearched
                .contains(&UnsearchedScope::PdfPagesForShortTerms)
            {
                list = list.child(
                    div().flex().child(
                        button("search-all-pages", "Search all PDF pages too", true)
                            .on_click(cx.listener(|this, _, _, cx| this.search_all_pages(cx))),
                    ),
                );
            }
        }
        if let Some(note) = &s.narrowed {
            list = list.child(
                div()
                    .px_2()
                    .py_1()
                    .rounded(px(RADIUS.md))
                    .bg(rgb(tok().warn_bg))
                    .text_size(px(dims().font_small))
                    .child(note.clone()),
            );
        }
        list = list.child(self.results_status(cx));
        let rows = self.result_rows();
        for row in rows {
            list = list.child(self.result_row(row, cx));
        }
        if s.next.is_some() {
            list = list.child(
                div().pt_1().child(
                    button("search-more", "Load more", !s.loading)
                        .on_click(cx.listener(|this, _, _, cx| this.load_more(cx))),
                ),
            );
        }
        list
    }
    /// One line above the rows: searching, waiting for ↩, or nothing found.
    fn results_status(&self, cx: &mut Context<Self>) -> Div {
        let s = &self.find_search;
        let line = div().px_1().flex().items_center().gap_2().min_h(px(4.));
        match &s.waiting {
            Waiting::Typing => line.child(loading_inline("Searching as you type…")),
            Waiting::ShortTerms(terms) => line
                .child(hint(format!(
                    "{} {} shorter than 3 characters: press ↩ to search {} (a slower scan).",
                    terms
                        .iter()
                        .map(|t| format!("“{t}”"))
                        .collect::<Vec<_>>()
                        .join(", "),
                    if terms.len() == 1 { "is" } else { "are" },
                    if terms.len() == 1 { "it" } else { "them" },
                )))
                .child(
                    Button::new("search-run-now", "Search now")
                        .icon(Icon::Search)
                        .tip(Tip::command(sid::RUN))
                        .build()
                        .on_click(cx.listener(|this, _, _, cx| this.header_search(cx))),
                ),
            Waiting::Incomplete => line.child(hint(
                "Finish the query, or press ↩ to see what needs fixing.",
            )),
            Waiting::NoPapers => line.child(hint(
                "No paper in this scope matches the Type / Author / PDF filters.",
            )),
            Waiting::None if s.loading && s.hits.is_empty() => {
                line.child(loading_inline("Searching…"))
            }
            Waiting::None if s.hits.is_empty() && s.errors.is_empty() && s.coverage.is_some() => {
                line.child(hint("No results in the searched areas."))
            }
            Waiting::None => line,
        }
    }
    fn result_row(&self, row: Row, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.find_search;
        let hits = &s.hits;
        let grouped = &s.grouped;
        let key = unified::key(row, grouped, hits);
        let selected = key.is_some() && key == s.cursor;
        let base = |id: ElementId, indent: bool| {
            div()
                .id(id)
                .px_2()
                .py_1()
                .when(indent, |el| el.ml_4())
                .rounded(px(RADIUS.md))
                .border_1()
                .border_color(rgb(if selected {
                    tok().accent
                } else {
                    tok().surface
                }))
                .when(selected, |el| el.bg(rgb(tok().accent_soft)))
                .when(!selected, |el| el.hover(|st| st.bg(rgb(tok().hover))))
                .cursor_pointer()
                .role(Role::ListItem)
                .aria_selected(selected)
                .flex()
                .flex_col()
                .gap_1()
        };
        let click = |key: Option<RowKey>| {
            cx.listener(
                move |this: &mut Self, _: &ClickEvent, window: &mut Window, cx| {
                    this.find_search.results_focus.focus(window, cx);
                    if let Some(key) = key.clone() {
                        this.activate_row(key, cx);
                    }
                },
            )
        };
        match row {
            Row::Header(section, n) => section_header(format!(
                "{} · {n}",
                match section {
                    Section::Papers => "PAPERS",
                    Section::PdfText => "PDF TEXT",
                    Section::Notes => "NOTES",
                }
            ))
            .into_any_element(),
            Row::Paper(i) | Row::Note(i) => {
                let hit = &hits[i];
                base(("search-hit", i).into(), false)
                    .aria_label(format!("{} — {}", hit.paper_title, source_label(hit)))
                    .on_click(click(key))
                    .child(self.hit_title(hit, i, cx))
                    .child(snippet(hit))
                    .into_any_element()
            }
            Row::PageGroup(g) => {
                let group = &grouped.pages[g];
                let hit = &hits[group.best];
                let pages = group.pages.len();
                base(("search-group", g).into(), false)
                    .aria_label(format!("{}, {pages} pages", hit.paper_title))
                    .aria_expanded(s.expanded.contains(&group.paper))
                    .on_click(click(key))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(title_text(hit.paper_title.clone()))
                            .child(badge(format!(
                                "{pages} page{}",
                                if pages == 1 { "" } else { "s" }
                            )))
                            .when(hit.deleted, |el| el.child(hint("in Trash"))),
                    )
                    .into_any_element()
            }
            Row::Page(_, i) => {
                let hit = &hits[i];
                base(("search-page", i).into(), true)
                    .aria_label(format!("{} — {}", hit.paper_title, source_label(hit)))
                    .on_click(click(key))
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap_2()
                            .child(badge(source_label(hit)))
                            .child(div().flex_1().min_w_0().child(snippet(hit)))
                            .child(self.copy_link_button(hit, i, cx)),
                    )
                    .into_any_element()
            }
            Row::More(g, hidden) => {
                let open = s.expanded.contains(&grouped.pages[g].paper);
                base(("search-more-pages", g).into(), true)
                    .aria_expanded(open)
                    .on_click(click(key))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_size(px(dims().font_small))
                            .text_color(rgb(tok().accent_text))
                            .child(icon(
                                if open {
                                    Icon::ChevronUp
                                } else {
                                    Icon::ChevronDown
                                },
                                tok().accent_text,
                            ))
                            .child(if open {
                                "Show fewer pages".to_string()
                            } else {
                                format!("{hidden} more page{}", if hidden == 1 { "" } else { "s" })
                            }),
                    )
                    .aria_label(if open {
                        "Show fewer pages".to_string()
                    } else {
                        format!("{hidden} more pages")
                    })
                    .into_any_element()
            }
        }
    }
    fn hit_title(&self, hit: &SearchHit, i: usize, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(title_text(hit.paper_title.clone()))
            .child(badge(match hit.source {
                DocumentSource::Annotation => "Note".into(),
                _ => hit
                    .snippet_field
                    .map(|f| format!("{f:?}"))
                    .unwrap_or_else(|| source_label(hit)),
            }))
            .when(hit.deleted, |el| el.child(hint("in Trash")))
            .child(self.copy_link_button(hit, i, cx))
    }
    fn copy_link_button(&self, hit: &SearchHit, i: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let link = DeepLink {
            paper: hit.paper_id,
            target: match (hit.attachment_id, hit.page_index) {
                (Some(a), Some(p)) => LinkTarget::Page(a, p),
                (Some(a), None) => LinkTarget::Attachment(a),
                _ => LinkTarget::Paper,
            },
        }
        .to_string();
        Button::icon_only(("search-link", i), Icon::Copy, "Copy link")
            .ghost()
            .build()
            .flex_none()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                this.toast(ToastKind::Success, "Copied link", None, cx);
                this.status(format!("Copied {link}"), false, cx);
            }))
    }
    /// The header's search slot: the scope chip, the box (↓ enters the results) and the
    /// history menu.
    pub(super) fn search_slot(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let chip = self.shell.search_scope;
        let scope_label = match chip.scope() {
            Scope::Library => "All library".to_string(),
            other => format!("In: {}", self.scope_name(other)),
        };
        let history_open = self
            .menu
            .as_ref()
            .is_some_and(|m| m.kind == menu_ui::MenuKind::SearchHistory);
        div()
            .id("search-slot")
            .flex()
            .items_center()
            .gap_1()
            .flex_shrink(1.)
            .min_w(px(180.))
            .w(px(520.))
            .child(
                Button::new("search-scope", scope_label)
                    .trailing(Icon::ChevronDown)
                    .selected(chip.all)
                    .tip(Tip::command(crate::commands::shell_ids::SEARCH_ALL))
                    .build()
                    .flex_none()
                    .max_w(px(180.))
                    .overflow_hidden()
                    .aria_label("Search scope")
                    .on_click(cx.listener(|this, _, w, cx| this.toggle_search_all(w, cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .key_context(crate::ui::shortcuts::contexts::SEARCH_BOX)
                    .child(self.search.clone()),
            )
            .child(
                Button::icon_only("search-history", Icon::Clock, "Recent searches")
                    .ghost()
                    .selected(history_open)
                    .when(!history_open, |b| b.tip(Tip::command(sid::HISTORY)))
                    .build()
                    .flex_none()
                    .aria_expanded(history_open)
                    .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                        let at = point(
                            event.position().x - px(260.),
                            px(dims().toolbar_height + 4.),
                        );
                        this.open_menu(menu_ui::MenuKind::SearchHistory, at, window, cx);
                    })),
            )
    }
}

fn title_text(text: String) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .font_weight(FontWeight::SEMIBOLD)
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .child(text)
}

fn badge(text: String) -> Div {
    div()
        .flex_none()
        .px_2()
        .rounded(px(RADIUS.sm))
        .bg(rgb(tok().sidebar))
        .text_size(px(dims().font_caption))
        .child(text)
}

/// The hit's snippet as one wrapping text with its matches marked. #110: one text element,
/// so a long run wraps at the row's width instead of overflowing it as a separate box.
fn snippet(hit: &SearchHit) -> Div {
    let mut text = String::new();
    let mut marks = Vec::new();
    for (run, marked) in snippet_runs(&hit.snippet, &hit.highlights) {
        let start = text.len();
        text.push_str(&run.replace(['\r', '\n'], " "));
        if marked {
            marks.push((
                start..text.len(),
                HighlightStyle {
                    color: Some(rgb(tok().text).into()),
                    background_color: Some(rgb(tok().match_bg).into()),
                    ..Default::default()
                },
            ));
        }
    }
    div()
        .min_w_0()
        .text_size(px(dims().font_small))
        .text_color(rgb(tok().muted))
        .child(StyledText::new(text).with_highlights(marks))
}
