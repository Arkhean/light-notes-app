//! Launch-at-login support.
//!
//! The OS is the source of truth: nothing is stored in the app's own settings.
//! On Windows this writes/removes an entry in the `Run` registry key, so there
//! is no background cost when the setting is off.

use auto_launch::{AutoLaunch, AutoLaunchBuilder};

// Name under which the entry is registered with the OS.
const APP_NAME: &str = "LightNotes";

fn handle() -> Result<AutoLaunch, String> {
    // The registered path is the *currently running* executable, so enable
    // this from the final (release) binary, not from `target/debug`.
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = exe.to_str().ok_or("invalid executable path")?;

    AutoLaunchBuilder::new()
        .set_app_name(APP_NAME)
        .set_app_path(path)
        .build()
        .map_err(|e| e.to_string())
}

/// Whether the app is currently registered to start with the OS.
pub fn is_enabled() -> bool {
    handle()
        .and_then(|a| a.is_enabled().map_err(|e| e.to_string()))
        .unwrap_or(false)
}

/// Register or unregister the app. Returns a printable error on failure.
pub fn set(enabled: bool) -> Result<(), String> {
    let auto = handle()?;
    let result = if enabled {
        auto.enable()
    } else {
        auto.disable()
    };
    result.map_err(|e| e.to_string())
}
