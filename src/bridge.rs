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

pub fn entry(n: &Note) -> NoteEntry {
    NoteEntry {
        title: n.title().into(),
        date: fmt_date(n.modified).into(),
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

/// Updates the editor model by touching only the lines that change (common
/// prefix and suffix preserved): unchanged lines keep their focus, selection,
/// and scroll position.
pub fn sync(vm: &VecModel<LineData>, new: &[Line]) {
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
