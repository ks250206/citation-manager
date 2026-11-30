//! #93 (M6-10) list forms, column layout, pane resizing and collapse, keyset prefetch and
//! the saved list state. All framework-free (`cm_desktop::list_layout`, `library`,
//! `shell::session`); the native host only draws these decisions.
use cm_desktop::{
    columns::ColumnKind,
    commands::{CommandRegistry, view_ids},
    library::Library,
    list_layout::{
        self as lv, CARD_MIN_WIDTH, ColumnResize, Grid, ListLayout, MAX_RESTORE_ROWS, PAGE_SIZE,
        Pane, PaneDrag, RestoreStep, ScrollRestore,
    },
    shell::{
        ObjectRef, OpenMode, Scope, Workspace,
        layout::{self, PanePrefs},
        session::{SESSION_VERSION, SavedScroll, UiSession, restore},
    },
    ui::{shortcuts, theme},
};
use cm_protocol::{
    domain::{CollectionId, Paper, PaperId},
    library_query::{LibraryCursor, LibraryPage, SortValue},
    settings::{Density, Settings},
};
use uuid::Uuid;

fn id(n: u128) -> PaperId {
    PaperId(Uuid::from_u128(n))
}
fn paper(n: u128) -> Paper {
    Paper {
        id: id(n),
        title: format!("paper {n}"),
        external_ids: vec![],
        bibliography: Default::default(),
        created_at: None,
        updated_at: None,
        deleted_at: None,
    }
}
fn cursor(library: &Library, n: u128) -> LibraryCursor {
    LibraryCursor::from_position(&library.query, id(n), SortValue::Id).unwrap()
}
fn page(range: std::ops::RangeInclusive<u128>, next: Option<LibraryCursor>) -> LibraryPage {
    LibraryPage {
        papers: range.map(paper).collect(),
        next,
        with_pdf: vec![],
    }
}
fn names(settings: &Settings) -> Vec<&str> {
    settings.columns.iter().map(|c| c.name.as_str()).collect()
}

// ---- list forms -------------------------------------------------------------------------

#[test]
fn three_forms_follow_the_density_and_keep_table_rows_at_32_and_24() {
    let comfortable = theme::metrics(Density::Comfortable);
    let compact = theme::metrics(Density::Compact);
    // ADR §14.1: table rows stay #87's 32 / 24.
    assert_eq!(lv::item_height(ListLayout::Table, &comfortable), 32.);
    assert_eq!(lv::item_height(ListLayout::Table, &compact), 24.);
    // Two lines per compact row; cards are taller still. Both shrink with the density.
    for m in [comfortable, compact] {
        let table = lv::item_height(ListLayout::Table, &m);
        let two = lv::item_height(ListLayout::Compact, &m);
        let card = lv::item_height(ListLayout::Cards, &m);
        assert!(two > table && two < 2. * table + 1., "{two}");
        assert!(
            two >= m.font_body + m.font_small + 2. * m.item_py,
            "room for two lines"
        );
        assert!(card > two);
    }
    assert!(
        lv::item_height(ListLayout::Compact, &compact)
            < lv::item_height(ListLayout::Compact, &comfortable)
    );
    // Cycling visits all three.
    let mut form = ListLayout::Table;
    let mut seen = vec![];
    for _ in 0..3 {
        seen.push(form);
        form = lv::next_form(form);
    }
    assert_eq!(form, ListLayout::Table);
    assert_eq!(seen, ListLayout::ALL);
    assert_eq!(
        ListLayout::ALL.map(ListLayout::label),
        ["Table", "Compact", "Cards"]
    );
}

#[test]
fn the_card_grid_maps_papers_to_rows_of_cards_and_never_goes_below_one() {
    assert_eq!(
        lv::card_columns(100., 8.),
        1,
        "a narrow pane still shows cards"
    );
    assert_eq!(lv::card_columns(CARD_MIN_WIDTH, 8.), 1);
    assert_eq!(lv::card_columns(2. * CARD_MIN_WIDTH + 8., 8.), 2);
    assert_eq!(lv::card_columns(2. * CARD_MIN_WIDTH + 7., 8.), 1);
    assert_eq!(lv::card_columns(1000., 8.), 4);
    let grid = Grid::new(ListLayout::Cards, 1000., 8.);
    assert_eq!(grid.per_item, 4);
    assert_eq!(grid.items(0), 0);
    assert_eq!(grid.items(9), 3, "the last row is partly filled");
    assert_eq!(grid.item_of(0), 0);
    assert_eq!(grid.item_of(7), 1);
    assert_eq!(grid.papers_in(1..3, 9), 4..9);
    assert_eq!(grid.papers_in(5..9, 9), 9..9, "clamped to what is loaded");
    assert_eq!(grid.vertical_step(), 4, "↑/↓ move by a row of cards");
    // Table and compact rows: one paper per item whatever the width.
    for form in [ListLayout::Table, ListLayout::Compact] {
        let grid = Grid::new(form, 1000., 8.);
        assert_eq!((grid.per_item, grid.items(9), grid.item_of(7)), (1, 9, 7));
        assert_eq!(grid.papers_in(2..5, 9), 2..5);
        assert_eq!(grid.vertical_step(), 1);
    }
}

#[test]
fn the_list_form_is_a_setting_and_older_files_load_as_table() {
    assert_eq!(Settings::default().list_layout, ListLayout::Table);
    // A settings file written before #93 has no `list_layout`.
    let mut old = serde_json::to_value(Settings::default()).unwrap();
    old.as_object_mut().unwrap().remove("list_layout");
    let loaded: Settings = serde_json::from_value(old).unwrap();
    assert_eq!(loaded.list_layout, ListLayout::Table);
    assert!(loaded.valid());
    for form in ListLayout::ALL {
        let chosen = Settings {
            list_layout: form,
            ..Default::default()
        };
        let json = serde_json::to_string(&chosen).unwrap();
        assert!(json.contains(&format!(r#""list_layout":"{}""#, form.label())));
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), chosen);
    }
    let bad = serde_json::to_string(&Settings::default())
        .unwrap()
        .replace(r#""list_layout":"Table""#, r#""list_layout":"Gallery""#);
    assert!(serde_json::from_str::<Settings>(&bad).is_err());
}

// ---- columns ----------------------------------------------------------------------------

#[test]
fn columns_reorder_by_drag_and_any_order_of_the_known_columns_is_valid() {
    let mut s = Settings::default();
    assert!(lv::move_column(
        &mut s.columns,
        ColumnKind::Year,
        ColumnKind::Author
    ));
    assert_eq!(
        names(&s)[..4],
        ["Year", "Author", "Title", "Journal"],
        "Year takes Author's place; the ones between shift right"
    );
    assert!(lv::move_column(
        &mut s.columns,
        ColumnKind::Year,
        ColumnKind::Journal
    ));
    assert_eq!(names(&s)[..4], ["Author", "Title", "Journal", "Year"]);
    assert!(!lv::move_column(
        &mut s.columns,
        ColumnKind::Year,
        ColumnKind::Year
    ));
    assert!(s.valid(), "a reordered layout is persistable");
    let json = serde_json::to_string(&s).unwrap();
    assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), s);
    // Keyboard / menu alternative: one place among the *visible* columns (Type, DOI and
    // Added are hidden by default and are stepped over).
    assert!(lv::shift_column(&mut s.columns, ColumnKind::Author, 1));
    assert_eq!(names(&s)[..2], ["Title", "Author"]);
    assert!(
        !lv::shift_column(&mut s.columns, ColumnKind::Title, -1),
        "already first"
    );
    let last = cm_desktop::columns::visible(&s.columns).last().unwrap().0;
    assert!(!lv::shift_column(&mut s.columns, last, 1), "already last");
    // Still exactly one of each known column: duplicates or a missing one are refused.
    let mut dup = Settings::default();
    dup.columns[0].name = "Title".into();
    assert!(!dup.valid());
    let mut short = Settings::default();
    short.columns.pop();
    assert!(!short.valid());
    let mut hidden_title = s.clone();
    hidden_title
        .columns
        .iter_mut()
        .find(|c| c.name == "Title")
        .unwrap()
        .visible = false;
    assert!(!hidden_title.valid(), "Title stays visible in any order");
}

#[test]
fn the_table_draws_configured_widths_with_title_taking_the_rest_or_giving_way_first() {
    let shown = cm_desktop::columns::visible(&Settings::default().columns);
    // Author 160, Title 300, Year 60, Journal 170, PDF 50 = 740.
    let wide = lv::column_widths(&shown, 1000.);
    assert_eq!(
        wide,
        vec![160., 560., 60., 170., 50.],
        "Title takes the spare 260"
    );
    assert_eq!(
        lv::column_widths(&shown, 740.),
        vec![160., 300., 60., 170., 50.]
    );
    // Too narrow: Author, Title and Journal give way in proportion; Year and PDF keep theirs.
    let narrow = lv::column_widths(&shown, 640.);
    assert!(
        (narrow.iter().sum::<f32>() - 640.).abs() < 0.1,
        "{narrow:?}"
    );
    assert_eq!((narrow[2], narrow[4]), (60., 50.));
    assert!(narrow[1] < 300. && narrow[0] < 160. && narrow[3] < 170.);
    // Never below a column's minimum (`fit` drops whole columns before that).
    let tight = lv::column_widths(&shown, 300.);
    assert!(
        tight[0] >= 70. && tight[1] >= 120. && tight[3] >= 70.,
        "{tight:?}"
    );
}

#[test]
fn a_dragged_column_edge_follows_the_pointer_and_title_gives_the_room() {
    let mut s = Settings::default();
    let width = |s: &Settings, name: &str| s.columns.iter().find(|c| c.name == name).unwrap().width;
    let shown = cm_desktop::columns::visible(&s.columns);
    // What the table drew in a 1000 px list when Author's edge was grabbed at x = 400.
    let drawn: Vec<(ColumnKind, f32)> = shown
        .iter()
        .map(|(k, _)| *k)
        .zip(lv::column_widths(&shown, 1000.))
        .collect();
    let resize = ColumnResize {
        kind: ColumnKind::Author,
        start_x: 400.,
        start: drawn,
    };
    assert_eq!(resize.width_at(440.), 200);
    assert_eq!(resize.width_at(300.), 70, "Author's text minimum (#84)");
    assert_eq!(resize.width_at(5000.), lv::COLUMN_MAX);
    assert!(resize.apply(&mut s.columns, 440.));
    assert_eq!(width(&s, "Author"), 200);
    assert_eq!(
        width(&s, "Title"),
        520,
        "the drawn 560 less the 40 Author took"
    );
    assert_eq!(width(&s, "Year"), 60);
    // Drawn again, every edge right of Author moved by exactly the drag; the total holds.
    let again = lv::column_widths(&cm_desktop::columns::visible(&s.columns), 1000.);
    assert_eq!(again, vec![200., 520., 60., 170., 50.]);
    assert!(
        !resize.apply(&mut s.columns, 440.),
        "same pointer, nothing new"
    );
    assert!(s.valid(), "every width a drag produces is persistable");
    // Title never goes below its minimum.
    let mut t = Settings::default();
    resize.apply(&mut t.columns, 1400.);
    assert!(width(&t, "Title") >= 120);
    // The plain setter clamps too.
    assert!(lv::set_width(&mut t.columns, ColumnKind::Year, f32::NAN));
    assert_eq!(width(&t, "Year"), lv::COLUMN_MIN);
}

#[test]
fn a_column_after_title_is_compensated_on_its_right_so_its_edge_follows_the_pointer() {
    let mut s = Settings::default();
    let width = |s: &Settings, name: &str| s.columns.iter().find(|c| c.name == name).unwrap().width;
    let shown = cm_desktop::columns::visible(&s.columns);
    let drawn: Vec<(ColumnKind, f32)> = shown
        .iter()
        .map(|(k, _)| *k)
        .zip(lv::column_widths(&shown, 1000.))
        .collect();
    // Year sits right of Title: Journal (its right neighbour) gives the room, so Title and
    // Year's left edge stay put and Year's right edge moves with the pointer.
    let year = ColumnResize {
        kind: ColumnKind::Year,
        start_x: 700.,
        start: drawn.clone(),
    };
    assert_eq!(year.compensating(), Some(ColumnKind::Journal));
    assert!(year.apply(&mut s.columns, 740.));
    assert_eq!(width(&s, "Title"), 560, "left of the edge: unchanged");
    assert_eq!(width(&s, "Year"), 100);
    assert_eq!(width(&s, "Journal"), 130);
    // Author (left of Title) still uses Title; the last column (PDF) has nothing to its
    // right, so Title takes the difference there.
    let author = ColumnResize {
        kind: ColumnKind::Author,
        start_x: 160.,
        start: drawn.clone(),
    };
    assert_eq!(author.compensating(), Some(ColumnKind::Title));
    let pdf = ColumnResize {
        kind: ColumnKind::Pdf,
        start_x: 1000.,
        start: drawn,
    };
    assert_eq!(pdf.compensating(), Some(ColumnKind::Title));
}

#[test]
fn reset_restores_order_and_widths_but_keeps_the_shown_columns() {
    let mut s = Settings::default();
    lv::set_width(&mut s.columns, ColumnKind::Author, 300.);
    lv::move_column(&mut s.columns, ColumnKind::Pdf, ColumnKind::Author);
    s.columns
        .iter_mut()
        .find(|c| c.name == "DOI")
        .unwrap()
        .visible = true;
    s.columns
        .iter_mut()
        .find(|c| c.name == "Journal")
        .unwrap()
        .visible = false;
    lv::reset_columns(&mut s.columns);
    let defaults = Settings::default();
    assert_eq!(names(&s), names(&defaults));
    assert_eq!(s.columns[0].width, 160);
    let doi = s.columns.iter().find(|c| c.name == "DOI").unwrap();
    let journal = s.columns.iter().find(|c| c.name == "Journal").unwrap();
    assert!(doi.visible && !journal.visible);
}

#[test]
fn narrow_lists_drop_whole_columns_from_journal_before_anything_is_clipped() {
    let all: Vec<(ColumnKind, u16)> = ColumnKind::ALL.iter().map(|&k| (k, 150)).collect();
    // Wide enough: everything stays (the native table shrinks text columns to their minimum).
    assert_eq!(lv::fit(&all, 5000.), all);
    let minimums = |cols: &[(ColumnKind, u16)]| -> f32 {
        cols.iter()
            .map(|&(k, w)| f32::from(k.min_width().unwrap_or(w).min(w)))
            .sum()
    };
    for width in [900., 700., 480., 300., 120.] {
        let shown = lv::fit(&all, width);
        assert!(
            shown.iter().any(|(k, _)| *k == ColumnKind::Title),
            "Title is never hidden"
        );
        // Only Title left may still be wider than a tiny pane; otherwise it fits.
        assert!(
            shown.len() == 1 || minimums(&shown) <= width,
            "{width}: {shown:?}"
        );
        // The order of the remaining ones is unchanged.
        let order: Vec<usize> = shown
            .iter()
            .map(|(k, _)| ColumnKind::ALL.iter().position(|x| x == k).unwrap())
            .collect();
        assert!(order.windows(2).all(|w| w[0] < w[1]));
    }
    // Journal goes first (ADR §9).
    let defaults = cm_desktop::columns::visible(&Settings::default().columns);
    let needed = minimums(&defaults);
    let shown = lv::fit(&defaults, needed - 1.);
    assert_eq!(shown.len(), defaults.len() - 1);
    assert!(!shown.iter().any(|(k, _)| *k == ColumnKind::Journal));
    assert_eq!(lv::fit(&defaults, needed), defaults);
}

// ---- panes ------------------------------------------------------------------------------

#[test]
fn splitter_drags_clamp_to_the_pane_range_and_keep_the_main_pane_wide_enough() {
    let prefs = PanePrefs {
        inspector_width: 380.,
        ..Default::default()
    };
    // Navigation: its width is the pointer's x.
    assert_eq!(
        lv::drag(Pane::Navigation, 250.4, 1600., &prefs),
        PaneDrag::Width(250.)
    );
    assert_eq!(
        lv::drag(Pane::Navigation, 120., 1600., &prefs),
        PaneDrag::Width(layout::NAVIGATION_MIN),
        "below the minimum it sticks at the minimum first"
    );
    assert_eq!(
        lv::drag(Pane::Navigation, 900., 1600., &prefs),
        PaneDrag::Width(layout::NAVIGATION_MAX)
    );
    // Inspector: its width is measured from the right edge.
    assert_eq!(
        lv::drag(Pane::Inspector, 1200., 1600., &prefs),
        PaneDrag::Width(400.)
    );
    assert_eq!(
        lv::drag(Pane::Inspector, 100., 1600., &prefs),
        PaneDrag::Width(layout::INSPECTOR_MAX)
    );
    // In a 1100 px window the main pane keeps its 480: navigation ≤ 1100 − 380 − 480.
    assert_eq!(lv::max_width(Pane::Navigation, 1100., &prefs), 240.);
    assert_eq!(
        lv::drag(Pane::Navigation, 330., 1100., &prefs),
        PaneDrag::Width(240.)
    );
    assert_eq!(lv::max_width(Pane::Inspector, 1100., &prefs), 400.);
    // A drag never produces a layout that collapses the other pane.
    for x in (0..1100).step_by(25) {
        for pane in [Pane::Navigation, Pane::Inspector] {
            if let PaneDrag::Width(w) = lv::drag(pane, x as f32, 1100., &prefs) {
                let mut next = prefs;
                match pane {
                    Pane::Navigation => next.navigation_width = w,
                    Pane::Inspector => next.inspector_width = w,
                }
                let l = layout::layout(1100., &next);
                assert!(l.main >= layout::MAIN_MIN, "{pane:?} at {x}: {l:?}");
                assert!(matches!(l.inspector, layout::Inspector::Docked(_)));
            }
        }
    }
    // Hidden Inspector: the navigation may take the room (up to its own maximum).
    let hidden = PanePrefs {
        inspector_open: false,
        ..prefs
    };
    assert_eq!(
        lv::max_width(Pane::Navigation, 1100., &hidden),
        layout::NAVIGATION_MAX
    );
    // The widths are the settings' u16 values.
    assert_eq!(lv::setting(250.6), 251);
    assert!(
        Settings {
            navigation_width: lv::setting(layout::NAVIGATION_MAX),
            details_width: lv::setting(layout::INSPECTOR_MAX),
            ..Default::default()
        }
        .valid()
    );
}

#[test]
fn dragging_far_past_the_minimum_collapses_and_dragging_back_opens_again() {
    let prefs = PanePrefs::default();
    assert_eq!(
        lv::drag(
            Pane::Navigation,
            lv::collapse_below(Pane::Navigation) - 1.,
            1400.,
            &prefs
        ),
        PaneDrag::Collapse
    );
    assert_eq!(
        lv::drag(Pane::Navigation, -20., 1400., &prefs),
        PaneDrag::Collapse
    );
    assert_eq!(
        lv::drag(Pane::Inspector, 1390., 1400., &prefs),
        PaneDrag::Collapse
    );
    assert_eq!(
        lv::drag(Pane::Inspector, f32::NAN, 1400., &prefs),
        PaneDrag::Collapse
    );
    // While collapsed the drag goes on; out again it docks at the minimum or more.
    let rail = PanePrefs {
        navigation_open: false,
        ..prefs
    };
    assert_eq!(
        lv::drag(
            Pane::Navigation,
            lv::collapse_below(Pane::Navigation) + 1.,
            1400.,
            &rail
        ),
        PaneDrag::Width(layout::NAVIGATION_MIN)
    );
    assert_eq!(
        lv::drag(Pane::Navigation, 300., 1400., &rail),
        PaneDrag::Width(300.)
    );
}

#[test]
fn keyboard_steps_resize_within_the_same_bounds() {
    let prefs = PanePrefs::default();
    assert_eq!(lv::step(Pane::Navigation, 220., 20., 1400., &prefs), 240.);
    assert_eq!(
        lv::step(Pane::Navigation, 170., -20., 1400., &prefs),
        layout::NAVIGATION_MIN
    );
    assert_eq!(
        lv::step(Pane::Inspector, 690., 20., 1600., &prefs),
        layout::INSPECTOR_MAX
    );
    // A step that would squeeze the main pane stops at the room left.
    assert_eq!(
        lv::step(Pane::Inspector, 320., 200., 1100., &prefs),
        lv::max_width(Pane::Inspector, 1100., &prefs)
    );
}

// ---- continuous scrolling ---------------------------------------------------------------

#[test]
fn the_next_keyset_page_is_prefetched_before_the_end_is_reached() {
    let loaded = PAGE_SIZE as usize;
    // Top of the first page: nothing to do yet.
    assert!(!lv::should_prefetch(loaded, 0..25, true, false));
    // Within the margin (60 rows or two screens) of the end: ask for more.
    assert!(lv::should_prefetch(loaded, 15..40, true, false));
    assert!(lv::should_prefetch(loaded, 75..100, true, false));
    // A tall window (50 visible rows) asks two screens ahead.
    assert!(lv::should_prefetch(loaded, 0..50, true, false));
    // Never twice, never past the end, never before the first page.
    assert!(!lv::should_prefetch(loaded, 75..100, true, true));
    assert!(!lv::should_prefetch(loaded, 75..100, false, false));
    assert!(!lv::should_prefetch(0, 0..0, true, false));
    // A refresh keeps what is on screen plus the margin, at least one page.
    assert_eq!(lv::refill_target(1_000, 430), 490);
    assert_eq!(lv::refill_target(1_000, 10), PAGE_SIZE as usize);
    assert_eq!(lv::refill_target(450, 440), 450);
}

#[test]
fn scrolling_through_ten_thousand_papers_appends_pages_without_explicit_paging() {
    let mut library = Library::default();
    let first = library.reload();
    assert_eq!(first.limit, PAGE_SIZE);
    let per = u128::from(PAGE_SIZE);
    let total = 10_000u128;
    let mut requests = 1;
    let next_cursor = |library: &Library, last: u128| (last < total).then(|| cursor(library, last));
    let c = next_cursor(&library, per);
    library.complete(library.generation, page(1..=per, c));
    let mut visible = 0..30;
    // Scroll down 30 rows at a time, prefetching like the native tick does.
    while visible.start < total as usize {
        if lv::should_prefetch(
            library.papers.len(),
            visible.clone(),
            library.next.is_some(),
            library.loading(),
        ) {
            let q = library.load_more().expect("one request at a time");
            requests += 1;
            let start = library.papers.len() as u128 + 1;
            let end = (start + per - 1).min(total);
            let c = next_cursor(&library, end);
            assert!(q.after.is_some());
            library.complete(library.generation, page(start..=end, c));
        }
        assert!(
            visible.end <= library.papers.len() || library.next.is_none(),
            "the rows on screen are always loaded"
        );
        visible = (visible.start + 30)..(visible.end + 30).min(total as usize);
    }
    assert_eq!(library.papers.len(), total as usize);
    assert!(library.next.is_none());
    assert_eq!(requests, total / per);
    let unique: std::collections::HashSet<_> = library.papers.iter().map(|p| p.id).collect();
    assert_eq!(unique.len(), total as usize, "no paper twice");
}

#[test]
fn a_refresh_keeps_the_rows_on_screen_until_enough_are_loaded_again() {
    let mut library = Library::default();
    library.reload();
    let c = cursor(&library, 100);
    library.complete(library.generation, page(1..=100, Some(c)));
    library.load_more().unwrap();
    let c = cursor(&library, 200);
    library.complete(library.generation, page(101..=200, Some(c)));
    library.select_only(id(150));
    assert!(library.same_list());
    // An edit elsewhere: the same list is loaded again, keeping 150 rows.
    let q = library.refresh(150);
    assert!(q.after.is_none());
    assert_eq!(
        library.papers.len(),
        200,
        "old rows stay while the refresh runs"
    );
    assert!(library.load_more().is_none(), "no append during a refresh");
    let c = cursor(&library, 100);
    let mut changed = page(1..=100, Some(c));
    changed.papers[0].title = "edited".into();
    library.complete(library.generation, changed);
    assert_eq!(
        library.papers.len(),
        200,
        "not enough yet: still the old rows"
    );
    assert_eq!(library.papers[0].title, "paper 1");
    let q = library
        .follow_up()
        .expect("the refresh asks for its next page");
    assert!(q.after.is_some());
    assert!(library.follow_up().is_none(), "asked once");
    let c = cursor(&library, 200);
    library.complete(library.generation, page(101..=200, Some(c)));
    assert_eq!(library.papers.len(), 200);
    assert_eq!(library.papers[0].title, "edited", "replaced at once");
    assert!(library.next.is_some());
    assert_eq!(
        library.selected,
        vec![id(150)],
        "the selection is untouched"
    );
    // A failed refresh keeps the old rows.
    library.refresh(100);
    assert!(library.fail(library.generation));
    assert_eq!(library.papers.len(), 200);
    // Another filter is a new list, not a refresh.
    library.query.filter.keyword = Some("other".into());
    assert!(!library.same_list());
    library.refresh(100);
    assert!(library.papers.is_empty());
}

#[test]
fn a_saved_scroll_position_loads_its_pages_then_scrolls_there() {
    let r = ScrollRestore::new(250);
    assert_eq!(r.step(100, true), RestoreStep::LoadMore);
    assert_eq!(r.step(200, true), RestoreStep::LoadMore);
    assert_eq!(r.step(300, true), RestoreStep::ScrollTo(250));
    // The list got shorter elsewhere: the last row instead.
    assert_eq!(r.step(120, false), RestoreStep::ScrollTo(119));
    assert_eq!(r.step(0, false), RestoreStep::ScrollTo(0));
    // Bounded start-up work.
    assert_eq!(ScrollRestore::new(usize::MAX).row, MAX_RESTORE_ROWS);
}

// ---- saved session ----------------------------------------------------------------------

fn collection(n: u128) -> CollectionId {
    CollectionId(Uuid::from_u128(1000 + n))
}

#[test]
fn list_scroll_positions_are_saved_per_open_list_and_old_files_still_load() {
    let reading = ObjectRef::List(Scope::Collection(collection(1)));
    let mut w = Workspace::default();
    w.open(reading.clone(), OpenMode::NewTab).unwrap();
    let session = UiSession {
        workspace: w.snapshot(),
        scroll: vec![
            SavedScroll {
                object: ObjectRef::List(Scope::Library),
                row: 420,
            },
            SavedScroll {
                object: reading.clone(),
                row: 12,
            },
            // A list that is no longer open is dropped on restore.
            SavedScroll {
                object: ObjectRef::List(Scope::Trash),
                row: 3,
            },
        ],
        ..Default::default()
    };
    let text = session.to_text();
    assert!(text.contains(r#""scroll""#) && text.contains("420"));
    let parsed = UiSession::parse(&text).unwrap();
    assert_eq!(parsed, session);
    let restored = restore(&parsed, |_| true, &[]);
    assert_eq!(restored.scroll, session.scroll[..2].to_vec());
    // A session written before #93 has no `scroll`; an empty one is not written.
    let empty = UiSession::default().to_text();
    assert!(!empty.contains("scroll"));
    let mut old: serde_json::Value = serde_json::from_str(&text).unwrap();
    old.as_object_mut().unwrap().remove("scroll");
    let old = UiSession::parse(&old.to_string()).unwrap();
    assert!(old.scroll.is_empty());
    assert_eq!(old.version, SESSION_VERSION);
    // Hand-edited huge rows are capped like a restore would be.
    let huge = text.replace("420", "99999999");
    assert_eq!(
        UiSession::parse(&huge).unwrap().scroll[0].row,
        MAX_RESTORE_ROWS
    );
    // A deleted collection's position goes with its tab.
    let gone = restore(&parsed, |o| *o != reading, &[]);
    assert_eq!(gone.scroll.len(), 1);
}

#[test]
fn pane_state_lives_in_the_two_files_the_adr_names() {
    // Widths (and the list form, columns, density) are settings…
    let s = Settings {
        navigation_width: 300,
        details_width: 420,
        density: Density::Compact,
        list_layout: ListLayout::Cards,
        ..Default::default()
    };
    let json = serde_json::to_string(&s).unwrap();
    for key in [
        "navigation_width",
        "details_width",
        "density",
        "list_layout",
        "columns",
    ] {
        assert!(json.contains(key), "{key}");
    }
    // …open / closed and the scroll position are the session's.
    let session = UiSession::default().to_text();
    assert!(session.contains("navigation_open") && session.contains("inspector_open"));
    assert!(!session.contains("width"));
}

// ---- commands ---------------------------------------------------------------------------

#[test]
fn view_commands_are_registered_with_conflict_free_shortcuts() {
    let registry = CommandRegistry::m1();
    for id in [
        view_ids::TABLE,
        view_ids::COMPACT,
        view_ids::CARDS,
        view_ids::RESET_COLUMNS,
        view_ids::WIDEN_NAVIGATION,
        view_ids::NARROW_NAVIGATION,
        view_ids::WIDEN_INSPECTOR,
        view_ids::NARROW_INSPECTOR,
        view_ids::RESET_PANES,
    ] {
        assert!(registry.get(id).is_some(), "{id}");
    }
    assert_eq!(shortcuts::fixed_keys(view_ids::TABLE), Some("Cmd+Alt+1"));
    assert_eq!(shortcuts::fixed_keys(view_ids::COMPACT), Some("Cmd+Alt+2"));
    assert_eq!(shortcuts::fixed_keys(view_ids::CARDS), Some("Cmd+Alt+3"));
    // ⌘1–⌘4 stay the global navigation (ADR §14.2); the panes keep ⌘B / ⌥⌘B.
    for (keys, command) in [
        ("Cmd+1", "view.library"),
        ("Cmd+2", "view.search"),
        ("Cmd+3", "view.recents"),
        ("Cmd+4", "view.favorites"),
        ("Cmd+b", "layout.toggle_navigation"),
        ("Cmd+Alt+b", "layout.toggle_inspector"),
    ] {
        assert_eq!(shortcuts::fixed_keys(command), Some(keys), "{command}");
    }
    // The palette finds them by title.
    let default_context = Default::default();
    let ranked = cm_desktop::palette::rank(&registry, &default_context, "cards", &[]);
    assert_eq!(ranked.first().map(|e| e.id), Some(view_ids::CARDS));
}
