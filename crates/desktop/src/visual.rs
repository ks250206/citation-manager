//! #110 (M6-20) visual regression capture mode: a fixed UI state from a scene file, reached
//! through the app's own key bindings and commands, then a "ready" file for the screenshot.
//!
//! Off unless [`ENV`] names an **absolute** scene file when the GUI starts. When off, every
//! hook is one `OnceLock` load and a branch, and the library client is not wrapped: a normal
//! run behaves exactly as before. `scripts/visual/run.py` is the only intended user.
//!
//! When on:
//! - The window opens at the scene's size at the screen origin (the harness sizes the private
//!   Xvfb screen to match, so the root window is the app).
//! - The library client is wrapped in [`Tracked`], which counts requests in flight. A step
//!   runs only when the app is *settled*: nothing in flight, no reply processed and no frame
//!   drawn for [`QUIET_TICKS`] pump ticks in a row ([`Settle`]). Steps therefore never race
//!   a reply, whatever the machine's speed; there are no sleeps.
//! - Steps are the same paths a person uses: [`Step::Key`] goes through GPUI's key dispatch
//!   (the keymap and the bindings table), [`Step::Type`] through the focused input's IME
//!   handler, [`Step::Paste`] through the clipboard and the paste key, [`Step::Command`]
//!   through the Command Registry exactly as the palette runs it, [`Step::Navigate`] through
//!   the tree's own navigation.
//! - [`Step::Hold`] withholds the replies of one request kind from then on, so a loading
//!   state stays on screen (never used outside a scene).
//! - Timed dismissals (toast expiry) are off, so what a step showed is still there when the
//!   screenshot is taken. Nothing in the UI blinks or animates.
//! - After the last step settles, the ready file is written (temp + rename) with `"ready"`,
//!   or with `"error"` and the reason if a step failed or the app never settled. The harness
//!   captures the screen and stops the app.
use cm_protocol::library::{Completion, LibraryClient, LibraryRequest, Reply, ServiceError};
use serde::Deserialize;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};

/// Environment variable naming the scene file (absolute path). Unset or empty: disabled.
pub const ENV: &str = "CM_VISUAL_SCENE";
pub const SCHEMA: &str = "cm-visual-scene/1";
/// Pump ticks (16 ms each) with nothing in flight, no reply and no frame before a step runs
/// or the scene is declared ready. Longer than any frame the app draws after a reply.
pub const QUIET_TICKS: u32 = 30;
/// Ticks to wait for a settled app before the scene fails (about 90 s).
pub const SETTLE_LIMIT_TICKS: u32 = 5_600;
/// Smallest window the app accepts (the GPUI minimum size) and the largest a scene may ask for.
pub const MIN_WINDOW: (u32, u32) = (640, 400);
pub const MAX_WINDOW: (u32, u32) = (3840, 2160);

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub schema: String,
    pub window: WindowSize,
    /// Written once the last step has settled (absolute path).
    pub ready_file: PathBuf,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowSize {
    pub width: u32,
    pub height: u32,
}

/// One step of a scene, run when the app has settled after the previous one.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    /// A key press in GPUI's syntax (`"down"`, `"shift-down"`, `"ctrl-f"`, `"escape"`),
    /// dispatched to the focused element like a real one.
    Key(String),
    /// Text for the focused input, one character at a time through its input handler (the
    /// path an IME commit takes), so non-ASCII text needs no keyboard layout.
    Type(String),
    /// Text put on the clipboard, then the platform paste key (Ctrl+V / ⌘V) for the focused
    /// input: the person's paste, multi-line blocks included.
    Paste(String),
    /// A Command Registry ID, invoked against the current selection and focus and run the way
    /// the Command Palette runs it. A disabled command fails the scene with its reason.
    Command(String),
    /// Show a list in the active list tab, as a click in the navigation or tree does.
    Navigate(Destination),
    /// From now on, withhold the replies of this request kind (a [`Kind`] name).
    Hold(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Destination {
    Library,
    Trash,
    /// A collection by its name (the first match in tree order).
    Collection(String),
    /// A smart collection by its name.
    Smart(String),
}

impl Scene {
    pub fn parse(text: &str) -> Result<Self, String> {
        let scene: Scene =
            serde_json::from_str(text).map_err(|e| format!("invalid scene file: {e}"))?;
        scene.validate()?;
        Ok(scene)
    }
    fn validate(&self) -> Result<(), String> {
        if self.schema != SCHEMA {
            return Err(format!("scene schema must be {SCHEMA}"));
        }
        let WindowSize { width, height } = self.window;
        if !(MIN_WINDOW.0..=MAX_WINDOW.0).contains(&width)
            || !(MIN_WINDOW.1..=MAX_WINDOW.1).contains(&height)
        {
            return Err(format!(
                "window {width}x{height} is outside the supported sizes"
            ));
        }
        if !self.ready_file.is_absolute() {
            return Err("ready_file must be an absolute path".into());
        }
        for step in &self.steps {
            match step {
                Step::Key(k) | Step::Command(k) if k.trim().is_empty() => {
                    return Err("empty key or command step".into());
                }
                Step::Type(t) | Step::Paste(t) if t.is_empty() => {
                    return Err("empty type or paste step".into());
                }
                Step::Hold(kind) if Kind::from_name(kind).is_none() => {
                    return Err(format!("unknown request kind to hold: {kind}"));
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// The request kinds of [`LibraryClient`], one per method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Submit,
    Query,
    Organization,
    Lifecycle,
    Search,
    Fulltext,
    Annotations,
    Api,
    LoadSettings,
    SaveSettings,
    LoadSession,
    SaveSession,
    LoadDrafts,
    SaveDrafts,
    Import,
    Resolve,
    Export,
    Pdf,
}

impl Kind {
    pub const ALL: [Kind; 18] = [
        Kind::Submit,
        Kind::Query,
        Kind::Organization,
        Kind::Lifecycle,
        Kind::Search,
        Kind::Fulltext,
        Kind::Annotations,
        Kind::Api,
        Kind::LoadSettings,
        Kind::SaveSettings,
        Kind::LoadSession,
        Kind::SaveSession,
        Kind::LoadDrafts,
        Kind::SaveDrafts,
        Kind::Import,
        Kind::Resolve,
        Kind::Export,
        Kind::Pdf,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Kind::Submit => "submit",
            Kind::Query => "query",
            Kind::Organization => "organization",
            Kind::Lifecycle => "lifecycle",
            Kind::Search => "search",
            Kind::Fulltext => "fulltext",
            Kind::Annotations => "annotations",
            Kind::Api => "api",
            Kind::LoadSettings => "load_settings",
            Kind::SaveSettings => "save_settings",
            Kind::LoadSession => "load_session",
            Kind::SaveSession => "save_session",
            Kind::LoadDrafts => "load_drafts",
            Kind::SaveDrafts => "save_drafts",
            Kind::Import => "import",
            Kind::Resolve => "resolve",
            Kind::Export => "export",
            Kind::Pdf => "pdf",
        }
    }
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }
}

/// What the wrapped client and the frame hook report to the scene driver.
#[derive(Debug, Default)]
pub struct Activity {
    in_flight: AtomicUsize,
    /// Bumped for every reply processed and every frame drawn.
    events: AtomicU64,
    held: Mutex<Vec<Kind>>,
}

impl Activity {
    pub fn in_flight(&self) -> usize {
        self.in_flight.load(Ordering::Acquire)
    }
    pub fn events(&self) -> u64 {
        self.events.load(Ordering::Acquire)
    }
    pub fn note(&self) {
        self.events.fetch_add(1, Ordering::AcqRel);
    }
    pub fn hold(&self, kind: Kind) {
        if let Ok(mut held) = self.held.lock()
            && !held.contains(&kind)
        {
            held.push(kind);
        }
    }
    fn holds(&self, kind: Kind) -> bool {
        self.held.lock().is_ok_and(|h| h.contains(&kind))
    }
}

/// Decrements the in-flight count when the reply has been delivered, or when the completion
/// is dropped without being called (a refused submit).
struct InFlight(Arc<Activity>);
impl InFlight {
    fn new(activity: &Arc<Activity>) -> Self {
        activity.in_flight.fetch_add(1, Ordering::AcqRel);
        Self(activity.clone())
    }
}
impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.in_flight.fetch_sub(1, Ordering::AcqRel);
        self.0.note();
    }
}

/// The library client of a scene run: forwards every request unchanged and counts it until
/// its reply has been handed to the app. A held kind is never sent and never answered.
pub struct Tracked {
    inner: Arc<dyn LibraryClient>,
    activity: Arc<Activity>,
}

impl Tracked {
    pub fn new(inner: Arc<dyn LibraryClient>, activity: Arc<Activity>) -> Self {
        Self { inner, activity }
    }
    /// `None`: the request is held (its completion is kept alive forever, so the app keeps
    /// waiting and never sees an error).
    fn track<T: Send + 'static>(&self, kind: Kind, complete: Reply<T>) -> Option<Reply<T>> {
        if self.activity.holds(kind) {
            std::mem::forget(complete);
            return None;
        }
        let guard = InFlight::new(&self.activity);
        Some(Box::new(move |result| {
            complete(result);
            drop(guard);
        }))
    }
}

macro_rules! forward {
    ($self:ident, $kind:expr, $complete:ident, $call:expr) => {
        match $self.track($kind, $complete) {
            Some($complete) => $call,
            None => Ok(()),
        }
    };
}

// Every method of `LibraryClient` is forwarded: a missing one would answer Unavailable from
// the trait's default (`tracked_client_forwards_every_request_kind` checks them all).
impl LibraryClient for Tracked {
    fn submit(&self, request: LibraryRequest, complete: Completion) -> Result<(), ServiceError> {
        forward!(
            self,
            Kind::Submit,
            complete,
            self.inner.submit(request, complete)
        )
    }
    fn query(
        &self,
        query: cm_protocol::library_query::LibraryQuery,
        complete: Reply<cm_protocol::library_query::LibraryPage>,
    ) -> Result<(), ServiceError> {
        forward!(
            self,
            Kind::Query,
            complete,
            self.inner.query(query, complete)
        )
    }
    fn organization(
        &self,
        request: cm_protocol::organization::OrganizationRequest,
        complete: Reply<cm_protocol::organization::Organization>,
    ) -> Result<(), ServiceError> {
        forward!(
            self,
            Kind::Organization,
            complete,
            self.inner.organization(request, complete)
        )
    }
    fn lifecycle(
        &self,
        paper: cm_protocol::domain::PaperId,
        deleted: bool,
        complete: Reply<cm_protocol::domain::Paper>,
    ) -> Result<(), ServiceError> {
        forward!(
            self,
            Kind::Lifecycle,
            complete,
            self.inner.lifecycle(paper, deleted, complete)
        )
    }
    fn search(
        &self,
        request: cm_protocol::search::SearchRequest,
        complete: Reply<cm_protocol::search::SearchReply>,
    ) -> Result<(), ServiceError> {
        forward!(
            self,
            Kind::Search,
            complete,
            self.inner.search(request, complete)
        )
    }
    fn fulltext(
        &self,
        request: cm_protocol::search::FulltextRequest,
        complete: Reply<cm_protocol::search::FulltextReply>,
    ) -> Result<(), ServiceError> {
        forward!(
            self,
            Kind::Fulltext,
            complete,
            self.inner.fulltext(request, complete)
        )
    }
    fn annotations(
        &self,
        request: cm_protocol::annotations::AnnotationRequest,
        complete: Reply<cm_protocol::annotations::AnnotationReply>,
    ) -> Result<(), ServiceError> {
        forward!(
            self,
            Kind::Annotations,
            complete,
            self.inner.annotations(request, complete)
        )
    }
    fn api(
        &self,
        command: cm_protocol::api::ApiCommand,
        complete: Reply<cm_protocol::api::ApiReply>,
    ) -> Result<(), ServiceError> {
        forward!(self, Kind::Api, complete, self.inner.api(command, complete))
    }
    fn load_settings(
        &self,
        complete: Reply<cm_protocol::settings::SettingsLoaded>,
    ) -> Result<(), ServiceError> {
        forward!(
            self,
            Kind::LoadSettings,
            complete,
            self.inner.load_settings(complete)
        )
    }
    fn save_settings(
        &self,
        settings: cm_protocol::settings::Settings,
        complete: Reply<()>,
    ) -> Result<(), ServiceError> {
        forward!(
            self,
            Kind::SaveSettings,
            complete,
            self.inner.save_settings(settings, complete)
        )
    }
    fn load_session(&self, complete: Reply<Option<String>>) -> Result<(), ServiceError> {
        forward!(
            self,
            Kind::LoadSession,
            complete,
            self.inner.load_session(complete)
        )
    }
    fn save_session(&self, session: String, complete: Reply<()>) -> Result<(), ServiceError> {
        forward!(
            self,
            Kind::SaveSession,
            complete,
            self.inner.save_session(session, complete)
        )
    }
    fn load_drafts(&self, complete: Reply<Option<String>>) -> Result<(), ServiceError> {
        forward!(
            self,
            Kind::LoadDrafts,
            complete,
            self.inner.load_drafts(complete)
        )
    }
    fn save_drafts(&self, drafts: String, complete: Reply<()>) -> Result<(), ServiceError> {
        forward!(
            self,
            Kind::SaveDrafts,
            complete,
            self.inner.save_drafts(drafts, complete)
        )
    }
    fn import(
        &self,
        request: cm_protocol::exchange::ImportRequestUi,
        complete: Reply<cm_protocol::exchange::ImportReply>,
    ) -> Result<(), ServiceError> {
        forward!(
            self,
            Kind::Import,
            complete,
            self.inner.import(request, complete)
        )
    }
    fn resolve(
        &self,
        doi: String,
        cancel: cm_protocol::exchange::Cancellation,
        complete: Reply<cm_protocol::exchange::MetadataResolution>,
    ) -> Result<(), ServiceError> {
        forward!(
            self,
            Kind::Resolve,
            complete,
            self.inner.resolve(doi, cancel, complete)
        )
    }
    fn export(
        &self,
        request: cm_protocol::exchange::ExportRequest,
        complete: Reply<cm_protocol::exchange::Exported>,
    ) -> Result<(), ServiceError> {
        forward!(
            self,
            Kind::Export,
            complete,
            self.inner.export(request, complete)
        )
    }
    fn pdf(
        &self,
        request: cm_protocol::attachments::PdfRequest,
        progress: cm_protocol::attachments::PdfProgress,
        complete: Reply<cm_protocol::attachments::PdfReply>,
    ) -> Result<(), ServiceError> {
        forward!(
            self,
            Kind::Pdf,
            complete,
            self.inner.pdf(request, progress, complete)
        )
    }
}

/// When the app counts as settled: nothing in flight and no new activity (reply processed,
/// frame drawn) for [`QUIET_TICKS`] consecutive ticks. Framework-free so it is unit-tested.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Settle {
    last_events: Option<u64>,
    quiet: u32,
    waited: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settled {
    Yes,
    NotYet,
    /// [`SETTLE_LIMIT_TICKS`] passed without settling.
    TimedOut,
}

impl Settle {
    pub fn tick(&mut self, in_flight: usize, events: u64) -> Settled {
        self.waited += 1;
        let changed = self.last_events != Some(events);
        self.last_events = Some(events);
        if in_flight > 0 || changed {
            self.quiet = 0;
        } else {
            self.quiet += 1;
        }
        if self.quiet >= QUIET_TICKS {
            Settled::Yes
        } else if self.waited >= SETTLE_LIMIT_TICKS {
            Settled::TimedOut
        } else {
            Settled::NotYet
        }
    }
    /// Start counting again for the next step.
    pub fn restart(&mut self) {
        *self = Self::default();
    }
}

/// The scene of this run, read once from [`ENV`].
pub struct Run {
    pub scene: Scene,
    pub activity: Arc<Activity>,
}

static RUN: OnceLock<Option<Run>> = OnceLock::new();

/// Reads [`ENV`] once. A scene file that cannot be read or parsed is reported and the
/// process exits with status 2: a capture must never fall back to a normal run.
pub fn init_from_env() -> Option<&'static Run> {
    RUN.get_or_init(|| {
        let path = match scene_path(std::env::var_os(ENV).as_deref()) {
            Ok(Some(path)) => path,
            Ok(None) => return None,
            Err(message) => fail(&message),
        };
        let scene = std::fs::read_to_string(&path)
            .map_err(|e| format!("{ENV}: cannot read {}: {e}", path.display()))
            .and_then(|text| Scene::parse(&text).map_err(|e| format!("{ENV}: {e}")))
            .unwrap_or_else(|message| fail(&message));
        eprintln!(
            "{ENV}: capture mode, {} steps, window {}x{}",
            scene.steps.len(),
            scene.window.width,
            scene.window.height
        );
        Some(Run {
            scene,
            activity: Arc::default(),
        })
    })
    .as_ref()
}

fn fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(2);
}

fn scene_path(value: Option<&std::ffi::OsStr>) -> Result<Option<PathBuf>, String> {
    match value {
        None => Ok(None),
        Some(v) if v.is_empty() => Ok(None),
        Some(v) => {
            let path = PathBuf::from(v);
            if path.is_absolute() {
                Ok(Some(path))
            } else {
                Err(format!("{ENV} must be an absolute path"))
            }
        }
    }
}

/// The scene of this run, if capture mode is on.
#[inline]
pub fn run() -> Option<&'static Run> {
    RUN.get().and_then(Option::as_ref)
}

#[inline]
pub fn active() -> bool {
    run().is_some()
}

/// A frame was drawn or a reply processed (capture mode only).
#[inline]
pub fn note_activity() {
    if let Some(run) = run() {
        run.activity.note();
    }
}

/// The ready file's text: `"ready"` or the error that stopped the scene.
pub fn outcome_json(steps: usize, error: Option<&str>) -> String {
    let value = match error {
        None => serde_json::json!({"schema": SCHEMA, "status": "ready", "steps": steps}),
        Some(e) => {
            serde_json::json!({"schema": SCHEMA, "status": "error", "steps": steps, "error": e})
        }
    };
    format!("{value}\n")
}

/// Temp file and rename, so the harness never reads a partial file.
pub fn write_ready(path: &Path, text: &str) -> std::io::Result<()> {
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn scene(steps: &str) -> String {
        format!(
            r#"{{"schema":"{SCHEMA}","window":{{"width":1320,"height":860}},"ready_file":"/tmp/x/ready","steps":{steps}}}"#
        )
    }

    #[test]
    fn scenes_parse_every_step_kind_and_reject_bad_input() {
        let parsed = Scene::parse(&scene(
            r#"[{"key":"down"},{"type":"LiFePO₄ 電池"},{"paste":"@article{a,\ntitle={T}}"},
                {"command":"paper.open_pdf"},
                {"navigate":{"collection":"Reading list"}},{"navigate":"trash"},{"hold":"query"}]"#,
        ))
        .unwrap();
        assert_eq!(
            parsed.steps,
            vec![
                Step::Key("down".into()),
                Step::Type("LiFePO₄ 電池".into()),
                Step::Paste("@article{a,\ntitle={T}}".into()),
                Step::Command("paper.open_pdf".into()),
                Step::Navigate(Destination::Collection("Reading list".into())),
                Step::Navigate(Destination::Trash),
                Step::Hold("query".into()),
            ]
        );
        assert_eq!(
            parsed.window,
            WindowSize {
                width: 1320,
                height: 860
            }
        );
        for bad in [
            scene(r#"[{"hold":"everything"}]"#),
            scene(r#"[{"key":" "}]"#),
            scene(r#"[{"type":""}]"#),
            scene(r#"[{"click":[1,2]}]"#),
            scene("[]").replace("1320", "320"),
            scene("[]").replace("/tmp/x/ready", "ready"),
            scene("[]").replace(SCHEMA, "cm-visual-scene/0"),
            scene("[]").replace("\"steps\"", "\"extra\":1,\"steps\""),
        ] {
            assert!(Scene::parse(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn capture_mode_needs_an_absolute_scene_path() {
        assert_eq!(scene_path(None), Ok(None));
        assert_eq!(scene_path(Some("".as_ref())), Ok(None));
        assert!(scene_path(Some("scene.json".as_ref())).is_err());
        assert_eq!(
            scene_path(Some("/tmp/scene.json".as_ref())),
            Ok(Some(PathBuf::from("/tmp/scene.json")))
        );
        // Never set in the test process: every hook is a no-op.
        assert!(!active());
        note_activity();
    }

    #[test]
    fn settles_only_after_a_quiet_period_with_nothing_in_flight() {
        let mut s = Settle::default();
        // The first tick only records the event count.
        assert_eq!(s.tick(0, 5), Settled::NotYet);
        for _ in 1..QUIET_TICKS {
            assert_eq!(s.tick(0, 5), Settled::NotYet);
        }
        assert_eq!(s.tick(0, 5), Settled::Yes);
        // A reply in flight, then a new event, each restart the quiet period.
        s.restart();
        for _ in 0..QUIET_TICKS * 2 {
            assert_eq!(s.tick(1, 5), Settled::NotYet);
        }
        for _ in 0..QUIET_TICKS - 1 {
            assert_eq!(s.tick(0, 5), Settled::NotYet);
        }
        assert_eq!(s.tick(0, 6), Settled::NotYet);
        for _ in 0..QUIET_TICKS - 1 {
            assert_eq!(s.tick(0, 6), Settled::NotYet);
        }
        assert_eq!(s.tick(0, 6), Settled::Yes);
        // Never quiet: times out.
        s.restart();
        let mut last = Settled::NotYet;
        for i in 0..SETTLE_LIMIT_TICKS {
            last = s.tick(0, u64::from(i));
        }
        assert_eq!(last, Settled::TimedOut);
    }

    #[test]
    fn ready_file_reports_success_or_the_error() {
        let ok: serde_json::Value = serde_json::from_str(&outcome_json(3, None)).unwrap();
        assert_eq!(ok["status"], "ready");
        assert_eq!(ok["steps"], 3);
        let err: serde_json::Value =
            serde_json::from_str(&outcome_json(1, Some("Edit Paper — Select a paper first")))
                .unwrap();
        assert_eq!(err["status"], "error");
        assert_eq!(err["error"], "Edit Paper — Select a paper first");
        let dir = std::env::temp_dir().join(format!("cm-visual-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ready = dir.join("ready");
        write_ready(&ready, "x").unwrap();
        assert_eq!(std::fs::read_to_string(&ready).unwrap(), "x");
        assert!(!ready.with_extension("tmp").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Answers every request at once with Unavailable and records which method was called.
    struct Echo(Mutex<Vec<&'static str>>);
    impl Echo {
        fn record(&self, name: &'static str) {
            self.0.lock().unwrap().push(name);
        }
    }
    macro_rules! echo {
        ($self:ident, $name:literal, $complete:ident) => {{
            $self.record($name);
            $complete(Err(ServiceError::Unavailable));
            Ok(())
        }};
    }
    impl LibraryClient for Echo {
        fn submit(&self, _: LibraryRequest, c: Completion) -> Result<(), ServiceError> {
            echo!(self, "submit", c)
        }
        fn query(
            &self,
            _: cm_protocol::library_query::LibraryQuery,
            c: Reply<cm_protocol::library_query::LibraryPage>,
        ) -> Result<(), ServiceError> {
            echo!(self, "query", c)
        }
        fn organization(
            &self,
            _: cm_protocol::organization::OrganizationRequest,
            c: Reply<cm_protocol::organization::Organization>,
        ) -> Result<(), ServiceError> {
            echo!(self, "organization", c)
        }
        fn lifecycle(
            &self,
            _: cm_protocol::domain::PaperId,
            _: bool,
            c: Reply<cm_protocol::domain::Paper>,
        ) -> Result<(), ServiceError> {
            echo!(self, "lifecycle", c)
        }
        fn search(
            &self,
            _: cm_protocol::search::SearchRequest,
            c: Reply<cm_protocol::search::SearchReply>,
        ) -> Result<(), ServiceError> {
            echo!(self, "search", c)
        }
        fn fulltext(
            &self,
            _: cm_protocol::search::FulltextRequest,
            c: Reply<cm_protocol::search::FulltextReply>,
        ) -> Result<(), ServiceError> {
            echo!(self, "fulltext", c)
        }
        fn annotations(
            &self,
            _: cm_protocol::annotations::AnnotationRequest,
            c: Reply<cm_protocol::annotations::AnnotationReply>,
        ) -> Result<(), ServiceError> {
            echo!(self, "annotations", c)
        }
        fn api(
            &self,
            _: cm_protocol::api::ApiCommand,
            c: Reply<cm_protocol::api::ApiReply>,
        ) -> Result<(), ServiceError> {
            echo!(self, "api", c)
        }
        fn load_settings(
            &self,
            c: Reply<cm_protocol::settings::SettingsLoaded>,
        ) -> Result<(), ServiceError> {
            echo!(self, "load_settings", c)
        }
        fn save_settings(
            &self,
            _: cm_protocol::settings::Settings,
            c: Reply<()>,
        ) -> Result<(), ServiceError> {
            echo!(self, "save_settings", c)
        }
        fn load_session(&self, c: Reply<Option<String>>) -> Result<(), ServiceError> {
            echo!(self, "load_session", c)
        }
        fn save_session(&self, _: String, c: Reply<()>) -> Result<(), ServiceError> {
            echo!(self, "save_session", c)
        }
        fn load_drafts(&self, c: Reply<Option<String>>) -> Result<(), ServiceError> {
            echo!(self, "load_drafts", c)
        }
        fn save_drafts(&self, _: String, c: Reply<()>) -> Result<(), ServiceError> {
            echo!(self, "save_drafts", c)
        }
        fn import(
            &self,
            _: cm_protocol::exchange::ImportRequestUi,
            c: Reply<cm_protocol::exchange::ImportReply>,
        ) -> Result<(), ServiceError> {
            echo!(self, "import", c)
        }
        fn resolve(
            &self,
            _: String,
            _: cm_protocol::exchange::Cancellation,
            c: Reply<cm_protocol::exchange::MetadataResolution>,
        ) -> Result<(), ServiceError> {
            echo!(self, "resolve", c)
        }
        fn export(
            &self,
            _: cm_protocol::exchange::ExportRequest,
            c: Reply<cm_protocol::exchange::Exported>,
        ) -> Result<(), ServiceError> {
            echo!(self, "export", c)
        }
        fn pdf(
            &self,
            _: cm_protocol::attachments::PdfRequest,
            _: cm_protocol::attachments::PdfProgress,
            c: Reply<cm_protocol::attachments::PdfReply>,
        ) -> Result<(), ServiceError> {
            echo!(self, "pdf", c)
        }
    }

    /// Calls every `LibraryClient` method once; each completion reports on `tx`.
    fn call_every_method(client: &dyn LibraryClient, tx: &mpsc::Sender<&'static str>) {
        macro_rules! reply {
            ($name:literal) => {{
                let tx = tx.clone();
                Box::new(move |_| {
                    let _ = tx.send($name);
                })
            }};
        }
        let paper = cm_protocol::domain::PaperId(uuid::Uuid::nil());
        let _ = client.submit(LibraryRequest::Get(paper), reply!("submit"));
        let _ = client.query(Default::default(), reply!("query"));
        let _ = client.organization(
            cm_protocol::organization::OrganizationRequest::List,
            reply!("organization"),
        );
        let _ = client.lifecycle(paper, true, reply!("lifecycle"));
        let _ = client.search(
            serde_json::from_value(serde_json::json!({"query": "x"})).unwrap(),
            reply!("search"),
        );
        let _ = client.fulltext(
            cm_protocol::search::FulltextRequest::Status(paper),
            reply!("fulltext"),
        );
        let _ = client.annotations(
            cm_protocol::annotations::AnnotationRequest::ForPaper(paper),
            reply!("annotations"),
        );
        let _ = client.api(cm_protocol::api::ApiCommand::Overview, reply!("api"));
        let _ = client.load_settings(reply!("load_settings"));
        let _ = client.save_settings(Default::default(), reply!("save_settings"));
        let _ = client.load_session(reply!("load_session"));
        let _ = client.save_session(String::new(), reply!("save_session"));
        let _ = client.load_drafts(reply!("load_drafts"));
        let _ = client.save_drafts(String::new(), reply!("save_drafts"));
        let _ = client.import(
            cm_protocol::exchange::ImportRequestUi::Cancel(cm_protocol::import::PreviewId(
                String::new(),
            )),
            reply!("import"),
        );
        let _ = client.resolve(String::new(), Default::default(), reply!("resolve"));
        let _ = client.export(
            cm_protocol::exchange::ExportRequest {
                selection: cm_protocol::exchange::ExportSelection::All,
                format: cm_protocol::exchange::Format::Bibtex,
                path: PathBuf::new(),
            },
            reply!("export"),
        );
        let _ = client.pdf(
            cm_protocol::attachments::PdfRequest::List(paper),
            Box::new(|_| {}),
            reply!("pdf"),
        );
    }

    #[test]
    fn tracked_client_forwards_every_request_kind() {
        let echo = Arc::new(Echo(Mutex::default()));
        let activity = Arc::new(Activity::default());
        let tracked = Tracked::new(echo.clone(), activity.clone());
        let (tx, rx) = mpsc::channel();
        call_every_method(&tracked, &tx);
        let names: Vec<_> = Kind::ALL.iter().map(|k| k.name()).collect();
        assert_eq!(
            *echo.0.lock().unwrap(),
            names,
            "every method reaches the client"
        );
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            names,
            "and every reply the app"
        );
        assert_eq!(activity.in_flight(), 0);
        assert_eq!(activity.events(), Kind::ALL.len() as u64);
    }

    #[test]
    fn requests_stay_in_flight_until_answered_and_held_kinds_never_answer() {
        /// Keeps every completion; the test answers them.
        struct Later(Mutex<Vec<Reply<cm_protocol::library_query::LibraryPage>>>);
        impl LibraryClient for Later {
            fn submit(&self, _: LibraryRequest, _: Completion) -> Result<(), ServiceError> {
                Err(ServiceError::Unavailable)
            }
            fn query(
                &self,
                _: cm_protocol::library_query::LibraryQuery,
                c: Reply<cm_protocol::library_query::LibraryPage>,
            ) -> Result<(), ServiceError> {
                self.0.lock().unwrap().push(c);
                Ok(())
            }
        }
        let later = Arc::new(Later(Mutex::default()));
        let activity = Arc::new(Activity::default());
        let tracked = Tracked::new(later.clone(), activity.clone());
        let (tx, rx) = mpsc::channel();
        let send = |tx: &mpsc::Sender<u8>, n| {
            let tx = tx.clone();
            Box::new(move |_| {
                let _ = tx.send(n);
            })
        };
        tracked.query(Default::default(), send(&tx, 1)).unwrap();
        tracked.query(Default::default(), send(&tx, 2)).unwrap();
        assert_eq!(activity.in_flight(), 2);
        // A refused submit drops its completion: no longer in flight.
        assert!(
            tracked
                .submit(LibraryRequest::List(Default::default()), Box::new(|_| {}))
                .is_err()
        );
        assert_eq!(activity.in_flight(), 2);
        let first = later.0.lock().unwrap().remove(0);
        first(Err(ServiceError::Unavailable));
        assert_eq!(activity.in_flight(), 1);
        assert_eq!(rx.try_recv(), Ok(1));
        activity.hold(Kind::Query);
        tracked.query(Default::default(), send(&tx, 3)).unwrap();
        assert_eq!(later.0.lock().unwrap().len(), 1, "a held query is not sent");
        assert_eq!(activity.in_flight(), 1, "nor waited for");
        assert!(rx.try_recv().is_err(), "nor answered");
        let second = later.0.lock().unwrap().remove(0);
        second(Err(ServiceError::Unavailable));
        assert_eq!((activity.in_flight(), rx.try_recv()), (0, Ok(2)));
    }

    /// The harness's settings file is a complete, valid settings file: the defaults with only
    /// the theme and density pinned (the harness sets both per scene).
    #[test]
    fn harness_settings_are_the_defaults_with_a_pinned_theme_and_density() {
        use cm_protocol::settings::{Density, Settings, ThemeMode};
        let text = include_str!("../../../scripts/visual/settings.json");
        let settings: Settings = serde_json::from_str(text).unwrap();
        assert!(settings.valid());
        assert_eq!(
            (settings.theme, settings.density),
            (ThemeMode::Light, Density::Comfortable)
        );
        let expected = Settings {
            theme: ThemeMode::Light,
            density: Density::Comfortable,
            ..Settings::default()
        };
        assert_eq!(settings, expected);
    }

    /// Every step of the harness's scenes is a valid step, and every command it names is a
    /// registered command (a renamed command fails here, not as a timed-out capture).
    #[test]
    fn harness_scenes_use_valid_steps_and_registered_commands() {
        let spec: serde_json::Value =
            serde_json::from_str(include_str!("../../../scripts/visual/scenes.json")).unwrap();
        let registry = crate::commands::CommandRegistry::m1();
        let scenes = spec["scenes"].as_array().unwrap();
        assert!(!scenes.is_empty());
        for scene in scenes {
            let steps: Vec<Step> = serde_json::from_value(scene["steps"].clone())
                .unwrap_or_else(|e| panic!("{}: {e}", scene["name"]));
            for step in &steps {
                match step {
                    Step::Command(id) => assert!(registry.get(id).is_some(), "unknown {id}"),
                    #[cfg(feature = "native-gpui")]
                    Step::Key(keys) => {
                        let keys: &'static str = keys.clone().leak();
                        assert!(gpui::Keystroke::parse(keys).is_ok(), "{keys}");
                    }
                    Step::Hold(kind) => assert!(Kind::from_name(kind).is_some(), "{kind}"),
                    _ => {}
                }
            }
        }
    }
}
