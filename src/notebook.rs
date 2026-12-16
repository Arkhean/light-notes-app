//! The list of notes and which one is open, plus reading/writing the notes
//! file. No UI dependency: everything here is covered by `cargo test`.

use std::io;
use std::path::Path;

use crate::model::{self, Folder, Note, Store};

/// Which notes the history list shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    All,
    Folder(u32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FolderError {
    Empty,
    Duplicate,
    Unknown,
}

pub struct Notebook {
    /// Sorted from most recently modified to oldest. Never empty.
    notes: Vec<Note>,
    /// Index in `notes`. The open note always passes the current filter.
    current: usize,
    /// Sorted by name (case-insensitive).
    folders: Vec<Folder>,
    filter: Filter,
}

impl Notebook {
    /// Sorts the notes by modification date and guarantees there is at least
    /// one (a blank one) to open. Notes pointing to a missing folder are
    /// treated as not filed.
    pub fn new(store: Store, now: i64) -> Self {
        let Store { folders, mut notes } = store;

        let mut unique: Vec<Folder> = Vec::new();
        for f in folders {
            if !unique.iter().any(|u| u.id == f.id) {
                unique.push(f);
            }
        }
        unique.sort_by_key(|f| f.name.to_lowercase());

        for n in &mut notes {
            if n.folder
                .is_some_and(|id| !unique.iter().any(|f| f.id == id))
            {
                n.folder = None;
            }
        }
        notes.sort_by_key(|n| std::cmp::Reverse(n.modified));
        if notes.is_empty() {
            notes.push(Note::blank(now));
        }
        Notebook {
            notes,
            current: 0,
            folders: unique,
            filter: Filter::All,
        }
    }

    pub fn current_note(&self) -> &Note {
        &self.notes[self.current]
    }

    // --- Folders and filter -------------------------------------------------

    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    pub fn filter(&self) -> Filter {
        self.filter
    }

    pub fn folder_name(&self, id: u32) -> Option<&str> {
        self.folders
            .iter()
            .find(|f| f.id == id)
            .map(|f| f.name.as_str())
    }

    /// Position of a folder in `folders()`.
    pub fn folder_position(&self, id: u32) -> Option<usize> {
        self.folders.iter().position(|f| f.id == id)
    }

    fn matches(&self, note: &Note) -> bool {
        match self.filter {
            Filter::All => true,
            Filter::Folder(id) => note.folder == Some(id),
        }
    }

    /// The notes shown in the history list (same order as `notes()`).
    pub fn visible_notes(&self) -> Vec<&Note> {
        self.notes.iter().filter(|n| self.matches(n)).collect()
    }

    /// Position of the open note in the history list.
    pub fn visible_position(&self) -> usize {
        self.notes[..self.current]
            .iter()
            .filter(|n| self.matches(n))
            .count()
    }

    /// Validates a folder name and returns it trimmed. `except` is the folder
    /// being renamed (it may keep its own name).
    fn check_name(&self, name: &str, except: Option<u32>) -> Result<String, FolderError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(FolderError::Empty);
        }
        let key = name.to_lowercase();
        let taken = self
            .folders
            .iter()
            .any(|f| Some(f.id) != except && f.name.to_lowercase() == key);
        if taken {
            return Err(FolderError::Duplicate);
        }
        Ok(name.to_owned())
    }

    pub fn add_folder(&mut self, name: &str) -> Result<u32, FolderError> {
        let name = self.check_name(name, None)?;
        let id = self.folders.iter().map(|f| f.id).max().unwrap_or(0) + 1;
        self.folders.push(Folder { id, name });
        self.folders.sort_by_key(|f| f.name.to_lowercase());
        Ok(id)
    }

    pub fn rename_folder(&mut self, id: u32, name: &str) -> Result<(), FolderError> {
        if self.folder_position(id).is_none() {
            return Err(FolderError::Unknown);
        }
        let name = self.check_name(name, Some(id))?;
        if let Some(f) = self.folders.iter_mut().find(|f| f.id == id) {
            f.name = name;
        }
        self.folders.sort_by_key(|f| f.name.to_lowercase());
        Ok(())
    }

    /// Deletes a folder. Its notes are kept, just not filed anymore.
    pub fn delete_folder(&mut self, id: u32) -> bool {
        let Some(pos) = self.folder_position(id) else {
            return false;
        };
        self.folders.remove(pos);
        for n in &mut self.notes {
            if n.folder == Some(id) {
                n.folder = None;
            }
        }
        if self.filter == Filter::Folder(id) {
            self.filter = Filter::All;
        }
        true
    }

    /// Changes what the history list shows. If the open note is not part of
    /// it, opens the first note of the list (or a blank note filed there when
    /// the list is empty). Returns `false` if nothing changed.
    pub fn set_filter(&mut self, filter: Filter, now: i64) -> bool {
        if self.filter == filter {
            return false;
        }
        if let Filter::Folder(id) = filter
            && self.folder_position(id).is_none()
        {
            return false;
        }
        self.filter = filter;
        if self.matches(&self.notes[self.current]) {
            return true;
        }
        let first = self.notes.iter().position(|n| self.matches(n));
        match first {
            Some(target) => {
                self.select(target);
            }
            None => self.new_note(now),
        }
        true
    }

    /// Files the open note in `folder` (or takes it out of its folder). The
    /// modification date is left alone. If the note leaves the current
    /// filter, the filter follows it. Returns `false` if nothing changed.
    pub fn move_current(&mut self, folder: Option<u32>) -> bool {
        if folder.is_some_and(|id| self.folder_position(id).is_none()) {
            return false;
        }
        if self.current_note().folder == folder {
            return false;
        }
        self.notes[self.current].folder = folder;
        if !self.matches(&self.notes[self.current]) {
            self.filter = folder.map_or(Filter::All, Filter::Folder);
        }
        true
    }

    fn filter_folder(&self) -> Option<u32> {
        match self.filter {
            Filter::All => None,
            Filter::Folder(id) => Some(id),
        }
    }

    // --- Notes ----------------------------------------------------------------

    /// Opens a new blank note on top, filed in the folder being browsed. If
    /// the open note is already blank, stay on it (no clutter of empty notes).
    pub fn new_note(&mut self, now: i64) {
        if !self.current_note().is_blank() {
            self.notes
                .insert(0, Note::blank_in(now, self.filter_folder()));
            self.current = 0;
        } else if !self.matches(&self.notes[self.current]) {
            let folder = self.filter_folder();
            self.notes[self.current].folder = folder;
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

    /// Same as `select`, with `position` taken in the history list.
    pub fn select_visible(&mut self, position: usize) -> bool {
        let target = self
            .notes
            .iter()
            .enumerate()
            .filter(|(_, n)| self.matches(n))
            .nth(position)
            .map(|(i, _)| i);
        target.is_some_and(|t| self.select(t))
    }

    /// Deletes the open note and opens its neighbor in the history list (or a
    /// blank note if none remains).
    pub fn delete_current(&mut self, now: i64) {
        let visible: Vec<usize> = (0..self.notes.len())
            .filter(|&i| self.matches(&self.notes[i]))
            .collect();
        let pos = visible.iter().position(|&i| i == self.current);
        self.notes.remove(self.current);

        // Next (older) note of the list, otherwise the previous one.
        let next = pos.and_then(|p| {
            visible
                .get(p + 1)
                .map(|&i| i - 1)
                .or_else(|| p.checked_sub(1).map(|q| visible[q]))
        });
        match next {
            Some(i) => self.current = i,
            None => {
                self.notes
                    .insert(0, Note::blank_in(now, self.filter_folder()));
                self.current = 0;
            }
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

pub fn read_notes(path: &Path) -> io::Result<Store> {
    std::fs::read(path).map(|data| model::decode(&data))
}

/// Writes the notes file atomically (temporary file, then rename), creating
/// the folder if needed.
pub fn write_notes<'a>(
    path: &Path,
    folders: &[Folder],
    notes: impl IntoIterator<Item = &'a Note>,
) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, model::encode(folders, notes))?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Store;

    impl Notebook {
        fn notes(&self) -> &[Note] {
            &self.notes
        }

        fn current(&self) -> usize {
            self.current
        }
    }

    fn note(text: &str, modified: i64) -> Note {
        Note {
            created: modified,
            modified,
            text: text.into(),
            folder: None,
        }
    }

    fn new_nb(notes: Vec<Note>, now: i64) -> Notebook {
        Notebook::new(
            Store {
                folders: Vec::new(),
                notes,
            },
            now,
        )
    }

    fn filed(text: &str, modified: i64, folder: u32) -> Note {
        Note {
            folder: Some(folder),
            ..note(text, modified)
        }
    }

    fn texts(nb: &Notebook) -> Vec<&str> {
        nb.notes().iter().map(|n| n.text.as_str()).collect()
    }

    fn sample() -> Notebook {
        new_nb(vec![note("a", 1), note("c", 3), note("b", 2)], 0)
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
        let nb = new_nb(Vec::new(), 7);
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
            folders: Vec::new(),
            filter: Filter::All,
        };
        assert!(nb.select(0));
        assert_eq!(texts(&nb), ["x", "y"]);
        assert_eq!(nb.current_note().text, "x");

        let mut nb = Notebook {
            notes: vec![note("x", 3), blank(), note("y", 1)],
            current: 1,
            folders: Vec::new(),
            filter: Filter::All,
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
        let mut nb = new_nb(vec![note("a", 1)], 0);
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

    // --- Folders -----------------------------------------------------------

    /// Folders "Home" (id 1) and "Work" (id 2); notes newest first:
    /// w2 (Work), loose, h1 (Home), w1 (Work).
    fn with_folders() -> Notebook {
        Notebook::new(
            Store {
                folders: vec![
                    Folder {
                        id: 2,
                        name: "Work".into(),
                    },
                    Folder {
                        id: 1,
                        name: "Home".into(),
                    },
                ],
                notes: vec![
                    filed("w1", 1, 2),
                    filed("h1", 3, 1),
                    note("loose", 4),
                    filed("w2", 5, 2),
                ],
            },
            0,
        )
    }

    fn visible_texts(nb: &Notebook) -> Vec<&str> {
        nb.visible_notes().iter().map(|n| n.text.as_str()).collect()
    }

    fn folder_names(nb: &Notebook) -> Vec<&str> {
        nb.folders().iter().map(|f| f.name.as_str()).collect()
    }

    #[test]
    fn folders_are_sorted_by_name_and_unknown_folders_are_dropped_from_notes() {
        let nb = with_folders();
        assert_eq!(folder_names(&nb), ["Home", "Work"]);

        let nb = Notebook::new(
            Store {
                folders: vec![Folder {
                    id: 1,
                    name: "a".into(),
                }],
                notes: vec![filed("x", 1, 9), filed("y", 2, 1)],
            },
            0,
        );
        assert_eq!(nb.notes()[0].folder, Some(1)); // y
        assert_eq!(nb.notes()[1].folder, None); // x: folder 9 does not exist
    }

    #[test]
    fn add_folder_validates_the_name() {
        let mut nb = with_folders();
        assert_eq!(nb.add_folder("   "), Err(FolderError::Empty));
        assert_eq!(nb.add_folder(" work "), Err(FolderError::Duplicate));
        let id = nb.add_folder("  Archive ").unwrap();
        assert_eq!(id, 3);
        assert_eq!(folder_names(&nb), ["Archive", "Home", "Work"]);
    }

    #[test]
    fn rename_folder_validates_and_resorts() {
        let mut nb = with_folders();
        assert_eq!(nb.rename_folder(1, ""), Err(FolderError::Empty));
        assert_eq!(nb.rename_folder(1, "WORK"), Err(FolderError::Duplicate));
        assert_eq!(nb.rename_folder(9, "x"), Err(FolderError::Unknown));
        assert_eq!(nb.rename_folder(1, "home"), Ok(())); // its own name, other case
        assert_eq!(nb.rename_folder(1, "Zen"), Ok(()));
        assert_eq!(folder_names(&nb), ["Work", "Zen"]);
        assert_eq!(nb.folder_name(1), Some("Zen"));
    }

    #[test]
    fn filter_shows_only_the_notes_of_a_folder() {
        let mut nb = with_folders();
        assert_eq!(visible_texts(&nb), ["w2", "loose", "h1", "w1"]);
        nb.set_filter(Filter::Folder(2), 10);
        assert_eq!(visible_texts(&nb), ["w2", "w1"]);
        nb.set_filter(Filter::Folder(1), 10);
        assert_eq!(visible_texts(&nb), ["h1"]);
    }

    #[test]
    fn set_filter_keeps_the_open_note_when_it_is_in_the_new_filter() {
        let mut nb = with_folders(); // w2 (Work) is open
        assert!(nb.set_filter(Filter::Folder(2), 10));
        assert_eq!(nb.current_note().text, "w2");
        assert!(!nb.set_filter(Filter::Folder(2), 10)); // no change
        assert!(nb.set_filter(Filter::All, 10));
        assert_eq!(nb.current_note().text, "w2");
    }

    #[test]
    fn set_filter_opens_the_first_note_of_the_folder() {
        let mut nb = with_folders(); // w2 (Work) is open
        assert!(nb.set_filter(Filter::Folder(1), 10));
        assert_eq!(nb.current_note().text, "h1");
        assert_eq!(nb.visible_position(), 0);
    }

    #[test]
    fn set_filter_on_an_empty_folder_opens_a_blank_note_in_it() {
        let mut nb = with_folders();
        let id = nb.add_folder("Archive").unwrap();
        assert!(nb.set_filter(Filter::Folder(id), 10));
        assert!(nb.current_note().is_blank());
        assert_eq!(nb.current_note().folder, Some(id));
        assert_eq!(nb.notes().len(), 5);
        assert_eq!(nb.visible_notes().len(), 1);

        // Back to "All": the blank note is part of it, so it stays open.
        assert!(nb.set_filter(Filter::All, 11));
        assert_eq!(nb.notes().len(), 5);
        assert!(nb.current_note().is_blank());
        assert_eq!(nb.current_note().folder, Some(id));
    }

    #[test]
    fn leaving_a_folder_discards_the_blank_note_of_an_empty_folder() {
        let mut nb = with_folders();
        let id = nb.add_folder("Archive").unwrap();
        nb.set_filter(Filter::Folder(id), 10);
        assert!(nb.set_filter(Filter::Folder(1), 11));
        assert_eq!(nb.current_note().text, "h1");
        assert_eq!(nb.notes().len(), 4);
    }

    #[test]
    fn set_filter_ignores_a_missing_folder() {
        let mut nb = with_folders();
        assert!(!nb.set_filter(Filter::Folder(42), 10));
        assert_eq!(nb.filter(), Filter::All);
    }

    #[test]
    fn new_note_is_filed_in_the_folder_being_browsed() {
        let mut nb = with_folders();
        nb.set_filter(Filter::Folder(2), 10);
        nb.new_note(11);
        assert_eq!(nb.current_note().folder, Some(2));
        assert!(nb.current_note().is_blank());
        assert_eq!(visible_texts(&nb), ["", "w2", "w1"]);

        nb.set_filter(Filter::All, 12);
        nb.set_text("typed".into(), 13);
        nb.new_note(14);
        assert_eq!(nb.current_note().folder, None);
    }

    #[test]
    fn new_note_reuses_the_blank_note_but_files_it_where_it_is_visible() {
        let mut nb = Notebook::new(
            Store {
                folders: vec![Folder {
                    id: 1,
                    name: "a".into(),
                }],
                notes: vec![note("x", 1)],
            },
            0,
        );
        nb.new_note(5); // blank, unfiled
        nb.set_filter(Filter::Folder(1), 6); // opens a blank note in the folder
        assert_eq!(nb.notes().len(), 2); // the old blank one was discarded
        assert_eq!(nb.current_note().folder, Some(1));
    }

    #[test]
    fn move_current_files_the_note_without_touching_its_date() {
        let mut nb = with_folders(); // w2 open
        assert!(nb.move_current(Some(1)));
        assert_eq!(nb.current_note().folder, Some(1));
        assert_eq!(nb.current_note().modified, 5);
        assert!(!nb.move_current(Some(1))); // already there
        assert!(!nb.move_current(Some(42))); // no such folder
        assert!(nb.move_current(None));
        assert_eq!(nb.current_note().folder, None);
    }

    #[test]
    fn the_filter_follows_a_note_moved_out_of_it() {
        let mut nb = with_folders();
        nb.set_filter(Filter::Folder(2), 10); // w2 open
        assert!(nb.move_current(Some(1)));
        assert_eq!(nb.filter(), Filter::Folder(1));
        assert_eq!(visible_texts(&nb), ["w2", "h1"]);
        assert_eq!(nb.visible_position(), 0);

        assert!(nb.move_current(None));
        assert_eq!(nb.filter(), Filter::All);
    }

    #[test]
    fn the_filter_stays_on_all_when_a_note_is_filed() {
        let mut nb = with_folders();
        nb.select(1); // loose
        assert!(nb.move_current(Some(2)));
        assert_eq!(nb.filter(), Filter::All);
    }

    #[test]
    fn select_visible_uses_positions_of_the_history_list() {
        let mut nb = with_folders();
        nb.set_filter(Filter::Folder(2), 10); // list: w2, w1
        assert!(nb.select_visible(1));
        assert_eq!(nb.current_note().text, "w1");
        assert_eq!(nb.visible_position(), 1);
        assert!(!nb.select_visible(1)); // already open
        assert!(!nb.select_visible(5)); // out of range
    }

    #[test]
    fn deleting_opens_the_neighbor_in_the_same_folder() {
        let mut nb = with_folders();
        nb.set_filter(Filter::Folder(2), 10); // list: w2, w1
        nb.delete_current(11); // deletes w2
        assert_eq!(nb.current_note().text, "w1");
        assert_eq!(nb.notes().len(), 3);

        nb.delete_current(12); // last note of the folder: a blank one in it
        assert!(nb.current_note().is_blank());
        assert_eq!(nb.current_note().folder, Some(2));
        assert_eq!(nb.notes().len(), 3); // loose, h1, blank
    }

    #[test]
    fn deleting_the_last_of_the_list_opens_the_previous_note_of_the_folder() {
        let mut nb = with_folders();
        nb.set_filter(Filter::Folder(2), 10);
        nb.select_visible(1); // w1, the last one
        nb.delete_current(11);
        assert_eq!(nb.current_note().text, "w2");
    }

    #[test]
    fn deleting_a_folder_keeps_its_notes() {
        let mut nb = with_folders();
        nb.set_filter(Filter::Folder(2), 10);
        assert!(nb.delete_folder(2));
        assert_eq!(nb.filter(), Filter::All);
        assert_eq!(folder_names(&nb), ["Home"]);
        assert_eq!(visible_texts(&nb), ["w2", "loose", "h1", "w1"]);
        assert!(nb.notes().iter().all(|n| n.folder != Some(2)));
        assert!(!nb.delete_folder(2));
    }

    #[test]
    fn folders_survive_a_save_and_a_reload() {
        let dir = temp_dir("folders");
        let path = dir.join("notes.dat");
        let nb = with_folders();
        write_notes(&path, nb.folders(), nb.saved()).unwrap();

        let back = Notebook::new(read_notes(&path).unwrap(), 0);
        assert_eq!(folder_names(&back), ["Home", "Work"]);
        let mut back = back;
        back.set_filter(Filter::Folder(2), 1);
        assert_eq!(visible_texts(&back), ["w2", "w1"]);
        let _ = std::fs::remove_dir_all(&dir);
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
        write_notes(&path, &[], &notes).unwrap();
        let back = read_notes(&path).unwrap().notes;
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].text, "é\nline 2");
        assert_eq!(back[1].modified, 6);
        assert!(!path.with_extension("tmp").exists());

        // Overwriting replaces the previous content.
        write_notes(&path, &[], &notes[..1]).unwrap();
        assert_eq!(read_notes(&path).unwrap().notes.len(), 1);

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
        assert!(write_notes(&file.join("notes.dat"), &[], &[note("a", 1)]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
