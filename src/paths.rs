//! Locations of the settings and notes files on disk.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The OS folder for per-user application data, given a way to read
/// environment variables (injected so the logic can be tested).
fn data_home(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if cfg!(windows) {
        var("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        var("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| var("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    }
}

/// Default folder: contains settings (always) and notes (as long as no other
/// folder is chosen).
pub fn base_dir() -> PathBuf {
    data_home(|name| std::env::var_os(name))
        .unwrap_or_else(|| PathBuf::from("."))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            vars.iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[test]
    fn no_environment_means_no_data_home() {
        assert_eq!(data_home(env(&[])), None);
    }

    #[cfg(windows)]
    #[test]
    fn data_home_is_appdata_on_windows() {
        let home = data_home(env(&[("APPDATA", "C:\\Users\\me\\AppData\\Roaming")]));
        assert_eq!(home, Some(PathBuf::from("C:\\Users\\me\\AppData\\Roaming")));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn data_home_is_application_support_on_macos() {
        let home = data_home(env(&[("HOME", "/Users/me")]));
        assert_eq!(
            home,
            Some(PathBuf::from("/Users/me/Library/Application Support"))
        );
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn data_home_follows_xdg_on_linux() {
        let xdg = data_home(env(&[("XDG_DATA_HOME", "/x"), ("HOME", "/h")]));
        assert_eq!(xdg, Some(PathBuf::from("/x")));

        // An empty XDG_DATA_HOME is ignored.
        let empty = data_home(env(&[("XDG_DATA_HOME", ""), ("HOME", "/h")]));
        assert_eq!(empty, Some(PathBuf::from("/h/.local/share")));

        let home_only = data_home(env(&[("HOME", "/h")]));
        assert_eq!(home_only, Some(PathBuf::from("/h/.local/share")));
    }

    #[test]
    fn files_live_in_the_expected_folders() {
        let base = base_dir();
        assert!(base.ends_with("notes-slint"));
        assert_eq!(settings_file(), base.join("settings.conf"));
        assert_eq!(window_file(), base.join("window.conf"));
        assert_eq!(
            notes_file(Path::new("some/dir")),
            Path::new("some/dir").join("notes.dat")
        );
    }
}
