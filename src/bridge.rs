//! Glue between the pure note model (`model.rs`) and the Slint UI types.

use chrono::{Local, TimeZone};
use slint::{ComponentHandle, Model, VecModel};

use crate::model::{Focus, Kind, Line, Note};
use crate::{FocusRequest, LineData, LineKind, MainWindow, NoteEntry};

fn fmt_date(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|d| d.format("%d/%m/%Y %H:%M").to_string())
        .unwrap_or_default()
}

/// Row of the history list. `folder` is shown after the date when the list
/// mixes notes of several folders.
pub fn entry(n: &Note, folder: Option<&str>) -> NoteEntry {
    let date = match folder {
        Some(name) => format!("{} · {}", fmt_date(n.modified), name),
        None => fmt_date(n.modified),
    };
    NoteEntry {
        title: n.title().into(),
        date: date.into(),
    }
}

pub fn info(n: &Note) -> String {
    format!(
        "Created on {} · modified on {}",
        fmt_date(n.created),
        fmt_date(n.modified)
    )
}

pub fn to_kind(k: Kind) -> LineKind {
    match k {
        Kind::Normal => LineKind::Normal,
        Kind::Title => LineKind::Title,
        Kind::Bullet => LineKind::Bullet,
    }
}

pub fn from_kind(k: LineKind) -> Kind {
    match k {
        LineKind::Normal => Kind::Normal,
        LineKind::Title => Kind::Title,
        LineKind::Bullet => Kind::Bullet,
    }
}

pub fn to_data(l: &Line) -> LineData {
    LineData {
        kind: to_kind(l.kind),
        level: l.level as i32,
        text: l.text.as_str().into(),
    }
}

/// Updates `vm` so that it shows `new` (converted with `convert`), touching
/// only the rows that change (common prefix and suffix preserved): unchanged
/// rows keep their focus, selection and scroll position.
pub fn sync_model<T, S>(vm: &VecModel<T>, new: &[S], convert: impl Fn(&S) -> T)
where
    T: Clone + PartialEq + 'static,
{
    let same = |i: usize, item: &S| vm.row_data(i).is_some_and(|row| row == convert(item));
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
        vm.set_row_data(p + i, convert(&new[p + i]));
    }
    for _ in common..old_mid {
        vm.remove(p + common);
    }
    for i in common..new_mid {
        vm.insert(p + i, convert(&new[p + i]));
    }
}

/// Shows `lines` in the editor.
pub fn sync_lines(vm: &VecModel<LineData>, lines: &[Line]) {
    sync_model(vm, lines, to_data);
}

/// Shows `notes` in the history list, each row built by `to_entry`.
pub fn sync_notes(
    vm: &VecModel<NoteEntry>,
    notes: &[&Note],
    to_entry: impl Fn(&Note) -> NoteEntry,
) {
    sync_model(vm, notes, |n| to_entry(n));
}

/// Sends a focus request to the UI (see `FocusRequest` in main.slint).
pub fn bump_focus(ui: &slint::Weak<MainWindow>, f: Option<Focus>) {
    if let Some(ui) = ui.upgrade() {
        let g = ui.global::<FocusRequest>();
        if let Some(f) = f {
            g.set_line(f.line as i32);
            g.set_col(f.col as i32);
        }
        g.set_seq(g.get_seq().wrapping_add(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<T: Clone + 'static>(vm: &VecModel<T>) -> Vec<T> {
        (0..vm.row_count()).filter_map(|i| vm.row_data(i)).collect()
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn sync_model_reaches_the_target_from_any_starting_point() {
        let cases: &[(&[&str], &[&str])] = &[
            (&[], &[]),
            (&[], &["a", "b"]),
            (&["a", "b"], &[]),
            (&["a", "b"], &["a", "b"]),
            (&["a", "b"], &["a", "b", "c"]),
            (&["b", "c"], &["a", "b", "c"]),
            (&["a", "b", "c"], &["a", "c"]),
            (&["a", "c"], &["a", "b", "c"]),
            (&["a", "b", "c"], &["a", "x", "c"]),
            (&["a", "b", "c"], &["x", "y"]),
            (&["a", "b"], &["x", "y", "z"]),
            (&["a", "a", "a"], &["a"]),
            (&["a"], &["a", "a", "a"]),
            (&["a", "b", "c"], &["c", "a", "b"]),
        ];
        for (old, new) in cases {
            let vm = VecModel::from(strings(old));
            let target = strings(new);
            sync_model(&vm, &target, |s| s.clone());
            assert_eq!(rows(&vm), target, "{old:?} -> {new:?}");
        }
    }

    #[test]
    fn sync_lines_matches_a_full_rebuild() {
        let old = [Line::normal("a"), Line::new(Kind::Bullet, "b", 1)];
        let new = [
            Line::new(Kind::Title, "t", 0),
            Line::new(Kind::Bullet, "b", 1),
            Line::normal("c"),
        ];
        let vm = VecModel::from(old.iter().map(to_data).collect::<Vec<_>>());
        sync_lines(&vm, &new);
        assert!(rows(&vm) == new.iter().map(to_data).collect::<Vec<_>>());
    }

    #[test]
    fn sync_notes_shows_one_row_per_note() {
        let note = |text: &str, modified| Note {
            created: modified,
            modified,
            text: text.into(),
            folder: None,
        };
        let vm = VecModel::<NoteEntry>::default();
        let (one, two) = (note("# One", 1_700_000_000), note("two", 1_700_000_100));
        sync_notes(&vm, &[&one, &two], |n| entry(n, None));
        let titles: Vec<_> = rows(&vm).iter().map(|e| e.title.to_string()).collect();
        assert_eq!(titles, ["One", "two"]);

        sync_notes(&vm, &[&two], |n| entry(n, None));
        assert_eq!(vm.row_count(), 1);
    }

    #[test]
    fn kinds_round_trip_between_model_and_ui() {
        for kind in [Kind::Normal, Kind::Title, Kind::Bullet] {
            assert_eq!(from_kind(to_kind(kind)), kind);
        }
    }

    #[test]
    fn to_data_copies_every_field() {
        let data = to_data(&Line::new(Kind::Bullet, "é", 3));
        assert!(data.kind == LineKind::Bullet);
        assert_eq!(data.level, 3);
        assert_eq!(data.text.as_str(), "é");
    }

    #[test]
    fn entry_and_info_format_dates() {
        let n = Note {
            created: 1_700_000_000,
            modified: 1_700_000_000,
            text: "# Hello".into(),
            folder: None,
        };
        let e = entry(&n, None);
        assert_eq!(e.title.as_str(), "Hello");
        assert_eq!(e.date.chars().count(), "dd/mm/yyyy hh:mm".len());

        let e = entry(&n, Some("Work"));
        assert!(e.date.ends_with(" · Work"));

        let text = info(&n);
        assert!(text.starts_with("Created on "));
        assert!(text.contains(" · modified on "));
    }
}
