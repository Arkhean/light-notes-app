//! The list of notes and which one is open, plus reading/writing the notes
//! file. No UI dependency: everything here is covered by `cargo test`.

use std::io;
use std::path::Path;

use crate::model::{self, Note};

pub struct Notebook {
    /// Sorted from most recently modified to oldest. Never empty.
    notes: Vec<Note>,
    current: usize,
}

impl Notebook {
    /// Sorts the notes by modification date and guarantees there is at least
    /// one (a blank one) to open.
    pub fn new(mut notes: Vec<Note>, now: i64) -> Self {
        notes.sort_by_key(|n| std::cmp::Reverse(n.modified));
        if notes.is_empty() {
            notes.push(Note::blank(now));
        }
        Notebook { notes, current: 0 }
    }

    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    pub fn current(&self) -> usize {
        self.current
    }

    pub fn current_note(&self) -> &Note {
        &self.notes[self.current]
    }

    /// Opens a new blank note on top. If the open note is already blank, stay
    /// on it (no clutter of empty notes).
    pub fn new_note(&mut self, now: i64) {
        if !self.current_note().is_blank() {
            self.notes.insert(0, Note::blank(now));
            self.current = 0;
        }
    }

    /// Opens the note at `target`; the previous one is discarded if the user
    /// hasn't written anything in it. Returns `false` if nothing changed.
    pub fn select(&mut self, mut target: usize) -> bool {
        if target == self.current || target >= self.notes.len() {
            return false;
        }
        if self.current_note().is_blank() {
            self.notes.remove(self.current);
            if target > self.current {
                target -= 1;
            }
        }
        self.current = target;
        true
    }

    /// Deletes the open note and opens its neighbor (or a blank note if none remain).
    pub fn delete_current(&mut self, now: i64) {
        self.notes.remove(self.current);
        if self.notes.is_empty() {
            self.notes.push(Note::blank(now));
            self.current = 0;
        } else if self.current >= self.notes.len() {
            self.current = self.notes.len() - 1;
        }
    }

    /// Stores new text in the open note, updates its timestamp and moves it to
    /// the top. Returns `true` if its position in the list changed.
    pub fn set_text(&mut self, text: String, now: i64) -> bool {
        let note = &mut self.notes[self.current];
        note.text = text;
        note.modified = now;

        let moved = self.current != 0;
        if moved {
            self.notes[..=self.current].rotate_right(1);
            self.current = 0;
        }
        moved
    }

    /// The notes worth writing to disk: blank notes are never saved.
    pub fn saved(&self) -> impl Iterator<Item = &Note> {
        self.notes.iter().filter(|n| !n.is_blank())
    }
}

pub fn read_notes(path: &Path) -> io::Result<Vec<Note>> {
    std::fs::read(path).map(|data| model::decode(&data))
}

/// Writes the notes file atomically (temporary file, then rename), creating
/// the folder if needed.
pub fn write_notes<'a>(path: &Path, notes: impl IntoIterator<Item = &'a Note>) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, model::encode(notes))?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(text: &str, modified: i64) -> Note {
        Note {
            created: modified,
            modified,
            text: text.into(),
        }
    }

    fn texts(nb: &Notebook) -> Vec<&str> {
        nb.notes().iter().map(|n| n.text.as_str()).collect()
    }

    fn sample() -> Notebook {
        Notebook::new(vec![note("a", 1), note("c", 3), note("b", 2)], 0)
    }

    #[test]
    fn new_sorts_from_most_recent_and_opens_the_first() {
        let nb = sample();
        assert_eq!(texts(&nb), ["c", "b", "a"]);
        assert_eq!(nb.current(), 0);
        assert_eq!(nb.current_note().text, "c");
    }

    #[test]
    fn new_notebook_is_never_empty() {
        let nb = Notebook::new(Vec::new(), 7);
        assert_eq!(nb.notes().len(), 1);
        assert!(nb.current_note().is_blank());
        assert_eq!(nb.current_note().created, 7);
    }

    #[test]
    fn new_note_goes_on_top_but_blank_notes_are_not_duplicated() {
        let mut nb = sample();
        nb.new_note(10);
        assert_eq!(nb.notes().len(), 4);
        assert_eq!(nb.current(), 0);
        assert!(nb.current_note().is_blank());

        nb.new_note(11);
        assert_eq!(nb.notes().len(), 4);
    }

    #[test]
    fn select_changes_the_open_note() {
        let mut nb = sample();
        assert!(nb.select(2));
        assert_eq!(nb.current_note().text, "a");
        assert!(!nb.select(2)); // already open
        assert!(!nb.select(9)); // out of range
        assert_eq!(nb.current_note().text, "a");
    }

    #[test]
    fn select_discards_a_blank_current_note() {
        let mut nb = sample();
        nb.new_note(10); // [blank, c, b, a]
        assert!(nb.select(3));
        assert_eq!(texts(&nb), ["c", "b", "a"]);
        assert_eq!(nb.current_note().text, "a");
    }

    #[test]
    fn select_adjusts_the_target_around_a_discarded_blank_note() {
        let blank = || note("", 0);
        let mut nb = Notebook {
            notes: vec![note("x", 3), blank(), note("y", 1)],
            current: 1,
        };
        assert!(nb.select(0));
        assert_eq!(texts(&nb), ["x", "y"]);
        assert_eq!(nb.current_note().text, "x");

        let mut nb = Notebook {
            notes: vec![note("x", 3), blank(), note("y", 1)],
            current: 1,
        };
        assert!(nb.select(2));
        assert_eq!(texts(&nb), ["x", "y"]);
        assert_eq!(nb.current_note().text, "y");
    }

    #[test]
    fn delete_opens_the_neighbor() {
        let mut nb = sample();
        nb.select(1);
        nb.delete_current(0);
        assert_eq!(texts(&nb), ["c", "a"]);
        assert_eq!(nb.current_note().text, "a");

        nb.delete_current(0); // last of the list: back to the previous one
        assert_eq!(texts(&nb), ["c"]);
        assert_eq!(nb.current_note().text, "c");
    }

    #[test]
    fn deleting_the_only_note_leaves_a_blank_one() {
        let mut nb = Notebook::new(vec![note("a", 1)], 0);
        nb.delete_current(5);
        assert_eq!(nb.notes().len(), 1);
        assert!(nb.current_note().is_blank());
        assert_eq!(nb.current(), 0);
    }

    #[test]
    fn set_text_moves_the_note_to_the_top() {
        let mut nb = sample();
        nb.select(2);
        assert!(nb.set_text("a!".into(), 10));
        assert_eq!(texts(&nb), ["a!", "c", "b"]);
        assert_eq!(nb.current(), 0);
        let top = nb.current_note();
        assert_eq!((top.created, top.modified), (1, 10));
    }

    #[test]
    fn set_text_on_the_top_note_keeps_the_order() {
        let mut nb = sample();
        assert!(!nb.set_text("c!".into(), 10));
        assert_eq!(texts(&nb), ["c!", "b", "a"]);
        assert_eq!(nb.current(), 0);
    }

    #[test]
    fn blank_notes_are_not_saved() {
        let mut nb = sample();
        nb.new_note(10);
        let saved: Vec<_> = nb.saved().map(|n| n.text.as_str()).collect();
        assert_eq!(saved, ["c", "b", "a"]);
    }

    // --- Files -------------------------------------------------------------

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("notes-slint-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn write_then_read_round_trip_creating_the_folder() {
        let dir = temp_dir("round-trip");
        let path = dir.join("nested").join("notes.dat");

        let notes = vec![note("é\nline 2", 5), note("x", 6)];
        write_notes(&path, &notes).unwrap();
        let back = read_notes(&path).unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].text, "é\nline 2");
        assert_eq!(back[1].modified, 6);
        assert!(!path.with_extension("tmp").exists());

        // Overwriting replaces the previous content.
        write_notes(&path, &notes[..1]).unwrap();
        assert_eq!(read_notes(&path).unwrap().len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reading_a_missing_file_is_an_error() {
        let dir = temp_dir("missing");
        assert!(read_notes(&dir.join("notes.dat")).is_err());
    }

    #[test]
    fn writing_to_an_impossible_location_is_an_error() {
        let dir = temp_dir("impossible");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("file");
        std::fs::write(&file, "x").unwrap();
        // A file cannot act as a parent folder.
        assert!(write_notes(&file.join("notes.dat"), &[note("a", 1)]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
