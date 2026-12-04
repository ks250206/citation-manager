//! #21 cross search requests and replies, opening hits at the right attachment/page/
//! characters, in-PDF find over extracted text, PDF Vim keys and `paper://` links. The #90
//! unified search component (box, chips, grouped results) is `unified_search_ui`.
use super::*;
use crate::{
    deep_links::{DeepLink, Target},
    search::{
        self as presentation, find_start, focus_text,
        unified::{ChipKind, Grouped, Incremental, RowKey, SearchHistory, SearchSpec},
    },
};
use cm_protocol::search::{
    ExtractionState, FulltextReply, FulltextRequest, PageTextRequest, SearchCoverage, SearchHit,
    SearchPage, SearchReply, SearchRequest, ShortTermScope,
};
use std::collections::HashSet;

/// Stored-text reads per find (50 pages each) before reporting a partial result.
const MAX_FIND_CALLS: u32 = 40;

pub(super) enum SearchOp {
    /// First page (`false`) or "load more" (`true`), tagged with the search sequence it
    /// answers; replies for an older search are dropped.
    Results(bool, u64),
    FindPages {
        attachment: AttachmentId,
        calls: u32,
        generation: u64,
    },
}

/// Where to go once the paper (and its attachment list) has loaded.
#[derive(Clone)]
pub(super) struct OpenTarget {
    pub paper: PaperId,
    pub attachment: Option<AttachmentId>,
    pub page: Option<u32>,
    pub focus: Option<String>,
    pub annotation: Option<String>,
}

/// A query error message with its suggested corrections `(start, end, replacement)`.
pub(super) type QueryError = (String, Vec<(usize, usize, String)>);

/// #90 why the results show no hits yet (besides "no results in the searched areas").
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Waiting {
    None,
    /// Typing: the search runs after the quiet time.
    Typing,
    /// 1–2 character terms: they run on ↩ only.
    ShortTerms(Vec<String>),
    /// The DSL does not parse yet: ↩ shows what to fix.
    Incomplete,
    /// No paper matches the chips the DSL cannot say (Type / Author / No PDF).
    NoPapers,
}

pub(super) struct SearchState {
    /// The active Search tab shows the results pane (its query has text), not the table.
    pub fulltext: bool,
    pub request: Option<SearchRequest>,
    pub hits: Vec<SearchHit>,
    pub total: u32,
    pub coverage: Option<SearchCoverage>,
    pub next: Option<SearchRequest>,
    pub errors: Vec<QueryError>,
    pub loading: bool,
    pub open: Option<OpenTarget>,
    /// Bumped for every new search (not "load more"); stale replies are ignored.
    pub seq: u64,
    /// The query text exactly as sent (trimmed); correction offsets refer to it.
    pub sent_query: String,
    /// #90 the query in the header box (text, target, chips) of the active Search tab.
    pub spec: SearchSpec,
    /// The query was run with ↩ (short terms included); chip / target changes keep that.
    pub confirmed: bool,
    /// Debounce and staleness: a reply is shown only for the current generation.
    pub inc: Incremental,
    pub waiting: Waiting,
    /// A prefilter was cut to the papers the service accepts (said above the results).
    pub narrowed: Option<String>,
    /// The full-text request waiting for its prefilter's papers, with its generation.
    pub prefilter: Option<(u64, SearchRequest)>,
    pub grouped: Grouped,
    /// The keyboard cursor in the results (an ID, never a row number).
    pub cursor: Option<RowKey>,
    /// Papers whose page hits are all shown.
    pub expanded: HashSet<PaperId>,
    pub scroll: ScrollHandle,
    /// Scroll offset to restore once a tab's results are back.
    pub restore_scroll: Option<f32>,
    pub results_focus: FocusHandle,
    /// The typed chip being edited (Year, Type, Author) and its field.
    pub chip_edit: Option<ChipKind>,
    pub chip_input: Entity<TextInput>,
    pub chip_error: Option<String>,
    /// Searches run on this computer (saved with the window session, clearable).
    pub history: SearchHistory,
}
impl SearchState {
    pub fn new(cx: &mut Context<LibraryView>) -> Self {
        Self {
            fulltext: false,
            request: None,
            hits: vec![],
            total: 0,
            coverage: None,
            next: None,
            errors: vec![],
            loading: false,
            open: None,
            seq: 0,
            sent_query: String::new(),
            spec: SearchSpec::default(),
            confirmed: false,
            inc: Incremental::default(),
            waiting: Waiting::None,
            narrowed: None,
            prefilter: None,
            grouped: Grouped::default(),
            cursor: None,
            expanded: HashSet::new(),
            scroll: ScrollHandle::new(),
            restore_scroll: None,
            results_focus: cx.focus_handle(),
            chip_edit: None,
            chip_input: cx.new(|cx| TextInput::new("2018..2024", cx)),
            chip_error: None,
            history: SearchHistory::default(),
        }
    }
    /// Forget the shown results (a new query, scope or tab): nothing of another query stays.
    pub fn clear_results(&mut self) {
        self.request = None;
        self.next = None;
        self.total = 0;
        self.hits.clear();
        self.grouped = Grouped::default();
        self.errors.clear();
        self.coverage = None;
        self.loading = false;
        self.narrowed = None;
        self.prefilter = None;
        self.waiting = Waiting::None;
        self.sent_query.clear();
    }
}

pub(super) struct FindState {
    pub input: Entity<TextInput>,
    pub open: bool,
    pub query: String,
    pub attachment: Option<AttachmentId>,
    /// Pages with matches (from stored text), in order, with their counts.
    pub pages: Vec<(u32, usize)>,
    pub current: usize,
    pub status: String,
    /// Stored text unavailable: matches come only from pages already rendered.
    pub loaded_only: bool,
    pub last_g: Option<std::time::Instant>,
    /// Page the find was started from (an opened hit's page): the cursor starts at the
    /// first match on or after it instead of jumping to the first match.
    pub anchor: Option<u32>,
    /// Bumped when a find starts, is closed or its attachment goes away; replies from an
    /// older chain are dropped so two chains never merge their pages.
    pub generation: u64,
    /// PR #121 review: the PDF tab the find was started in (duplicates do not share it);
    /// #95 and its pane (the two panes of a Split View do not share it either).
    pub pane: Option<(crate::shell::TabId, crate::shell::split::Side)>,
}
impl FindState {
    pub fn new(cx: &mut Context<LibraryView>) -> Self {
        Self {
            input: cx.new(|cx| TextInput::new("Find in PDF", cx)),
            open: false,
            query: String::new(),
            attachment: None,
            pane: None,
            pages: vec![],
            current: 0,
            status: String::new(),
            loaded_only: false,
            last_g: None,
            anchor: None,
            generation: 0,
        }
    }
}

impl LibraryView {
    /// Send a full-text request. A new search (`!more`) answers the current generation, so
    /// any later change drops its reply; "load more" continues the shown one.
    pub(super) fn search_send(&mut self, request: SearchRequest, more: bool) {
        let sender = self.sender.clone();
        if !more {
            self.find_search.seq = self.find_search.inc.generation();
            self.find_search.next = None;
            self.find_search.total = 0;
        }
        let seq = self.find_search.seq;
        self.find_search.loading = true;
        let follow = request.clone();
        let sent = self.client.search(
            request,
            Box::new(move |result| {
                let _ = sender.send(Message {
                    lane: Lane::Pdf,
                    ticket: 0,
                    event: Event::Search(Box::new(SearchOp::Results(more, seq)), Box::new(result)),
                });
            }),
        );
        self.find_search.request = Some(follow);
        if sent.is_err() {
            self.find_search.loading = false;
            self.message = "Full-text search needs the library service".into();
            self.error = true;
        }
    }
    pub(super) fn load_more(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.find_search.next.clone() {
            self.search_send(next, true);
            cx.notify();
        }
    }
    pub(super) fn search_all_pages(&mut self, cx: &mut Context<Self>) {
        if let Some(mut request) = self.find_search.request.clone() {
            request.short_term_scope = ShortTermScope::AllPages;
            request.cursor = None;
            self.find_search.inc.now();
            self.find_search.hits.clear();
            self.find_search.grouped = Grouped::default();
            self.find_search.coverage = None;
            self.search_send(request, false);
            cx.notify();
        }
    }
    pub(super) fn search_reply(
        &mut self,
        op: SearchOp,
        result: Result<SearchReply, ServiceError>,
        cx: &mut Context<Self>,
    ) {
        // #90 only the latest query in the latest scope: a reply for a generation that was
        // superseded (typing, a chip, the scope, another tab) is dropped.
        if let SearchOp::Results(_, seq) = op
            && (seq != self.find_search.seq || !self.find_search.inc.is_current(seq))
        {
            return;
        }
        self.find_search.loading = false;
        match (op, result) {
            (SearchOp::Results(more, _), Ok(SearchReply::Results(page))) => {
                let SearchPage {
                    hits,
                    next_page,
                    total_hits,
                    coverage,
                } = *page;
                if !more {
                    self.find_search.hits.clear();
                }
                self.find_search.hits.extend(hits);
                self.find_search.grouped = Grouped::group(&self.find_search.hits);
                if let Some(offset) = self.find_search.restore_scroll.take() {
                    self.find_search
                        .scroll
                        .set_offset(point(px(0.), px(-offset)));
                }
                self.find_search.total = total_hits;
                let cursor = next_page.or(coverage.continuation);
                self.find_search.next = cursor.and_then(|c| {
                    self.find_search.request.clone().map(|mut r| {
                        r.cursor = Some(c);
                        r
                    })
                });
                self.find_search.coverage = Some(coverage);
                self.status(
                    format!("{} result(s)", self.find_search.hits.len()),
                    false,
                    cx,
                );
            }
            (SearchOp::Results(..), Ok(SearchReply::Invalid(errors))) => {
                self.find_search.hits.clear();
                self.find_search.grouped = Grouped::default();
                self.find_search.next = None;
                self.find_search.total = 0;
                self.find_search.coverage = None;
                self.find_search.errors = errors
                    .diagnostics
                    .into_iter()
                    .map(|d| {
                        (
                            d.message,
                            d.corrections
                                .into_iter()
                                .map(|c| (c.start, c.end, c.replacement))
                                .collect(),
                        )
                    })
                    .collect();
                self.status(
                    "The search needs a small fix — see the suggestions",
                    true,
                    cx,
                );
            }
            (SearchOp::Results(..), Err(e)) => {
                self.find_search.next = None;
                self.status(format!("Search failed: {e}"), true, cx)
            }
            (SearchOp::FindPages { .. }, _) => {}
        }
        cx.notify();
    }
    /// Apply a parser correction to the query (byte range into the original text).
    pub(super) fn apply_correction(
        &mut self,
        start: usize,
        end: usize,
        replacement: String,
        cx: &mut Context<Self>,
    ) {
        // Offsets refer to the query as sent (trimmed), not the raw field text.
        let query = self.find_search.sent_query.clone();
        if start <= end
            && end <= query.len()
            && query.is_char_boundary(start)
            && query.is_char_boundary(end)
        {
            let fixed = format!("{}{}{}", &query[..start], replacement, &query[end..]);
            self.search.update(cx, |f, cx| f.set_text(fixed, cx));
            self.header_search(cx);
        }
    }
    /// Open a hit (or a deep link): load the paper, then its attachment and page.
    pub(super) fn open_target(&mut self, target: OpenTarget, cx: &mut Context<Self>) {
        // #89 the open paper's edits stay as its draft (refused only if they cannot).
        if !self.park_draft(cx) {
            return;
        }
        let paper = target.paper;
        // #94 a hit in a PDF (or a link to one) opens that PDF's tab; the page jump waits for
        // the paper's attachment list (`continue_open`) and is a step of the tab's page
        // history.
        if let Some(attachment) = target.attachment {
            self.open_pdf(
                crate::shell::PdfRef { paper, attachment },
                None,
                crate::shell::OpenMode::Reuse,
                cx,
            );
            // Opening the tab ends earlier opens; this one continues when the list arrives —
            // only if the tab is shown (PR #121 review: a full strip leaves another tab active,
            // and the later reply must not start a find or a jump there).
            if self.active_pdf().map(|(_, p)| p) != Some(crate::shell::PdfRef { paper, attachment })
            {
                cx.notify();
                return;
            }
            self.find_search.open = Some(target);
            if self.editor.as_ref().map(|p| p.id) == Some(paper)
                && self.host.paper == Some(paper)
                && !self.busy(Lane::Attachments)
            {
                self.continue_open(cx);
            }
            cx.notify();
            return;
        }
        // #94 a PDF or Paper tab shows its own paper: the paper of a hit or link goes to its
        // Paper tab there instead of replacing what that tab shows.
        if !self.shell.browsing() && self.shell.route.is_none() {
            self.open_paper_tab_for(paper, cx);
            if target.annotation.is_some()
                && self
                    .inspector
                    .sections
                    .open(crate::inspector::Section::Notes)
            {
                self.session_changed();
            }
            self.find_search.open = Some(target);
            if self.editor.as_ref().map(|p| p.id) == Some(paper) {
                self.continue_open(cx);
            }
            cx.notify();
            return;
        }
        // #108 a note hit opens the Inspector's Notes section (the old Notes tab).
        if target.annotation.is_some() && target.attachment.is_none() {
            if self
                .inspector
                .sections
                .open(crate::inspector::Section::Notes)
            {
                self.session_changed();
            }
            self.inspector.pending_scroll = Some(crate::inspector::Section::Notes);
        }
        self.find_search.open = Some(target);
        self.load_paper(paper);
        cx.notify();
    }
    /// Called when the attachment list of the opened paper arrives.
    pub(super) fn continue_open(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.find_search.open.clone() else {
            return;
        };
        if self.editor.as_ref().map(|p| p.id) != Some(target.paper) {
            return;
        }
        self.find_search.open = None;
        if let Some(annotation) = &target.annotation
            && let Ok(id) = uuid::Uuid::parse_str(annotation)
        {
            let id = cm_protocol::annotations::AnnotationId(id);
            self.ann_select_when_loaded(id, cx);
        }
        let Some(attachment) = target.attachment else {
            return;
        };
        if !self
            .host
            .attachments
            .iter()
            .any(|(a, _)| a.id == attachment)
        {
            self.status("That PDF is no longer attached to this paper", true, cx);
            return;
        }
        self.host.selected = Some(attachment);
        if let Some(page) = target.page {
            self.request_jump(attachment, page);
        }
        if let Some(text) = target.focus {
            self.find
                .input
                .update(cx, |f, cx| f.set_text(text.clone(), cx));
            self.find.open = true;
            // Keep the hit's page even when the text also occurs earlier in the PDF.
            self.start_find(attachment, text, target.page, cx);
        }
        cx.notify();
    }
    pub(super) fn open_hit(&mut self, hit: &SearchHit, cx: &mut Context<Self>) {
        // #90 a search that led somewhere is worth remembering (typing alone is not).
        self.remember_search();
        self.open_target(
            OpenTarget {
                paper: hit.paper_id,
                attachment: hit.attachment_id,
                page: hit.page_index,
                focus: (hit.source == cm_protocol::search::DocumentSource::Page
                    && hit.page_index.is_some())
                .then(|| focus_text(hit))
                .flatten(),
                annotation: hit.annotation_id.clone(),
            },
            cx,
        );
    }
    pub(super) fn open_link(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(link) = DeepLink::parse(text) else {
            self.status("The clipboard does not contain a paper:// link", true, cx);
            return;
        };
        let (attachment, page, annotation) = match link.target {
            Target::Paper => (None, None, None),
            Target::Attachment(a) => (Some(a), None, None),
            Target::Page(a, p) => (Some(a), Some(p), None),
            Target::Annotation(n) => (None, None, Some(n.to_string())),
        };
        self.open_target(
            OpenTarget {
                paper: link.paper,
                attachment,
                page,
                focus: None,
                annotation,
            },
            cx,
        );
    }
    pub(super) fn copy_link(&mut self, cx: &mut Context<Self>) {
        // PR #121 review: in a PDF tab the link names the tab's paper and attachment, never
        // the paper still in the form (it can differ while the tab's paper loads).
        let (paper, target) = match (self.active_pdf(), &self.viewer) {
            (Some((_, pdf)), viewer) => {
                let page = viewer
                    .as_ref()
                    .filter(|v| self.pdf_shown() && v.attachment_id() == pdf.attachment)
                    .map_or(0, |v| v.shown_page());
                let paper = crate::shell::pdf::pdf_action_paper(
                    crate::shell::pdf::PdfAction::Names,
                    pdf.paper,
                    self.editor.as_ref().map(|p| p.id),
                );
                (paper, Target::Page(pdf.attachment, page))
            }
            (None, _) => (self.editor.as_ref().map(|p| p.id), Target::Paper),
        };
        let Some(paper) = paper else {
            self.status("Select a paper first", true, cx);
            return;
        };
        let link = DeepLink { paper, target }.to_string();
        cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
        self.toast(ToastKind::Success, "Copied link", None, cx);
        self.status(format!("Copied {link}"), false, cx);
    }

    // ---- In-PDF find over stored (extracted) page text ----

    pub(super) fn start_find(
        &mut self,
        attachment: AttachmentId,
        query: String,
        anchor: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        self.find.generation += 1;
        self.find.anchor = anchor;
        self.find.query = query.trim().to_owned();
        self.find.attachment = Some(attachment);
        // PR #121 review: the find (and its jumps) belongs to the tab it was started in, #95
        // and to its pane.
        self.find.pane = self
            .active_pane()
            .filter(|(_, _, pdf)| pdf.attachment == attachment)
            .map(|(tab, side, _)| (tab, side));
        self.find.pages.clear();
        self.find.current = 0;
        self.find.loaded_only = false;
        if self.find.query.is_empty() {
            self.find.status.clear();
            cx.notify();
            return;
        }
        self.find.status = "Searching…".into();
        self.find_pages(attachment, 0, 0);
        cx.notify();
    }
    fn find_pages(&mut self, attachment: AttachmentId, from_page: u32, calls: u32) {
        let sender = self.sender.clone();
        let generation = self.find.generation;
        let request = FulltextRequest::Pages(PageTextRequest {
            attachment,
            from_page,
            max_pages: 50,
            max_chars: 400_000,
        });
        let sent = self.client.fulltext(
            request,
            Box::new(move |result| {
                let _ = sender.send(Message {
                    lane: Lane::Pdf,
                    ticket: 0,
                    event: Event::Find(
                        Box::new(SearchOp::FindPages {
                            attachment,
                            calls,
                            generation,
                        }),
                        Box::new(result),
                    ),
                });
            }),
        );
        if sent.is_err() {
            self.find.loaded_only = true;
            self.find.status = "Full text unavailable; searching rendered pages only".into();
        }
    }
    pub(super) fn find_reply(
        &mut self,
        op: SearchOp,
        result: Result<FulltextReply, ServiceError>,
        cx: &mut Context<Self>,
    ) {
        let SearchOp::FindPages {
            attachment,
            calls,
            generation,
        } = op
        else {
            return;
        };
        if generation != self.find.generation
            || self.find.attachment != Some(attachment)
            || self.find.query.is_empty()
        {
            return;
        }
        match result {
            Ok(FulltextReply::Pages(read)) => {
                let state = read.extraction.state;
                for page in &read.pages {
                    let n = presentation::count_in_text(&page.text, &self.find.query);
                    if n > 0 {
                        self.find.pages.push((page.page_index, n));
                    }
                }
                let indexed = matches!(state, ExtractionState::Complete | ExtractionState::Partial);
                let capped = read.next_page.is_some() && calls + 1 >= MAX_FIND_CALLS;
                if let Some(next) = read.next_page
                    && !capped
                {
                    self.find_pages(attachment, next, calls + 1)
                }
                if read.next_page.is_none() || capped {
                    let total: usize = self.find.pages.iter().map(|(_, n)| n).sum();
                    self.find.status = if !indexed && self.find.pages.is_empty() {
                        self.find.loaded_only = true;
                        format!(
                            "PDF text not indexed ({}); matching rendered pages only",
                            extraction_label(state)
                        )
                    } else if total == 0 {
                        "No matches".into()
                    } else {
                        format!("{total} match(es) on {} page(s)", self.find.pages.len())
                    };
                    if capped {
                        self.find.status.push_str(" — stopped after 2000 pages");
                    }
                    if let Some((current, jump)) = find_start(&self.find.pages, self.find.anchor) {
                        self.find.current = current;
                        // Only into the pane the find was started in (not a duplicate tab, not
                        // the other pane of a split).
                        if let Some(page) = jump
                            && self.active_pane().map(|(tab, side, _)| (tab, side))
                                == self.find.pane
                        {
                            self.request_jump(attachment, page);
                        }
                    }
                }
            }
            Ok(_) => {}
            Err(e) => {
                self.find.loaded_only = true;
                self.find.status = format!("Full text unavailable ({e}); rendered pages only");
            }
        }
        cx.notify();
    }
    pub(super) fn find_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(attachment) = self.find.attachment else {
            return;
        };
        // #94 the matches belong to the PDF tab they were found in (PR #121 review: not to a
        // duplicate tab on the same document), #95 and to its pane.
        if self
            .active_pane()
            .map(|(tab, side, p)| (tab, side, p.attachment))
            != self.find.pane.map(|(tab, side)| (tab, side, attachment))
        {
            return;
        }
        if self.find.pages.is_empty() {
            return;
        }
        let n = self.find.pages.len();
        self.find.current = if forward {
            (self.find.current + 1) % n
        } else {
            (self.find.current + n - 1) % n
        };
        let page = self.find.pages[self.find.current].0;
        self.request_jump(attachment, page);
        self.find.status = format!("Page {} of {} with matches", self.find.current + 1, n);
        cx.notify();
    }
    /// Forget find results (and any pending jump) that belong to another attachment.
    pub(super) fn reset_find(&mut self) {
        self.find.generation += 1;
        self.find.anchor = None;
        self.find.query.clear();
        self.find.pages.clear();
        self.find.current = 0;
        self.find.status.clear();
        self.find.attachment = None;
        self.find.pane = None;
        self.find.loaded_only = false;
    }
    /// Where keyboard focus goes on the Library screen: the table, or the results list while
    /// the full-text results are shown.
    pub(super) fn list_focus(&self) -> FocusHandle {
        if self.find_search.fulltext {
            self.find_search.results_focus.clone()
        } else {
            self.table_focus.clone()
        }
    }
    pub(super) fn subscribe_search_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.subscribe_in(
            &self.find.input,
            window,
            |this, _, _: &text_input::Submitted, _, cx| {
                let query = this.find.input.read(cx).content.to_string();
                if this.find.query == query.trim() && !this.find.pages.is_empty() {
                    this.find_step(true, cx);
                } else if let Some((_, pdf)) = this.active_pdf() {
                    this.start_find(pdf.attachment, query, None, cx);
                }
            },
        )
        .detach();
    }
    /// PDF Vim keys in the page area (text fields never reach this handler):
    /// j/k scroll, J/K next/previous page, gg/G first/last page, h highlight selection,
    /// a annotation list, / find, n/N next/previous match.
    pub(super) fn viewer_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.vim || self.palette_open {
            return;
        }
        let m = &event.keystroke.modifiers;
        if m.control || m.platform || m.alt || m.function {
            return;
        }
        let Some(ch) = event.keystroke.key_char.as_deref() else {
            return;
        };
        let gg = self
            .find
            .last_g
            .take()
            .is_some_and(|t| t.elapsed() < Duration::from_millis(1000));
        // Keys that run a command come from `ui::shortcuts::VIEWER_VIM`, the table the
        // tooltips and the palette read; j/k scroll and gg is a two-key sequence.
        let command = crate::ui::shortcuts::viewer_vim_command(ch);
        use crate::commands::pdf_ids as pdf;
        let handled = match (ch, command) {
            ("j" | "k", _) => {
                if let Some(v) = &mut self.viewer {
                    v.scroll_by(if ch == "j" { 80.0 } else { -80.0 });
                }
                true
            }
            (_, Some(id @ (pdf::NEXT_PAGE | pdf::PREVIOUS_PAGE))) => {
                self.viewer_turn(id == pdf::NEXT_PAGE, cx);
                true
            }
            // #94 gg / G jump (Back returns); j / k / J / K only page through.
            ("g", _) if gg => {
                if let Some(v) = &mut self.viewer {
                    v.jump_recorded(0);
                }
                self.session_changed();
                true
            }
            ("g", _) => {
                self.find.last_g = Some(std::time::Instant::now());
                true
            }
            ("G", _) => {
                if let Some(v) = &mut self.viewer {
                    v.jump_recorded(u32::MAX);
                }
                self.session_changed();
                true
            }
            (_, Some(id @ (pdf::HIGHLIGHT | pdf::SHOW_ANNOTATIONS | pdf::FIND))) => {
                self.run_command(id, window, cx);
                true
            }
            (_, Some(id @ (pdf::FIND_NEXT | pdf::FIND_PREVIOUS))) => {
                self.find_step(id == pdf::FIND_NEXT, cx);
                true
            }
            _ => false,
        };
        if handled {
            cx.stop_propagation();
            cx.notify();
        }
    }
}

fn extraction_label(state: ExtractionState) -> &'static str {
    match state {
        ExtractionState::Pending => "waiting for extraction",
        ExtractionState::Extracting => "extraction in progress",
        ExtractionState::Complete => "complete",
        ExtractionState::Partial => "partially indexed",
        ExtractionState::NoText => "image-only, no text",
        ExtractionState::Encrypted => "encrypted",
        ExtractionState::Malformed => "damaged",
        _ => "not indexed",
    }
}
