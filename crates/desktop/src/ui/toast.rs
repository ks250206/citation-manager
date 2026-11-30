//! #88 Toast notifications: a short queue of messages for finished operations (save, copy,
//! delete, background jobs), each optionally carrying the undo of what it reports.
//!
//! GPUI-free. The host owns the clock (milliseconds since it started) and the undo payload
//! type `U`; this queue only decides what is visible, for how long, and hands the undo back
//! exactly once.

/// How long a toast stays: long enough to read and reach Undo, short enough not to pile up.
pub const DURATION_MS: u64 = 5_000;
/// Undo needs time to move the pointer or Tab to the button.
pub const UNDO_DURATION_MS: u64 = 10_000;
/// At most this many toasts are shown; a new one pushes the oldest out.
pub const MAX_VISIBLE: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    /// Saved, copied, finished.
    Success,
    /// Neutral information (e.g. moved to Trash).
    Info,
    /// A job finished with problems.
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Toast<U> {
    pub id: u64,
    pub kind: ToastKind,
    pub text: String,
    /// Present when the reported operation can be reversed through an existing request.
    pub undo: Option<U>,
    pub expires_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Toasts<U> {
    items: Vec<Toast<U>>,
    next_id: u64,
}

impl<U> Default for Toasts<U> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            next_id: 1,
        }
    }
}

impl<U> Toasts<U> {
    /// Show a toast from `now_ms`; returns its id. The same text replaces an older toast
    /// (copying twice shows one toast with a fresh timer, not two).
    pub fn push(
        &mut self,
        kind: ToastKind,
        text: impl Into<String>,
        undo: Option<U>,
        now_ms: u64,
    ) -> u64 {
        let text = text.into();
        self.items.retain(|t| t.text != text);
        let id = self.next_id;
        self.next_id += 1;
        let duration = if undo.is_some() {
            UNDO_DURATION_MS
        } else {
            DURATION_MS
        };
        self.items.push(Toast {
            id,
            kind,
            text,
            undo,
            expires_at_ms: now_ms.saturating_add(duration),
        });
        if self.items.len() > MAX_VISIBLE {
            let excess = self.items.len() - MAX_VISIBLE;
            self.items.drain(..excess);
        }
        id
    }
    /// Drop expired toasts; true when something disappeared (the host re-renders then).
    pub fn expire(&mut self, now_ms: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|t| t.expires_at_ms > now_ms);
        before != self.items.len()
    }
    pub fn dismiss(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|t| t.id != id);
        before != self.items.len()
    }
    /// Dismiss the newest toast (Esc on the toast stack).
    pub fn dismiss_latest(&mut self) -> bool {
        self.items.pop().is_some()
    }
    /// Take the undo of toast `id` and close it, so Undo runs at most once.
    pub fn take_undo(&mut self, id: u64) -> Option<U> {
        let index = self.items.iter().position(|t| t.id == id)?;
        let toast = self.items.remove(index);
        toast.undo
    }
    /// Close every toast whose undo matches (it no longer reverses the newest change).
    pub fn remove_where(&mut self, stale: impl Fn(&U) -> bool) {
        self.items.retain(|t| !t.undo.as_ref().is_some_and(&stale));
    }
    /// Oldest first (drawn top to bottom above the status bar).
    pub fn visible(&self) -> &[Toast<U>] {
        &self.items
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}
