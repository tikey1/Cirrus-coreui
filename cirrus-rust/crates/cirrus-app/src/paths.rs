//! Filesystem layout. Mirrors what the .NET build used (%LOCALAPPDATA%\Cirrus).

use std::path::PathBuf;

pub const APP_NAME: &str = "Cirrus";

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(APP_NAME);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn cache_dir() -> PathBuf {
    let dir = data_dir().join("Cache");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn audio_dir() -> PathBuf {
    let dir = cache_dir().join("audio");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn session_file() -> PathBuf {
    data_dir().join("session.json")
}

pub fn settings_file() -> PathBuf {
    data_dir().join("settings.json")
}

pub fn log_file() -> PathBuf {
    data_dir().join("cirrus.log")
}

/// Directory holding `cirrus.uix`, `lang/` and `assets/`.
///
/// Resolution order: `<exe>/ui`, then the source tree (handy while developing
/// without packaging). Returns `None` when neither exists — the caller then
/// falls back to the `.uix` source compiled into the binary.
pub fn ui_dir() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("ui");
            if candidate.join("cirrus.uix").exists() {
                return Some(candidate);
            }
        }
    }
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("ui");
    dev.join("cirrus.uix").exists().then_some(dev)
}

/// Locates a file that may live either in `ui/` or inside the binary.
pub fn ui_asset(relative: &str) -> Option<PathBuf> {
    ui_dir()
        .map(|dir| dir.join(relative))
        .filter(|path| path.exists())
}
