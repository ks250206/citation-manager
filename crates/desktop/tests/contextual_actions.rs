//! #107 (M6-17) Command Registry + Action Context: which actions the toolbar offers for each
//! selection and focus, why a disabled one is disabled, that every entry point (toolbar,
//! menu, palette, shortcut) turns a command into the same invocation, and that an
//! invocation keeps the target it captured. Pure: no GPUI focus or rendering is proven here
//! (that is the Xvfb evidence in `docs/validation/ISSUE_107.md`).
use cm_desktop::commands::{
    ActionContext, ActionItem, Availability, CommandContext, CommandRegistry, DisabledReason,
    Focus, Group, Invocation, OpenPdf, Requirement, Target, TextSpan, citation_ids as citation,
    contextual_actions, ids, invoke, item, pdf_ids as pdf, shell_ids as shell, toolbar_items,
    verify, workbench_ids as wb,
};
use cm_desktop::keymap::{Context, InputState, KeyResolver, KeyStroke, Keymap, Mode, Resolution};
use cm_desktop::menu::{Entry, Menu, Outcome};
use cm_desktop::palette;
use cm_desktop::ui::shortcuts::{self, FIXED, KeyHints, contexts};
use cm_protocol::domain::{AttachmentId, CollectionId, PaperId};
use uuid::Uuid;

fn paper(n: u128) -> PaperId {
    PaperId(Uuid::from_u128(n))
}
fn attachment(n: u128) -> AttachmentId {
    AttachmentId(Uuid::from_u128(0x1000 + n))
}
fn collection(n: u128) -> CollectionId {
    CollectionId(Uuid::from_u128(0x2000 + n))
}
const A: u128 = 1;
const B: u128 = 2;
const C: u128 = 3;

/// Every registered command is connected, as in the native host (it connects every
/// non-deferred descriptor; `native::actions_ui` tests that list against this one).
fn handlers(registry: &CommandRegistry) -> Vec<&'static str> {
    registry.iter().map(|c| c.id).collect()
}

fn context<'a>(
    handlers: &'a [&'a str],
    action: &'a ActionContext,
    busy: bool,
) -> CommandContext<'a> {
    CommandContext {
        connected_handlers: handlers,
        library_ready: true,
        has_selection: action.open_paper.is_some(),
        busy,
        action,
    }
}

fn nothing() -> ActionContext {
    ActionContext::default()
}
fn one(p: u128) -> ActionContext {
    ActionContext {
        papers: vec![paper(p)],
        open_paper: Some(paper(p)),
        ..Default::default()
    }
}
fn many(ps: &[u128]) -> ActionContext {
    ActionContext {
        papers: ps.iter().map(|p| paper(*p)).collect(),
        open_paper: ps.last().map(|p| paper(*p)),
        ..Default::default()
    }
}
fn in_collection(c: u128) -> ActionContext {
    ActionContext {
        focus: Focus::Collections,
        collection: Some(collection(c)),
        ..Default::default()
    }
}
fn span(from: u32, to: u32) -> TextSpan {
    TextSpan {
        start: (0, from),
        end: (0, to),
    }
}
fn pdf_open(p: u128, a: u128, text: Option<TextSpan>) -> ActionContext {
    ActionContext {
        focus: Focus::Pdf,
        papers: vec![paper(p)],
        open_paper: Some(paper(p)),
        pdf: Some(OpenPdf {
            paper: paper(p),
            attachment: attachment(a),
            text,
        }),
        ..Default::default()
    }
}

fn items(registry: &CommandRegistry, action: &ActionContext, busy: bool) -> Vec<ActionItem> {
    let handlers = handlers(registry);
    toolbar_items(
        registry,
        &KeyHints::defaults(),
        &context(&handlers, action, busy),
    )
}
fn shown(items: &[ActionItem]) -> Vec<(&'static str, &'static str, bool)> {
    items.iter().map(|i| (i.id, i.label, i.enabled())).collect()
}

#[test]
fn the_toolbar_follows_the_selection_and_focus() {
    let registry = CommandRegistry::m1();
    // No selection: Add / Import.
    assert_eq!(nothing().group(), Group::Nothing);
    assert_eq!(
        shown(&items(&registry, &nothing(), false)),
        [
            (ids::ADD_MENU, "Add", true),
            (ids::IMPORT_MENU, "Import", true)
        ]
    );
    // One paper: Open / Cite / Cite as / Edit (#97: the host shows "Cite (ACS)").
    assert_eq!(one(A).group(), Group::OnePaper);
    assert_eq!(
        shown(&items(&registry, &one(A), false)),
        [
            (shell::OPEN_PAPER_TAB, "Open", true),
            (ids::COPY, "Cite", true),
            (citation::COPY_AS, "Cite as", true),
            (ids::OPEN, "Edit", true)
        ]
    );
    // Several papers: Cite / Cite as (#97, "Cite 2 (ACS)") / Bulk tag / Export.
    assert_eq!(many(&[A, B]).group(), Group::Papers);
    assert_eq!(
        shown(&items(&registry, &many(&[A, B]), false)),
        [
            (ids::COPY, "Cite", true),
            (citation::COPY_AS, "Cite as", true),
            (ids::TAG, "Tag", true),
            (wb::EXPORT, "Export", true)
        ]
    );
    // In the Trash the papers cannot be cited (the daemon reads active papers only).
    let mut binned = many(&[A, B]);
    binned.trash = true;
    let trash_items = items(&registry, &binned, false);
    for item in trash_items
        .iter()
        .filter(|i| i.id == ids::COPY || i.id == citation::COPY_AS)
    {
        assert_eq!(
            item.availability,
            Availability::Disabled(DisabledReason::InTrash),
            "{}",
            item.id
        );
    }
    // A collection (focus in the tree): Rename / New subcollection.
    assert_eq!(in_collection(1).group(), Group::Collection);
    assert_eq!(
        shown(&items(&registry, &in_collection(1), false)),
        [
            (wb::RENAME_COLLECTION, "Rename", true),
            (wb::NEW_SUBCOLLECTION, "New subcollection", true)
        ]
    );
    // PDF: Annotate / Split / Find. #95 (M6-12) connected Split View (it was shown disabled
    // as deferred before).
    let pdf_page = pdf_open(A, 1, None);
    assert_eq!(pdf_page.group(), Group::Pdf);
    assert_eq!(
        shown(&items(&registry, &pdf_page, false)),
        [
            (pdf::ADD_NOTE, "Annotate", true),
            (pdf::SPLIT, "Split", true),
            (pdf::FIND, "Find", true)
        ]
    );
    // Text selected in the PDF: Highlight / Add note / Copy.
    let text = pdf_open(A, 1, Some(span(3, 9)));
    assert_eq!(text.group(), Group::PdfText);
    assert_eq!(
        shown(&items(&registry, &text, false)),
        [
            (pdf::HIGHLIGHT, "Highlight", true),
            (pdf::ADD_NOTE, "Add note", true),
            (pdf::COPY_SELECTION, "Copy", true)
        ]
    );
}

#[test]
fn focus_decides_between_the_list_the_tree_and_the_pdf() {
    // The PDF actions need focus in the PDF *and* an open PDF; the collection actions need
    // focus in the tree *and* a collection. Otherwise the list selection decides.
    let mut action = pdf_open(A, 1, Some(span(0, 1)));
    action.focus = Focus::List;
    assert_eq!(action.group(), Group::OnePaper);
    action.focus = Focus::Pdf;
    action.pdf = None;
    assert_eq!(action.group(), Group::OnePaper);
    let mut tree = in_collection(1);
    tree.collection = None;
    assert_eq!(tree.group(), Group::Nothing);
    let mut tree_with_papers = many(&[A, B]);
    tree_with_papers.focus = Focus::Collections;
    tree_with_papers.collection = Some(collection(1));
    assert_eq!(tree_with_papers.group(), Group::Collection);
    // The toolbar follows the list's papers (the host lists the open paper there when
    // nothing is ticked, and in a Paper tab). A paper only open behind the Settings tab
    // gets no paper actions there, though "the selection" commands still reach it.
    let open_only = ActionContext {
        open_paper: Some(paper(A)),
        ..Default::default()
    };
    assert_eq!(open_only.group(), Group::Nothing);
    assert_eq!(open_only.selected(), [paper(A)]);
}

#[test]
fn every_contextual_action_comes_from_the_registry() {
    let registry = CommandRegistry::m1();
    for group in [
        Group::Nothing,
        Group::OnePaper,
        Group::Papers,
        Group::Collection,
        Group::Pdf,
        Group::PdfText,
    ] {
        let actions = contextual_actions(group);
        assert!(!actions.is_empty(), "{group:?}");
        for action in actions {
            let command = registry.get(action.command).expect(action.command);
            assert!(command.icon.is_some(), "{} has an icon", action.command);
            assert!(!action.label.is_empty() && !command.title.is_empty());
            assert!(!command.description.is_empty());
        }
    }
    // Every command a contextual action names is reachable from the palette as well.
    let ranked = palette::rank(&registry, &CommandContext::default(), "", &[]);
    for group in [
        Group::Nothing,
        Group::Pdf,
        Group::PdfText,
        Group::Collection,
    ] {
        for action in contextual_actions(group) {
            assert!(ranked.iter().any(|e| e.id == action.command));
        }
    }
}

#[test]
fn unimplemented_actions_are_never_runnable() {
    // #95 connected the last built-in placeholder (Split View); a deferred descriptor a later
    // feature registers is still shown with its reason and never runs.
    let mut registry = CommandRegistry::m1();
    registry
        .register(cm_desktop::commands::Command::new(
            "pdf.later_feature",
            "Later Feature",
            "Arrives later",
            cm_desktop::commands::Requirement::Deferred {
                issue: 999,
                reason: "Arrives with a later issue",
            },
        ))
        .unwrap();
    let pdf_page = pdf_open(A, 1, None);
    let handlers = handlers(&registry);
    let ctx = context(&handlers, &pdf_page, false);
    let later = item(
        &registry,
        &KeyHints::defaults(),
        &ctx,
        "pdf.later_feature",
        None,
    );
    assert!(later.invocation.is_none());
    assert_eq!(
        later.reason().as_deref(),
        Some("Arrives with a later issue (#999)")
    );
    assert_eq!(
        invoke(&registry, "pdf.later_feature", &ctx),
        Err(DisabledReason::Deferred {
            issue: 999,
            reason: "Arrives with a later issue"
        })
    );
    // Even a hand-made invocation is refused at run time.
    assert!(verify(&registry, &Invocation::plain("pdf.later_feature"), &ctx).is_err());
}

#[test]
fn disabled_actions_say_why() {
    let registry = CommandRegistry::m1();
    let hints = KeyHints::defaults();
    let handlers = handlers(&registry);
    let check = |action: &ActionContext, busy: bool, id: &str, reason: DisabledReason| {
        let ctx = context(&handlers, action, busy);
        let it = item(&registry, &hints, &ctx, id, None);
        assert_eq!(it.availability, Availability::Disabled(reason), "{id}");
        assert!(it.invocation.is_none());
        assert_eq!(it.reason(), Some(reason.text()));
        assert_eq!(invoke(&registry, id, &ctx), Err(reason));
        // The menu row shows the same reason and cannot be chosen.
        match it.menu_entry("x", ()) {
            Entry::Item {
                enabled, reason: r, ..
            } => {
                assert!(!enabled);
                assert_eq!(r, Some(reason.text()));
            }
            other => panic!("{other:?}"),
        }
    };
    check(
        &nothing(),
        false,
        ids::COPY,
        DisabledReason::SelectionRequired,
    );
    check(
        &many(&[A, B]),
        false,
        ids::OPEN,
        DisabledReason::SinglePaperOnly,
    );
    check(
        &many(&[A, B]),
        false,
        shell::OPEN_PAPER_TAB,
        DisabledReason::SinglePaperOnly,
    );
    let mut trash = many(&[A, B]);
    trash.trash = true;
    check(&trash, false, ids::TAG, DisabledReason::InTrash);
    check(
        &one(A),
        false,
        wb::RENAME_COLLECTION,
        DisabledReason::CollectionRequired,
    );
    check(&one(A), false, pdf::FIND, DisabledReason::PdfRequired);
    check(
        &pdf_open(A, 1, None),
        false,
        pdf::HIGHLIGHT,
        DisabledReason::TextRequired,
    );
    check(&one(A), true, ids::COPY, DisabledReason::Busy);
    // A running job does not block what never touches the library.
    let handlers_ref = &handlers;
    let busy_one = one(A);
    let ctx = context(handlers_ref, &busy_one, true);
    assert!(item(&registry, &hints, &ctx, ids::ADD_MENU, None).enabled());
    // Every reason reads as a sentence, never an empty string or a debug name.
    for reason in [
        DisabledReason::NotConnected,
        DisabledReason::LibraryUnavailable,
        DisabledReason::SelectionRequired,
        DisabledReason::Busy,
        DisabledReason::NotRegistered,
        DisabledReason::SinglePaperOnly,
        DisabledReason::InTrash,
        DisabledReason::CollectionRequired,
        DisabledReason::PdfRequired,
        DisabledReason::TextRequired,
        DisabledReason::TargetChanged,
    ] {
        let text = reason.text();
        assert!(!text.is_empty() && !text.contains("Required"), "{reason:?}");
    }
}

/// The invocation each entry point produces for `id` in `action`, `None` where that entry
/// point does not offer the command.
struct EntryPoints {
    toolbar: Option<Invocation>,
    menu: Option<Invocation>,
    palette: Option<Invocation>,
    shortcut: Option<Invocation>,
}

fn entry_points(registry: &CommandRegistry, action: &ActionContext, id: &str) -> EntryPoints {
    let handlers = handlers(registry);
    let ctx = context(&handlers, action, false);
    let hints = KeyHints::defaults();
    // Toolbar: the button drawn for the current group carries its invocation.
    let toolbar = toolbar_items(registry, &hints, &ctx)
        .into_iter()
        .find(|i| i.id == id)
        .and_then(|i| i.invocation);
    // Menu: a command row built from the same item; ↩ on it runs its action.
    let row = item(registry, &hints, &ctx, id, None);
    let action_of = row
        .invocation
        .clone()
        .unwrap_or_else(|| Invocation::plain(row.id));
    let mut menu = Menu::new(vec![Entry::Separator, row.menu_entry("row", action_of)]);
    let menu = match menu.confirm() {
        Outcome::Run(invocation) => Some(invocation),
        _ => None,
    };
    // Palette: the ranked row, then the same capture the host does on ↩.
    let palette = palette::rank(registry, &ctx, row.title, &[])
        .into_iter()
        .find(|e| e.id == id)
        .filter(|e| e.availability == Availability::Enabled)
        .and_then(|e| invoke(registry, e.id, &ctx).ok());
    // Shortcut: a keymap sequence resolves to the command, or a fixed / PDF Vim key names
    // it; either way the host captures with the same `invoke`.
    let keymap = Keymap::defaults(registry).unwrap();
    let mut resolver = KeyResolver::new(keymap.clone());
    let via_keymap = keymap
        .shortcut(id, Context::Library, Mode::Normal)
        .and_then(|keys| {
            let mut last = Resolution::PassThrough;
            for (i, key) in keys.split(' ').enumerate() {
                let input = InputState {
                    context: Context::Library,
                    mode: Mode::Normal,
                    editing: false,
                    composing: false,
                };
                last = resolver.resolve(
                    &KeyStroke::parse(key).unwrap(),
                    input,
                    i as u64,
                    registry,
                    &ctx,
                );
            }
            match last {
                Resolution::Command { id, .. } => invoke(registry, &id, &ctx).ok(),
                _ => None,
            }
        });
    let shortcut = via_keymap.or_else(|| {
        shortcuts::fixed_keys(id)
            .is_some()
            .then(|| invoke(registry, id, &ctx).ok())
            .flatten()
    });
    EntryPoints {
        toolbar,
        menu,
        palette,
        shortcut,
    }
}

#[test]
fn every_entry_point_runs_the_same_invocation() {
    let registry = CommandRegistry::m1();
    let states = [
        nothing(),
        one(A),
        many(&[A, B, C]),
        in_collection(2),
        pdf_open(B, 1, None),
        pdf_open(B, 1, Some(span(2, 7))),
    ];
    let mut with_shortcut = 0;
    for action in &states {
        for contextual in contextual_actions(action.group()) {
            let id = contextual.command;
            let e = entry_points(&registry, action, id);
            let toolbar = e.toolbar.expect(id);
            assert_eq!(e.menu.as_ref(), Some(&toolbar), "menu {id}");
            assert_eq!(e.palette.as_ref(), Some(&toolbar), "palette {id}");
            if let Some(shortcut) = &e.shortcut {
                assert_eq!(shortcut, &toolbar, "shortcut {id}");
                with_shortcut += 1;
            }
            // And the host accepts it as it stands.
            let handlers = handlers(&registry);
            assert_eq!(
                verify(&registry, &toolbar, &context(&handlers, action, false)),
                Ok(()),
                "{id}"
            );
        }
    }
    // Open (⌘↩), Cite (⌘⇧C / y, one and several papers), Edit (↩), Find (/), Highlight
    // (h), Copy (⌘C), #92 Add (⇧⌘N, Add Papers), #95 Split (⌘\) and #97 Cite as (⌥⌘C,
    // one and several papers).
    assert_eq!(with_shortcut, 11);
}

#[test]
fn the_target_is_captured_when_the_action_is_chosen() {
    let registry = CommandRegistry::m1();
    let handlers = handlers(&registry);
    let capture = |action: &ActionContext, id: &str| {
        invoke(&registry, id, &context(&handlers, action, false)).unwrap()
    };
    let check = |inv: &Invocation, action: &ActionContext, busy: bool| {
        verify(&registry, inv, &context(&handlers, action, busy))
    };

    // A search reloads the list while a menu is open: the citation is still A's.
    let cite = capture(&one(A), ids::COPY);
    assert_eq!(cite.target, Target::Papers(vec![paper(A)]));
    assert_eq!(check(&cite, &one(B), false), Ok(()));
    assert_eq!(cite.target.papers(), [paper(A)]);

    // Multi-select: Tag acts on exactly the papers selected when it was chosen.
    let tag = capture(&many(&[A, B]), ids::TAG);
    assert_eq!(tag.target, Target::Papers(vec![paper(A), paper(B)]));
    assert_eq!(check(&tag, &one(C), false), Ok(()));
    // …and so does Export (a library command that takes the selection along).
    let export = capture(&many(&[A, B]), wb::EXPORT);
    assert_eq!(export.target, Target::Papers(vec![paper(A), paper(B)]));
    assert_eq!(capture(&nothing(), wb::EXPORT).target, Target::None);

    // A job starts before the row is chosen: nothing runs until it is done.
    assert_eq!(check(&tag, &many(&[A, B]), true), Err(DisabledReason::Busy));
    assert_eq!(
        invoke(
            &registry,
            ids::TAG,
            &context(&handlers, &many(&[A, B]), true)
        ),
        Err(DisabledReason::Busy)
    );

    // Trash shown in the meantime: filing is refused rather than applied in Trash.
    let mut trash = many(&[A, B]);
    trash.trash = true;
    assert_eq!(check(&tag, &trash, false), Err(DisabledReason::InTrash));

    // Edit works on the open paper's form: if another paper is open now, it is refused
    // instead of editing that one.
    let edit = capture(&one(A), ids::OPEN);
    assert_eq!(edit.target, Target::Papers(vec![paper(A)]));
    assert_eq!(check(&edit, &one(A), false), Ok(()));
    assert_eq!(
        check(&edit, &one(B), false),
        Err(DisabledReason::TargetChanged)
    );
    // An edit in progress keeps the open paper (the list cannot move away from unsaved
    // edits), so the captured paper is still the one being edited.
    let editing_a_while_list_shows_b = ActionContext {
        papers: vec![paper(A)],
        open_paper: Some(paper(A)),
        ..Default::default()
    };
    assert_eq!(check(&edit, &editing_a_while_list_shows_b, false), Ok(()));
    // Several selected: single-paper actions are not offered at all.
    assert_eq!(
        invoke(
            &registry,
            ids::OPEN,
            &context(&handlers, &many(&[A, B]), false)
        ),
        Err(DisabledReason::SinglePaperOnly)
    );
    let hand_made = Invocation {
        command: ids::OPEN,
        target: Target::Papers(vec![paper(A), paper(B)]),
    };
    assert_eq!(
        check(&hand_made, &many(&[A, B]), false),
        Err(DisabledReason::SinglePaperOnly)
    );
    // A command that needs a target never runs without one.
    assert_eq!(
        check(&Invocation::plain(ids::COPY), &one(A), false),
        Err(DisabledReason::SelectionRequired)
    );

    // PDF: Highlight is bound to the exact text selected when it was chosen.
    let highlight = capture(&pdf_open(A, 1, Some(span(3, 9))), pdf::HIGHLIGHT);
    assert_eq!(
        highlight.target,
        Target::PdfText {
            paper: paper(A),
            attachment: attachment(1),
            span: span(3, 9)
        }
    );
    assert_eq!(
        check(&highlight, &pdf_open(A, 1, Some(span(3, 9))), false),
        Ok(())
    );
    assert_eq!(
        check(&highlight, &pdf_open(A, 1, Some(span(4, 9))), false),
        Err(DisabledReason::TargetChanged)
    );
    assert_eq!(
        check(&highlight, &pdf_open(A, 2, Some(span(3, 9))), false),
        Err(DisabledReason::TargetChanged)
    );
    assert_eq!(
        check(&highlight, &one(A), false),
        Err(DisabledReason::PdfRequired)
    );
    let find = capture(&pdf_open(A, 1, None), pdf::FIND);
    assert_eq!(
        check(&find, &pdf_open(B, 3, None), false),
        Err(DisabledReason::TargetChanged)
    );

    // A tree row's collection menu acts on that collection, whichever list is open.
    let rename = capture(&in_collection(1), wb::RENAME_COLLECTION);
    assert_eq!(rename.target, Target::Collection(collection(1)));
    assert_eq!(check(&rename, &in_collection(2), false), Ok(()));
    assert_eq!(rename.target, Target::Collection(collection(1)));

    // Commands without a target ignore the selection entirely.
    assert_eq!(capture(&one(A), ids::ADD_MENU).target, Target::None);
}

#[test]
fn availability_for_each_selection_state() {
    let registry = CommandRegistry::m1();
    let handlers = handlers(&registry);
    let states: [(&str, ActionContext); 7] = [
        ("nothing", nothing()),
        ("one", one(A)),
        ("many", many(&[A, B])),
        ("collection", in_collection(1)),
        ("pdf", pdf_open(A, 1, None)),
        ("text", pdf_open(A, 1, Some(span(0, 2)))),
        ("trash", {
            let mut t = many(&[A, B]);
            t.trash = true;
            t
        }),
    ];
    // (command, enabled in: nothing, one, many, collection, pdf, text, trash)
    let table: &[(&str, [bool; 7])] = &[
        (ids::ADD_MENU, [true; 7]),
        (ids::IMPORT_MENU, [true; 7]),
        (
            shell::OPEN_PAPER_TAB,
            [false, true, false, false, true, true, false],
        ),
        // #97 citing reads active papers: never in the Trash.
        (ids::COPY, [false, true, true, false, true, true, false]),
        (
            citation::COPY_AS,
            [false, true, true, false, true, true, false],
        ),
        (
            citation::IEEE,
            [false, true, true, false, true, true, false],
        ),
        (citation::RIS, [false, true, true, false, true, true, false]),
        (ids::OPEN, [false, true, false, false, true, true, false]),
        (ids::TAG, [false, true, true, false, true, true, false]),
        (wb::EXPORT, [true; 7]),
        (
            wb::RENAME_COLLECTION,
            [false, false, false, true, false, false, false],
        ),
        (
            wb::NEW_SUBCOLLECTION,
            [false, false, false, true, false, false, false],
        ),
        (
            pdf::ADD_NOTE,
            [false, false, false, false, true, true, false],
        ),
        (pdf::SPLIT, [false, false, false, false, true, true, false]),
        (pdf::FIND, [false, false, false, false, true, true, false]),
        (
            pdf::HIGHLIGHT,
            [false, false, false, false, false, true, false],
        ),
        (
            pdf::COPY_SELECTION,
            [false, false, false, false, false, true, false],
        ),
    ];
    for (id, expected) in table {
        for ((name, action), want) in states.iter().zip(expected) {
            let got = registry.availability(id, &context(&handlers, action, false));
            assert_eq!(
                got == Availability::Enabled,
                *want,
                "{id} in {name}: {got:?}"
            );
        }
    }
    // Every requirement in the table is one of the documented kinds.
    for (id, _) in table {
        let r = registry.get(id).unwrap().requirement;
        assert!(matches!(
            r,
            Requirement::Ui
                | Requirement::Library
                | Requirement::Selection
                | Requirement::OnePaper
                | Requirement::Filing
                | Requirement::Cite
                | Requirement::Collection
                | Requirement::Pdf
                | Requirement::PdfText
                | Requirement::PdfSplit
                | Requirement::Deferred { .. }
        ));
    }
}

#[test]
fn shortcuts_never_fire_inside_text_inputs_or_ime() {
    let registry = CommandRegistry::m1();
    let handlers = handlers(&registry);
    let action = one(A);
    let ctx = context(&handlers, &action, false);
    let keymap = Keymap::defaults(&registry).unwrap();
    for (keys, id) in [
        ("y", ids::COPY),
        ("Enter", ids::OPEN),
        ("Cmd+k", ids::PALETTE),
    ] {
        for (editing, composing) in [(true, false), (false, true), (true, true)] {
            let mut resolver = KeyResolver::new(keymap.clone());
            let input = InputState {
                context: Context::Library,
                mode: Mode::Normal,
                editing,
                composing,
            };
            assert_eq!(
                resolver.resolve(&KeyStroke::parse(keys).unwrap(), input, 0, &registry, &ctx),
                Resolution::PassThrough,
                "{id} while editing={editing} composing={composing}"
            );
        }
    }
    // The fixed keys of contextual actions live in the list, the PDF pages or the toolbar,
    // never in a text input's own context (where ⌘C / ↩ are the field's).
    for f in FIXED {
        if let Some(command) = f.command
            && [
                ids::COPY,
                ids::OPEN,
                shell::OPEN_PAPER_TAB,
                pdf::COPY_SELECTION,
            ]
            .contains(&command)
        {
            assert!(
                matches!(
                    f.context,
                    Some(contexts::PAPER_TABLE | contexts::PDF_VIEWER)
                ),
                "{f:?}"
            );
        }
    }
    // The toolbar is operable from the keyboard: ←/→ move between its controls (the tab
    // list bindings), and Esc returns focus (`focus.restore`).
    assert!(FIXED.iter().any(|f| f.keys == "Right"
        && f.context == Some(contexts::TAB_LIST)
        && f.action == shortcuts::Bound::FocusNext));
    assert!(FIXED.iter().any(|f| f.keys == "Esc"
        && f.context == Some(contexts::LIBRARY)
        && f.command == Some(ids::RESTORE_FOCUS)));
    assert!(
        FIXED
            .iter()
            .any(|f| f.keys == "Esc" && f.context == Some(contexts::MENU))
    );
    assert!(
        FIXED
            .iter()
            .any(|f| f.keys == "Esc" && f.context == Some(contexts::PALETTE))
    );
}

/// #89 (M6-6) a paper with an unsaved draft offers Save (preview) / Discard in place, and
/// Resolve instead of Save when its draft conflicts with a newer stored version. The draft
/// actions act on the one paper they captured, open or not, and say why they are disabled.
#[test]
fn draft_actions_follow_the_papers_draft_and_conflict() {
    use cm_desktop::commands::draft_ids as draft;
    let registry = CommandRegistry::m1();
    let with_draft = ActionContext {
        drafts: vec![paper(A)],
        ..one(A)
    };
    assert_eq!(with_draft.group(), Group::Draft);
    assert_eq!(
        shown(&items(&registry, &with_draft, false)),
        [
            (shell::OPEN_PAPER_TAB, "Open", true),
            (ids::COPY, "Cite", true),
            (ids::OPEN, "Edit", true),
            (draft::SAVE, "Save draft…", true),
            (draft::DISCARD, "Discard draft", true),
        ]
    );
    let conflict = ActionContext {
        conflicts: vec![paper(A)],
        ..with_draft.clone()
    };
    assert_eq!(conflict.group(), Group::DraftConflict);
    assert_eq!(
        shown(&items(&registry, &conflict, false)),
        [
            (shell::OPEN_PAPER_TAB, "Open", true),
            (ids::COPY, "Cite", true),
            (ids::OPEN, "Edit", true),
            (draft::RESOLVE, "Resolve conflict…", true),
            (draft::DISCARD, "Discard draft", true),
        ]
    );
    for group in [Group::Draft, Group::DraftConflict] {
        for action in contextual_actions(group) {
            assert!(registry.get(action.command).unwrap().icon.is_some());
        }
    }

    let handlers = handlers(&registry);
    let reason = |action: &ActionContext, id: &str| {
        registry
            .availability(id, &context(&handlers, action, false))
            .reason()
    };
    // Why each is disabled: no draft, no conflict, several papers, nothing selected, busy.
    assert_eq!(
        reason(&one(A), draft::SAVE).as_deref(),
        Some("This paper has no unsaved edits")
    );
    assert_eq!(
        reason(&with_draft, draft::RESOLVE).as_deref(),
        Some("The paper did not change elsewhere; nothing to resolve")
    );
    let two = ActionContext {
        drafts: vec![paper(A), paper(B)],
        ..many(&[A, B])
    };
    assert_eq!(two.group(), Group::Papers);
    assert_eq!(
        reason(&two, draft::DISCARD).as_deref(),
        Some("Select only one paper")
    );
    assert_eq!(
        reason(&nothing(), draft::SAVE).as_deref(),
        Some("Select a paper first")
    );
    assert_eq!(
        registry.availability(draft::SAVE, &context(&handlers, &with_draft, true)),
        Availability::Disabled(DisabledReason::Busy)
    );
    // The list of drafts is always available (it says when there are none).
    assert!(reason(&nothing(), draft::LIST).is_none());

    // A paper in the list that is not open (the badge's own context): still its draft.
    let badge = ActionContext {
        papers: vec![paper(B)],
        drafts: vec![paper(B)],
        open_paper: Some(paper(A)),
        ..Default::default()
    };
    let save = invoke(&registry, draft::SAVE, &context(&handlers, &badge, false)).unwrap();
    assert_eq!(save.target, Target::Papers(vec![paper(B)]));
    // Captured: a later selection change does not redirect it to the selected paper.
    let now = ActionContext {
        drafts: vec![paper(C)],
        ..one(C)
    };
    assert_eq!(
        verify(&registry, &save, &context(&handlers, &now, false)),
        Ok(())
    );
    assert_eq!(save.target.papers(), vec![paper(B)]);
    assert_eq!(
        verify(
            &registry,
            &Invocation::plain(draft::DISCARD),
            &context(&handlers, &now, false)
        ),
        Err(DisabledReason::SelectionRequired)
    );
    // The palette reaches every draft action, with the same availability.
    let ranked = palette::rank(
        &registry,
        &context(&handlers, &with_draft, false),
        "draft",
        &[],
    );
    for id in [draft::SAVE, draft::DISCARD, draft::RESOLVE, draft::LIST] {
        assert!(ranked.iter().any(|e| e.id == id), "{id}");
    }
    let resolve = ranked.iter().find(|e| e.id == draft::RESOLVE).unwrap();
    assert_eq!(
        resolve.availability,
        Availability::Disabled(DisabledReason::NoConflict)
    );
}

#[test]
fn previous_and_next_location_are_available_only_with_a_page_on_that_side() {
    // #94 (PR #121 review): the palette, the keys and the toolbar arrows agree; a step with
    // nothing on that side is not offered (it used to run and drop the tab's saved page).
    let registry = CommandRegistry::m1();
    let h = handlers(&registry);
    let mut action = pdf_open(1, A, None);
    let availability = |action: &ActionContext, id| {
        registry
            .get(id)
            .unwrap()
            .availability(&context(&h, action, false))
    };
    for id in [pdf::PAGE_BACK, pdf::PAGE_FORWARD] {
        assert_eq!(
            availability(&action, id),
            Availability::Disabled(DisabledReason::NoPageHistory)
        );
    }
    action.page_back = true;
    assert_eq!(availability(&action, pdf::PAGE_BACK), Availability::Enabled);
    assert_eq!(
        availability(&action, pdf::PAGE_FORWARD),
        Availability::Disabled(DisabledReason::NoPageHistory)
    );
    // Captured with a page behind, refused if the history emptied before it ran.
    let invocation = invoke(&registry, pdf::PAGE_BACK, &context(&h, &action, false)).unwrap();
    action.page_back = false;
    assert_eq!(
        verify(&registry, &invocation, &context(&h, &action, false)),
        Err(DisabledReason::NoPageHistory)
    );
    // Without a PDF shown, it says what the other PDF commands say.
    assert_eq!(
        availability(&nothing(), pdf::PAGE_FORWARD),
        availability(&nothing(), pdf::FIND)
    );
    let mut paper_only = pdf_open(1, A, None);
    paper_only.pdf = None;
    assert_eq!(
        availability(&paper_only, pdf::PAGE_BACK),
        Availability::Disabled(DisabledReason::PdfRequired)
    );
}

/// #96 (M6-13) Save as Smart Collection and the smart collection operations: availability
/// with the reason for every blocked state, the tab's and the tree row's toolbar, and an
/// invocation that keeps the smart collection it captured.
#[test]
fn smart_collection_actions_say_why_and_keep_their_target() {
    use cm_desktop::commands::{SearchSave, smart_ids as smart};
    use cm_protocol::domain::SmartCollectionId;
    let registry = CommandRegistry::m1();
    let hints = KeyHints::defaults();
    let handlers = handlers(&registry);
    let reason = |action: &ActionContext, id: &str| {
        item(
            &registry,
            &hints,
            &context(&handlers, action, false),
            id,
            None,
        )
        .availability
    };
    // Save: only from a Search tab with a query that can be saved.
    for (state, expected) in [
        (SearchSave::NoSearch, DisabledReason::SearchRequired),
        (SearchSave::Empty, DisabledReason::EmptySearch),
        (SearchSave::InTrash, DisabledReason::SearchInTrash),
        (SearchSave::Invalid, DisabledReason::InvalidSearch),
    ] {
        let action = ActionContext {
            search_save: state,
            ..Default::default()
        };
        assert_eq!(
            reason(&action, smart::SAVE),
            Availability::Disabled(expected)
        );
        assert!(!expected.text().is_empty());
    }
    let ready = ActionContext {
        search_save: SearchSave::Ready,
        ..Default::default()
    };
    assert_eq!(reason(&ready, smart::SAVE), Availability::Enabled);
    // A search that changed to the Trash before the captured Save runs is refused.
    let ctx = context(&handlers, &ready, false);
    let save = invoke(&registry, smart::SAVE, &ctx).unwrap();
    let trash = ActionContext {
        search_save: SearchSave::InTrash,
        ..Default::default()
    };
    assert_eq!(
        verify(&registry, &save, &context(&handlers, &trash, false)),
        Err(DisabledReason::SearchInTrash)
    );

    // The operations need a smart collection …
    for id in [smart::EDIT_QUERY, smart::RENAME, smart::DELETE] {
        assert_eq!(
            reason(&one(A), id),
            Availability::Disabled(DisabledReason::SmartRequired),
            "{id}"
        );
    }
    let s = SmartCollectionId(Uuid::from_u128(0x3000));
    let tab = ActionContext {
        smart: Some(s),
        smart_valid: true,
        smart_editable: true,
        ..Default::default()
    };
    // … its tab with nothing selected (or its tree row) shows them; a selected paper wins.
    assert_eq!(tab.group(), Group::Smart);
    let labels: Vec<&str> = contextual_actions(Group::Smart)
        .iter()
        .map(|a| a.command)
        .collect();
    assert_eq!(
        labels,
        vec![smart::EDIT_QUERY, smart::RENAME, smart::DELETE]
    );
    let row = ActionContext {
        focus: Focus::Collections,
        ..tab.clone()
    };
    assert_eq!(row.group(), Group::Smart);
    let selected = ActionContext {
        papers: vec![paper(A)],
        open_paper: Some(paper(A)),
        ..tab.clone()
    };
    assert_eq!(selected.group(), Group::OnePaper);
    for id in [smart::EDIT_QUERY, smart::RENAME, smart::DELETE] {
        assert_eq!(reason(&tab, id), Availability::Enabled, "{id}");
    }
    // … a broken one can only have its query edited (when the Search tab can show it) or
    // be deleted …
    let broken = ActionContext {
        smart_valid: false,
        ..tab.clone()
    };
    assert_eq!(
        reason(&broken, smart::RENAME),
        Availability::Disabled(DisabledReason::SmartBroken)
    );
    assert_eq!(reason(&broken, smart::EDIT_QUERY), Availability::Enabled);
    assert_eq!(reason(&broken, smart::DELETE), Availability::Enabled);
    let unshowable = ActionContext {
        smart_editable: false,
        ..broken
    };
    assert_eq!(
        reason(&unshowable, smart::EDIT_QUERY),
        Availability::Disabled(DisabledReason::SmartNotEditable)
    );
    assert_eq!(reason(&unshowable, smart::DELETE), Availability::Enabled);
    // … and an invocation keeps the smart collection it captured.
    let ctx = context(&handlers, &tab, false);
    let delete = invoke(&registry, smart::DELETE, &ctx).unwrap();
    assert_eq!(delete.target, Target::Smart(s));
    assert_eq!(
        verify(&registry, &delete, &context(&handlers, &nothing(), false)),
        Ok(()),
        "the host checks the captured ID still exists"
    );
    assert_eq!(
        verify(
            &registry,
            &Invocation::plain(smart::DELETE),
            &context(&handlers, &tab, false)
        ),
        Err(DisabledReason::SmartRequired)
    );
    // No smart command adds papers; the refusal reason names why.
    assert!(
        registry
            .iter()
            .all(|c| !(c.id.starts_with("smart.") && c.id.contains("add")))
    );
    let text = DisabledReason::SmartMembership.text();
    assert!(text.contains("saved searches"), "{text}");
    let _ = Requirement::SmartEditable;
}
