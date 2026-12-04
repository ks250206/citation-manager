//! #97 (M6-14) quick copy of citations in the desktop, framework-free: one command per format
//! plus "Copy Citation" (format chosen last) and "Copy Citation As…", their availability,
//! the labels every entry point shows ("Copy 3 Citations (ACS)"), the captured target in
//! list order, and the binding of the daemon's reply to the copy that asked for it.
use cm_desktop::citation::{self, CopyState, Outcome};
use cm_desktop::commands::{
    ActionContext, Availability, CommandContext, CommandRegistry, DisabledReason, Requirement,
    Target, citation_commands, citation_ids as ids, cite_availability, invoke, verify,
};
use cm_desktop::keymap::Keymap;
use cm_protocol::{
    citation::{CitationFormat, Citations, MAX_CITE_PAPERS},
    domain::PaperId,
    library::ServiceError,
};
use uuid::Uuid;

fn paper(n: u128) -> PaperId {
    PaperId(Uuid::from_u128(n))
}
fn papers(ns: &[u128]) -> Vec<PaperId> {
    ns.iter().map(|n| paper(*n)).collect()
}
fn selected(ns: &[u128]) -> ActionContext {
    ActionContext {
        papers: papers(ns),
        open_paper: ns.last().map(|n| paper(*n)),
        ..Default::default()
    }
}
fn context<'a>(handlers: &'a [&'a str], action: &'a ActionContext) -> CommandContext<'a> {
    CommandContext {
        connected_handlers: handlers,
        library_ready: true,
        has_selection: action.open_paper.is_some(),
        busy: false,
        action,
    }
}
fn ok(format: CitationFormat, count: usize, text: &str) -> Result<Citations, ServiceError> {
    Ok(Citations {
        format,
        count,
        text: text.into(),
    })
}

#[test]
fn every_format_has_one_registered_copy_command() {
    let registry = CommandRegistry::m1();
    let all: Vec<&str> = CitationFormat::ALL
        .iter()
        .map(|f| citation::command(*f))
        .collect();
    assert_eq!(
        all,
        [
            ids::ACS,
            ids::RSC,
            ids::NATURE,
            ids::IEEE,
            ids::APA,
            ids::BIBTEX,
            ids::RIS
        ]
    );
    for format in CitationFormat::ALL {
        let id = citation::command(format);
        assert_eq!(citation::format_of(id), Some(format));
        assert!(citation::is_copy(id));
        let command = registry.get(id).expect(id);
        assert_eq!(command.requirement, Requirement::Cite, "{id}");
        assert!(command.title.contains(format.label()), "{}", command.title);
    }
    // "Copy Citation" uses the format chosen last; "Copy Citation As…" opens the menu.
    assert_eq!(citation::format_of(ids::COPY), None);
    assert!(citation::is_copy(ids::COPY));
    assert!(!citation::is_copy(ids::COPY_AS));
    assert_eq!(
        registry.get(ids::COPY).unwrap().requirement,
        Requirement::Cite
    );
    assert_eq!(
        registry.get(ids::COPY_AS).unwrap().requirement,
        Requirement::Cite
    );
    // Registered once: the citation rows plus the existing "Copy Citation".
    assert_eq!(citation_commands().len(), 8);
    for c in citation_commands() {
        assert_eq!(
            registry.iter().filter(|r| r.id == c.id).count(),
            1,
            "{}",
            c.id
        );
    }
    assert_eq!(registry.iter().filter(|r| r.id == ids::COPY).count(), 1);
}

#[test]
fn availability_is_decided_by_one_pure_helper() {
    assert_eq!(cite_availability(false, 1), Ok(()));
    assert_eq!(cite_availability(false, MAX_CITE_PAPERS), Ok(()));
    assert_eq!(
        cite_availability(false, 0),
        Err(DisabledReason::SelectionRequired)
    );
    assert_eq!(
        cite_availability(false, MAX_CITE_PAPERS + 1),
        Err(DisabledReason::TooManyToCite)
    );
    // The Trash wins over every other reason (the daemon cites active papers only).
    for n in [0, 1, MAX_CITE_PAPERS + 1] {
        assert_eq!(cite_availability(true, n), Err(DisabledReason::InTrash));
    }
    assert!(
        DisabledReason::TooManyToCite.text().contains("5000"),
        "{}",
        DisabledReason::TooManyToCite.text()
    );
    // The registry says the same for every copy command.
    let registry = CommandRegistry::m1();
    let handlers: Vec<&str> = registry.iter().map(|c| c.id).collect();
    let too_many: Vec<u128> = (1..=(MAX_CITE_PAPERS as u128 + 1)).collect();
    let mut binned = selected(&[1, 2]);
    binned.trash = true;
    for id in [ids::COPY, ids::COPY_AS, ids::ACS, ids::BIBTEX, ids::RIS] {
        let at = |action: &ActionContext| registry.availability(id, &context(&handlers, action));
        assert_eq!(at(&selected(&[1])), Availability::Enabled, "{id}");
        assert_eq!(
            at(&selected(&[])),
            Availability::Disabled(DisabledReason::SelectionRequired),
            "{id}"
        );
        assert_eq!(
            at(&binned),
            Availability::Disabled(DisabledReason::InTrash),
            "{id}"
        );
        assert_eq!(
            at(&selected(&too_many)),
            Availability::Disabled(DisabledReason::TooManyToCite),
            "{id}"
        );
    }
}

#[test]
fn the_target_is_the_selection_in_list_order() {
    let registry = CommandRegistry::m1();
    let handlers: Vec<&str> = registry.iter().map(|c| c.id).collect();
    // The host lists the selection top to bottom (`Library::selected_in_order`): here the
    // rows show C, A, B, whatever order they were clicked in.
    let action = selected(&[3, 1, 2]);
    let inv = invoke(&registry, ids::IEEE, &context(&handlers, &action)).unwrap();
    assert_eq!(inv.target, Target::Papers(papers(&[3, 1, 2])));
    // The captured papers are copied even if the selection moved on before the run.
    assert_eq!(
        verify(&registry, &inv, &context(&handlers, &selected(&[4]))),
        Ok(())
    );
    // A paper only open (nothing ticked) is "the selection" too.
    let open_only = ActionContext {
        open_paper: Some(paper(9)),
        ..Default::default()
    };
    let inv = invoke(&registry, ids::COPY, &context(&handlers, &open_only)).unwrap();
    assert_eq!(inv.target, Target::Papers(papers(&[9])));
    // Moved to the Trash meanwhile: refused before anything is asked of the daemon.
    let mut binned = selected(&[3, 1, 2]);
    binned.trash = true;
    let inv = invoke(&registry, ids::APA, &context(&handlers, &action)).unwrap();
    assert_eq!(
        verify(&registry, &inv, &context(&handlers, &binned)),
        Err(DisabledReason::InTrash)
    );
}

#[test]
fn labels_say_how_many_papers_in_which_format() {
    use CitationFormat::*;
    assert_eq!(citation::copy_label(Acs, 1), "Copy Citation (ACS)");
    assert_eq!(citation::copy_label(Acs, 3), "Copy 3 Citations (ACS)");
    assert_eq!(citation::copy_label(Bibtex, 2), "Copy 2 Citations (BibTeX)");
    assert_eq!(citation::toolbar_label(Nature, 1), "Cite (Nature)");
    assert_eq!(citation::toolbar_label(Ieee, 12), "Cite 12 (IEEE)");
    assert_eq!(citation::menu_row(Apa, 1), "APA");
    assert_eq!(
        citation::menu_row(Ieee, 3),
        "IEEE — 3 citations, list order"
    );
    assert_eq!(
        citation::progress_label(Rsc, 1),
        "Copying 1 citation (RSC)…"
    );
    assert_eq!(
        citation::copied_label(Nature, 3),
        "Copied 3 citations (Nature)"
    );
    assert_eq!(citation::copied_label(Ris, 1), "Copied 1 citation (RIS)");
    // The palette says what the command would copy now; nothing without a selection.
    assert_eq!(
        citation::palette_hint(ids::COPY, Ieee, 3).as_deref(),
        Some("Copy 3 Citations (IEEE) in list order")
    );
    assert_eq!(
        citation::palette_hint(ids::APA, Ieee, 1).as_deref(),
        Some("Copy Citation (APA) of the selected paper")
    );
    assert_eq!(citation::palette_hint(ids::COPY, Ieee, 0), None);
    assert_eq!(citation::palette_hint(ids::COPY_AS, Ieee, 2), None);
}

#[test]
fn a_reply_is_copied_only_for_the_copy_and_selection_that_asked() {
    use CitationFormat::*;
    let sel = papers(&[3, 1, 2]);
    let mut state = CopyState::default();
    assert_eq!(state.format, Acs);
    let first = state.begin(sel.clone(), Nature, sel.clone(), false);
    assert_eq!(first.request.papers, sel);
    assert_eq!(first.request.format, Nature);
    // "Copy Citation" (not remembered) keeps the format chosen last.
    assert_eq!(state.format, Acs);
    assert_eq!(
        state.finish(first.serial, ok(Nature, 3, "1. a\n2. b\n3. c"), &sel),
        Outcome::Copy {
            text: "1. a\n2. b\n3. c".into(),
            message: "Copied 3 citations (Nature)".into()
        }
    );
    // Answered once: a duplicate is stale.
    assert_eq!(
        state.finish(first.serial, ok(Nature, 3, "x"), &sel),
        Outcome::Stale
    );

    // A newer copy replaces the one in flight: the older reply is dropped silently, even
    // if it arrives last.
    let older = state.begin(sel.clone(), Ieee, sel.clone(), true);
    let newer = state.begin(sel.clone(), Apa, sel.clone(), true);
    assert_eq!(state.format, Apa, "a per-format copy is remembered");
    assert_ne!(older.serial, newer.serial);
    assert_eq!(
        state.finish(older.serial, ok(Ieee, 3, "[1] a"), &sel),
        Outcome::Stale
    );
    assert_eq!(state.pending().map(|p| p.serial), Some(newer.serial));
    assert!(matches!(
        state.finish(newer.serial, ok(Apa, 3, "a"), &sel),
        Outcome::Copy { .. }
    ));

    // The selection changed while the text was prepared: nothing is copied.
    let p = state.begin(sel.clone(), Acs, sel.clone(), false);
    assert_eq!(
        state.finish(p.serial, ok(Acs, 3, "a"), &papers(&[3, 1])),
        Outcome::SelectionChanged
    );
    // The same papers in another order is another selection (the order is what is copied).
    let p = state.begin(sel.clone(), Acs, sel.clone(), false);
    assert_eq!(
        state.finish(p.serial, ok(Acs, 3, "a"), &papers(&[1, 2, 3])),
        Outcome::SelectionChanged
    );

    // A reply that does not match the request is never used.
    let p = state.begin(sel.clone(), Ris, sel.clone(), false);
    assert_eq!(
        state.finish(p.serial, ok(Ris, 2, "TY  - JOUR"), &sel),
        Outcome::Failed("Nothing was copied: the library changed; try again".into())
    );
    let p = state.begin(sel.clone(), Ris, sel.clone(), false);
    assert!(matches!(
        state.finish(p.serial, ok(Bibtex, 3, "@article{a,}"), &sel),
        Outcome::Failed(_)
    ));

    // Errors say why nothing was copied.
    let p = state.begin(sel.clone(), Bibtex, sel.clone(), false);
    assert_eq!(
        state.finish(
            p.serial,
            Err(ServiceError::InvalidInput(
                "“X” cannot be written as BibTeX".into()
            )),
            &sel
        ),
        Outcome::Failed("Nothing was copied: “X” cannot be written as BibTeX".into())
    );
    let p = state.begin(sel.clone(), Acs, sel.clone(), false);
    assert_eq!(
        state.finish(p.serial, Err(ServiceError::NotFound), &sel),
        Outcome::Failed(
            "A selected paper is in the Trash or no longer exists; nothing was copied".into()
        )
    );

    // A copy that could not be sent is forgotten; a late reply for it is stale.
    let p = state.begin(sel.clone(), Acs, sel.clone(), false);
    state.abandon(p.serial);
    assert_eq!(state.pending(), None);
    assert_eq!(
        state.finish(p.serial, ok(Acs, 3, "a"), &sel),
        Outcome::Stale
    );
    // Abandoning an older serial leaves the copy in flight alone.
    let a = state.begin(sel.clone(), Acs, sel.clone(), false);
    let b = state.begin(sel.clone(), Acs, sel.clone(), false);
    state.abandon(a.serial);
    assert_eq!(state.pending().map(|p| p.serial), Some(b.serial));
}

#[test]
fn shortcuts_reach_the_copy_commands_without_collisions() {
    use cm_desktop::keymap::{Context, Mode};
    use cm_desktop::ui::shortcuts::{self, FIXED};
    let registry = CommandRegistry::m1();
    // ⌘⇧C and Vim `y` keep running "Copy Citation" (the format chosen last).
    assert_eq!(shortcuts::fixed_keys(ids::COPY), Some("Cmd+Shift+c"));
    let keymap = Keymap::defaults(&registry).unwrap();
    assert_eq!(
        keymap
            .shortcut(ids::COPY, Context::Library, Mode::Normal)
            .as_deref(),
        Some("y")
    );
    // ⌥⌘C opens "Copy Citation As…"; no other fixed binding or keymap default uses it
    // (the components test also checks that no two fixed bindings share keys and context).
    assert_eq!(shortcuts::fixed_keys(ids::COPY_AS), Some("Cmd+Alt+c"));
    assert_eq!(
        FIXED
            .iter()
            .filter(|f| f.keys.eq_ignore_ascii_case("Cmd+Alt+c"))
            .count(),
        1
    );
    let defaults = include_str!("../src/keymap/default.json").to_ascii_lowercase();
    assert!(!defaults.contains("cmd+alt+c"));
    assert!(!defaults.contains("ctrl+alt+c"));
}
