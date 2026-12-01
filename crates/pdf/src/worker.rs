//! A single dedicated serial thread; PDFium values never cross the channel.
//! Cancellation is cooperative between native calls, not native-parser preemption.
use crate::geometry::{Quad, Rect, Rotation};
use cm_domain::PageIndex;
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub const PDFIUM_BUILD: &str = "158.0.8125.0";
pub const PDFIUM_ABI: &str = "pdfium-render=0.9.5;pdfium_8125;thread_safe";
/// SHA-256 of the pinned chromium/8125 library for this target
/// (`scripts/pdfium/runtime-lock.json`): macOS universal dylib or Linux x86_64 .so.
#[cfg(not(target_os = "linux"))]
pub const PDFIUM_SHA256: &str = MACOS_PDFIUM_SHA256;
#[cfg(target_os = "linux")]
pub const PDFIUM_SHA256: &str = LINUX_PDFIUM_SHA256;
pub const MACOS_PDFIUM_SHA256: &str =
    "8d1e46a6dbe32d7cb95279ab3def2e71e557a3d4cc49162453afa3e3b250dc5e";
pub const LINUX_PDFIUM_SHA256: &str =
    "1c251efce460d67437a4c76d4be9033ae2f17bf5603f5bff1af10209b94ca723";
/// #34/#31: SHA-256 of the bundled dylib **after** the packaging job signed it. A signed
/// `.app` must carry a real signature on its nested code (even ad hoc; the upstream linker
/// signature is refused by `codesign`), and signing rewrites the file, so the release job
/// signs the dylib first and builds with `CM_PDFIUM_SIGNED_SHA256=<digest>`. The value is
/// compiled into the (then signed) executables, so it is as trusted as the upstream pin.
/// Unset in development builds: only [`PDFIUM_SHA256`] is accepted.
pub const PDFIUM_SIGNED_SHA256: Option<&str> = option_env!("CM_PDFIUM_SIGNED_SHA256");
const _: () = assert!(
    match PDFIUM_SIGNED_SHA256 {
        Some(digest) => is_sha256_hex(digest),
        None => true,
    },
    "CM_PDFIUM_SIGNED_SHA256 must be 64 lowercase hex digits"
);
const fn is_sha256_hex(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 64 {
        return false;
    }
    let mut i = 0;
    while i < bytes.len() {
        if !matches!(bytes[i], b'0'..=b'9' | b'a'..=b'f') {
            return false;
        }
        i += 1;
    }
    true
}
/// Whether a library with this lowercase hex SHA-256 may be loaded: the pinned upstream
/// build, or its build-time pinned signed copy ([`PDFIUM_SIGNED_SHA256`]).
pub fn trusted_library_digest(digest: &str) -> bool {
    digest == PDFIUM_SHA256 || PDFIUM_SIGNED_SHA256 == Some(digest)
}
pub const MAX_INPUT_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_PIXELS: usize = cm_core::geometry::MAX_RENDER_PIXELS;
pub const MAX_CHARS: usize = 100_000;
pub const QUEUE_CAPACITY: usize = 8;
// pdfium-render 0.9.5 retains process-global bindings in OnceLock, even after Pdfium drops.
static STARTED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum PdfError {
    Io,
    LibraryPath,
    LibraryChecksum,
    LibraryLoad,
    AlreadyStarted,
    QueueFull,
    WorkerClosed,
    Cancelled,
    Deadline,
    InvalidPage,
    InvalidGeometry,
    InvalidText,
    InvalidSource,
    LimitExceeded,
    Malformed,
    PasswordRequiredOrIncorrect,
    UnsupportedSecurity,
    NativeFailure,
}
impl std::fmt::Display for PdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for PdfError {}

/// Trusted adapter input, not an API authorization boundary. Never log passwords or PDF text.
#[derive(Clone)]
pub struct Source {
    pub path: PathBuf,
    pub password: Option<String>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Character {
    pub index: usize,
    pub unicode: Option<char>,
    pub bounds: Rect,
    /// Axis-aligned loose glyph bounds in unrotated PDF space, not an exact ink outline.
    pub quad: Quad,
}
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub enum TextStatus {
    Extracted,
    NoExtractableText,
}
#[derive(Debug, Clone, Serialize)]
pub struct AnnotationSnapshot {
    pub kind: String,
    pub contents: Option<String>,
    pub bounds: Rect,
    pub quads: Vec<Quad>,
}
#[derive(Debug, Serialize)]
pub struct PageSnapshot {
    pub page_index: PageIndex,
    pub physical_page: u32,
    pub page_label: Option<String>,
    pub page_count: i32,
    pub crop: Rect,
    pub rotation: Rotation,
    pub text: String,
    pub text_status: TextStatus,
    pub characters: Vec<Character>,
    pub annotations: Vec<AnnotationSnapshot>,
    #[serde(skip)]
    pub bitmap: Option<Bitmap>,
}
#[derive(Debug)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}
/// A standard Highlight annotation to create (#20). Quads are axis-aligned Z-order boxes in
/// unrotated PDF space inside the page's effective crop.
#[derive(Debug, Clone, Serialize)]
pub struct Highlight {
    /// `/NM`, used to match the re-read output to the plan; empty for none.
    pub name: String,
    pub page_index: PageIndex,
    pub quads: Vec<Quad>,
    /// `/Contents`.
    pub comment: String,
    /// `/C` and the appearance fill.
    pub color: [u8; 3],
    /// `/CA` in (0, 1].
    pub opacity: f32,
}
/// A standard Text ("sticky note") annotation to create (#20).
#[derive(Debug, Clone, Serialize)]
pub struct Note {
    /// `/NM`; empty for none.
    pub name: String,
    pub page_index: PageIndex,
    /// Icon rectangle; `None`, or one outside the crop, is placed by
    /// `cm_core::pdf_export::note_slot` in the visible top-left corner.
    pub bounds: Option<Rect>,
    pub contents: String,
    pub color: [u8; 3],
}
#[derive(Debug, Clone)]
pub struct MetadataSnapshot {
    pub sha256: [u8; 32],
    pub draft: cm_core::import::PaperDraft,
    pub page_count: i32,
    pub warnings: Vec<String>,
}
pub enum Operation {
    Metadata {
        source: Source,
    },
    Page {
        source: Source,
        page_index: PageIndex,
        zoom: Option<f32>,
    },
    /// #18: text of pages `first_page..first_page+max_pages` (clamped) from one load,
    /// each cut to `max_chars` scalars. No glyph geometry, bitmaps or annotations.
    Text {
        source: Source,
        first_page: u32,
        max_pages: u32,
        max_chars: u32,
    },
    /// Returns a separate PDF in memory with the annotations appended after any existing
    /// ones; the source file is only read. The caller writes it with create-new/atomic
    /// storage and re-reads it (`Annotations`) before calling it a success.
    Export {
        source: Source,
        highlights: Vec<Highlight>,
        notes: Vec<Note>,
    },
    /// #20: every annotation of every page as PDFium re-reads it, including the parsed
    /// normal appearance, for export verification. At most `MAX_READ_ANNOTATIONS` in total.
    Annotations {
        source: Source,
    },
    /// #94: the document outline (bookmarks), flattened depth-first, bounded by
    /// `MAX_OUTLINE_ENTRIES` / `MAX_OUTLINE_DEPTH` / `MAX_OUTLINE_TITLE` (cut, not refused).
    Outline {
        source: Source,
    },
}
/// #94 outline bounds. Bookmark trees can loop in damaged files; at most
/// `MAX_OUTLINE_VISITS` bookmarks are visited whatever the tree looks like.
pub const MAX_OUTLINE_ENTRIES: usize = 2000;
pub const MAX_OUTLINE_DEPTH: u8 = 16;
pub const MAX_OUTLINE_TITLE: usize = 300;
pub const MAX_OUTLINE_VISITS: usize = 10_000;
/// #94 one outline entry: title (control characters removed, cut to `MAX_OUTLINE_TITLE`
/// scalars), depth (0 = top level) and the zero-based page of a destination in this
/// document (`None` for none, or one elsewhere).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutlineEntry {
    pub title: String,
    pub depth: u8,
    pub page: Option<u32>,
}
/// Export bytes. Every created annotation carries a persistent normal appearance stream
/// (`/AP /N`) generated in Rust with `FPDFAnnot_SetAP` (#20); PDFium 8125 does not write one.
pub struct NativeExport {
    pub bytes: Vec<u8>,
    pub appearance: AppearanceStatus,
    /// Final icon rectangle of each requested note, in request order.
    pub note_rects: Vec<Rect>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppearanceStatus {
    /// Highlight polygons / note icons written as `/AP /N` form XObjects.
    NormalAppearanceGenerated,
}
pub const MAX_READ_ANNOTATIONS: usize = 4096;
#[derive(Debug, Clone)]
pub struct AnnotationsSnapshot {
    pub sha256: [u8; 32],
    pub page_count: i32,
    pub annotations: Vec<cm_core::pdf_export::ReadAnnotation>,
}
pub enum Output {
    Metadata(Box<MetadataSnapshot>),
    Page(Box<PageSnapshot>),
    Text(Box<crate::extract::TextBatch>),
    Export(NativeExport),
    Annotations(Box<AnnotationsSnapshot>),
    Outline(Vec<OutlineEntry>),
}
#[derive(Clone, Default)]
pub struct Cancellation(Arc<AtomicBool>);
impl Cancellation {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
}
pub(crate) struct Context {
    pub cancel: Cancellation,
    pub deadline: Instant,
}
impl Context {
    pub fn check(&self) -> Result<(), PdfError> {
        if self.cancel.0.load(Ordering::Acquire) {
            Err(PdfError::Cancelled)
        } else if Instant::now() >= self.deadline {
            Err(PdfError::Deadline)
        } else {
            Ok(())
        }
    }
}
struct Request {
    op: Operation,
    context: Context,
    reply: SyncSender<Result<Output, PdfError>>,
}
pub struct Ticket {
    reply: Receiver<Result<Output, PdfError>>,
    cancel: Cancellation,
}
impl Ticket {
    pub fn wait(self, timeout: Duration) -> Result<Output, PdfError> {
        match self.reply.recv_timeout(timeout) {
            Ok(r) => r,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.cancel.cancel();
                Err(PdfError::Deadline)
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(PdfError::WorkerClosed),
        }
    }
    /// Like `wait`, but polls `stop` (e.g. a caller's cancellation) every 25 ms and cancels the
    /// operation cooperatively as soon as it returns true.
    pub fn wait_unless(
        self,
        timeout: Duration,
        stop: impl Fn() -> bool,
    ) -> Result<Output, PdfError> {
        let deadline = Instant::now() + timeout;
        loop {
            if stop() {
                self.cancel.cancel();
                return Err(PdfError::Cancelled);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                self.cancel.cancel();
                return Err(PdfError::Deadline);
            }
            match self.reply.recv_timeout(left.min(Duration::from_millis(25))) {
                Ok(r) => return r,
                Err(mpsc::RecvTimeoutError::Timeout) => (),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(PdfError::WorkerClosed),
            }
        }
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}
pub struct PdfWorker {
    sender: Option<SyncSender<Request>>,
    thread: Option<JoinHandle<()>>,
}
/// A cloneable handle that queues operations on the same serial worker from another thread.
/// While a handle is alive the worker thread keeps running, so dropping `PdfWorker` waits for
/// outstanding handles; holders must bound their work with deadlines.
#[derive(Clone)]
pub struct Submitter {
    sender: SyncSender<Request>,
}
impl Submitter {
    pub fn submit(
        &self,
        op: Operation,
        cancel: Cancellation,
        budget: Duration,
    ) -> Result<Ticket, PdfError> {
        submit(&self.sender, op, cancel, budget)
    }
}
fn submit(
    sender: &SyncSender<Request>,
    op: Operation,
    cancel: Cancellation,
    budget: Duration,
) -> Result<Ticket, PdfError> {
    validate_operation(&op)?;
    if budget > Duration::from_secs(60) {
        return Err(PdfError::LimitExceeded);
    }
    let (reply_tx, reply) = mpsc::sync_channel(1);
    let request = Request {
        op,
        context: Context {
            cancel: cancel.clone(),
            deadline: Instant::now() + budget,
        },
        reply: reply_tx,
    };
    match sender.try_send(request) {
        Ok(()) => Ok(Ticket { reply, cancel }),
        Err(TrySendError::Full(_)) => Err(PdfError::QueueFull),
        Err(TrySendError::Disconnected(_)) => Err(PdfError::WorkerClosed),
    }
}
impl PdfWorker {
    /// Absolute developer override or bundle-resolved path only; verifies pinned original bytes.
    /// One start per process, because the binding's global library cannot be replaced/unloaded.
    pub fn start(library: PathBuf) -> Result<Self, PdfError> {
        let (sender, receiver) = mpsc::sync_channel::<Request>(QUEUE_CAPACITY);
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("cm-pdf-serial".into())
            .spawn(move || {
                let pdfium = match crate::adapter::load(&library) {
                    Ok(pdfium) => pdfium,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(()));
                while let Ok(request) = receiver.recv() {
                    let result = request.context.check().and_then(|()| {
                        crate::adapter::execute(&pdfium, request.op, &request.context)
                    });
                    let _ = request.reply.send(result);
                }
                // All pages, text pages, bitmaps, annotations and documents were dropped per operation.
            })
            .map_err(|_| PdfError::WorkerClosed)?;
        match ready_rx.recv().map_err(|_| PdfError::WorkerClosed)? {
            Ok(()) => Ok(Self {
                sender: Some(sender),
                thread: Some(thread),
            }),
            Err(e) => {
                let _ = thread.join();
                Err(e)
            }
        }
    }
    pub fn submit(
        &self,
        op: Operation,
        cancel: Cancellation,
        budget: Duration,
    ) -> Result<Ticket, PdfError> {
        submit(
            self.sender.as_ref().ok_or(PdfError::WorkerClosed)?,
            op,
            cancel,
            budget,
        )
    }
    pub fn submitter(&self) -> Result<Submitter, PdfError> {
        Ok(Submitter {
            sender: self.sender.clone().ok_or(PdfError::WorkerClosed)?,
        })
    }
    /// Drain queued requests and join. Cancel outstanding tickets first for prompt cooperative exit.
    /// A native call can still delay shutdown; process isolation is a later hard-timeout boundary.
    pub fn shutdown(mut self) -> Result<(), PdfError> {
        self.join()
    }
    fn join(&mut self) -> Result<(), PdfError> {
        self.sender.take();
        self.thread
            .take()
            .map_or(Ok(()), |t| t.join().map_err(|_| PdfError::WorkerClosed))
    }
}
impl Drop for PdfWorker {
    fn drop(&mut self) {
        let _ = self.join();
    }
}
pub(crate) fn process_started() -> bool {
    STARTED.load(Ordering::Acquire)
}
pub(crate) fn claim_process() -> Result<(), PdfError> {
    STARTED
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map(|_| ())
        .map_err(|_| PdfError::AlreadyStarted)
}
fn validate_operation(op: &Operation) -> Result<(), PdfError> {
    let source = match op {
        Operation::Page { source, .. }
        | Operation::Export { source, .. }
        | Operation::Text { source, .. }
        | Operation::Metadata { source }
        | Operation::Annotations { source }
        | Operation::Outline { source } => source,
    };
    if let Operation::Text {
        first_page,
        max_pages,
        max_chars,
        ..
    } = op
    {
        crate::extract::validate(*first_page, *max_pages, *max_chars)?;
    }
    if !source.path.is_absolute()
        || source
            .password
            .as_ref()
            .is_some_and(|p| p.len() > 1024 || p.contains('\0'))
    {
        return Err(PdfError::InvalidSource);
    }
    if let Operation::Export {
        highlights, notes, ..
    } = op
    {
        if highlights
            .iter()
            .any(|h| h.comment.contains('\0') || !valid_name(&h.name))
            || notes
                .iter()
                .any(|n| n.contents.contains('\0') || !valid_name(&n.name))
        {
            return Err(PdfError::InvalidText);
        }
        if highlights
            .iter()
            .any(|h| !(h.opacity.is_finite() && h.opacity > 0.0 && h.opacity <= 1.0))
        {
            return Err(PdfError::InvalidGeometry);
        }
        let count = highlights.len().saturating_add(notes.len());
        let quads = highlights
            .iter()
            .fold(0usize, |n, h| n.saturating_add(h.quads.len()));
        let text = highlights
            .iter()
            .map(|h| h.comment.len())
            .chain(notes.iter().map(|n| n.contents.len()))
            .fold(0usize, usize::saturating_add);
        if count > 1024
            || quads > 4096
            || text > 1024 * 1024
            || highlights
                .iter()
                .any(|h| h.quads.is_empty() || h.quads.len() > 1024 || h.comment.len() > 65536)
            || notes.iter().any(|n| n.contents.len() > 65536)
        {
            return Err(PdfError::LimitExceeded);
        }
    }
    Ok(())
}
/// `/NM` values are short printable ASCII (the export uses UUIDs).
fn valid_name(name: &str) -> bool {
    name.len() <= 128 && name.bytes().all(|b| b.is_ascii_graphic())
}
/// #34: pass current_exe(), no CWD/PATH/system-library fallback or implicit env override.
/// macOS: `X.app/Contents/MacOS/<exe>` -> `X.app/Contents/Frameworks/libpdfium.dylib`.
/// Linux: `<prefix>/bin/<exe>` -> `<prefix>/lib/citation-manager/libpdfium.so`, an
/// app-owned directory that is never on the loader search path. The pinned
/// checksum is enforced at load time on both platforms.
pub fn bundled_library(executable: &Path) -> Result<PathBuf, PdfError> {
    if cfg!(target_os = "linux") {
        linux_bundled_library(executable)
    } else {
        macos_bundled_library(executable)
    }
}
fn macos_bundled_library(executable: &Path) -> Result<PathBuf, PdfError> {
    if !executable.is_absolute()
        || executable
            .parent()
            .and_then(Path::file_name)
            .is_none_or(|p| p != "MacOS")
    {
        return Err(PdfError::LibraryPath);
    }
    let contents = executable
        .parent()
        .and_then(Path::parent)
        .ok_or(PdfError::LibraryPath)?;
    if contents.file_name().is_none_or(|p| p != "Contents") {
        return Err(PdfError::LibraryPath);
    }
    Ok(contents.join("Frameworks/libpdfium.dylib"))
}
fn linux_bundled_library(executable: &Path) -> Result<PathBuf, PdfError> {
    let bin = executable.parent().ok_or(PdfError::LibraryPath)?;
    if !executable.is_absolute() || bin.file_name().is_none_or(|p| p != "bin") {
        return Err(PdfError::LibraryPath);
    }
    let prefix = bin.parent().ok_or(PdfError::LibraryPath)?;
    Ok(prefix.join("lib/citation-manager/libpdfium.so"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_pinned_digests_are_trusted() {
        assert!(trusted_library_digest(PDFIUM_SHA256));
        assert!(!trusted_library_digest(&"0".repeat(64)));
        assert!(!trusted_library_digest(""));
        assert!(is_sha256_hex(MACOS_PDFIUM_SHA256) && is_sha256_hex(LINUX_PDFIUM_SHA256));
        assert!(!is_sha256_hex(&"A".repeat(64)));
        assert!(!is_sha256_hex(&"a".repeat(63)));
        if let Some(signed) = PDFIUM_SIGNED_SHA256 {
            assert!(trusted_library_digest(signed));
        }
    }
    fn op() -> Operation {
        Operation::Page {
            source: Source {
                path: PathBuf::from("/synthetic.pdf"),
                password: None,
            },
            page_index: PageIndex::try_from(0).unwrap(),
            zoom: None,
        }
    }
    #[test]
    fn queue_admission_bounds_and_closed_worker() {
        let (tx, rx) = mpsc::sync_channel(QUEUE_CAPACITY);
        let worker = PdfWorker {
            sender: Some(tx),
            thread: None,
        };
        let mut tickets = Vec::new();
        for _ in 0..QUEUE_CAPACITY {
            tickets.push(
                worker
                    .submit(op(), Cancellation::default(), Duration::from_secs(1))
                    .unwrap(),
            );
        }
        assert!(matches!(
            worker.submit(op(), Cancellation::default(), Duration::from_secs(1)),
            Err(PdfError::QueueFull)
        ));
        drop(rx);
        assert!(matches!(
            worker.submit(op(), Cancellation::default(), Duration::from_secs(1)),
            Err(PdfError::WorkerClosed)
        ));
        for t in tickets {
            assert!(matches!(
                t.wait(Duration::ZERO),
                Err(PdfError::WorkerClosed)
            ));
        }
    }
    #[test]
    fn resources_use_absolute_bundle_location() {
        assert_eq!(
            macos_bundled_library(Path::new("/tmp/移動した App.app/Contents/MacOS/papersd"))
                .unwrap(),
            PathBuf::from("/tmp/移動した App.app/Contents/Frameworks/libpdfium.dylib")
        );
        assert_eq!(
            macos_bundled_library(Path::new("target/papersd")),
            Err(PdfError::LibraryPath)
        );
        assert_eq!(
            macos_bundled_library(Path::new("/usr/bin/papersd")),
            Err(PdfError::LibraryPath)
        );
    }
    #[test]
    fn linux_resources_use_the_prefix_owned_lib_directory() {
        assert_eq!(
            linux_bundled_library(Path::new(
                "/opt/移動した citation-manager/bin/citation-manager"
            ))
            .unwrap(),
            PathBuf::from("/opt/移動した citation-manager/lib/citation-manager/libpdfium.so")
        );
        for invalid in [
            "bin/citation-manager",
            "/opt/citation-manager/citation-manager",
            "/tmp/App.app/Contents/MacOS/papersd",
            "/citation-manager",
        ] {
            assert_eq!(
                linux_bundled_library(Path::new(invalid)),
                Err(PdfError::LibraryPath),
                "{invalid}"
            );
        }
        let expected = if cfg!(target_os = "linux") {
            linux_bundled_library(Path::new("/opt/cm/bin/citation-manager"))
        } else {
            macos_bundled_library(Path::new("/opt/cm/bin/citation-manager"))
        };
        assert_eq!(
            bundled_library(Path::new("/opt/cm/bin/citation-manager")),
            expected
        );
    }
    #[test]
    fn annotations_reject_nul_without_truncation() {
        let source = Source {
            path: PathBuf::from("/synthetic.pdf"),
            password: None,
        };
        let note = Note {
            name: String::new(),
            page_index: PageIndex::try_from(0).unwrap(),
            bounds: Some(Rect {
                left: 1.,
                bottom: 1.,
                right: 3.,
                top: 3.,
            }),
            contents: "before\0after".into(),
            color: [255, 204, 0],
        };
        let export = |highlights, notes| {
            validate_operation(&Operation::Export {
                source: source.clone(),
                highlights,
                notes,
            })
        };
        assert_eq!(
            export(vec![], vec![note.clone()]),
            Err(PdfError::InvalidText)
        );
        let named = |name: &str| Note {
            name: name.into(),
            contents: "ok".into(),
            ..note.clone()
        };
        assert_eq!(
            export(vec![], vec![named("id with space")]),
            Err(PdfError::InvalidText)
        );
        assert_eq!(export(vec![], vec![named("0190-uuid")]), Ok(()));
        let highlight = |opacity| Highlight {
            name: String::new(),
            page_index: PageIndex::try_from(0).unwrap(),
            quads: vec![note.bounds.unwrap().quad()],
            comment: String::new(),
            color: [255, 255, 0],
            opacity,
        };
        for bad in [0.0, 1.5, f32::NAN] {
            assert_eq!(
                export(vec![highlight(bad)], vec![]),
                Err(PdfError::InvalidGeometry)
            );
        }
        assert_eq!(export(vec![highlight(0.5)], vec![]), Ok(()));
    }
    #[test]
    fn ticket_drop_cancels_and_wait_is_bounded() {
        let (tx, rx) = mpsc::sync_channel(1);
        let cancel = Cancellation::default();
        let ticket = Ticket {
            reply: rx,
            cancel: cancel.clone(),
        };
        assert!(matches!(
            ticket.wait(Duration::ZERO),
            Err(PdfError::Deadline)
        ));
        assert!(cancel.0.load(Ordering::Acquire));
        drop(tx);
    }
}
