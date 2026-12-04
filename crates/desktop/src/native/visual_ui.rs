//! #110 (M6-20) GPUI glue for the visual regression capture mode ([`crate::visual`]).
//! Nothing here runs unless `CM_VISUAL_SCENE` named a scene file at start-up.
use super::LibraryView;
use crate::shell::Scope;
use crate::visual::{Destination, Kind, Run, Settle, Settled, Step};
use gpui::{prelude::*, *};
use std::time::Duration;

/// Runs the scene's steps one at a time, each once the app has settled, then writes the ready
/// file. Started from `LibraryView::new` only in capture mode.
pub(super) fn start(window: &mut Window, cx: &mut Context<LibraryView>) {
    let Some(run) = crate::visual::run() else {
        return;
    };
    cx.spawn_in(window, async move |view, cx| {
        let mut settle = Settle::default();
        let mut next = 0;
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(16))
                .await;
            match settle.tick(run.activity.in_flight(), run.activity.events()) {
                Settled::NotYet => continue,
                Settled::TimedOut => {
                    let what = format!(
                        "the app did not settle before step {} ({} requests in flight)",
                        next + 1,
                        run.activity.in_flight()
                    );
                    return finish(run, next, Some(&what));
                }
                Settled::Yes => {}
            }
            let Some(step) = run.scene.steps.get(next) else {
                return finish(run, next, None);
            };
            if let Err(error) = perform(run, step, &view, cx) {
                return finish(run, next, Some(&format!("step {}: {error}", next + 1)));
            }
            next += 1;
            settle.restart();
        }
    })
    .detach();
}

fn perform(
    run: &'static Run,
    step: &'static Step,
    view: &WeakEntity<LibraryView>,
    cx: &mut AsyncWindowContext,
) -> Result<(), String> {
    match step {
        // Outside the view's update: the key reaches the view through GPUI's dispatch.
        Step::Key(keys) => {
            let keystroke =
                Keystroke::parse(keys).map_err(|e| format!("invalid key {keys:?}: {e}"))?;
            cx.update(|window, cx| {
                window.dispatch_keystroke(keystroke, cx);
            })
            .map_err(|e| e.to_string())
        }
        Step::Type(text) => cx
            .update(|window, cx| {
                for c in text.chars() {
                    let c = c.to_string();
                    window.dispatch_keystroke(
                        Keystroke {
                            modifiers: Modifiers::default(),
                            key: c.clone(),
                            key_char: Some(c),
                        },
                        cx,
                    );
                }
            })
            .map_err(|e| e.to_string()),
        Step::Paste(text) => {
            let paste = Keystroke::parse(if cfg!(target_os = "macos") {
                "cmd-v"
            } else {
                "ctrl-v"
            })
            .map_err(|e| e.to_string())?;
            cx.update(|window, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                window.dispatch_keystroke(paste, cx);
            })
            .map_err(|e| e.to_string())
        }
        Step::Command(id) => view
            .update_in(cx, |view, window, cx| {
                view.try_command(id, window, cx)
                    .map_err(|reason| format!("{id}: {}", reason.text()))
            })
            .map_err(|e| e.to_string())?,
        Step::Navigate(destination) => view
            .update(cx, |view, cx| {
                let scope = view.visual_scope(destination)?;
                view.navigate(scope, cx);
                Ok(())
            })
            .map_err(|e| e.to_string())?,
        Step::Hold(kind) => {
            let kind = Kind::from_name(kind).ok_or_else(|| format!("unknown kind {kind}"))?;
            run.activity.hold(kind);
            Ok(())
        }
    }
}

fn finish(run: &Run, steps: usize, error: Option<&str>) {
    if let Some(error) = error {
        eprintln!("{}: {error}", crate::visual::ENV);
    }
    let text = crate::visual::outcome_json(steps, error);
    if let Err(e) = crate::visual::write_ready(&run.scene.ready_file, &text) {
        eprintln!("{}: cannot write the ready file: {e}", crate::visual::ENV);
    }
}

impl LibraryView {
    /// The list a [`Destination`] names, from the organization the tree shows.
    fn visual_scope(&self, destination: &Destination) -> Result<Scope, String> {
        match destination {
            Destination::Library => Ok(Scope::Library),
            Destination::Trash => Ok(Scope::Trash),
            Destination::Collection(name) => self
                .organization
                .collections
                .iter()
                .find(|c| c.name == *name)
                .map(|c| Scope::Collection(c.id))
                .ok_or_else(|| format!("no collection named {name:?}")),
            Destination::Smart(name) => self
                .organization
                .smart_collections
                .iter()
                .find(|c| c.name == *name)
                .map(|c| Scope::Smart(c.id))
                .ok_or_else(|| format!("no smart collection named {name:?}")),
        }
    }
}
