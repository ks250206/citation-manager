//! #107 (M6-17) the Action Context: what the selection and focus point at, which
//! contextual actions that shows, and the target an invocation captures.
//!
//! Every entry point — the context toolbar, context menus, the Command Palette and the
//! shortcuts — turns a command ID into an [`Invocation`] with [`invoke`], and the host runs
//! it only after [`verify`]. The invocation carries its target IDs explicitly (captured when
//! the action was chosen), so a selection that changes afterwards — a search reloading the
//! list, a finished job, another row clicked — can never redirect it to another paper. The
//! host's handlers act on those IDs; for actions that act on what is shown (the open
//! paper's form, the open PDF, its text selection), [`verify`] refuses when that is no
//! longer what was captured.
//!
//! GPUI-free: the native host builds an [`ActionContext`] from its state each time it needs
//! one, and the tests drive every selection state here.
use super::{
    Availability, CommandContext, CommandRegistry, DisabledReason, Requirement, draft_ids, ids,
    pdf_ids, shell_ids, workbench_ids,
};
use crate::menu::Entry;
use crate::ui::icons::Icon;
use crate::ui::shortcuts::KeyHints;
use cm_protocol::domain::{AttachmentId, CollectionId, PaperId, SmartCollectionId};

/// The content region that last had keyboard focus (or the pointer). Toolbars, menus, the
/// palette and the header do not change it, so moving into the toolbar keeps its actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Focus {
    /// The paper list (or a Paper tab).
    #[default]
    List,
    /// The collection tree.
    Collections,
    /// The PDF viewer's pages.
    Pdf,
}

pub use crate::smart::SearchSave;

/// Selected PDF text: first and last character as (page, index), in reading order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextSpan {
    pub start: (u32, u32),
    pub end: (u32, u32),
}

/// The PDF shown in the viewer and its text selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenPdf {
    pub paper: PaperId,
    pub attachment: AttachmentId,
    pub text: Option<TextSpan>,
}

/// Facts the host supplies; IDs only. Presentation availability, never authorization: the
/// daemon still decides every write.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ActionContext {
    pub focus: Focus,
    /// Selected papers in list order; the open paper when nothing in the list is selected.
    pub papers: Vec<PaperId>,
    /// The paper the Inspector or Paper tab shows (what Edit acts on).
    pub open_paper: Option<PaperId>,
    /// The collection the active list shows (or a tree row's, for its menu).
    pub collection: Option<CollectionId>,
    pub pdf: Option<OpenPdf>,
    /// The list shows Trash.
    pub trash: bool,
    /// #89 the papers among `papers` that have an unsaved draft …
    pub drafts: Vec<PaperId>,
    /// … and those whose draft conflicts with a newer stored version.
    pub conflicts: Vec<PaperId>,
    /// #94 (PR #121 review) the PDF tab shown has an earlier / a later page in its own page
    /// history (Previous / Next Location are available only then).
    pub page_back: bool,
    pub page_forward: bool,
    /// #95 the active tab is a Split View shown without a route over it (`pdf` is then its
    /// focused pane's PDF, once that pane's paper is loaded).
    pub split: bool,
    /// #96 the smart collection the active list shows (or a tree row's, for its menu), …
    pub smart: Option<SmartCollectionId>,
    /// … whether its stored query evaluates, …
    pub smart_valid: bool,
    /// … and whether the Search tab can show its query (`smart::edit`).
    pub smart_editable: bool,
    /// #96 what Save as Smart Collection would save from the active tab.
    pub search_save: SearchSave,
}

/// #94 whether the shown PDF tab's page history has a page on that side.
fn history_side(action: &ActionContext, forward: bool) -> bool {
    if forward {
        action.page_forward
    } else {
        action.page_back
    }
}

/// Which actions the toolbar offers (#107 acceptance criterion 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Nothing,
    OnePaper,
    Papers,
    Collection,
    Pdf,
    PdfText,
    /// #89 one paper with an unsaved draft …
    Draft,
    /// … whose draft conflicts with a newer stored version.
    DraftConflict,
    /// #96 a smart collection: its tree row, or its tab with no paper selected.
    Smart,
}

impl ActionContext {
    pub const EMPTY: Self = Self {
        focus: Focus::List,
        papers: Vec::new(),
        open_paper: None,
        collection: None,
        pdf: None,
        trash: false,
        drafts: Vec::new(),
        conflicts: Vec::new(),
        page_back: false,
        page_forward: false,
        split: false,
        smart: None,
        smart_valid: false,
        smart_editable: false,
        search_save: SearchSave::NoSearch,
    };
    /// The papers an action on "the selection" acts on.
    pub fn selected(&self) -> Vec<PaperId> {
        if self.papers.is_empty() {
            self.open_paper.into_iter().collect()
        } else {
            self.papers.clone()
        }
    }
    pub fn group(&self) -> Group {
        match (self.focus, &self.pdf, self.collection) {
            (Focus::Pdf, Some(pdf), _) if pdf.text.is_some() => Group::PdfText,
            (Focus::Pdf, Some(_), _) => Group::Pdf,
            (Focus::Collections, _, Some(_)) => Group::Collection,
            (Focus::Collections, _, None) if self.smart.is_some() => Group::Smart,
            (Focus::List, _, _) if self.papers.is_empty() && self.smart.is_some() => Group::Smart,
            // The list's papers (the host puts the open paper there when nothing is ticked,
            // and in a Paper tab). A paper that is only open behind Settings is not offered.
            _ => match self.papers.as_slice() {
                [] => Group::Nothing,
                [one] if self.conflicts.contains(one) => Group::DraftConflict,
                [one] if self.drafts.contains(one) => Group::Draft,
                [_] => Group::OnePaper,
                _ => Group::Papers,
            },
        }
    }
    /// What a command with `requirement` acts on, captured now.
    pub fn target(&self, requirement: Requirement) -> Target {
        match requirement {
            Requirement::Ui | Requirement::Deferred { .. } | Requirement::Split => Target::None,
            // Library-wide commands that can also act on a selection (Export) capture it;
            // the others ignore it.
            Requirement::Library if self.papers.is_empty() => Target::None,
            Requirement::Library => Target::Papers(self.papers.clone()),
            Requirement::Selection | Requirement::Filing | Requirement::Cite => {
                let papers = self.selected();
                if papers.is_empty() {
                    Target::None
                } else {
                    Target::Papers(papers)
                }
            }
            // #89 the one paper whose draft the action is for (open or not).
            Requirement::Draft | Requirement::DraftConflict => match self.papers.as_slice() {
                [one] => Target::Papers(vec![*one]),
                _ => Target::None,
            },
            // The one selected (or shown) paper; `verify` then requires it to be the open one.
            Requirement::OnePaper => match self.papers.as_slice() {
                [one] => Target::Papers(vec![*one]),
                [] => self
                    .open_paper
                    .map_or(Target::None, |p| Target::Papers(vec![p])),
                _ => Target::None,
            },
            Requirement::Collection => self.collection.map_or(Target::None, Target::Collection),
            Requirement::SearchSave => Target::None,
            Requirement::Smart | Requirement::SmartValid | Requirement::SmartEditable => {
                self.smart.map_or(Target::None, Target::Smart)
            }
            Requirement::Pdf
            | Requirement::PdfHistory { .. }
            | Requirement::PdfSplit
            | Requirement::PdfOutline => self.pdf.map_or(Target::None, |p| Target::Pdf {
                paper: p.paper,
                attachment: p.attachment,
            }),
            Requirement::PdfText => match self.pdf {
                Some(OpenPdf {
                    paper,
                    attachment,
                    text: Some(span),
                }) => Target::PdfText {
                    paper,
                    attachment,
                    span,
                },
                _ => Target::None,
            },
        }
    }
}

/// What an invocation acts on.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Target {
    /// The command does not act on the selection (navigation, Add, settings).
    #[default]
    None,
    Papers(Vec<PaperId>),
    Collection(CollectionId),
    /// #96 a smart collection, by ID.
    Smart(SmartCollectionId),
    Pdf {
        paper: PaperId,
        attachment: AttachmentId,
    },
    PdfText {
        paper: PaperId,
        attachment: AttachmentId,
        span: TextSpan,
    },
}

impl Target {
    /// The papers this target names (the PDF's paper for PDF targets).
    pub fn papers(&self) -> Vec<PaperId> {
        match self {
            Target::Papers(p) => p.clone(),
            Target::Pdf { paper, .. } | Target::PdfText { paper, .. } => vec![*paper],
            Target::None | Target::Collection(_) | Target::Smart(_) => vec![],
        }
    }
}

/// A command chosen from an entry point, with the target captured at that moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    pub command: &'static str,
    pub target: Target,
}

impl Invocation {
    /// A command that takes no target (Ui / Library requirement).
    pub fn plain(command: &'static str) -> Self {
        Self {
            command,
            target: Target::None,
        }
    }
}

/// Check availability now and capture the target. The only way an entry point turns a
/// command ID into something the host runs.
pub fn invoke(
    registry: &CommandRegistry,
    id: &str,
    context: &CommandContext<'_>,
) -> Result<Invocation, DisabledReason> {
    let command = registry.get(id).ok_or(DisabledReason::NotRegistered)?;
    if let Availability::Disabled(reason) = command.availability(context) {
        return Err(reason);
    }
    Ok(Invocation {
        command: command.id,
        target: context.action.target(command.requirement),
    })
}

/// Recheck an invocation when it runs (it may have been captured earlier: a menu, a
/// toolbar button drawn last frame). The target is never replaced by the current
/// selection; when the action works on what is shown and that changed, it is refused.
pub fn verify(
    registry: &CommandRegistry,
    invocation: &Invocation,
    context: &CommandContext<'_>,
) -> Result<(), DisabledReason> {
    use DisabledReason::*;
    let command = registry
        .get(invocation.command)
        .ok_or(DisabledReason::NotRegistered)?;
    command.base_availability(context)?;
    let action = context.action;
    match (command.requirement, &invocation.target) {
        (Requirement::Ui | Requirement::Library | Requirement::Deferred { .. }, _) => Ok(()),
        // #95 a split operation acts on the split shown when it runs (focus, sync), never on
        // a captured paper; outside a split it is refused.
        (Requirement::Split, _) if action.split => Ok(()),
        (Requirement::Split, _) => Err(SplitRequired),
        // #95 opening a split names the PDF it captured: refused when that is no longer the
        // PDF shown, or the tab became a split.
        (Requirement::PdfSplit, _) if action.split => Err(AlreadySplit),
        (Requirement::PdfSplit, Target::Pdf { paper, attachment }) => match action.pdf {
            None => Err(PdfRequired),
            Some(pdf) if pdf.paper == *paper && pdf.attachment == *attachment => Ok(()),
            Some(_) => Err(TargetChanged),
        },
        (Requirement::PdfSplit, _) => Err(PdfRequired),
        (Requirement::PdfOutline, _) if action.split => Err(OutlineInSplit),
        (Requirement::PdfOutline, Target::Pdf { paper, attachment }) => match action.pdf {
            None => Err(PdfRequired),
            Some(pdf) if pdf.paper == *paper && pdf.attachment == *attachment => Ok(()),
            Some(_) => Err(TargetChanged),
        },
        (Requirement::PdfOutline, _) => Err(PdfRequired),
        (Requirement::Filing, Target::Papers(p)) if !p.is_empty() && action.trash => Err(InTrash),
        (Requirement::Selection | Requirement::Filing, Target::Papers(p)) if !p.is_empty() => {
            Ok(())
        }
        // #97 the papers captured when the copy was chosen, in their list order.
        (Requirement::Cite, Target::Papers(p)) => super::cite_availability(action.trash, p.len()),
        (Requirement::Cite, _) => Err(SelectionRequired),
        (Requirement::Selection | Requirement::Filing, _) => Err(SelectionRequired),
        (Requirement::OnePaper, Target::Papers(p)) if p.len() > 1 => Err(SinglePaperOnly),
        (Requirement::OnePaper, Target::Papers(p)) if p.len() == 1 => {
            if action.open_paper == Some(p[0]) {
                Ok(())
            } else {
                Err(TargetChanged)
            }
        }
        (Requirement::OnePaper, _) => Err(SelectionRequired),
        // #89 a draft action acts on the paper it captured, whatever is selected now; the
        // host refuses when that paper no longer has a draft (or a conflict).
        (Requirement::Draft | Requirement::DraftConflict, Target::Papers(p)) if p.len() == 1 => {
            Ok(())
        }
        (Requirement::Draft | Requirement::DraftConflict, _) => Err(SelectionRequired),
        (Requirement::Collection, Target::Collection(_)) => Ok(()),
        (Requirement::Collection, _) => Err(CollectionRequired),
        // #96 the query shown when the command runs is what is saved (the dialog then keeps
        // the definition it captured).
        (Requirement::SearchSave, _) => action.search_save.blocked().map_or(Ok(()), Err),
        // #96 a smart collection action acts on the ID it captured; the host refuses when
        // that smart collection was deleted or changed meanwhile (`smart::edit`).
        (
            Requirement::Smart | Requirement::SmartValid | Requirement::SmartEditable,
            Target::Smart(_),
        ) => Ok(()),
        (Requirement::Smart | Requirement::SmartValid | Requirement::SmartEditable, _) => {
            Err(SmartRequired)
        }
        // #94 a page-history step acts on the PDF it captured, if that side still has a page.
        (Requirement::PdfHistory { forward }, Target::Pdf { paper, attachment }) => {
            match action.pdf {
                None => Err(PdfRequired),
                Some(pdf) if pdf.paper != *paper || pdf.attachment != *attachment => {
                    Err(TargetChanged)
                }
                Some(_) if !history_side(action, forward) => Err(NoPageHistory),
                Some(_) => Ok(()),
            }
        }
        (Requirement::PdfHistory { .. }, _) => Err(PdfRequired),
        (Requirement::Pdf, Target::Pdf { paper, attachment }) => match action.pdf {
            None => Err(PdfRequired),
            Some(pdf) if pdf.paper == *paper && pdf.attachment == *attachment => Ok(()),
            Some(_) => Err(TargetChanged),
        },
        (Requirement::Pdf, _) => Err(PdfRequired),
        (
            Requirement::PdfText,
            Target::PdfText {
                paper,
                attachment,
                span,
            },
        ) => match action.pdf {
            None => Err(PdfRequired),
            Some(pdf)
                if pdf.paper == *paper
                    && pdf.attachment == *attachment
                    && pdf.text == Some(*span) =>
            {
                Ok(())
            }
            Some(_) => Err(TargetChanged),
        },
        (Requirement::PdfText, _) => Err(TextRequired),
    }
}

/// One contextual action: the command and the short label the toolbar shows for it in
/// that state (the same command reads "Annotate" on a page and "Add note" on a text
/// selection). Title, description, icon, shortcut, availability and the handler all come
/// from the registry and the host's one dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextAction {
    pub command: &'static str,
    pub label: &'static str,
}

const fn action(command: &'static str, label: &'static str) -> ContextAction {
    ContextAction { command, label }
}

const NOTHING: &[ContextAction] = &[
    action(ids::ADD_MENU, "Add"),
    action(ids::IMPORT_MENU, "Import"),
];
/// #97 "Cite" copies in the format chosen last (the host shows it: "Cite (ACS)", "Cite 3
/// (ACS)"); "Cite as" opens the format menu.
const ONE_PAPER: &[ContextAction] = &[
    action(shell_ids::OPEN_PAPER_TAB, "Open"),
    action(ids::COPY, "Cite"),
    action(super::citation_ids::COPY_AS, "Cite as"),
    action(ids::OPEN, "Edit"),
];
const PAPERS: &[ContextAction] = &[
    action(ids::COPY, "Cite"),
    action(super::citation_ids::COPY_AS, "Cite as"),
    action(ids::TAG, "Tag"),
    action(workbench_ids::EXPORT, "Export"),
];
const COLLECTION: &[ContextAction] = &[
    action(workbench_ids::RENAME_COLLECTION, "Rename"),
    action(workbench_ids::NEW_SUBCOLLECTION, "New subcollection"),
];
/// #96 a smart collection: its explicit operations (it never takes papers).
const SMART: &[ContextAction] = &[
    action(super::smart_ids::EDIT_QUERY, "Edit query"),
    action(super::smart_ids::RENAME, "Rename"),
    action(super::smart_ids::DELETE, "Delete"),
];
const PDF: &[ContextAction] = &[
    action(pdf_ids::ADD_NOTE, "Annotate"),
    action(pdf_ids::SPLIT, "Split"),
    action(pdf_ids::FIND, "Find"),
];
/// #89 a paper with unsaved edits: its usual actions, then Save (preview) / Discard in place.
const DRAFT: &[ContextAction] = &[
    action(shell_ids::OPEN_PAPER_TAB, "Open"),
    action(ids::COPY, "Cite"),
    action(ids::OPEN, "Edit"),
    action(draft_ids::SAVE, "Save draft…"),
    action(draft_ids::DISCARD, "Discard draft"),
];
/// #89 … whose draft conflicts with a newer stored version: Resolve instead of Save.
const DRAFT_CONFLICT: &[ContextAction] = &[
    action(shell_ids::OPEN_PAPER_TAB, "Open"),
    action(ids::COPY, "Cite"),
    action(ids::OPEN, "Edit"),
    action(draft_ids::RESOLVE, "Resolve conflict…"),
    action(draft_ids::DISCARD, "Discard draft"),
];
const PDF_TEXT: &[ContextAction] = &[
    action(pdf_ids::HIGHLIGHT, "Highlight"),
    action(pdf_ids::ADD_NOTE, "Add note"),
    action(pdf_ids::COPY_SELECTION, "Copy"),
];

/// The actions the context toolbar shows for `group`, in order.
pub fn contextual_actions(group: Group) -> &'static [ContextAction] {
    match group {
        Group::Nothing => NOTHING,
        Group::OnePaper => ONE_PAPER,
        Group::Papers => PAPERS,
        Group::Collection => COLLECTION,
        Group::Smart => SMART,
        Group::Pdf => PDF,
        Group::PdfText => PDF_TEXT,
        Group::Draft => DRAFT,
        Group::DraftConflict => DRAFT_CONFLICT,
    }
}

/// Everything a toolbar button, menu row or palette row shows for a command, read from
/// the registry, the keymap and the context, plus the invocation it runs when enabled.
#[derive(Debug, Clone, PartialEq)]
pub struct ActionItem {
    pub id: &'static str,
    pub label: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub icon: Option<Icon>,
    pub shortcut: Option<String>,
    pub availability: Availability,
    /// The target captured now; `None` when disabled.
    pub invocation: Option<Invocation>,
}

impl ActionItem {
    /// Why it cannot run, if it cannot.
    pub fn reason(&self) -> Option<String> {
        self.availability.reason()
    }
    pub fn enabled(&self) -> bool {
        self.invocation.is_some()
    }
    /// The same action as a menu row: label, shortcut, enabled state and reason.
    pub fn menu_entry<A>(&self, label: impl Into<String>, action: A) -> Entry<A> {
        Entry::item(label, action)
            .shortcut(self.shortcut.clone())
            .enabled(self.enabled())
            .reason(self.reason())
    }
}

/// Look up `id` for display and capture its invocation. `label` overrides the title (the
/// toolbar's short labels).
pub fn item(
    registry: &CommandRegistry,
    hints: &KeyHints,
    context: &CommandContext<'_>,
    id: &str,
    label: Option<&'static str>,
) -> ActionItem {
    let Some(command) = registry.get(id) else {
        return ActionItem {
            id: "",
            label: label.unwrap_or(""),
            title: "",
            description: "",
            icon: None,
            shortcut: None,
            availability: Availability::Disabled(DisabledReason::NotRegistered),
            invocation: None,
        };
    };
    ActionItem {
        id: command.id,
        label: label.unwrap_or(command.title),
        title: command.title,
        description: command.description,
        icon: command.icon,
        shortcut: hints.menu_label(command.id),
        availability: command.availability(context),
        invocation: invoke(registry, command.id, context).ok(),
    }
}

/// The context toolbar's actions for the current selection and focus.
pub fn toolbar_items(
    registry: &CommandRegistry,
    hints: &KeyHints,
    context: &CommandContext<'_>,
) -> Vec<ActionItem> {
    contextual_actions(context.action.group())
        .iter()
        .map(|a| item(registry, hints, context, a.command, Some(a.label)))
        .collect()
}
