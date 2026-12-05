//! Remembers the window's size, position and maximized state between runs.
//!
//! Kept in its own small file (`window.conf`, next to the settings) so it does
//! not depend on the notes settings format.

use slint::{CloseRequestResponse, ComponentHandle, LogicalSize, PhysicalPosition, Window};

use crate::MainWindow;
use crate::paths::window_file;

#[derive(Default)]
struct State {
    /// Logical size: independent of the screen's scaling factor.
    size: Option<(f32, f32)>,
    /// Physical position of the window's top-left corner.
    pos: Option<(i32, i32)>,
    maximized: bool,
}

fn load() -> State {
    let mut state = State::default();
    let Ok(text) = std::fs::read_to_string(window_file()) else {
        return state;
    };

    let (mut w, mut h, mut x, mut y) = (None, None, None, None);
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "width" => w = value.parse::<f32>().ok(),
            "height" => h = value.parse::<f32>().ok(),
            "x" => x = value.parse::<i32>().ok(),
            "y" => y = value.parse::<i32>().ok(),
            "maximized" => state.maximized = value == "true",
            _ => {}
        }
    }

    state.size = w.zip(h).filter(|&(w, h)| w >= 100.0 && h >= 100.0);
    // Windows reports about (-32000, -32000) for a minimized window: ignore it.
    state.pos = x.zip(y).filter(|&(x, y)| x > -30_000 && y > -30_000);
    state
}

fn save(state: &State) {
    let mut out = String::new();
    if let Some((w, h)) = state.size {
        out += &format!("width={w}\nheight={h}\n");
    }
    if let Some((x, y)) = state.pos {
        out += &format!("x={x}\ny={y}\n");
    }
    out += &format!("maximized={}\n", state.maximized);

    let path = window_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, out);
}

fn restore(window: &Window) {
    let state = load();
    if let Some((w, h)) = state.size {
        window.set_size(LogicalSize::new(w, h));
    }
    if let Some((x, y)) = state.pos {
        window.set_position(PhysicalPosition::new(x, y));
    }
    if state.maximized {
        window.set_maximized(true);
    }
}

/// Reads the current geometry; must be called while the window is still visible.
fn capture(window: &Window) {
    if window.is_minimized() {
        return;
    }
    let mut state = load();
    state.maximized = window.is_maximized();
    // When maximized, keep the previous "normal" geometry so that un-maximizing
    // after the next launch brings back a sensible window.
    if !state.maximized {
        let size = window.size().to_logical(window.scale_factor());
        let pos = window.position();
        state.size = Some((size.width, size.height));
        state.pos = Some((pos.x, pos.y));
    }
    save(&state);
}

/// Restores the previous window geometry now and saves it when the window is closed.
pub fn install(ui: &MainWindow) {
    restore(ui.window());

    let weak = ui.as_weak();
    ui.window().on_close_requested(move || {
        if let Some(ui) = weak.upgrade() {
            capture(ui.window());
        }
        CloseRequestResponse::HideWindow
    });
}
