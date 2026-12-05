//! Locations of the settings and notes files on disk.

use std::path::{Path, PathBuf};

/// Default folder: contains settings (always) and notes (as long as no other
/// folder is chosen).
pub fn base_dir() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    };
    base.unwrap_or_else(|| PathBuf::from("."))
        .join("notes-slint")
}

pub fn settings_file() -> PathBuf {
    base_dir().join("settings.conf")
}

pub fn window_file() -> PathBuf {
    base_dir().join("window.conf")
}

pub fn notes_file(dir: &Path) -> PathBuf {
    dir.join("notes.dat")
}
