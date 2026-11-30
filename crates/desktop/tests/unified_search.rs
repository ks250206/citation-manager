//! #90 (M6-7) the unified search component: query and chips, execution plan, incremental
//! debounce and staleness, grouping, keyboard rows, history and the Search tab view state.
use cm_desktop::search::unified::*;
use cm_desktop::shell::Scope;
use cm_protocol::{
    domain::{AttachmentId, CollectionId, PaperId, TagId},
    library_query::{PaperVisibility, TagMatch},
    search::{DocumentSource, SearchHit, SnippetRange},
};
use std::collections::HashSet;

fn id(n: u8) -> uuid::Uuid {
    format!("00000000-0000-0000-0000-0000000000{n:02}")
        .parse()
        .unwrap()
}
fn paper(n: u8) -> PaperId {
    PaperId(id(n))
}
fn tag(n: u8, name: &str) -> Chip {
    Chip::Tag {
        id: TagId(id(n)),
        name: name.into(),
    }
}
fn collection(n: u8, name: &str) -> Chip {
    Chip::Collection {
        id: CollectionId(id(n)),
        name: name.into(),
    }
}
fn search(plan: Plan) -> Prepared {
    match plan {
        Plan::Search(p) => *p,
        other => panic!("expected a search, got {other:?}"),
    }
}
fn hit(p: u8, source: DocumentSource, page: Option<u32>, note: Option<&str>) -> SearchHit {
    SearchHit {
        paper_id: paper(p),
        paper_title: format!("Paper {p}"),
        doi: None,
        deleted: false,
        source,
        attachment_id: page.map(|_| AttachmentId(id(50 + p))),
        annotation_id: note.map(Into::into),
        page_index: page,
        page_label: None,
        matched_fields: vec![],
        snippet_field: None,
        snippet: "…interphase…".into(),
        highlights: vec![SnippetRange { start: 3, end: 13 }],
        snippet_truncated: false,
        score: 1.0,
    }
}

#[test]
fn targets_choose_the_documents_searched() {
    let sources = |t: Target| {
        search(plan(
            &SearchSpec {
                target: t,
                ..SearchSpec::text("interphase")
            },
            Scope::Library,
            true,
        ))
        .request
        .sources
    };
    let all = sources(Target::All);
    assert!(all.bibliographic && all.pages && all.annotations);
    let papers = sources(Target::Papers);
    assert!(papers.bibliographic && !papers.pages && !papers.annotations);
    let pdf = sources(Target::PdfText);
    assert!(!pdf.bibliographic && pdf.pages && !pdf.annotations);
    let notes = sources(Target::Notes);
    assert!(!notes.bibliographic && !notes.pages && notes.annotations);
    assert_eq!(
        Target::ALL.map(Target::label),
        ["All", "Papers", "PDF text", "Notes"]
    );
}

#[test]
fn chips_compile_to_dsl_or_a_prefilter() {
    let mut spec = SearchSpec::text("  solid electrolyte ");
    assert!(spec.set_chip(Chip::Year {
        from: Some(2020),
        to: None
    }));
    spec.set_chip(Chip::HasPdf(true));
    spec.set_chip(tag(7, "battery cell"));
    spec.set_chip(tag(8, r#"a"b\c"#));
    spec.set_chip(collection(9, "Reading"));
    let prepared = search(plan(&spec, Scope::Library, true));
    let r = &prepared.request;
    assert_eq!(
        r.query,
        r#"solid electrolyte year:2020..9999 has:pdf tag:"battery cell" tag:"a\"b\\c""#
    );
    // The collection chip in the whole library is the request's collection ID (exact).
    assert_eq!(r.collection, Some(CollectionId(id(9))));
    assert!(prepared.prefilter.is_none());
    assert!(r.validate().is_ok());
    assert!(cm_protocol::search::query::parse(&r.query).is_ok());

    // Type, Author and "No PDF" are not in the DSL: a library query narrows first, with
    // every chip it can express and the scope.
    let mut spec = SearchSpec::text("anode");
    spec.set_chip(Chip::Type("article-journal".into()));
    spec.set_chip(Chip::Author("Tanaka".into()));
    spec.set_chip(Chip::HasPdf(false));
    spec.set_chip(Chip::Year {
        from: Some(2018),
        to: Some(2024),
    });
    spec.set_chip(tag(7, "battery"));
    let prepared = search(plan(&spec, Scope::Collection(CollectionId(id(3))), true));
    assert_eq!(
        prepared.request.query,
        r#"anode year:2018..2024 tag:"battery""#
    );
    assert_eq!(prepared.request.collection, Some(CollectionId(id(3))));
    let filter = prepared.prefilter.expect("prefilter");
    assert_eq!(filter.paper_type.as_deref(), Some("article-journal"));
    assert_eq!(filter.author.as_deref(), Some("Tanaka"));
    assert_eq!(filter.has_pdf, Some(false));
    assert_eq!((filter.year_from, filter.year_to), (Some(2018), Some(2024)));
    assert_eq!(filter.tags, vec![TagId(id(7))]);
    assert_eq!(filter.tag_match, TagMatch::All);
    assert_eq!(filter.collection, Some(CollectionId(id(3))));

    // A second collection while the scope is another one goes by name (the service
    // resolves it and reports an ambiguous name; it is never dropped).
    let mut spec = SearchSpec::text("anode");
    spec.set_chip(collection(9, "Thesis draft"));
    let r = search(plan(&spec, Scope::Collection(CollectionId(id(3))), true)).request;
    assert_eq!(r.query, r#"anode collection:"Thesis draft""#);
    assert_eq!(r.collection, Some(CollectionId(id(3))));
}

#[test]
fn chips_replace_their_kind_and_are_removed_with_their_x() {
    let mut spec = SearchSpec::default();
    spec.set_chip(Chip::Year {
        from: Some(2018),
        to: Some(2020),
    });
    spec.set_chip(Chip::Year {
        from: Some(2021),
        to: None,
    });
    spec.set_chip(Chip::HasPdf(true));
    spec.set_chip(Chip::HasPdf(false));
    spec.set_chip(tag(1, "a"));
    spec.set_chip(tag(2, "b"));
    spec.set_chip(tag(1, "a"));
    spec.set_chip(collection(3, "X"));
    spec.set_chip(collection(4, "Y"));
    let labels: Vec<String> = spec.chips.iter().map(Chip::label).collect();
    assert_eq!(
        labels,
        ["2021 or later", "No PDF", "#a", "#b", "Collection: Y"]
    );
    assert_eq!(spec.remove_chip(1), Some(Chip::HasPdf(false)));
    assert_eq!(spec.remove_chip(9), None);
    spec.toggle_tag(TagId(id(1)), "a");
    assert_eq!(spec.chips.len(), 3);
    spec.toggle_tag(TagId(id(1)), "a");
    assert!(spec.chip(ChipKind::Tag).is_some());
    for n in 0..40 {
        spec.set_chip(tag(10 + n, "t"));
    }
    assert_eq!(spec.chips.len(), MAX_CHIPS);
}

#[test]
fn typed_chips_parse_years_and_names() {
    let year = |s| Chip::parse(ChipKind::Year, s);
    assert_eq!(
        year("2018..2024"),
        Ok(Chip::Year {
            from: Some(2018),
            to: Some(2024)
        })
    );
    assert_eq!(year("2018-2024"), year("2018..2024"));
    assert_eq!(year("2018–2024"), year("2018..2024"));
    assert_eq!(
        year(" 2020 "),
        Ok(Chip::Year {
            from: Some(2020),
            to: Some(2020)
        })
    );
    assert_eq!(
        year("..2024"),
        Ok(Chip::Year {
            from: None,
            to: Some(2024)
        })
    );
    assert_eq!(
        year("2018.."),
        Ok(Chip::Year {
            from: Some(2018),
            to: None
        })
    );
    for bad in [
        "",
        "..",
        "20x0",
        "2024..2018",
        "0",
        "10000",
        "２０２０",
        "-5-",
    ] {
        assert!(year(bad).is_err(), "{bad}");
    }
    assert_eq!(year("2020").unwrap().label(), "2020");
    assert_eq!(year("..2024").unwrap().label(), "Up to 2024");
    assert_eq!(year("2018..2024").unwrap().edit_text(), "2018..2024");
    assert_eq!(
        Chip::parse(ChipKind::Author, " Tanaka "),
        Ok(Chip::Author("Tanaka".into()))
    );
    assert!(Chip::parse(ChipKind::Type, "  ").is_err());
    assert!(Chip::parse(ChipKind::Tag, "x").is_err());
}

#[test]
fn no_text_lists_the_scope_matching_the_chips() {
    let mut spec = SearchSpec::default();
    spec.set_chip(Chip::Type("book".into()));
    spec.set_chip(Chip::HasPdf(true));
    match plan(&spec, Scope::Trash, false) {
        Plan::List(filter) => {
            assert_eq!(filter.visibility, PaperVisibility::Deleted);
            assert_eq!(filter.paper_type.as_deref(), Some("book"));
            assert_eq!(filter.has_pdf, Some(true));
            assert_eq!(filter.keyword, None);
        }
        other => panic!("{other:?}"),
    }
    match plan(
        &SearchSpec::text("   "),
        Scope::Collection(CollectionId(id(2))),
        false,
    ) {
        Plan::List(filter) => assert_eq!(filter.collection, Some(CollectionId(id(2)))),
        other => panic!("{other:?}"),
    }
    // A collection chip in the whole library filters the list by it.
    let mut spec = SearchSpec::default();
    spec.set_chip(collection(5, "R"));
    match plan(&spec, Scope::Library, false) {
        Plan::List(filter) => assert_eq!(filter.collection, Some(CollectionId(id(5)))),
        other => panic!("{other:?}"),
    }
    // Inside another collection it cannot be a list filter: a search by name, papers only.
    let spec = search(plan(&spec, Scope::Collection(CollectionId(id(2))), false));
    assert_eq!(spec.request.query, r#"collection:"R""#);
}

#[test]
fn short_terms_and_unfinished_dsl_wait_for_enter() {
    let incremental = |text: &str| plan(&SearchSpec::text(text), Scope::Library, false);
    assert_eq!(
        incremental("電池"),
        Plan::WaitForEnter {
            short_terms: vec!["電池".into()]
        }
    );
    assert_eq!(
        incremental("deep AI"),
        Plan::WaitForEnter {
            short_terms: vec!["AI".into()]
        }
    );
    assert!(matches!(incremental(r#""ab""#), Plan::WaitForEnter { .. }));
    assert_eq!(incremental(r#""open quote"#), Plan::Incomplete);
    assert_eq!(incremental("tag:"), Plan::Incomplete);
    // Three characters, phrases and field clauses run as you type.
    for text in [
        "電池材",
        "interphase",
        r#""solid state""#,
        "tag:sei",
        "year:2020..2024",
    ] {
        assert!(matches!(incremental(text), Plan::Search(_)), "{text}");
    }
    // ↩ runs everything (the service reports DSL errors with corrections).
    assert!(matches!(
        plan(&SearchSpec::text("電池"), Scope::Library, true),
        Plan::Search(_)
    ));
    assert!(matches!(
        plan(&SearchSpec::text(r#""open"#), Scope::Library, true),
        Plan::Search(_)
    ));
}

#[test]
fn scopes_never_mix() {
    let spec = SearchSpec::text("interphase");
    let library = search(plan(&spec, Scope::Library, true)).request;
    let collection = search(plan(&spec, Scope::Collection(CollectionId(id(4))), true)).request;
    let trash = search(plan(&spec, Scope::Trash, true)).request;
    assert_eq!(library.collection, None);
    assert_eq!(library.visibility, PaperVisibility::Active);
    assert_eq!(collection.collection, Some(CollectionId(id(4))));
    assert_eq!(trash.visibility, PaperVisibility::Deleted);
    assert_ne!(library, collection);
    assert_eq!(visibility(Scope::Trash), PaperVisibility::Deleted);
}

#[test]
fn prefilters_never_widen_the_search() {
    assert_eq!(narrow(vec![], false), Narrowed::Nothing);
    assert_eq!(
        narrow(vec![paper(1), paper(2)], false),
        Narrowed::Papers {
            papers: vec![paper(1), paper(2)],
            truncated: false
        }
    );
    let many: Vec<PaperId> = (0..600)
        .map(|n| PaperId(uuid::Uuid::from_u128(n + 1)))
        .collect();
    match narrow(many, false) {
        Narrowed::Papers { papers, truncated } => {
            assert_eq!(papers.len(), MAX_PREFILTER as usize);
            assert!(truncated);
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        narrow(vec![paper(1)], true),
        Narrowed::Papers {
            truncated: true,
            ..
        }
    ));
}

#[test]
fn incremental_search_debounces_and_drops_stale_replies() {
    let mut inc = Incremental::default();
    let first = inc.typed(1_000);
    assert_eq!(inc.poll(1_000 + DEBOUNCE_MS - 1), None);
    // Another keystroke before the quiet time: the first is never sent.
    let second = inc.typed(1_100);
    assert!(!inc.is_current(first));
    assert_eq!(inc.poll(1_000 + DEBOUNCE_MS), None);
    assert_eq!(inc.poll(1_100 + DEBOUNCE_MS), Some(second));
    assert_eq!(inc.poll(5_000), None, "sent once");
    assert!(inc.is_current(second));
    // The reply of `second` arrives after the user typed again: dropped, even though the
    // new search was not sent yet.
    let third = inc.typed(1_400);
    assert!(!inc.is_current(second));
    assert!(!inc.is_current(third), "still waiting for its quiet time");
    assert_eq!(inc.poll(1_400 + DEBOUNCE_MS), Some(third));
    assert!(inc.is_current(third));
    // ↩ / a chip / the scope: run now and supersede.
    let now = inc.now();
    assert!(!inc.is_current(third) && inc.is_current(now) && !inc.pending());
    inc.cancel();
    assert!(!inc.is_current(now));
    assert!((150..=250).contains(&DEBOUNCE_MS));
}

#[test]
fn retained_results_keep_load_more_current() {
    let mut inc = Incremental::default();
    let shown = inc.now();
    assert!(inc.is_current(shown));
    // Back on a tab whose finished search is kept: replies still on their way for `shown`
    // are dropped, but the next page asked for with the returned generation is accepted.
    let kept = inc.retain();
    assert!(!inc.is_current(shown));
    assert!(inc.is_current(kept) && !inc.pending());
}

#[test]
fn hits_are_grouped_by_kind_and_pages_by_paper() {
    let hits = vec![
        hit(1, DocumentSource::Page, Some(6), None),
        hit(2, DocumentSource::Paper, None, None),
        hit(1, DocumentSource::Page, Some(3), None),
        hit(3, DocumentSource::Annotation, None, Some("n1")),
        hit(1, DocumentSource::Page, Some(9), None),
        hit(4, DocumentSource::Page, Some(0), None),
        hit(1, DocumentSource::Paper, None, None),
    ];
    let g = Grouped::group(&hits);
    assert_eq!(g.papers, vec![1, 6]);
    assert_eq!(g.notes, vec![3]);
    assert_eq!(g.pages.len(), 2);
    assert_eq!(g.pages[0].paper, paper(1));
    // Pages in page order; ↩ on the group opens the best-ranked page.
    assert_eq!(g.pages[0].pages, vec![2, 0, 4]);
    assert_eq!(g.pages[0].best, 0);
    assert_eq!(Grouped::paper_count(&hits), 4);

    let collapsed = rows(&g, &HashSet::new());
    assert_eq!(
        collapsed,
        vec![
            Row::Header(Section::Papers, 2),
            Row::Paper(1),
            Row::Paper(6),
            Row::Header(Section::PdfText, 4),
            Row::PageGroup(0),
            Row::Page(0, 2),
            Row::Page(0, 0),
            Row::More(0, 1),
            Row::PageGroup(1),
            Row::Page(1, 5),
            Row::Header(Section::Notes, 1),
            Row::Note(3),
        ]
    );
    let open = rows(&g, &HashSet::from([paper(1)]));
    assert!(open.contains(&Row::Page(0, 4)));
    assert!(
        open.contains(&Row::More(0, 1)),
        "the toggle stays to collapse"
    );
}

#[test]
fn keyboard_walks_rows_expands_groups_and_opens_hits() {
    let hits = vec![
        hit(1, DocumentSource::Paper, None, None),
        hit(2, DocumentSource::Page, Some(4), None),
        hit(2, DocumentSource::Page, Some(1), None),
        hit(2, DocumentSource::Page, Some(7), None),
        hit(3, DocumentSource::Annotation, None, Some("a1")),
    ];
    let g = Grouped::group(&hits);
    let mut expanded = HashSet::new();
    let r = rows(&g, &expanded);
    let down = |c: Option<&RowKey>| step(&r, &g, &hits, c, true);
    let first = down(None).unwrap();
    assert_eq!(first, RowKey::Paper(paper(1)));
    let group = down(Some(&first)).unwrap();
    assert_eq!(group, RowKey::PageGroup(paper(2)));
    let page = down(Some(&group)).unwrap();
    assert_eq!(
        page,
        RowKey::Page {
            paper: paper(2),
            attachment: Some(AttachmentId(id(52))),
            page: 1
        }
    );
    // ↑ from the first row stays; ↑ with no cursor goes to the last row.
    assert_eq!(
        step(&r, &g, &hits, Some(&first), false),
        Some(first.clone())
    );
    assert!(matches!(
        step(&r, &g, &hits, None, false),
        Some(RowKey::Note { .. })
    ));
    // ↩: metadata → the paper, group → its best page, page → that page, note → the note.
    assert_eq!(activate(&first, &g, &hits), Some(Activate::Open(0)));
    assert_eq!(activate(&group, &g, &hits), Some(Activate::Open(1)));
    assert_eq!(activate(&page, &g, &hits), Some(Activate::Open(2)));
    let note = RowKey::Note {
        paper: paper(3),
        annotation: "a1".into(),
    };
    assert_eq!(activate(&note, &g, &hits), Some(Activate::Open(4)));
    assert_eq!(
        activate(&RowKey::More(paper(2)), &g, &hits),
        Some(Activate::Toggle(paper(2)))
    );
    // → expands the group (p. 7 appears); ← on a page collapses and moves to the group.
    assert_eq!(expand(&page, true, &mut expanded), page);
    assert!(expanded.contains(&paper(2)));
    assert!(rows(&g, &expanded).contains(&Row::Page(0, 3)));
    assert_eq!(expand(&page, false, &mut expanded), group);
    assert!(expanded.is_empty());
    assert_eq!(expand(&first, true, &mut expanded), first);
    // A cursor whose row went away (another query) restarts at the top.
    let gone = RowKey::Paper(paper(9));
    assert_eq!(down(Some(&gone)), Some(first));
    assert_eq!(step(&[], &Grouped::default(), &[], None, true), None);
}

#[test]
fn history_is_local_bounded_and_clearable() {
    let mut history = SearchHistory::default();
    history.record(&SearchSpec::text("   "));
    assert!(history.is_empty(), "blank searches are not kept");
    history.record(&SearchSpec::text("interphase "));
    let mut chips = SearchSpec::text("anode");
    chips.set_chip(Chip::HasPdf(true));
    history.record(&chips);
    history.record(&SearchSpec::text("interphase"));
    assert_eq!(history.entries()[0], SearchSpec::text("interphase"));
    assert_eq!(history.entries().len(), 2);
    for n in 0..40 {
        history.record(&SearchSpec::text(format!("q{n}")));
    }
    assert_eq!(history.entries().len(), MAX_HISTORY);
    assert_eq!(history.entries()[0].text, "q39");
    history.record(&SearchSpec::text("x".repeat(MAX_TEXT_BYTES + 1)));
    assert_eq!(
        history.entries()[0].text,
        "q39",
        "oversized text is not kept"
    );
    let json = serde_json::to_string(&history).unwrap();
    let back: SearchHistory = serde_json::from_str(&json).unwrap();
    assert_eq!(back.sanitized(), history);
    history.clear();
    assert!(history.is_empty());
    assert_eq!(describe(&chips), "“anode” · Has PDF");
    assert_eq!(describe(&SearchSpec::default()), "Everything");
}

#[test]
fn search_view_state_round_trips_for_tab_restore() {
    let mut spec = SearchSpec {
        target: Target::PdfText,
        ..SearchSpec::text("interphase")
    };
    spec.set_chip(tag(2, "sei"));
    let state = SearchViewState {
        spec,
        cursor: Some(RowKey::Page {
            paper: paper(1),
            attachment: Some(AttachmentId(id(2))),
            page: 4,
        }),
        expanded: vec![paper(1)],
        scroll: 120.5,
    };
    let json = serde_json::to_string(&state).unwrap();
    assert!(
        !json.contains("hits"),
        "results are searched again, not stored"
    );
    let back: SearchViewState = serde_json::from_str(&json).unwrap();
    assert_eq!(back, state);
    assert_eq!(back.expanded_set(), HashSet::from([paper(1)]));
    // Unknown fields are refused; a bad scroll offset is reset.
    assert!(serde_json::from_str::<SearchViewState>(r#"{"spec":{"text":"a"},"x":1}"#).is_err());
    let odd = SearchViewState {
        scroll: f32::NAN,
        ..state.clone()
    };
    assert_eq!(odd.sanitized().unwrap().scroll, 0.0);
    let huge = SearchViewState {
        spec: SearchSpec::text("x".repeat(MAX_TEXT_BYTES + 1)),
        ..Default::default()
    };
    assert!(huge.sanitized().is_none());
}

#[test]
fn the_scope_chip_switches_and_returns_to_the_collection() {
    use cm_desktop::shell::ObjectRef;
    let reading = Scope::Collection(CollectionId(id(1)));
    let mut chip = ScopeChip::default();
    chip.toggle();
    assert_eq!(
        chip.scope(),
        Scope::Library,
        "nothing narrower to switch to"
    );
    assert!(!chip.all);
    chip.follow(&ObjectRef::List(reading));
    assert_eq!(chip.scope(), reading);
    // ⇧⌘F: the whole library; its Search tab keeps the collection to return to.
    chip.toggle();
    assert_eq!(chip.scope(), Scope::Library);
    chip.follow(&ObjectRef::Search(Scope::Library));
    assert_eq!(chip.local, reading);
    chip.toggle();
    assert_eq!(chip.scope(), reading);
    // Another tab is its own place.
    chip.follow(&ObjectRef::Search(Scope::Trash));
    assert_eq!(chip.scope(), Scope::Trash);
    chip.follow(&ObjectRef::Paper(paper(1)));
    assert_eq!(chip, ScopeChip::default());
    chip.follow(&ObjectRef::Search(Scope::Library));
    assert_eq!(chip.scope(), Scope::Library);
    chip.follow(&ObjectRef::List(reading));
    chip.toggle();
    chip.reset();
    assert_eq!(chip.scope(), reading);
}

#[test]
fn the_search_history_is_the_only_text_in_the_session_and_only_when_kept() {
    use cm_desktop::shell::session::UiSession;
    let mut session = UiSession::default();
    assert!(!session.to_text().contains("search_history"));
    session
        .search_history
        .record(&SearchSpec::text("interphase"));
    let text = session.to_text();
    assert!(text.contains("interphase"));
    assert_eq!(UiSession::parse(&text).unwrap(), session);
    session.search_history.clear();
    assert!(!session.to_text().contains("interphase"));
}
