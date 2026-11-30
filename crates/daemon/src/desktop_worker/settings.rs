use super::files::{invalid, safe};
use cm_protocol::{library::ServiceError, settings::*};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};
fn private(path: &Path) -> Result<(), ServiceError> {
    safe(path, true)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let m = fs::symlink_metadata(path).map_err(|e| invalid(e.to_string()))?;
        if m.mode() & 0o7777 != 0o600 || m.uid() != rustix::process::geteuid().as_raw() {
            return Err(invalid("Settings must be an owned private 0600 file"));
        }
    }
    Ok(())
}
pub(super) fn load(path: &Path) -> Result<SettingsLoaded, ServiceError> {
    safe(
        path.parent()
            .ok_or_else(|| invalid("Settings require a private directory"))?,
        false,
    )?;
    let result = (|| {
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
            Err(e) => return Err(invalid(e.to_string())),
            Ok(_) => (),
        }
        private(path)?;
        let mut bytes = Vec::new();
        File::open(path)
            .map_err(|e| invalid(e.to_string()))?
            .take(16385)
            .read_to_end(&mut bytes)
            .map_err(|e| invalid(e.to_string()))?;
        if bytes.len() > 16384 {
            return Err(invalid("Settings exceed 16 KiB"));
        }
        let mut settings: Settings = serde_json::from_slice(&bytes)
            .map_err(|e| invalid(format!("Invalid settings: {e}")))?;
        settings.upgrade();
        if !settings.valid() {
            return Err(invalid("Invalid layout values"));
        }
        Ok(settings)
    })();
    let keymap_path = path.with_file_name("keymap.json");
    let (keymap, keymap_warning) = match load_keymap(&keymap_path) {
        Ok(bytes) => (bytes, None),
        Err(e) => (None, Some(format!("Keymap file ignored: {e}"))),
    };
    let (settings, warning) = match result {
        Ok(settings) => (settings, None),
        Err(e) => (
            Settings::default(),
            Some(format!("Using default layout: {e}")),
        ),
    };
    let warning = match (warning, keymap_warning) {
        (Some(a), Some(b)) => Some(format!("{a}; {b}")),
        (a, b) => a.or(b),
    };
    Ok(SettingsLoaded {
        settings,
        warning,
        keymap,
        keymap_path: Some(keymap_path),
    })
}
/// Same private-file rules as settings; the bytes are validated by the desktop keymap parser.
const MAX_KEYMAP_BYTES: u64 = 64 * 1024;
fn load_keymap(path: &Path) -> Result<Option<Vec<u8>>, ServiceError> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(invalid(e.to_string())),
        Ok(_) => (),
    }
    private(path).map_err(|_| {
        invalid("keymap.json must be a regular file you own with mode 0600 (chmod 600 keymap.json)")
    })?;
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|e| invalid(e.to_string()))?
        .take(MAX_KEYMAP_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| invalid(e.to_string()))?;
    if bytes.len() as u64 > MAX_KEYMAP_BYTES {
        return Err(invalid("Keymap exceeds 64 KiB"));
    }
    Ok(Some(bytes))
}
pub(super) fn save(path: &Path, settings: &Settings) -> Result<(), ServiceError> {
    if !settings.valid() {
        return Err(invalid("Invalid layout values"));
    }
    write_private(
        path,
        &serde_json::to_vec(settings).map_err(|e| invalid(e.to_string()))?,
    )
}
/// #106 `ui-session.json` beside the settings file (tabs, history, Recents, Favorites, tree
/// and pane state). Same private-file rules as the settings; the desktop validates the
/// content, so a file it cannot use only resets the window to the Library.
fn session_path(settings: &Path) -> std::path::PathBuf {
    settings.with_file_name("ui-session.json")
}
pub(super) fn load_session(settings: &Path) -> Result<Option<String>, ServiceError> {
    load_private_text(&session_path(settings), MAX_SESSION_BYTES, "Window session")
}
pub(super) fn save_session(settings: &Path, session: &str) -> Result<(), ServiceError> {
    if session.len() > MAX_SESSION_BYTES {
        return Err(invalid("Window session exceeds 256 KiB"));
    }
    write_private(&session_path(settings), session.as_bytes())
}
/// #89 `ui-drafts.json` beside the settings file (unsaved metadata edits per paper). Same
/// private-file rules as the session; the desktop validates the content and never writes
/// the library from it.
fn drafts_path(settings: &Path) -> std::path::PathBuf {
    settings.with_file_name("ui-drafts.json")
}
pub(super) fn load_drafts(settings: &Path) -> Result<Option<String>, ServiceError> {
    load_private_text(&drafts_path(settings), MAX_DRAFTS_BYTES, "Editing drafts")
}
pub(super) fn save_drafts(settings: &Path, drafts: &str) -> Result<(), ServiceError> {
    if drafts.len() > MAX_DRAFTS_BYTES {
        return Err(invalid("Editing drafts exceed 1 MiB"));
    }
    write_private(&drafts_path(settings), drafts.as_bytes())
}
/// A private UTF-8 text file of at most `max` bytes (`None` when absent). Never follows a
/// link; the directory and the file must be the owner's.
fn load_private_text(path: &Path, max: usize, what: &str) -> Result<Option<String>, ServiceError> {
    safe(
        path.parent()
            .ok_or_else(|| invalid("Settings require a private directory"))?,
        false,
    )?;
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(invalid(e.to_string())),
        Ok(_) => (),
    }
    private(path)?;
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|e| invalid(e.to_string()))?
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| invalid(e.to_string()))?;
    if bytes.len() > max {
        return Err(invalid(format!("{what} file exceeds {} KiB", max / 1024)));
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| invalid(format!("{what} file is not UTF-8 text")))
}
/// Write `bytes` to `path` atomically: private 0700 parent, existing file must be private,
/// temporary file and rename, then sync the directory.
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), ServiceError> {
    let parent = path
        .parent()
        .ok_or_else(|| invalid("Settings require a directory"))?;
    safe(parent, false)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let m = fs::metadata(parent).map_err(|e| invalid(e.to_string()))?;
        if m.mode() & 0o7777 != 0o700 || m.uid() != rustix::process::geteuid().as_raw() {
            return Err(invalid("Settings directory must be private 0700"));
        }
    }
    match fs::symlink_metadata(path) {
        Ok(_) => private(path)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(invalid(e.to_string())),
    }
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| invalid(e.to_string()))?;
    temp.write_all(bytes)
        .and_then(|()| temp.as_file().sync_all())
        .map_err(|e| invalid(e.to_string()))?;
    temp.persist(path).map_err(|e| invalid(e.to_string()))?;
    File::open(parent)
        .and_then(|f| f.sync_all())
        .map_err(|e| invalid(e.to_string()))
}
