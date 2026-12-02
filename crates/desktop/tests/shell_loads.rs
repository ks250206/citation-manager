//! #106 review follow-up: paper loads are tied to the navigation that asked for them, and a
//! Paper tab blocked by another paper's unsaved edits shows its paper once they are resolved.
use cm_desktop::shell::{ObjectRef, Scope, loads::PaperLoads};
use cm_protocol::domain::PaperId;
use uuid::Uuid;

fn paper(n: u128) -> PaperId {
    PaperId(Uuid::from_u128(n))
}

#[test]
fn a_blocked_paper_tab_loads_its_paper_once_the_edits_are_saved_or_discarded() {
    let (a, b) = (paper(1), paper(2));
    let mut loads = PaperLoads::default();
    // A has unsaved edits; the user opens B's Paper tab: B is held back, not dropped.
    loads.block(b);
    // Saving (or discarding) A leaves A in the editor: B's tab now loads B, once.
    assert_eq!(loads.resume(&ObjectRef::Paper(b), Some(a)), Some(b));
    assert_eq!(loads.resume(&ObjectRef::Paper(b), Some(a)), None);

    // The user left B's tab before resolving the edits: nothing loads behind their back.
    loads.block(b);
    loads.navigated();
    assert_eq!(loads.resume(&ObjectRef::Paper(b), Some(a)), None);

    // B's tab is no longer active: nothing loads.
    loads.block(b);
    assert_eq!(
        loads.resume(&ObjectRef::List(Scope::Library), Some(a)),
        None
    );

    // The editor already shows B: no second load.
    loads.block(b);
    assert_eq!(loads.resume(&ObjectRef::Paper(b), Some(b)), None);
}

#[test]
fn a_load_is_dropped_after_navigation_even_when_the_new_tab_starts_none() {
    let a = paper(1);
    let mut loads = PaperLoads::default();
    // Paper A (not on the list page) is loading; the user switches back to B's tab, whose
    // paper is already in the editor, so no new load replaces A's.
    loads.request(a);
    assert_eq!(loads.expected(), Some(a));
    loads.navigated();
    assert_eq!(loads.expected(), None);
    // A's late reply (or its failure) must not replace B or the selection.
    assert!(!loads.accept(Some(a)));
    assert!(!loads.accept(None));
}

#[test]
fn only_the_latest_load_is_accepted_and_only_once() {
    let (a, b) = (paper(1), paper(2));
    let mut loads = PaperLoads::default();
    // A search hit / deep link / import result without navigation keeps working.
    loads.request(a);
    assert!(loads.accept(Some(a)));
    assert!(
        !loads.accept(Some(a)),
        "a settled load accepts nothing more"
    );

    loads.request(a);
    loads.request(b);
    assert!(
        !loads.accept(Some(a)),
        "a superseded paper's reply is ignored"
    );
    assert!(loads.accept(Some(b)));

    // A failure of the outstanding load is reported (it carries no paper).
    loads.request(a);
    assert!(loads.accept(None));
    assert!(!loads.accept(Some(a)));
}

#[test]
fn a_pdf_tab_blocked_by_other_edits_is_resumed_like_a_paper_tab() {
    // PR #121 review: a PDF tab loads its paper (editor, annotations) too; when another
    // paper's edits that could not be kept as a draft are resolved, it must get its paper.
    use cm_desktop::shell::{PdfRef, loads::form_paper};
    use cm_protocol::domain::AttachmentId;
    let (a, b) = (paper(1), paper(2));
    let pdf = ObjectRef::Pdf(PdfRef {
        paper: b,
        attachment: AttachmentId(Uuid::from_u128(9)),
    });
    let mut loads = PaperLoads::default();
    loads.block(b);
    assert_eq!(loads.resume(&pdf, Some(a)), Some(b));
    // Another paper's PDF tab, or a Note tab of B, is not B's form.
    loads.block(b);
    let other = ObjectRef::Pdf(PdfRef {
        paper: a,
        attachment: AttachmentId(Uuid::from_u128(8)),
    });
    assert_eq!(loads.resume(&other, Some(a)), None);
    assert_eq!(form_paper(&pdf), Some(b));
    assert_eq!(form_paper(&ObjectRef::Paper(b)), Some(b));
    assert_eq!(
        form_paper(&ObjectRef::Note {
            paper: b,
            annotation: cm_protocol::annotations::AnnotationId(Uuid::from_u128(3)),
        }),
        None
    );
    assert_eq!(form_paper(&ObjectRef::List(Scope::Library)), None);
}
