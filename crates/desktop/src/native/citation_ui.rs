//! #97 (M6-14) quick copy of citations in the native host. Every entry point (palette,
//! context menu, ⌘⇧C / `y` / ⌥⌘C, the Inspector and the context toolbar) reaches
//! `copy_citations` through `dispatch`, with the papers its invocation captured. The text is
//! prepared by the daemon (`LibraryRequest::Cite`, off the UI thread); its reply is bound
//! to the copy that asked for it (`citation::CopyState`), so a stale reply never reaches
//! the clipboard.
use super::*;
use crate::{
    citation::{self, Outcome},
    commands::{Target, citation_ids},
    menu::Entry,
};
use cm_protocol::citation::CitationFormat;

impl LibraryView {
    /// Copy the papers `target` captured (list order) in `command`'s format.
    pub(super) fn copy_citations(
        &mut self,
        command: &str,
        target: &Target,
        cx: &mut Context<Self>,
    ) {
        let papers = target.papers();
        if papers.is_empty() {
            self.status("Select a paper to copy its citation", true, cx);
            return;
        }
        let (format, remember) = match citation::format_of(command) {
            Some(format) => (format, true),
            None => (self.cite.format, false),
        };
        let selection = self.action_context().selected();
        let pending = self.cite.begin(papers, format, selection, remember);
        let n = pending.request.papers.len();
        self.status(citation::progress_label(format, n), false, cx);
        let serial = pending.serial;
        let lost_sender = self.sender.clone();
        let mut lost = LostReply(Some(Box::new(move || {
            let _ = lost_sender.send(Message {
                lane: Lane::Query,
                ticket: 0,
                event: Event::Cite(serial, Err(ServiceError::Unavailable)),
            });
        })));
        let sender = self.sender.clone();
        let sent = self.client.submit(
            LibraryRequest::Cite(pending.request),
            Box::new(move |result| {
                lost.disarm();
                let _ = sender.send(Message {
                    lane: Lane::Query,
                    ticket: 0,
                    event: Event::Cite(serial, result),
                });
            }),
        );
        if let Err(e) = sent {
            self.cite.abandon(serial);
            self.status(citation::failure_text(&e), true, cx);
        }
    }
    /// The daemon's text for copy `serial`.
    pub(super) fn cite_reply(
        &mut self,
        serial: u64,
        result: Result<LibraryReply, ServiceError>,
        cx: &mut Context<Self>,
    ) {
        let result = result.and_then(|reply| match reply {
            LibraryReply::Citations(c) => Ok(c),
            _ => Err(ServiceError::Conflict),
        });
        let selection = self.action_context().selected();
        match self.cite.finish(serial, result, &selection) {
            Outcome::Stale => {}
            Outcome::SelectionChanged => self.status(
                "The selection changed before the citations were ready; nothing was copied",
                true,
                cx,
            ),
            Outcome::Failed(text) => {
                self.toast(ToastKind::Error, text.clone(), None, cx);
                self.status(text, true, cx);
            }
            Outcome::Copy { text, message } => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.toast(ToastKind::Success, message.clone(), None, cx);
                self.status(message, false, cx);
            }
        }
        cx.notify();
    }
    /// The selected papers and the format "Copy Citation" uses now, for labels.
    pub(super) fn cite_facts(&self) -> (CitationFormat, usize) {
        (self.cite.format, self.action_context().selected().len())
    }
    /// The "Copy Citation As" menu: one registry row per format, the current one checked
    /// (the menu opens on it, so ↩ copies in the format used last).
    pub(super) fn cite_entries(&self) -> Vec<Entry<menu_ui::MenuAction>> {
        let (current, n) = self.cite_facts();
        CitationFormat::ALL
            .into_iter()
            .map(|format| {
                self.command_entry(citation::menu_row(format, n), citation::command(format))
                    .checked(format == current)
            })
            .collect()
    }
    /// Open the format menu below the toolbar button, or at the focused row (⌥⌘C).
    pub(super) fn open_cite_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let position = self
            .action_anchor
            .take()
            .unwrap_or_else(|| self.keyboard_menu_position());
        self.open_menu(menu_ui::MenuKind::CiteAs, position, window, cx);
    }
    /// The label a copy command shows here and now (count and format), if it is one.
    pub(super) fn cite_label(&self, command: &str) -> Option<String> {
        let (current, n) = self.cite_facts();
        if command == citation_ids::COPY {
            Some(citation::copy_label(current, n))
        } else {
            citation::format_of(command).map(|f| citation::copy_label(f, n))
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::commands::citation_commands;

    #[test]
    fn every_citation_command_is_connected() {
        // `dispatch` runs `is_copy` commands through `copy_citations` and COPY_AS opens the
        // format menu; the palette lists only connected commands.
        for c in citation_commands() {
            assert!(
                crate::citation::is_copy(c.id) || c.id == crate::commands::citation_ids::COPY_AS,
                "{}",
                c.id
            );
            assert!(
                super::super::palette_ui::CONNECTED.contains(&c.id),
                "{}",
                c.id
            );
        }
        assert!(super::super::palette_ui::CONNECTED.contains(&crate::commands::ids::COPY));
    }
}
