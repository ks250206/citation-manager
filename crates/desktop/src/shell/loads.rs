//! #106 which paper the details form may show next. Paper loads (`LibraryRequest::Get` on
//! the editor lane) are tied to the navigation that asked for them: a reply that arrives
//! after the user moved to another tab is dropped, and a Paper tab blocked by another
//! paper's unsaved edits loads its paper once those edits are saved or discarded.
//!
//! #89: unsaved edits normally move into their paper's draft (`crate::drafts`) and block
//! nothing. A Paper tab is blocked only when the edits cannot be kept as a draft (too many
//! drafts, too large, an IME conversion in progress, a new paper filled from a DOI lookup).
//! Framework-free; the GPUI shell keeps one [`PaperLoads`] per window.
use super::ObjectRef;
use cm_protocol::domain::PaperId;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PaperLoads {
    /// The paper the outstanding load is for. `None`: no load may replace the editor.
    expected: Option<PaperId>,
    /// The active Paper tab's paper, held back by unsaved edits to another paper.
    blocked: Option<PaperId>,
}

impl PaperLoads {
    /// A load of `paper` was sent; it replaces any earlier one.
    pub fn request(&mut self, paper: PaperId) {
        self.expected = Some(paper);
    }
    /// The active tab changed (switch, Back / Forward, close, restore): loads asked for
    /// before belong to what was shown, not to the new tab, even when the new tab starts no
    /// load of its own.
    pub fn navigated(&mut self) {
        self.expected = None;
        self.blocked = None;
    }
    /// A load reply arrived. `paper` is the loaded paper (`None` for a failure, which
    /// carries no paper). Returns whether it may change the editor and selection; an
    /// accepted reply settles the load.
    pub fn accept(&mut self, paper: Option<PaperId>) -> bool {
        match (self.expected, paper) {
            (Some(expected), Some(paper)) if expected != paper => false,
            (Some(_), _) => {
                self.expected = None;
                true
            }
            (None, _) => false,
        }
    }
    /// The paper whose load is outstanding, if any.
    pub fn expected(&self) -> Option<PaperId> {
        self.expected
    }
    /// The active Paper tab could not show `paper` because the form holds unsaved edits.
    pub fn block(&mut self, paper: PaperId) {
        self.blocked = Some(paper);
    }
    /// The draft became clean (saved or discarded): the blocked paper to show now, if its
    /// tab is still the active one and the editor does not already show it.
    pub fn resume(&mut self, active: &ObjectRef, editor: Option<PaperId>) -> Option<PaperId> {
        let paper = self.blocked.take()?;
        (form_paper(active) == Some(paper) && editor != Some(paper)).then_some(paper)
    }
}

/// The paper whose form (editor, attachments, annotations) the active tab loads: a Paper tab
/// and, #94, a PDF tab (PR #121 review: a PDF tab blocked by another paper's edits must be
/// resumed like a Paper tab). Lists show their selection; Note tabs read their note only.
pub fn form_paper(active: &ObjectRef) -> Option<PaperId> {
    match active {
        ObjectRef::Paper(p) => Some(*p),
        ObjectRef::Pdf(pdf) => Some(pdf.paper),
        _ => None,
    }
}
