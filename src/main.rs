#![cfg_attr(windows, windows_subsystem = "windows")]

mod autostart;
mod model;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Duration;

use chrono::{Local, TimeZone};
use model::{Focus, Kind, Line, Note, Settings};
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};

slint::include_modules!();

// ---------------------------------------------------------------------------
// Utilities
// ---------------------------------------------------------------------------

fn now() -> i64 {
    Local::now().timestamp()
}

fn fmt_date(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|d| d.format("%d/%m/%Y %H:%M").to_string())
        .unwrap_or_default()
}

/// Default folder: contains settings (always) and notes (as long as no other
/// folder is chosen).
fn base_dir() -> PathBuf {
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
        .join("light-notes")
}

fn settings_file() -> PathBuf {
    base_dir().join("settings.conf")
}

fn notes_file(dir: &Path) -> PathBuf {
    dir.join("notes.dat")
}

fn entry(n: &Note) -> NoteEntry {
    NoteEntry {
        title: n.title().into(),
        date: fmt_date(n.modified).into(),
    }
}

fn info(n: &Note) -> String {
    format!(
        "Created on {} · modified on {}",
        fmt_date(n.created),
        fmt_date(n.modified)
    )
}

fn to_kind(k: Kind) -> LineKind {
    match k {
        Kind::Normal => LineKind::Normal,
        Kind::Title => LineKind::Title,
        Kind::Bullet => LineKind::Bullet,
    }
}

fn to_data(l: &Line) -> LineData {
    LineData {
        kind: to_kind(l.kind),
        level: l.level as i32,
        text: l.text.as_str().into(),
    }
}

/// Updates the editor model by touching only the lines that change (common
/// prefix and suffix preserved): unchanged lines keep their focus, selection,
/// and scroll position.
fn sync(vm: &VecModel<LineData>, new: &[Line]) {
    let same = |i: usize, l: &Line| {
        vm.row_data(i).is_some_and(|d| {
            d.kind == to_kind(l.kind) && d.level == l.level as i32 && d.text.as_str() == l.text
        })
    };
    let old_len = vm.row_count();

    let mut p = 0;
    while p < old_len.min(new.len()) && same(p, &new[p]) {
        p += 1;
    }
    let mut s = 0;
    while s < old_len - p && s < new.len() - p && same(old_len - 1 - s, &new[new.len() - 1 - s]) {
        s += 1;
    }

    let old_mid = old_len - p - s;
    let new_mid = new.len() - p - s;
    let common = old_mid.min(new_mid);
    for i in 0..common {
        vm.set_row_data(p + i, to_data(&new[p + i]));
    }
    for _ in common..old_mid {
        vm.remove(p + common);
    }
    for i in common..new_mid {
        vm.insert(p + i, to_data(&new[p + i]));
    }
}

/// Sends a focus request to the UI (see `FocusRequest` in main.slint).
fn bump_focus(ui: &slint::Weak<MainWindow>, f: Option<Focus>) {
    if let Some(ui) = ui.upgrade() {
        let g = ui.global::<FocusRequest>();
        if let Some(f) = f {
            g.set_line(f.line as i32);
            g.set_col(f.col as i32);
        }
        g.set_seq(g.get_seq().wrapping_add(1));
    }
}

// ---------------------------------------------------------------------------
// Application state
// ---------------------------------------------------------------------------

struct App {
    me: Weak<RefCell<App>>,
    ui: slint::Weak<MainWindow>,
    settings: Settings,
    /// Notes file (in the folder chosen in settings).
    path: PathBuf,
    /// Sorted from most recently modified to oldest.
    notes: Vec<Note>,
    current: usize,
    /// Content currently being edited (current note).
    lines: Vec<Line>,
    history: Rc<VecModel<NoteEntry>>,
    editor: Rc<VecModel<LineData>>,
    dirty: bool,
    save_timer: Timer,
    focus_timer: Timer,
}

impl App {
    fn new(ui: &MainWindow) -> Rc<RefCell<App>> {
        let settings = std::fs::read_to_string(settings_file())
            .map(|s| model::parse_settings(&s))
            .unwrap_or_default();
        let dir = settings
            .notes_dir
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_else(base_dir);
        let path = notes_file(&dir);

        let mut notes = std::fs::read(&path)
            .map(|d| model::decode(&d))
            .unwrap_or_default();
        notes.sort_by_key(|a| std::cmp::Reverse(a.modified));
        if notes.is_empty() {
            notes.push(Note::blank(now()));
        }

        let history = Rc::new(VecModel::from(notes.iter().map(entry).collect::<Vec<_>>()));
        let editor = Rc::new(VecModel::<LineData>::default());
        ui.set_notes(ModelRc::from(history.clone()));
        ui.set_lines(ModelRc::from(editor.clone()));
        ui.set_editor_font_size(settings.font_size as i32);
        ui.set_notes_dir(dir.display().to_string().into());
        ui.set_autostart(autostart::is_enabled());

        let app = Rc::new_cyclic(|me| {
            RefCell::new(App {
                me: me.clone(),
                ui: ui.as_weak(),
                settings,
                path,
                notes,
                current: 0,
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
        self.lines = self.notes[self.current].lines();
        self.editor
            .set_vec(self.lines.iter().map(to_data).collect::<Vec<_>>());
        if let Some(ui) = self.ui.upgrade() {
            ui.set_current(self.current as i32);
        }
        self.refresh_info();
        let last = self.lines.len() - 1;
        let col = self.lines[last].text.len();
        self.request_focus(Focus { line: last, col });
    }

    fn refresh_info(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_info(info(&self.notes[self.current]).into());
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

    fn new_note(&mut self) {
        // If the current note is already empty, stay on it (no clutter of empty notes).
        if !self.notes[self.current].is_blank() {
            let n = Note::blank(now());
            self.history.insert(0, entry(&n));
            self.notes.insert(0, n);
            self.current = 0;
        }
        self.load_current();
    }

    fn select(&mut self, mut target: usize) {
        if target == self.current || target >= self.notes.len() {
            return;
        }
        // Discard the current note if the user hasn't written anything in it.
        if self.notes[self.current].is_blank() {
            self.notes.remove(self.current);
            self.history.remove(self.current);
            if target > self.current {
                target -= 1;
            }
        }
        self.current = target;
        self.load_current();
    }

    /// Deletes the open note and opens its neighbor (or an empty note if none remain).
    fn delete_note(&mut self) {
        self.notes.remove(self.current);
        self.history.remove(self.current);
        if self.notes.is_empty() {
            let n = Note::blank(now());
            self.history.push(entry(&n));
            self.notes.push(n);
            self.current = 0;
        } else if self.current >= self.notes.len() {
            self.current = self.notes.len() - 1;
        }
        self.dirty = true;
        self.save(); // a deletion is saved immediately
        self.load_current();
    }

    // --- Editing -----------------------------------------------------------

    fn line_edited(&mut self, idx: usize, text: &str, cursor: usize) {
        let focus = model::apply_edit(&mut self.lines, idx, text, cursor);
        self.after_change(focus);
    }

    /// Returns `true` if the key was handled (and therefore shouldn't be handled by the text field).
    fn line_key(&mut self, idx: usize, key: LineKey, cursor: usize) -> bool {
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

    fn after_change(&mut self, focus: Option<Focus>) {
        sync(&self.editor, &self.lines);
        self.touch();
        if let Some(f) = focus {
            self.request_focus(f);
        }
    }

    /// Saves content into the note, updates its timestamp, and moves it to the top of the history.
    fn touch(&mut self) {
        let note = &mut self.notes[self.current];
        note.text = model::lines_to_text(&self.lines);
        note.modified = now();
        self.dirty = true;

        if self.current == 0 {
            self.history.set_row_data(0, entry(&self.notes[0]));
        } else {
            let n = self.notes.remove(self.current);
            self.history.remove(self.current);
            self.notes.insert(0, n);
            self.history.insert(0, entry(&self.notes[0]));
            self.current = 0;
            if let Some(ui) = self.ui.upgrade() {
                ui.set_current(0);
            }
        }
        self.refresh_info();
        self.schedule_save();
    }

    // --- Settings ----------------------------------------------------------

    fn close_settings(&mut self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_show_settings(false);
        }
        self.load_current(); // editor is recreated: give focus back to it
    }

    fn set_font_size(&mut self, size: i32) {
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
    fn set_autostart(&mut self, enabled: bool) {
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

    fn set_notes_dir(&mut self, input: &str) {
        let input = input.trim().trim_matches('"').trim();
        let dir = if input.is_empty() {
            base_dir()
        } else {
            PathBuf::from(input)
        };
        let msg = match self.switch_dir(&dir) {
            Ok(m) | Err(m) => m,
        };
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

        let msg;
        if new_path.exists() {
            let data = std::fs::read(&new_path).map_err(|e| format!("Unable to read file: {e}"))?;
            let mut notes = model::decode(&data);
            notes.sort_by_key(|a| std::cmp::Reverse(a.modified));
            msg = format!("Folder changed: {} note(s) loaded.", notes.len());
            if notes.is_empty() {
                notes.push(Note::blank(now()));
            }
            self.notes = notes;
            self.current = 0;
            self.path = new_path;
            self.history
                .set_vec(self.notes.iter().map(entry).collect::<Vec<_>>());
            self.load_current();
        } else {
            let old = std::mem::replace(&mut self.path, new_path);
            self.dirty = true;
            self.save();
            if self.dirty {
                self.path = old;
                return Err("Unable to write to this folder.".into());
            }
            msg = "Folder changed: your notes were copied there.".into();
        }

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

    fn save(&mut self) {
        if !self.dirty {
            return;
        }
        // Empty notes are not saved.
        let data = model::encode(self.notes.iter().filter(|n| !n.is_blank()));
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = self.path.with_extension("tmp");
        if std::fs::write(&tmp, data).is_ok() && std::fs::rename(&tmp, &self.path).is_ok() {
            self.dirty = false;
        }
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;
    let app = App::new(&ui);

    {
        let app = app.clone();
        ui.on_new_note(move || app.borrow_mut().new_note());
    }
    {
        let app = app.clone();
        ui.on_select_note(move |i| app.borrow_mut().select(i.max(0) as usize));
    }
    {
        let app = app.clone();
        ui.on_delete_note(move || app.borrow_mut().delete_note());
    }
    {
        let app = app.clone();
        ui.on_close_settings(move || app.borrow_mut().close_settings());
    }
    {
        let app = app.clone();
        ui.on_set_font_size(move |n| app.borrow_mut().set_font_size(n));
    }
    {
        let app = app.clone();
        ui.on_set_notes_dir(move |dir| app.borrow_mut().set_notes_dir(&dir));
    }
    {
        let app = app.clone();
        ui.on_set_autostart(move |enabled| app.borrow_mut().set_autostart(enabled));
    }
    {
        let app = app.clone();
        ui.on_line_edited(move |i, text, cursor| {
            app.borrow_mut()
                .line_edited(i.max(0) as usize, &text, cursor.max(0) as usize)
        });
    }
    {
        let app = app.clone();
        ui.on_line_key(move |i, key, cursor| {
            app.borrow_mut()
                .line_key(i.max(0) as usize, key, cursor.max(0) as usize)
        });
    }

    ui.run()?;
    app.borrow_mut().save();
    Ok(())
}
