//! #109 (M6-19) direct manipulation, end to end without GPUI: a paper drop resolved and run
//! through the real bulk runner against a client that keeps memberships (multi-select, papers
//! that already have it, a failure part way, Undo of exactly what was added, a cancelled drag),
//! and tab reordering saved with the session and restored after a restart.
use cm_desktop::bulk::{self, BulkReport};
use cm_desktop::dnd::{
    self, DragKind, DragTracker, FilingOp, FilingPlan, Known, PaperPayload, PaperTarget, Refusal,
    Resolution, TabPlan, TabTarget,
};
use cm_desktop::shell::{
    ObjectRef, OpenMode, PdfRef, Scope, TabId, Workspace,
    session::{SessionFingerprint, UiSession, restore_text},
    split::Side,
};
use cm_protocol::domain::{
    AttachmentId, Collection, CollectionId, Paper, PaperId, Tag, TagId, TagKey,
};
use cm_protocol::library::{LibraryClient, LibraryRequest, Reply, ServiceError};
use cm_protocol::organization::{Organization, OrganizationRequest};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

fn p(n: u128) -> PaperId {
    PaperId(Uuid::from_u128(n))
}
fn c(n: u128) -> CollectionId {
    CollectionId(Uuid::from_u128(100 + n))
}
fn t(n: u128) -> TagId {
    TagId(Uuid::from_u128(200 + n))
}
fn org() -> Organization {
    Organization {
        collections: vec![Collection {
            id: c(1),
            parent: None,
            name: "Reading list".into(),
            sort_order: 0,
        }],
        tags: vec![Tag {
            id: t(1),
            name: "battery".into(),
            key: TagKey::new("battery").unwrap(),
            color: None,
        }],
        ..Default::default()
    }
}

/// A library worker that keeps collection and tag memberships, records every request, and
/// fails the write for one paper (as when it was deleted meanwhile).
#[derive(Default)]
struct Members {
    collections: Mutex<HashSet<(PaperId, CollectionId)>>,
    tags: Mutex<HashSet<(PaperId, TagId)>>,
    calls: Mutex<Vec<String>>,
    fail_write_for: Option<PaperId>,
}
impl LibraryClient for Members {
    fn submit(
        &self,
        _: LibraryRequest,
        _: cm_protocol::library::Completion,
    ) -> Result<(), ServiceError> {
        Err(ServiceError::Unavailable)
    }
    fn organization(
        &self,
        request: OrganizationRequest,
        complete: Reply<Organization>,
    ) -> Result<(), ServiceError> {
        self.calls.lock().unwrap().push(format!("{request:?}"));
        let all = org();
        let result = match request {
            OrganizationRequest::ForPaper(paper) => {
                let cs = self.collections.lock().unwrap();
                let ts = self.tags.lock().unwrap();
                Ok(Organization {
                    collections: all
                        .collections
                        .iter()
                        .filter(|x| cs.contains(&(paper, x.id)))
                        .cloned()
                        .collect(),
                    tags: all
                        .tags
                        .iter()
                        .filter(|x| ts.contains(&(paper, x.id)))
                        .cloned()
                        .collect(),
                    ..Default::default()
                })
            }
            OrganizationRequest::CollectionMember(paper, _, _)
            | OrganizationRequest::TagMember(paper, _, _)
                if self.fail_write_for == Some(paper) =>
            {
                Err(ServiceError::NotFound)
            }
            OrganizationRequest::CollectionMember(paper, col, present) => {
                let mut cs = self.collections.lock().unwrap();
                if present {
                    cs.insert((paper, col));
                } else {
                    cs.remove(&(paper, col));
                }
                Ok(all)
            }
            OrganizationRequest::TagMember(paper, tag, present) => {
                let mut ts = self.tags.lock().unwrap();
                if present {
                    ts.insert((paper, tag));
                } else {
                    ts.remove(&(paper, tag));
                }
                Ok(all)
            }
            _ => Ok(all),
        };
        // Reply from another thread, like the real worker.
        std::thread::spawn(move || complete(result));
        Ok(())
    }
    fn lifecycle(&self, _: PaperId, _: bool, _: Reply<Paper>) -> Result<(), ServiceError> {
        Err(ServiceError::Unavailable)
    }
}

fn run(client: &Arc<Members>, steps: Vec<bulk::Step>) -> BulkReport {
    let (tx, rx) = std::sync::mpsc::channel();
    bulk::run(
        client.clone(),
        steps,
        Box::new(move |r| tx.send(r).unwrap()),
    );
    let report = rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .unwrap()
        .unwrap();
    assert!(
        rx.recv_timeout(std::time::Duration::from_millis(50))
            .is_err(),
        "one report"
    );
    report
}
/// What the host does on an allowed drop: one add step per paper, in payload order.
fn file(client: &Arc<Members>, plan: &FilingPlan) -> BulkReport {
    run(
        client,
        plan.papers
            .iter()
            .map(|&paper| bulk::add_member_step(paper, plan.op))
            .collect(),
    )
}
/// What the toast's Undo runs: remove exactly the papers the run added.
fn undo(client: &Arc<Members>, op: FilingOp, papers: &[PaperId]) -> BulkReport {
    run(
        client,
        papers
            .iter()
            .map(|&paper| bulk::organization_step(op.request(paper, false)))
            .collect(),
    )
}
fn allowed(r: Resolution<FilingPlan>) -> FilingPlan {
    match r {
        Resolution::Allowed(plan) => plan,
        Resolution::Refused(r) => panic!("refused: {}", r.text()),
    }
}

#[test]
fn a_multi_selection_dropped_on_a_collection_adds_only_missing_memberships_and_undoes_them() {
    let client = Arc::new(Members::default());
    // Paper 2 is already in Reading list (from elsewhere; the drag cannot know).
    client.collections.lock().unwrap().insert((p(2), c(1)));
    let selection = [p(1), p(2), p(3)];
    let drag = PaperPayload::snapshot(p(2), &selection, Known::default());
    let plan = allowed(dnd::resolve_papers(
        &drag,
        PaperTarget::Collection(c(1)),
        &org(),
        None,
    ));
    assert_eq!(plan.label(), "Add 3 papers to Reading list");
    let report = file(&client, &plan);
    assert_eq!(report.done, 3);
    assert_eq!(report.changed, vec![true, false, true]);
    assert_eq!(
        dnd::filing_summary(&plan, &report),
        "Added 2 papers to Reading list (1 already in it)"
    );
    // Never a second membership, never a removal from anywhere.
    let calls = client.calls.lock().unwrap().clone();
    let adds = calls
        .iter()
        .filter(|c| c.starts_with("CollectionMember"))
        .count();
    assert_eq!(adds, 2, "{calls:?}");
    assert!(calls.iter().all(|c| !c.contains("false")), "{calls:?}");
    assert!(calls.iter().all(|c| !c.starts_with("MoveCollectionMember")));
    // Undo removes the two it added; paper 2 keeps the membership it had before.
    let added = dnd::filing_undo(&plan, &report).unwrap();
    assert_eq!(added, vec![p(1), p(3)]);
    let back = undo(&client, plan.op, &added);
    assert_eq!(back.done, 2);
    assert_eq!(
        *client.collections.lock().unwrap(),
        HashSet::from([(p(2), c(1))])
    );
}

#[test]
fn a_tag_drop_reports_a_partial_failure_and_undoes_what_it_added() {
    let client = Arc::new(Members {
        fail_write_for: Some(p(3)),
        ..Default::default()
    });
    client.tags.lock().unwrap().insert((p(2), t(1)));
    let drag = PaperPayload::of(&[p(1), p(2), p(3), p(4)], Known::default());
    let plan = allowed(dnd::resolve_papers(
        &drag,
        PaperTarget::Tag(t(1)),
        &org(),
        None,
    ));
    let report = file(&client, &plan);
    // 1 added, 2 had it, 3 failed, 4 not tried.
    assert_eq!((report.total, report.done), (4, 2));
    assert_eq!(report.error, Some(ServiceError::NotFound));
    let text = dnd::filing_summary(&plan, &report);
    assert!(
        text.starts_with("Tagged 1 of 4 papers #battery (1 already had it); stopped at paper 3:"),
        "{text}"
    );
    assert!(text.ends_with("; 1 paper not tried"), "{text}");
    assert!(
        !client
            .calls
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.contains(&format!("{:?}", p(4)))),
        "nothing after the failure is sent"
    );
    let added = dnd::filing_undo(&plan, &report).unwrap();
    assert_eq!(added, vec![p(1)]);
    undo(&client, plan.op, &added);
    assert_eq!(*client.tags.lock().unwrap(), HashSet::from([(p(2), t(1))]));
}

#[test]
fn invalid_and_cancelled_drops_change_nothing() {
    let client = Arc::new(Members::default());
    let drag = PaperPayload::of(&[p(1), p(2)], Known::default());
    let smart = cm_protocol::domain::SmartCollectionId(Uuid::from_u128(300));
    for target in [
        PaperTarget::Trash,
        PaperTarget::Library,
        PaperTarget::Smart(smart),
    ] {
        let Resolution::Refused(_) = dnd::resolve_papers(&drag, target, &org(), None) else {
            panic!("{target:?} must refuse");
        };
    }
    // A drag that is cancelled (Esc) or released outside any target runs nothing: the
    // tracker gives up its payload exactly once and no step is built from it.
    let mut tracker = DragTracker::default();
    tracker.start(DragKind::Papers(Box::new(drag.clone())));
    assert!(tracker.cancel().is_some());
    assert_eq!(tracker.drop(), None, "a cancelled drag cannot also drop");
    tracker.start(DragKind::Papers(Box::new(drag)));
    assert!(tracker.settle(false).is_some());
    assert_eq!(tracker.drop(), None);
    assert!(client.calls.lock().unwrap().is_empty());
    // From the list of the collection itself: every row is in it, refused before any request.
    let own = PaperPayload::of(
        &[p(1), p(2)],
        Known {
            rows: [p(1), p(2)].into(),
            collection: Some(c(1)),
            ..Default::default()
        },
    );
    assert!(matches!(
        dnd::resolve_papers(&own, PaperTarget::Collection(c(1)), &org(), None),
        Resolution::Refused(Refusal::AlreadyAll { count: 2, .. })
    ));
}

#[test]
fn the_drag_payload_is_the_selection_at_drag_start() {
    let mut selection = vec![p(5), p(6)];
    let drag = PaperPayload::snapshot(p(6), &selection, Known::default());
    // The selection changes while the drag is under way (a stale click, a reload).
    selection.push(p(7));
    selection.retain(|x| *x != p(5));
    let plan = allowed(dnd::resolve_papers(
        &drag,
        PaperTarget::Collection(c(1)),
        &org(),
        None,
    ));
    assert_eq!(plan.papers, vec![p(5), p(6)]);
}

fn pdf(n: u128) -> PdfRef {
    PdfRef {
        paper: p(n),
        attachment: AttachmentId(Uuid::from_u128(500 + n)),
    }
}
fn session_text(w: &Workspace) -> String {
    UiSession {
        workspace: w.snapshot(),
        ..Default::default()
    }
    .to_text()
}
fn apply(w: &mut Workspace, r: Resolution<TabPlan>) {
    match r {
        Resolution::Allowed(TabPlan::Move { tab, to }) => w.move_tab(tab, to).unwrap(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_reordered_strip_is_a_session_change_and_comes_back_after_a_restart() {
    let mut w = Workspace::default();
    w.open(ObjectRef::List(Scope::Collection(c(1))), OpenMode::NewTab)
        .unwrap();
    w.open(ObjectRef::Pdf(pdf(1)), OpenMode::NewTab).unwrap();
    w.open(ObjectRef::Pdf(pdf(2)), OpenMode::NewTab).unwrap();
    let ids: Vec<TabId> = w.tabs().iter().map(|t| t.id).collect();
    let mut fp = SessionFingerprint::default();
    fp.record(&session_text(&w));
    // Drag the last PDF tab before the collection's.
    let r = dnd::resolve_tab_drop(&w, ids[3], TabTarget::Before(ids[1]), None);
    apply(&mut w, r);
    let text = session_text(&w);
    assert!(fp.changed(&text), "the 250 ms check schedules a save");
    assert!(!fp.changed(&text), "once");
    // Ctrl+Shift+PageDown on the collection's tab.
    let r = dnd::tab_step(&w, ids[1], true);
    apply(&mut w, r);
    assert!(fp.changed(&session_text(&w)));
    let objects = |w: &Workspace| {
        w.tabs()
            .iter()
            .map(|t| t.object.clone())
            .collect::<Vec<_>>()
    };
    let before = objects(&w);
    assert_eq!(
        before,
        vec![
            ObjectRef::List(Scope::Library),
            ObjectRef::Pdf(pdf(2)),
            ObjectRef::Pdf(pdf(1)),
            ObjectRef::List(Scope::Collection(c(1))),
        ]
    );
    // What the quit flush writes is read back in the same order after a restart.
    let restored = restore_text(Some(&session_text(&w)), |_| true, &[]);
    assert!(restored.notices.is_empty());
    assert_eq!(objects(&restored.workspace), before);
    // Restoring and dragging back restores the first order.
    let mut again = restored.workspace;
    let ids: Vec<TabId> = again.tabs().iter().map(|t| t.id).collect();
    let r = dnd::resolve_tab_drop(&again, ids[3], TabTarget::After(ids[0]), None);
    apply(&mut again, r);
    let r = dnd::resolve_tab_drop(&again, ids[2], TabTarget::Before(ids[1]), None);
    apply(&mut again, r);
    assert_eq!(
        objects(&again),
        vec![
            ObjectRef::List(Scope::Library),
            ObjectRef::List(Scope::Collection(c(1))),
            ObjectRef::Pdf(pdf(1)),
            ObjectRef::Pdf(pdf(2)),
        ]
    );
}

#[test]
fn a_pdf_tab_dropped_on_a_split_side_uses_the_split_hook_and_is_saved() {
    let mut w = Workspace::default();
    w.open(ObjectRef::Pdf(pdf(1)), OpenMode::NewTab).unwrap();
    let third = w.open(ObjectRef::Pdf(pdf(3)), OpenMode::NewTab).unwrap();
    let split = w
        .open_split(pdf(1), pdf(1), Default::default())
        .expect("room");
    let mut fp = SessionFingerprint::default();
    fp.record(&session_text(&w));
    let Resolution::Allowed(TabPlan::Place {
        tab,
        split: s,
        side,
    }) = dnd::resolve_tab_drop(&w, third, TabTarget::Side(Side::Right), Some(split))
    else {
        panic!()
    };
    assert_eq!((tab, s, side), (third, split, Side::Right));
    // The host runs `place_in_split`, which calls the #95 hook with the tab's view.
    w.set_split_side(split, side, pdf(3), Default::default())
        .unwrap();
    assert_eq!(
        w.tab(split).unwrap().object,
        ObjectRef::Split {
            left: pdf(1),
            right: pdf(3)
        }
    );
    assert!(fp.changed(&session_text(&w)));
    // The same PDF on both sides stays possible (two places of one paper).
    let first = w.tabs()[1].id;
    assert!(matches!(
        dnd::resolve_tab_drop(&w, first, TabTarget::Side(Side::Right), Some(split)),
        Resolution::Allowed(TabPlan::Place { .. })
    ));
}

#[test]
fn a_filing_runs_undo_goes_only_to_its_own_reply() {
    use cm_desktop::bulk::{BulkRun, BulkSlot, RunUndo};
    let plan = FilingPlan {
        op: FilingOp::Collection(c(1)),
        name: "Reading list".into(),
        papers: vec![p(1), p(2)],
        already: 0,
    };
    let run = BulkRun {
        verb: "Added to Reading list:".into(),
        refetch: false,
        undo: Some(RunUndo::Filing(plan.clone())),
    };
    let mut slot: BulkSlot<u8> = BulkSlot::default();
    slot.start(1, 41, run.clone());
    // A late reply of an earlier run on the same lane, or of another lane, is not this one's:
    // it never shows this run's summary nor offers its Undo.
    assert_eq!(slot.finish(1, 40), None);
    assert_eq!(slot.finish(2, 41), None);
    let mine = slot.finish(1, 41).expect("its own reply");
    assert_eq!(mine.undo, Some(RunUndo::Filing(plan)));
    assert_eq!(slot.finish(1, 41), None, "once");
}

#[test]
fn a_hidden_list_says_nothing_about_the_pdf_tabs_paper() {
    // PR #126 review: the Library list is filtered by #battery, then a PDF tab whose paper (p9)
    // is not in that list and lacks #battery becomes active; the list stays behind it. The
    // Inspector's Tag menu on p9 must still add #battery, and the add must reach the worker.
    let client = Arc::new(Members::default());
    client.tags.lock().unwrap().insert((p(1), t(1)));
    let hidden_tag_list = Known {
        rows: [p(1)].into(),
        tags: vec![t(1)],
        paper: Some((p(9), vec![], vec![])),
        ..Default::default()
    };
    let inspector = PaperPayload::of(&[p(9)], hidden_tag_list.clone());
    let plan = allowed(dnd::resolve_papers(
        &inspector,
        PaperTarget::Tag(t(1)),
        &org(),
        None,
    ));
    let report = file(&client, &plan);
    assert_eq!(
        dnd::filing_summary(&plan, &report),
        "Tagged 1 paper #battery"
    );
    assert!(client.tags.lock().unwrap().contains(&(p(9), t(1))));
    // A row of that list keeps the list's fact: refused before any request.
    let calls = client.calls.lock().unwrap().len();
    let row = PaperPayload::snapshot(p(1), &[p(1)], hidden_tag_list);
    assert!(matches!(
        dnd::resolve_papers(&row, PaperTarget::Tag(t(1)), &org(), None),
        Resolution::Refused(Refusal::AlreadyAll { count: 1, .. })
    ));
    assert_eq!(client.calls.lock().unwrap().len(), calls);
    // The hidden list is the Trash: its rows are refused, the PDF tab's paper is not.
    let hidden_trash = Known {
        rows: [p(1)].into(),
        trashed: [p(1)].into(),
        ..Default::default()
    };
    assert!(matches!(
        dnd::resolve_papers(
            &PaperPayload::of(&[p(1)], hidden_trash.clone()),
            PaperTarget::Collection(c(1)),
            &org(),
            None
        ),
        Resolution::Refused(Refusal::FromTrash)
    ));
    let plan = allowed(dnd::resolve_papers(
        &PaperPayload::of(&[p(9)], hidden_trash),
        PaperTarget::Collection(c(1)),
        &org(),
        None,
    ));
    file(&client, &plan);
    assert!(client.collections.lock().unwrap().contains(&(p(9), c(1))));
}
