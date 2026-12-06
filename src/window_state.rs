//! Remembers the window's size, position and maximized state between runs.
//!
//! Kept in its own small file (`window.conf`, next to the settings) so it does
//! not depend on the notes settings format.

use slint::{CloseRequestResponse, ComponentHandle, LogicalSize, PhysicalPosition, Window};

use crate::MainWindow;
use crate::model::key_values;
use crate::paths::window_file;

#[derive(Default, Debug, PartialEq)]
struct State {
    /// Logical size: independent of the screen's scaling factor.
    size: Option<(f32, f32)>,
    /// Physical position of the window's top-left corner.
    pos: Option<(i32, i32)>,
    maximized: bool,
}

fn parse(text: &str) -> State {
    let mut state = State::default();
    let (mut w, mut h, mut x, mut y) = (None, None, None, None);
    for (key, value) in key_values(text) {
        match key {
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

fn format(state: &State) -> String {
    let mut out = String::new();
    if let Some((w, h)) = state.size {
        out += &format!("width={w}\nheight={h}\n");
    }
    if let Some((x, y)) = state.pos {
        out += &format!("x={x}\ny={y}\n");
    }
    out += &format!("maximized={}\n", state.maximized);
    out
}

fn load() -> State {
    std::fs::read_to_string(window_file())
        .map(|text| parse(&text))
        .unwrap_or_default()
}

fn save(state: &State) {
    let path = window_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, format(state));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_or_unreadable_text_gives_the_default_state() {
        assert_eq!(parse(""), State::default());
        assert_eq!(parse("garbage\nwidth=abc\n"), State::default());
    }

    #[test]
    fn state_round_trip() {
        let state = State {
            size: Some((1024.5, 768.0)),
            pos: Some((-1920, 40)), // a monitor to the left of the main one
            maximized: true,
        };
        assert_eq!(parse(&format(&state)), state);
        assert_eq!(parse(&format(&State::default())), State::default());
    }

    #[test]
    fn size_needs_both_values_and_a_sensible_minimum() {
        assert_eq!(parse("width=800\n").size, None);
        assert_eq!(parse("width=800\nheight=50\n").size, None);
        assert_eq!(parse("width=800\nheight=600\n").size, Some((800.0, 600.0)));
    }

    #[test]
    fn position_needs_both_values_and_ignores_minimized_windows() {
        assert_eq!(parse("x=10\n").pos, None);
        assert_eq!(parse("x=-32000\ny=-32000\n").pos, None);
        assert_eq!(parse("x=0\ny=0\n").pos, Some((0, 0)));
    }

    #[test]
    fn only_true_means_maximized() {
        assert!(parse("maximized=true\n").maximized);
        assert!(!parse("maximized=false\n").maximized);
        assert!(!parse("maximized=yes\n").maximized);
    }
}
