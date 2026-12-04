//! Framework-free paging/selection state. Query/filter/sort form one cursor identity.
//!
//! #93 (M6-10): one continuous list instead of explicit pages. The first keyset page
//! replaces the rows, later pages are appended as the list scrolls ([`Library::load_more`],
//! decided by `list_layout::should_prefetch`), and a refresh of the same list keeps the rows
//! on screen until enough of them are loaded again ([`Library::refresh`]).
use crate::list_layout::PAGE_SIZE;
use cm_protocol::{domain::*, library_query::*};
use std::collections::HashSet;
#[derive(Default)]
pub struct Library {
    pub query: LibraryQuery,
    /// Every loaded paper, in list order (keyset pages appended).
    pub papers: Vec<Paper>,
    /// Keyset cursor after the last loaded paper; `None` when the list is complete.
    pub next: Option<LibraryCursor>,
    /// Most recently selected last: keyboard movement and the details pane follow it.
    pub selected: Vec<PaperId>,
    /// Loaded papers with a PDF attachment (the PDF column).
    pub with_pdf: HashSet<PaperId>,
    pub generation: u64,
    pending: Option<Pending>,
    /// Filter and sort of the rows shown: a refresh with the same ones keeps the rows.
    shown: Option<(LibraryFilter, LibrarySort)>,
    /// Fixed end of a Shift range: the last plain or Cmd/Ctrl-clicked row.
    anchor: Option<PaperId>,
    /// The last "more" request failed: continuous scrolling waits for the user (a scroll, a
    /// Reload) instead of resending it on every frame.
    more_failed: bool,
}
/// How a row click combines with the current selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClickKind {
    /// Cmd (macOS) / Ctrl: add or remove one row.
    pub toggle: bool,
    /// Shift: select the rows between the anchor and this one.
    pub range: bool,
}
/// The request in flight.
enum Pending {
    /// The first page of a new list (the rows were cleared).
    First,
    /// The next page, appended.
    More,
    /// The same list loaded again: pages collect here while the old rows stay visible, and
    /// replace them once `until` papers (or the whole list) are in.
    Refill {
        rows: Vec<Paper>,
        with_pdf: Vec<PaperId>,
        until: usize,
        /// The cursor for the next refill page once a reply asked for one (taken by
        /// [`Library::follow_up`]).
        next: Option<LibraryCursor>,
    },
}
/// "1 paper" / "N papers" for status texts.
pub fn papers_count(n: usize) -> String {
    if n == 1 {
        "1 paper".into()
    } else {
        format!("{n} papers")
    }
}
fn append(rows: &mut Vec<Paper>, page: Vec<Paper>) {
    // Keyset pages do not overlap, but a paper edited between two pages could move into
    // the next one; show it once.
    let seen: HashSet<PaperId> = rows.iter().map(|p| p.id).collect();
    rows.extend(page.into_iter().filter(|p| !seen.contains(&p.id)));
}
impl Library {
    /// Footer of the paper list: "100+ papers · 1 selected · loading…" ("+": more load as
    /// the list scrolls).
    pub fn page_summary(&self, loading: bool) -> String {
        let count = if self.next.is_some() {
            format!("{}+ papers", self.papers.len())
        } else {
            papers_count(self.papers.len())
        };
        format!(
            "{count}{}{}",
            match self.selected.len() {
                0 => String::new(),
                n => format!(" · {n} selected"),
            },
            if loading { " · loading…" } else { "" }
        )
    }
    fn identity(&self) -> (LibraryFilter, LibrarySort) {
        (self.query.filter.clone(), self.query.sort)
    }
    /// A new list (another filter, sort or scope): the rows are cleared and the first page
    /// is requested.
    pub fn reload(&mut self) -> LibraryQuery {
        self.generation += 1;
        self.more_failed = false;
        self.pending = Some(Pending::First);
        self.query.after = None;
        self.query.limit = PAGE_SIZE;
        self.next = None;
        self.shown = None;
        // A new filter/sort starts a new cursor identity; old rows no longer apply.
        self.papers.clear();
        self.with_pdf.clear();
        self.query.clone()
    }
    /// #96 the rows shown no longer belong to this filter although it is unchanged (a smart
    /// collection's query was edited: same ID, other members). The next load is a new list
    /// ([`Self::reload`]), and a reply to anything requested before is stale.
    pub fn invalidate(&mut self) {
        self.shown = None;
        self.generation += 1;
        self.pending = None;
        self.more_failed = false;
    }
    /// #96 a list whose rows cannot be vouched for (a smart collection whose query failed):
    /// nothing is shown rather than the rows of an older definition.
    pub fn clear_rows(&mut self) {
        self.invalidate();
        self.papers.clear();
        self.with_pdf.clear();
        self.next = None;
    }
    /// Whether the rows shown belong to the current filter and sort.
    pub fn same_list(&self) -> bool {
        self.shown.as_ref() == Some(&self.identity())
    }
    /// Load the same list again (it may have changed) without clearing it: at least `keep`
    /// papers are loaded before the new rows replace the old ones. A different list is a
    /// [`Self::reload`].
    pub fn refresh(&mut self, keep: usize) -> LibraryQuery {
        if !self.same_list() {
            return self.reload();
        }
        self.generation += 1;
        self.more_failed = false;
        self.pending = Some(Pending::Refill {
            rows: vec![],
            with_pdf: vec![],
            until: keep.max(1),
            next: None,
        });
        self.query.after = None;
        self.query.limit = PAGE_SIZE;
        self.query.clone()
    }
    /// The next keyset page, to append (continuous scrolling). None while a request is in
    /// flight or when everything is loaded.
    pub fn load_more(&mut self) -> Option<LibraryQuery> {
        if self.pending.is_some() {
            return None;
        }
        let mut query = self.query.clone();
        query.after = Some(self.next.clone()?);
        query.limit = PAGE_SIZE;
        self.generation += 1;
        self.pending = Some(Pending::More);
        Some(query)
    }
    /// The last next-page request failed and no user action asked for it again.
    pub fn more_failed(&self) -> bool {
        self.more_failed
    }
    /// A user action (a scroll) may ask for the failed next page once more.
    pub fn retry_more(&mut self) {
        self.more_failed = false;
    }
    /// A request is in flight (first page, more, or a refresh).
    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }
    /// The next page is being appended.
    pub fn loading_more(&self) -> bool {
        matches!(self.pending, Some(Pending::More))
    }
    /// The request a refresh needs next (it has not loaded `keep` papers yet), if any.
    pub fn follow_up(&mut self) -> Option<LibraryQuery> {
        let Some(Pending::Refill { next, .. }) = &mut self.pending else {
            return None;
        };
        let mut query = self.query.clone();
        query.after = Some(next.take()?);
        self.generation += 1;
        Some(query)
    }
    pub fn fail(&mut self, generation: u64) -> bool {
        if generation != self.generation {
            return false;
        }
        // The rows shown stay (a failed refresh keeps the old ones, a failed "more" keeps
        // its cursor so the next scroll retries).
        if matches!(self.pending, Some(Pending::More)) {
            self.more_failed = true;
        }
        self.pending = None;
        true
    }
    pub fn complete(&mut self, generation: u64, page: LibraryPage) -> bool {
        if generation != self.generation {
            return false;
        }
        let identity = self.identity();
        match self.pending.take() {
            None => return false,
            Some(Pending::First) => {
                self.papers = page.papers;
                self.with_pdf = page.with_pdf.into_iter().collect();
                self.next = page.next;
                self.shown = Some(identity);
            }
            Some(Pending::More) => {
                self.more_failed = false;
                append(&mut self.papers, page.papers);
                self.with_pdf.extend(page.with_pdf);
                self.next = page.next;
            }
            Some(Pending::Refill {
                mut rows,
                mut with_pdf,
                until,
                ..
            }) => {
                append(&mut rows, page.papers);
                with_pdf.extend(page.with_pdf);
                if rows.len() >= until || page.next.is_none() {
                    self.papers = rows;
                    self.with_pdf = with_pdf.into_iter().collect();
                    self.next = page.next;
                    self.shown = Some(identity);
                } else {
                    self.pending = Some(Pending::Refill {
                        rows,
                        with_pdf,
                        until,
                        next: page.next,
                    });
                }
            }
        }
        true
    }
    pub fn has_pdf(&self, id: PaperId) -> bool {
        self.with_pdf.contains(&id)
    }
    /// Row reached by moving `delta` rows from the most recently selected visible
    /// paper. With no visible selection, Down starts at the first row and Up at
    /// the last. Movement clamps to the loaded rows; moving near the end loads the next
    /// page (continuous scrolling follows the selection into view).
    pub fn adjacent(&self, delta: isize) -> Option<PaperId> {
        let last = self.papers.len().checked_sub(1)?;
        let current = self
            .selected
            .iter()
            .rev()
            .find_map(|id| self.papers.iter().position(|p| p.id == *id));
        let index = match current {
            Some(i) => i.saturating_add_signed(delta).min(last),
            None if delta < 0 => last,
            None => 0,
        };
        Some(self.papers[index].id)
    }
    /// First or last row of the loaded page (Vim `gg` / `G`).
    pub fn edge(&self, last: bool) -> Option<PaperId> {
        if last {
            self.papers.last()
        } else {
            self.papers.first()
        }
        .map(|p| p.id)
    }
    /// Position of a paper in the loaded page, used to keep it scrolled into view.
    pub fn index_of(&self, id: PaperId) -> Option<usize> {
        self.papers.iter().position(|p| p.id == id)
    }
    /// Make `id` the whole selection, e.g. when a search hit or `paper://` link opens it in
    /// the editor, so actions on "the selection" (export Selected) follow the open paper.
    /// Unlike `select`, never toggles it off.
    pub fn select_only(&mut self, id: PaperId) {
        self.selected.clear();
        self.selected.push(id);
        self.anchor = Some(id);
    }
    /// #106 bring back a list's selection (tab switch, Back, restart); the most recently
    /// selected paper is last and becomes the anchor.
    pub fn restore_selection(&mut self, selected: Vec<PaperId>) {
        self.anchor = selected.last().copied();
        self.selected = selected;
    }
    pub fn select(&mut self, id: PaperId, multiple: bool) {
        if !multiple {
            self.selected.clear();
        }
        if let Some(index) = self.selected.iter().position(|p| *p == id) {
            self.selected.remove(index);
        } else {
            self.selected.push(id);
        }
        self.anchor = Some(id);
    }
    /// The row keyboard movement starts from and the details pane shows: the most
    /// recently selected paper that is on the loaded page.
    pub fn focused(&self) -> Option<PaperId> {
        self.selected
            .iter()
            .rev()
            .find(|id| self.index_of(**id).is_some())
            .copied()
    }
    /// Mouse selection. Plain: only this row. Cmd/Ctrl: toggle this row, keeping the rest.
    /// Shift: the rows from the anchor to this one (replacing the selection, or added to
    /// it with Cmd/Ctrl as well). The anchor stays put across Shift clicks, so a range
    /// can be grown and shrunk from the same end. Returns the paper to show, if any.
    pub fn click(&mut self, id: PaperId, kind: ClickKind) -> Option<PaperId> {
        let anchor = self.anchor.filter(|a| self.index_of(*a).is_some());
        match (kind.range, anchor) {
            (true, Some(anchor)) => {
                let range = self.range(anchor, id);
                if kind.toggle {
                    self.selected.retain(|p| !range.contains(p));
                    self.selected.extend(range);
                } else {
                    self.selected = range;
                }
            }
            _ if kind.toggle => {
                self.select(id, true);
                return self.focused();
            }
            _ => self.select_only(id),
        }
        Some(id)
    }
    /// Shift+Up/Down: move the moving end of the range by `delta` rows (clamped to the
    /// page) and select everything between it and the anchor. Returns the new end.
    pub fn extend(&mut self, delta: isize) -> Option<PaperId> {
        let head = self.adjacent(delta)?;
        let anchor = self
            .anchor
            .filter(|a| self.index_of(*a).is_some())
            .or(self.focused())
            .unwrap_or(head);
        self.anchor = Some(anchor);
        self.selected = self.range(anchor, head);
        Some(head)
    }
    /// Right-click on a selected row: keep the selection, make that row the focused one
    /// (the one "Open" shows). A row outside the selection becomes the whole selection.
    pub fn focus_within(&mut self, id: PaperId) -> Option<PaperId> {
        if let Some(index) = self.selected.iter().position(|p| *p == id) {
            self.selected.remove(index);
            self.selected.push(id);
        } else {
            self.select_only(id);
        }
        Some(id)
    }
    /// Every loaded row (Cmd/Ctrl+A); the focused row stays focused.
    pub fn select_all(&mut self) -> Option<PaperId> {
        let focused = self.focused();
        self.selected = self.papers.iter().map(|p| p.id).collect();
        if let Some(id) = focused {
            self.selected.retain(|p| *p != id);
            self.selected.push(id);
        }
        self.anchor = self.anchor.or(self.selected.first().copied());
        self.focused()
    }
    /// Selected papers in table order (for bulk actions and copied citations).
    pub fn selected_in_order(&self) -> Vec<PaperId> {
        self.papers
            .iter()
            .map(|p| p.id)
            .filter(|id| self.selected.contains(id))
            .collect()
    }
    /// Rows from `from` to `to` inclusive, ordered so that `to` comes last.
    fn range(&self, from: PaperId, to: PaperId) -> Vec<PaperId> {
        let (Some(a), Some(b)) = (self.index_of(from), self.index_of(to)) else {
            return vec![to];
        };
        let rows = self.papers.iter().map(|p| p.id);
        if a <= b {
            rows.skip(a).take(b - a + 1).collect()
        } else {
            let mut ids: Vec<_> = rows.skip(b).take(a - b + 1).collect();
            ids.reverse();
            ids
        }
    }
}
/// The loaded page's version of the paper the editor shows, when it is newer than the
/// editor's copy (changed by another client or a background job since the editor loaded
/// it). None for a new draft, a paper not on this page, or a row that is the same or older
/// — for example a page loaded before a search hit fetched the latest version into the
/// editor. `updated_at` is the store's fixed-width UTC timestamp
/// (`%Y-%m-%dT%H:%M:%fZ`), so it orders as text. Callers refresh a clean editor from it and
/// leave unsaved local edits alone (#84 review).
pub fn newer_row<'a>(editor: Option<&Paper>, page: &'a [Paper]) -> Option<&'a Paper> {
    let editor = editor?;
    page.iter()
        .find(|p| p.id == editor.id)
        .filter(|p| *p != editor && is_newer(&p.updated_at, &editor.updated_at))
}
/// Whether a stored `updated_at` is later than `base` (#84: the store's fixed-width UTC
/// text orders as text). #89 uses the same comparison for a draft's base version.
pub fn is_newer(stored: &Option<String>, base: &Option<String>) -> bool {
    stored > base
}
