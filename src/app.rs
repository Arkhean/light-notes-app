//! Application state and behavior: notes, editor, settings and persistence.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Duration;

use chrono::Local;
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};

use crate::bridge::{bump_focus, entry, from_kind, info, sync_lines, sync_notes, to_data, to_kind};
use crate::model::{self, Focus, Line, Settings};
use crate::notebook::{Notebook, read_notes, write_notes};
use crate::paths::{base_dir, notes_file, settings_file};
use crate::{LineData, LineKey, LineKind, MainWindow, NoteEntry, autostart};

fn now() -> i64 {
    Local::now().timestamp()
}

pub(crate) struct App {
    me: Weak<RefCell<App>>,
    ui: slint::Weak<MainWindow>,
    settings: Settings,
    /// Notes file (in the folder chosen in settings).
    path: PathBuf,
    notebook: Notebook,
    /// Content currently being edited (current note).
    lines: Vec<Line>,
    history: Rc<VecModel<NoteEntry>>,
    editor: Rc<VecModel<LineData>>,
    dirty: bool,
    save_timer: Timer,
    focus_timer: Timer,
}

impl App {
    pub(crate) fn new(ui: &MainWindow) -> Rc<RefCell<App>> {
        let settings = std::fs::read_to_string(settings_file())
            .map(|s| model::parse_settings(&s))
            .unwrap_or_default();
        let dir = settings
            .notes_dir
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_else(base_dir);
        let path = notes_file(&dir);

        let notebook = Notebook::new(read_notes(&path).unwrap_or_default(), now());

        let history = Rc::new(VecModel::<NoteEntry>::default());
        let editor = Rc::new(VecModel::<LineData>::default());
        ui.set_notes(ModelRc::from(history.clone()));
        ui.set_lines(ModelRc::from(editor.clone()));
        ui.set_editor_font_size(settings.font_size as i32);
        ui.set_notes_dir(dir.display().to_string().into());
        ui.set_autostart(autostart::is_enabled());
        // Taken from `version` in Cargo.toml at compile time.
        ui.set_app_version(env!("CARGO_PKG_VERSION").into());

        let app = Rc::new_cyclic(|me| {
            RefCell::new(App {
                me: me.clone(),
                ui: ui.as_weak(),
                settings,
                path,
                notebook,
                lines: Vec::new(),
                history,
                editor,
                dirty: false,
                save_timer: Timer::default(),
                focus_timer: Timer::default(),
            })
        });
        app.borrow_mut().load_current();
        app
    }

    /// Displays the current note in the editor, cursor at the end.
    fn load_current(&mut self) {
        self.lines = self.notebook.current_note().lines();
        self.editor
            .set_vec(self.lines.iter().map(to_data).collect::<Vec<_>>());
        self.refresh_history();
        let last = self.lines.len() - 1;
        let col = self.lines[last].text.len();
        self.request_focus(Focus { line: last, col });
    }

    /// Updates the whole history list, the selected row and the info line.
    fn refresh_history(&self) {
        sync_notes(&self.history, self.notebook.notes());
        self.refresh_selection();
    }

    /// Updates the selected row and the info line of the open note.
    fn refresh_selection(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_current(self.notebook.current() as i32);
            ui.set_info(info(self.notebook.current_note()).into());
        }
    }

    fn request_focus(&self, f: Focus) {
        let ui = self.ui.clone();
        bump_focus(&ui, Some(f));
        // A newly created line is only instantiated on the next render:
        // replay the request shortly after to ensure it reaches it.
        self.focus_timer.start(
            TimerMode::SingleShot,
            Duration::from_millis(40),
            move || bump_focus(&ui, None),
        );
    }

    // --- Notes -------------------------------------------------------------

    pub(crate) fn new_note(&mut self) {
        self.notebook.new_note(now());
        self.load_current();
    }

    pub(crate) fn select(&mut self, target: usize) {
        if self.notebook.select(target) {
            self.load_current();
        }
    }

    /// Deletes the open note and opens its neighbor (or an empty note if none remain).
    pub(crate) fn delete_note(&mut self) {
        self.notebook.delete_current(now());
        self.dirty = true;
        self.save(); // a deletion is saved immediately
        self.load_current();
    }

    /// Open note as Markdown ("# " titles, "- " bullets, no escaping).
    pub(crate) fn note_text(&self) -> String {
        model::lines_to_markdown(&self.lines)
    }

    // --- Editing -----------------------------------------------------------

    pub(crate) fn line_edited(&mut self, idx: usize, text: &str, cursor: usize) {
        let focus = model::apply_edit(&mut self.lines, idx, text, cursor);
        self.after_change(focus);
    }

    /// Returns `true` if the key was handled (and therefore shouldn't be handled by the text field).
    pub(crate) fn line_key(&mut self, idx: usize, key: LineKey, cursor: usize) -> bool {
        let focus = match key {
            LineKey::Enter => model::press_enter(&mut self.lines, idx, cursor),
            LineKey::Backspace => model::backspace_at_start(&mut self.lines, idx),
            LineKey::Delete => model::delete_at_end(&mut self.lines, idx, cursor),
            LineKey::Up => model::neighbor(&self.lines, idx, false, cursor),
            LineKey::Down => model::neighbor(&self.lines, idx, true, cursor),
            LineKey::Indent | LineKey::Outdent => {
                if model::change_indent(&mut self.lines, idx, matches!(key, LineKey::Indent)) {
                    self.after_change(None); // cursor does not move
                }
                return true; // Tab is always consumed
            }
        };
        let Some(f) = focus else { return false };
        if matches!(key, LineKey::Up | LineKey::Down) {
            self.request_focus(f); // simple movement: nothing changed in the note
        } else {
            self.after_change(Some(f));
        }
        true
    }

    /// Title / Bullet toolbar buttons: sets the kind of line `idx`, or turns it
    /// back into a normal line if it already has that kind. `col` is where the
    /// cursor goes back, since clicking a button takes the focus off the editor.
    pub(crate) fn set_line_kind(&mut self, idx: i32, kind: LineKind, col: i32) {
        let (Ok(idx), Ok(col)) = (usize::try_from(idx), usize::try_from(col)) else {
            return;
        };
        let Some(line) = self.lines.get_mut(idx) else {
            return;
        };
        let target = if to_kind(line.kind) == kind {
            LineKind::Normal
        } else {
            kind
        };
        line.kind = from_kind(target);
        if target != LineKind::Bullet {
            line.level = 0;
        }
        let col = col.min(line.text.len());
        self.after_change(Some(Focus { line: idx, col }));
    }

    fn after_change(&mut self, focus: Option<Focus>) {
        sync_lines(&self.editor, &self.lines);
        self.touch();
        if let Some(f) = focus {
            self.request_focus(f);
        }
    }

    /// Saves content into the note, updates its timestamp, and moves it to the top of the history.
    fn touch(&mut self) {
        let text = model::lines_to_text(&self.lines);
        if self.notebook.set_text(text, now()) {
            self.refresh_history();
        } else {
            // Common case while typing: only the first row changes.
            self.history
                .set_row_data(0, entry(self.notebook.current_note()));
            self.refresh_selection();
        }
        self.dirty = true;
        self.schedule_save();
    }

    // --- Settings ----------------------------------------------------------

    pub(crate) fn close_settings(&mut self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_show_settings(false);
        }
        self.load_current(); // editor is recreated: give focus back to it
    }

    pub(crate) fn set_font_size(&mut self, size: i32) {
        let size = size.clamp(model::MIN_FONT as i32, model::MAX_FONT as i32) as u32;
        self.settings.font_size = size;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_editor_font_size(size as i32);
        }
        self.save_settings();
    }

    /// Registers/unregisters the app for launch at OS startup. The OS is the
    /// source of truth, so nothing is stored in `settings.conf`. On failure the
    /// switch is put back to its previous state and the error is displayed.
    pub(crate) fn set_autostart(&mut self, enabled: bool) {
        let result = autostart::set(enabled);
        if let Some(ui) = self.ui.upgrade() {
            match result {
                Ok(()) => ui.set_settings_message("".into()),
                Err(e) => {
                    ui.set_autostart(!enabled);
                    ui.set_settings_message(
                        format!("Unable to change the startup setting: {e}").into(),
                    );
                }
            }
        }
    }

    pub(crate) fn set_notes_dir(&mut self, input: &str) {
        let input = input.trim().trim_matches('"').trim();
        let dir = if input.is_empty() {
            base_dir()
        } else {
            PathBuf::from(input)
        };
        let (Ok(msg) | Err(msg)) = self.switch_dir(&dir);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_settings_message(msg.into());
        }
    }

    /// Changes the notes folder. If the folder already contains notes, load
    /// them; otherwise copy the current notes there. The old folder is never modified.
    fn switch_dir(&mut self, dir: &Path) -> Result<String, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("Unable to use this folder: {e}"))?;
        let new_path = notes_file(dir);
        if new_path == self.path {
            return Ok("This is already the active folder.".into());
        }

        self.save(); // the old folder receives the latest state before leaving it

        let msg = if new_path.exists() {
            let notes = read_notes(&new_path).map_err(|e| format!("Unable to read file: {e}"))?;
            let msg = format!("Folder changed: {} note(s) loaded.", notes.len());
            self.notebook = Notebook::new(notes, now());
            self.load_current();
            msg
        } else {
            write_notes(&new_path, self.notebook.saved())
                .map_err(|_| "Unable to write to this folder.".to_string())?;
            "Folder changed: your notes were copied there.".to_string()
        };
        self.path = new_path;
        self.dirty = false;

        self.settings.notes_dir = (dir != base_dir()).then(|| dir.display().to_string());
        self.save_settings();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_notes_dir(dir.display().to_string().into());
        }
        Ok(msg)
    }

    fn save_settings(&self) {
        let path = settings_file();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, model::format_settings(&self.settings));
    }

    // --- Saving notes ------------------------------------------------------

    fn schedule_save(&self) {
        let me = self.me.clone();
        self.save_timer.start(
            TimerMode::SingleShot,
            Duration::from_millis(800),
            move || {
                if let Some(app) = me.upgrade() {
                    app.borrow_mut().save();
                }
            },
        );
    }

    pub(crate) fn save(&mut self) {
        if self.dirty && write_notes(&self.path, self.notebook.saved()).is_ok() {
            self.dirty = false;
        }
    }
}
