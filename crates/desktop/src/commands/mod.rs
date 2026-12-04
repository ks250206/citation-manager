//! Descriptions and UI availability only. Command IDs are never authorization grants.
//!
//! #107 (M6-17): the registry is also the one source of every contextual action. A
//! [`Command`] carries its ID, title, description, icon and [`Requirement`]; the
//! [`ActionContext`] ([`context`]) says what the selection and focus point at, so
//! availability (with a [`DisabledReason`]) and the [`Target`] an [`Invocation`] captures
//! are computed here once for the toolbar, the menus, the palette and the shortcuts.
mod api;
mod citation;
pub mod context;
mod deferred;
mod drafts;
mod inspector;
mod library;
mod pdf;
mod pdf_export;
mod search;
mod shell;
mod smart;
mod views;
mod workbench;

use std::collections::BTreeMap;

pub use api::{api_commands, ids as api_ids};
pub use citation::{citation_commands, ids as citation_ids};
pub use context::{
    ActionContext, ActionItem, ContextAction, Focus, Group, Invocation, OpenPdf, SearchSave,
    Target, TextSpan, contextual_actions, invoke, item, toolbar_items, verify,
};
pub use deferred::{deferred_commands, ids as deferred_ids};
pub use drafts::{draft_commands, ids as draft_ids};
pub use inspector::{ids as inspector_ids, inspector_commands};
pub use library::{ids, library_commands};
pub use pdf::{ids as pdf_ids, pdf_commands};
pub use pdf_export::{ids as pdf_export_ids, pdf_export_commands};
pub use search::{ids as search_ids, search_commands};
pub use shell::{ids as shell_ids, shell_commands};
pub use smart::{ids as smart_ids, smart_commands};
pub use views::{ids as view_ids, view_commands};
pub use workbench::{ids as workbench_ids, workbench_commands};

use crate::ui::icons::Icon;
use cm_protocol::citation::MAX_CITE_PAPERS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisabledReason {
    NotConnected,
    LibraryUnavailable,
    SelectionRequired,
    Busy,
    Deferred {
        issue: u32,
        reason: &'static str,
    },
    NotRegistered,
    /// #107 a single-paper action (Edit, Open) while several papers are selected.
    SinglePaperOnly,
    /// #107 filing (tags) is offered for active papers, not in Trash.
    InTrash,
    /// #107 a collection action without a collection.
    CollectionRequired,
    /// #107 a PDF action without an open PDF.
    PdfRequired,
    /// #107 a text action without selected PDF text.
    TextRequired,
    /// #107 what an invocation captured is no longer what the action would act on (the
    /// open paper, the PDF or the text selection changed). Nothing is done.
    TargetChanged,
    /// #89 a draft action on a paper without unsaved edits.
    NoDraft,
    /// #89 Resolve on a draft that no newer stored version conflicts with.
    NoConflict,
    /// #94 Previous / Next Location with nothing on that side of the PDF's page history.
    NoPageHistory,
    /// #95 a Split View action outside a Split View tab.
    SplitRequired,
    /// #95 "Split View" in a tab that already is one.
    AlreadySplit,
    /// #95 the outline is not drawn in a Split View (no room beside two panes).
    OutlineInSplit,
    /// #96 Save as Smart Collection outside a Search tab …
    SearchRequired,
    /// … with nothing typed and no filter (it would list every paper) …
    EmptySearch,
    /// … in a search of the Trash (smart collections list active papers) …
    SearchInTrash,
    /// … or with text that is not a valid search yet.
    InvalidSearch,
    /// #96 a smart collection action without a smart collection.
    SmartRequired,
    /// #96 the stored query no longer evaluates (Rename keeps it, so it must be valid).
    SmartBroken,
    /// #96 Edit Query on a definition the Search tab cannot show (a newer definition
    /// version, a source combination or more collections than its chips can say).
    SmartNotEditable,
    /// #96 adding papers to a smart collection (a drop, "Add to collection"): its members
    /// are the papers matching its query.
    SmartMembership,
    /// #97 more papers selected than one copy may cite ([`MAX_CITE_PAPERS`]).
    TooManyToCite,
}

impl DisabledReason {
    /// Why the action cannot run, as tooltips, menus, the palette and the status bar show
    /// it. One text per reason, so every entry point says the same thing.
    pub fn text(self) -> String {
        use DisabledReason::*;
        match self {
            NotConnected | NotRegistered => "Not available here".into(),
            LibraryUnavailable => "Library is not ready".into(),
            SelectionRequired => "Select a paper first".into(),
            Busy => "Wait for the current operation".into(),
            Deferred { issue, reason } => format!("{reason} (#{issue})"),
            SinglePaperOnly => "Select only one paper".into(),
            InTrash => "Restore the papers from Trash first".into(),
            CollectionRequired => "Open a collection first".into(),
            PdfRequired => "Open a PDF first".into(),
            TextRequired => "Select text in the PDF first".into(),
            TargetChanged => "The selection changed; nothing was done".into(),
            NoDraft => "This paper has no unsaved edits".into(),
            NoConflict => "The paper did not change elsewhere; nothing to resolve".into(),
            NoPageHistory => "No other location in this PDF's history yet".into(),
            SplitRequired => "Open a Split View first".into(),
            AlreadySplit => "This tab is already a Split View".into(),
            OutlineInSplit => "The outline is not shown in Split View".into(),
            SearchRequired => "Open a Search tab first".into(),
            EmptySearch => "Type a search or add a filter first".into(),
            SearchInTrash => {
                "Searches of the Trash cannot be saved: smart collections list active papers"
                    .into()
            }
            InvalidSearch => "Fix the search text first".into(),
            SmartRequired => "Open a smart collection first".into(),
            SmartBroken => {
                "This smart collection's query cannot be evaluated: edit its query or delete it"
                    .into()
            }
            SmartNotEditable => {
                "This saved query cannot be shown in the Search tab; delete it and save a new search"
                    .into()
            }
            SmartMembership => {
                "Smart collections are saved searches: papers appear in them when they match the query"
                    .into()
            }
            TooManyToCite => format!(
                "Copy at most {MAX_CITE_PAPERS} papers at a time; export larger sets to a file"
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    Enabled,
    Disabled(DisabledReason),
}

impl Availability {
    /// The reason text when disabled ([`DisabledReason::text`]).
    pub fn reason(self) -> Option<String> {
        match self {
            Availability::Enabled => None,
            Availability::Disabled(reason) => Some(reason.text()),
        }
    }
    pub fn enabled(self) -> bool {
        self == Availability::Enabled
    }
}

/// Host-supplied facts, not capabilities or permissions. Default is disconnected.
#[derive(Debug, Clone, Copy)]
pub struct CommandContext<'a> {
    pub connected_handlers: &'a [&'a str],
    pub library_ready: bool,
    /// A paper is open (the Inspector or a Paper tab shows it).
    pub has_selection: bool,
    pub busy: bool,
    /// #107 what the selection and focus point at. Defaults to nothing selected.
    pub action: &'a ActionContext,
}

static NO_ACTION: ActionContext = ActionContext::EMPTY;

impl Default for CommandContext<'_> {
    fn default() -> Self {
        Self {
            connected_handlers: &[],
            library_ready: false,
            has_selection: false,
            busy: false,
            action: &NO_ACTION,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Requirement {
    Ui,
    Library,
    /// A paper is open; the action targets the selected papers (or the open one).
    Selection,
    /// #107 exactly one paper, the open one (Edit, Open). Several selected: disabled.
    OnePaper,
    /// #107 one or more active papers (tags); not offered in Trash.
    Filing,
    /// #107 a collection (the one the active list shows, or the tree row's).
    Collection,
    /// #107 a PDF open in the viewer.
    Pdf,
    /// #107 text selected in the open PDF.
    PdfText,
    /// #94 a PDF open in its tab whose page history has a page on that side (Back / Forward).
    PdfHistory {
        forward: bool,
    },
    /// #95 a PDF tab shown (its paper loaded), not already a Split View: open a split from it.
    PdfSplit,
    /// #95 a PDF tab whose outline is drawn: like `Pdf`, but not in a Split View.
    PdfOutline,
    /// #95 a Split View tab shown (no route over it), whatever its panes are loading. Pure
    /// view operations (scroll sync, the focused pane): like `Ui`, never blocked by a busy
    /// library.
    Split,
    /// #97 copy citations: the selected papers (the open one when none is ticked), at most
    /// [`MAX_CITE_PAPERS`], active (not in Trash: the daemon cites stored active papers).
    Cite,
    /// #89 one paper (selected or shown) that has an unsaved draft. The paper need not be
    /// open: the action acts on the draft kept for it.
    Draft,
    /// #89 one paper whose draft conflicts with a newer stored version.
    DraftConflict,
    /// #96 the active Search tab has a query that can be saved as a smart collection.
    SearchSave,
    /// #96 a smart collection (the one the active list shows, or the tree row's) …
    Smart,
    /// … whose stored query evaluates (Rename) …
    SmartValid,
    /// … whose query the Search tab can show (Edit Query).
    SmartEditable,
    Deferred {
        issue: u32,
        reason: &'static str,
    },
}

/// Feature modules may register additional descriptors without extending a central enum.
#[derive(Debug, Clone, Copy)]
pub struct Command {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub requirement: Requirement,
    /// #107 the icon the toolbar and menus show for this command, if any.
    pub icon: Option<Icon>,
}

impl Command {
    pub const fn new(
        id: &'static str,
        title: &'static str,
        description: &'static str,
        requirement: Requirement,
    ) -> Self {
        Self {
            id,
            title,
            description,
            requirement,
            icon: None,
        }
    }
    pub const fn with_icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    /// The checks that do not depend on the target: deferred, connected, busy, ready.
    pub(crate) fn base_availability(
        &self,
        context: &CommandContext<'_>,
    ) -> Result<(), DisabledReason> {
        use DisabledReason::*;
        if let Requirement::Deferred { issue, reason } = self.requirement {
            return Err(Deferred { issue, reason });
        }
        if !context.connected_handlers.contains(&self.id) {
            return Err(NotConnected);
        }
        if matches!(self.requirement, Requirement::Ui | Requirement::Split) {
            return Ok(());
        }
        if context.busy {
            return Err(Busy);
        }
        if !context.library_ready {
            return Err(LibraryUnavailable);
        }
        Ok(())
    }
    /// What the selection and focus must provide, after [`Self::base_availability`].
    fn target_availability(&self, context: &CommandContext<'_>) -> Result<(), DisabledReason> {
        use DisabledReason::*;
        let action = context.action;
        let pdf = action.pdf.as_ref();
        match self.requirement {
            Requirement::Ui | Requirement::Library | Requirement::Deferred { .. } => Ok(()),
            // #95 inside a split only; it needs no selection (the panes may still load).
            Requirement::Split if action.split => Ok(()),
            Requirement::Split => Err(SplitRequired),
            Requirement::Collection if action.collection.is_none() => Err(CollectionRequired),
            Requirement::Collection => Ok(()),
            Requirement::SearchSave => action.search_save.blocked().map_or(Ok(()), Err),
            Requirement::Smart | Requirement::SmartValid | Requirement::SmartEditable
                if action.smart.is_none() =>
            {
                Err(SmartRequired)
            }
            Requirement::SmartValid if !action.smart_valid => Err(SmartBroken),
            Requirement::SmartEditable if !action.smart_editable => Err(SmartNotEditable),
            Requirement::Smart | Requirement::SmartValid | Requirement::SmartEditable => Ok(()),
            Requirement::Draft | Requirement::DraftConflict => match action.papers.as_slice() {
                [] => Err(SelectionRequired),
                [one] if !action.drafts.contains(one) => Err(NoDraft),
                [one]
                    if self.requirement == Requirement::DraftConflict
                        && !action.conflicts.contains(one) =>
                {
                    Err(NoConflict)
                }
                [_] => Ok(()),
                _ => Err(SinglePaperOnly),
            },
            _ if !context.has_selection => Err(SelectionRequired),
            Requirement::Selection => Ok(()),
            Requirement::OnePaper if action.papers.len() > 1 => Err(SinglePaperOnly),
            Requirement::OnePaper => Ok(()),
            Requirement::Filing if action.trash => Err(InTrash),
            Requirement::Filing => Ok(()),
            Requirement::Cite => cite_limits(action.trash, action.selected().len()),
            Requirement::PdfSplit if action.split => Err(AlreadySplit),
            Requirement::PdfOutline if action.split => Err(OutlineInSplit),
            Requirement::Pdf
            | Requirement::PdfText
            | Requirement::PdfHistory { .. }
            | Requirement::PdfSplit
            | Requirement::PdfOutline
                if pdf.is_none() =>
            {
                Err(PdfRequired)
            }
            Requirement::PdfHistory { forward: false } if !action.page_back => Err(NoPageHistory),
            Requirement::PdfHistory { forward: true } if !action.page_forward => Err(NoPageHistory),
            Requirement::PdfHistory { .. } => Ok(()),
            Requirement::PdfText if pdf.is_some_and(|p| p.text.is_none()) => Err(TextRequired),
            Requirement::Pdf
            | Requirement::PdfText
            | Requirement::PdfSplit
            | Requirement::PdfOutline => Ok(()),
        }
    }
    pub fn availability(&self, context: &CommandContext<'_>) -> Availability {
        match self
            .base_availability(context)
            .and_then(|()| self.target_availability(context))
        {
            Ok(()) => Availability::Enabled,
            Err(reason) => Availability::Disabled(reason),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistryError {
    DuplicateId(&'static str),
    InvalidId(&'static str),
}

#[derive(Debug, Default, Clone)]
pub struct CommandRegistry {
    commands: BTreeMap<&'static str, Command>,
}

impl CommandRegistry {
    pub fn register(&mut self, command: Command) -> Result<(), RegistryError> {
        // Stable dotted ASCII identifiers; labels/descriptions may be Unicode.
        if command.id.len() > 96
            || command.id.split('.').count() < 2
            || command.id.split('.').any(|part| {
                part.is_empty()
                    || !part
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b == b'_' || b.is_ascii_digit())
            })
        {
            return Err(RegistryError::InvalidId(command.id));
        }
        if self.commands.contains_key(command.id) {
            return Err(RegistryError::DuplicateId(command.id));
        }
        self.commands.insert(command.id, command);
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&Command> {
        self.commands.get(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Command> {
        self.commands.values()
    }

    pub fn availability(&self, id: &str, context: &CommandContext<'_>) -> Availability {
        self.get(id)
            .map_or(Availability::Disabled(DisabledReason::NotRegistered), |c| {
                c.availability(context)
            })
    }

    pub fn m1() -> Self {
        let mut registry = Self::default();
        for command in library_commands()
            .into_iter()
            .chain(workbench_commands())
            .chain(shell_commands())
            .chain(search_commands())
            .chain(smart_commands())
            .chain(citation_commands())
            .chain(pdf_commands())
            .chain(pdf_export_commands())
            .chain(api_commands())
            .chain(draft_commands())
            .chain(view_commands())
            .chain(inspector_commands())
            .chain(deferred_commands())
        {
            registry
                .register(command)
                .expect("built-in IDs are unique and valid");
        }
        registry
    }
}

/// #97 whether a copy of `count` selected papers can run: never in the Trash (the daemon
/// cites active papers only), never without a paper, at most [`MAX_CITE_PAPERS`]. The same
/// decision for the toolbar, menus, palette, keys and the run-time recheck of a target.
pub fn cite_availability(trash: bool, count: usize) -> Result<(), DisabledReason> {
    if !trash && count == 0 {
        return Err(DisabledReason::SelectionRequired);
    }
    cite_limits(trash, count)
}

/// [`cite_availability`] once a selection is known to exist (the registry checks
/// `has_selection` first; a context without paper detail counts as one paper).
fn cite_limits(trash: bool, count: usize) -> Result<(), DisabledReason> {
    if trash {
        Err(DisabledReason::InTrash)
    } else if count > MAX_CITE_PAPERS {
        Err(DisabledReason::TooManyToCite)
    } else {
        Ok(())
    }
}

/// Build descriptors from `(id, title, description, requirement)` rows.
fn rows(
    rows: impl IntoIterator<Item = (&'static str, &'static str, &'static str, Requirement)>,
) -> Vec<Command> {
    rows.into_iter()
        .map(|(id, title, description, requirement)| {
            Command::new(id, title, description, requirement)
        })
        .collect()
}

/// Attach icons to the commands named in `icons`.
fn with_icons(mut commands: Vec<Command>, icons: &[(&str, Icon)]) -> Vec<Command> {
    for command in &mut commands {
        if let Some((_, icon)) = icons.iter().find(|(id, _)| *id == command.id) {
            command.icon = Some(*icon);
        }
    }
    commands
}
