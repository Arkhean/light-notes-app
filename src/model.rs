//! Pure editor logic (no UI dependencies):
//! typed lines, text serialization, file format, settings, and
//! editing operations. Everything here is testable with `cargo test`.

/// Maximum nesting level of a bullet point (0 = no nesting).
pub const MAX_LEVEL: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Normal,
    Title,
    Bullet,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Line {
    pub kind: Kind,
    pub text: String,
    /// Nesting level; only meaningful for bullet points.
    pub level: usize,
}

impl Line {
    pub fn new(kind: Kind, text: impl Into<String>, level: usize) -> Self {
        Line {
            kind,
            text: text.into(),
            level,
        }
    }

    pub fn normal(text: impl Into<String>) -> Self {
        Line::new(Kind::Normal, text, 0)
    }
}

/// Cursor position requested from the UI (`col` in UTF-8 bytes).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Focus {
    pub line: usize,
    pub col: usize,
}

#[derive(Clone, Debug)]
pub struct Note {
    /// Unix seconds.
    pub created: i64,
    /// Unix seconds.
    pub modified: i64,
    /// One line of text per note line: `# ` = title, `- ` = bullet
    /// (preceded by two spaces per nesting level), otherwise normal text.
    pub text: String,
    /// Id of the folder the note is filed in (`None`: not in any folder).
    pub folder: Option<u32>,
}

/// A folder notes can be filed in. Ids start at 1 and never change, so a
/// folder can be renamed without touching its notes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub id: u32,
    pub name: String,
}

/// Everything stored in the notes file.
#[derive(Clone, Debug, Default)]
pub struct Store {
    pub folders: Vec<Folder>,
    pub notes: Vec<Note>,
}

impl Note {
    pub fn blank(now: i64) -> Self {
        Note::blank_in(now, None)
    }

    pub fn blank_in(now: i64, folder: Option<u32>) -> Self {
        Note {
            created: now,
            modified: now,
            text: String::new(),
            folder,
        }
    }

    pub fn lines(&self) -> Vec<Line> {
        text_to_lines(&self.text)
    }

    /// A note is blank if all of its lines are empty (excluding markers).
    pub fn is_blank(&self) -> bool {
        self.parsed().all(|l| l.text.trim().is_empty())
    }

    /// Text of the first non-empty line (displayed in the history list).
    pub fn title(&self) -> String {
        self.parsed()
            .map(|l| l.text)
            .find(|t| !t.trim().is_empty())
            .unwrap_or_default()
    }

    fn parsed(&self) -> impl Iterator<Item = Line> + '_ {
        self.text.split('\n').map(parse_line)
    }
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

pub const MIN_FONT: u32 = 10;
pub const MAX_FONT: u32 = 32;
pub const DEFAULT_FONT: u32 = 15;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Base font size for note text, in pixels.
    pub font_size: u32,
    /// Notes directory; `None` = default directory.
    pub notes_dir: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            font_size: DEFAULT_FONT,
            notes_dir: None,
        }
    }
}

/// The `key=value` lines of a small config file, trimmed. Lines without `=`
/// are skipped. Shared by `settings.conf` and `window.conf`.
pub fn key_values(s: &str) -> impl Iterator<Item = (&str, &str)> {
    s.lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.trim(), value.trim()))
}

/// `key=value` format, one per line. Lenient: unknown lines are ignored.
pub fn parse_settings(s: &str) -> Settings {
    let mut st = Settings::default();
    for (key, value) in key_values(s) {
        match key {
            "font_size" => {
                if let Ok(n) = value.parse::<u32>() {
                    st.font_size = n.clamp(MIN_FONT, MAX_FONT);
                }
            }
            "notes_dir" if !value.is_empty() => st.notes_dir = Some(value.to_owned()),
            _ => {}
        }
    }
    st
}

pub fn format_settings(s: &Settings) -> String {
    let mut out = format!("font_size={}\n", s.font_size);
    if let Some(dir) = &s.notes_dir {
        out.push_str(&format!("notes_dir={dir}\n"));
    }
    out
}

// ---------------------------------------------------------------------------
// Text <-> lines
// ---------------------------------------------------------------------------

/// Splits a title (`# `) or a bullet (`- ` / `* `, preceded by spaces: two
/// spaces = one nesting level) into its kind, its text and its level.
fn split_marker(s: &str) -> Option<(Kind, &str, usize)> {
    if let Some(t) = s.strip_prefix("# ") {
        return Some((Kind::Title, t, 0));
    }
    let rest = s.trim_start_matches(' ');
    let spaces = s.len() - rest.len();
    let t = rest
        .strip_prefix("- ")
        .or_else(|| rest.strip_prefix("* "))?;
    Some((Kind::Bullet, t, (spaces / 2).min(MAX_LEVEL)))
}

fn parse_marker(s: &str) -> Option<Line> {
    split_marker(s).map(|(kind, text, level)| Line::new(kind, text, level))
}

/// Parses a stored line: a leading `\` escapes normal text that
/// would otherwise look like a marker.
pub fn parse_line(s: &str) -> Line {
    parse_marker(s).unwrap_or_else(|| Line::normal(s.strip_prefix('\\').unwrap_or(s)))
}

/// Parses a pasted line: no `\` escaping.
fn parse_pasted(s: &str) -> Line {
    parse_marker(s).unwrap_or_else(|| Line::normal(s))
}

/// Whether normal text must be escaped with `\` to survive a round trip.
fn looks_like_marker(t: &str) -> bool {
    t.starts_with('\\') || split_marker(t).is_some()
}

/// Inverse of `lines_to_text`. Never empty: an empty text is one empty line.
pub fn text_to_lines(text: &str) -> Vec<Line> {
    text.split('\n').map(parse_line).collect()
}

pub fn lines_to_text(lines: &[Line]) -> String {
    let mut out = String::new();
    for (i, l) in lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        match l.kind {
            Kind::Title => {
                out.push_str("# ");
                out.push_str(&l.text);
            }
            Kind::Bullet => {
                out.push_str(&"  ".repeat(l.level.min(MAX_LEVEL)));
                out.push_str("- ");
                out.push_str(&l.text);
            }
            Kind::Normal => {
                if looks_like_marker(&l.text) {
                    out.push('\\');
                }
                out.push_str(&l.text);
            }
        }
    }
    out
}

/// Markdown export (copy button): same markers as `lines_to_text`, but
/// without `\` escaping. A blank line is added after a list followed by
/// normal text, otherwise Markdown would merge that text into the last item.
pub fn lines_to_markdown(lines: &[Line]) -> String {
    let mut out = String::new();
    for (i, l) in lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
            let after_list = lines[i - 1].kind == Kind::Bullet;
            if after_list && l.kind == Kind::Normal && !l.text.is_empty() {
                out.push('\n');
            }
        }
        match l.kind {
            Kind::Title => out.push_str("# "),
            Kind::Bullet => {
                out.push_str(&"  ".repeat(l.level.min(MAX_LEVEL)));
                out.push_str("- ");
            }
            Kind::Normal => {}
        }
        out.push_str(&l.text);
    }
    out
}

// ---------------------------------------------------------------------------
// File format (zero dependencies):
//   "NOTES1\n" followed, for each note, by:
//   "<created> <modified> <byte length>\n<text>\n"
//
// "NOTES2" adds folders. It is only written when there is at least one folder
// or a filed note (otherwise the file stays NOTES1, readable by older versions):
//   "NOTES2\n", then folder records "F <id> <byte length>\n<name>\n", then
//   note records "<created> <modified> <byte length> <folder id or 0>\n<text>\n".
// ---------------------------------------------------------------------------

pub fn encode<'a>(folders: &[Folder], notes: impl IntoIterator<Item = &'a Note>) -> Vec<u8> {
    let notes: Vec<&Note> = notes.into_iter().collect();
    let with_folders = !folders.is_empty() || notes.iter().any(|n| n.folder.is_some());
    let mut out = Vec::new();
    out.extend_from_slice(if with_folders {
        b"NOTES2\n"
    } else {
        b"NOTES1\n"
    });
    for f in folders {
        out.extend_from_slice(format!("F {} {}\n", f.id, f.name.len()).as_bytes());
        out.extend_from_slice(f.name.as_bytes());
        out.push(b'\n');
    }
    for n in notes {
        let header = if with_folders {
            format!(
                "{} {} {} {}\n",
                n.created,
                n.modified,
                n.text.len(),
                n.folder.unwrap_or(0)
            )
        } else {
            format!("{} {} {}\n", n.created, n.modified, n.text.len())
        };
        out.extend_from_slice(header.as_bytes());
        out.extend_from_slice(n.text.as_bytes());
        out.push(b'\n');
    }
    out
}

/// Lenient: stops at the first unreadable record and keeps the rest.
pub fn decode(data: &[u8]) -> Store {
    enum Record {
        Folder(u32),
        Note(i64, i64, u32),
    }

    let mut store = Store::default();
    let Some(mut rest) = data
        .strip_prefix(b"NOTES2\n")
        .or_else(|| data.strip_prefix(b"NOTES1\n"))
    else {
        return store;
    };
    while !rest.is_empty() {
        let Some(nl) = rest.iter().position(|&b| b == b'\n') else {
            break;
        };
        let Ok(header) = std::str::from_utf8(&rest[..nl]) else {
            break;
        };
        let fields: Vec<&str> = header.split_whitespace().collect();
        let (record, len) = match fields.as_slice() {
            ["F", id, len] => {
                let (Ok(id), Ok(len)) = (id.parse::<u32>(), len.parse::<usize>()) else {
                    break;
                };
                (Record::Folder(id), len)
            }
            [c, m, l] | [c, m, l, _] => {
                let folder = fields.get(3).map_or(Ok(0), |f| f.parse::<u32>());
                let (Ok(created), Ok(modified), Ok(len), Ok(folder)) = (
                    c.parse::<i64>(),
                    m.parse::<i64>(),
                    l.parse::<usize>(),
                    folder,
                ) else {
                    break;
                };
                (Record::Note(created, modified, folder), len)
            }
            _ => break,
        };
        let body = &rest[nl + 1..];
        if body.len() < len {
            break;
        }
        let Ok(text) = std::str::from_utf8(&body[..len]) else {
            break;
        };
        match record {
            Record::Folder(id) => store.folders.push(Folder {
                id,
                name: text.to_owned(),
            }),
            Record::Note(created, modified, folder) => store.notes.push(Note {
                created,
                modified,
                text: text.to_owned(),
                folder: (folder != 0).then_some(folder),
            }),
        }
        rest = &body[len..];
        if let Some(r) = rest.strip_prefix(b"\n") {
            rest = r;
        }
    }
    store
}

// ---------------------------------------------------------------------------
// Editing operations. Each modifies `lines` and returns, if needed, the
// position where the UI should place the cursor.
// ---------------------------------------------------------------------------

/// Clamps `i` to a valid character boundary in `s`.
fn clamp_boundary(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Line `idx` was modified by the user (typing, pasting, undoing...).
/// `cursor` is the cursor position (in bytes) after the modification.
pub fn apply_edit(
    lines: &mut Vec<Line>,
    idx: usize,
    new_text: &str,
    cursor: usize,
) -> Option<Focus> {
    if idx >= lines.len() {
        return None;
    }

    // Multi-line paste: split into separate lines.
    if new_text.contains(['\n', '\r']) {
        let norm = new_text.replace("\r\n", "\n").replace('\r', "\n");
        let pieces: Vec<&str> = norm.split('\n').collect();
        lines[idx].text = pieces[0].to_owned();
        let mut offset = pieces[0].len() + 1;
        let mut last_start = 0;
        for (n, p) in pieces.iter().enumerate().skip(1) {
            lines.insert(idx + n, parse_pasted(p));
            last_start = offset;
            offset += p.len() + 1;
        }
        let at = idx + pieces.len() - 1;
        let marker = pieces[pieces.len() - 1].len() - lines[at].text.len();
        let col = cursor.saturating_sub(last_start).saturating_sub(marker);
        let col = clamp_boundary(&lines[at].text, col);
        return Some(Focus { line: at, col });
    }

    // Markdown-style shortcuts: "# " or "- " at the start of a normal line.
    if lines[idx].kind == Kind::Normal
        && let Some(m) = parse_marker(new_text)
    {
        let marker = new_text.len() - m.text.len();
        let col = clamp_boundary(&m.text, cursor.saturating_sub(marker));
        lines[idx] = m;
        return Some(Focus { line: idx, col });
    }

    lines[idx].text = new_text.to_owned();
    None
}

/// Enter: splits the line at the cursor. An empty bullet moves up one level,
/// then exits the list.
pub fn press_enter(lines: &mut Vec<Line>, idx: usize, cursor: usize) -> Option<Focus> {
    let line = lines.get_mut(idx)?;
    if line.kind == Kind::Bullet && line.text.is_empty() {
        if line.level > 0 {
            line.level -= 1;
        } else {
            line.kind = Kind::Normal;
        }
        return Some(Focus { line: idx, col: 0 });
    }
    let (next_kind, next_level) = if line.kind == Kind::Bullet {
        (Kind::Bullet, line.level)
    } else {
        (Kind::Normal, 0)
    };
    let new_line = |text: String| Line::new(next_kind, text, next_level);
    let at = clamp_boundary(&line.text, cursor);
    if at == 0 && !line.text.is_empty() {
        // Enter at the start of a line: insert an empty line above.
        lines.insert(idx, new_line(String::new()));
    } else {
        let tail = line.text.split_off(at);
        lines.insert(idx + 1, new_line(tail));
    }
    Some(Focus {
        line: idx + 1,
        col: 0,
    })
}

/// Backspace at the start of a line: nested bullet -> moves up one level;
/// title/bullet -> normal text; otherwise merges with the previous line.
/// `None` = nothing to do.
pub fn backspace_at_start(lines: &mut Vec<Line>, idx: usize) -> Option<Focus> {
    let line = lines.get_mut(idx)?;
    if line.kind == Kind::Bullet && line.level > 0 {
        line.level -= 1;
        return Some(Focus { line: idx, col: 0 });
    }
    if line.kind != Kind::Normal {
        line.kind = Kind::Normal;
        line.level = 0;
        return Some(Focus { line: idx, col: 0 });
    }
    if idx == 0 {
        return None;
    }
    let removed = lines.remove(idx);
    let prev = &mut lines[idx - 1];
    let col = prev.text.len();
    prev.text.push_str(&removed.text);
    Some(Focus { line: idx - 1, col })
}

/// Delete at the end of a line: merges the next line into this one.
pub fn delete_at_end(lines: &mut Vec<Line>, idx: usize, cursor: usize) -> Option<Focus> {
    let len = lines.get(idx)?.text.len();
    if cursor != len || idx + 1 >= lines.len() {
        return None;
    }
    let next = lines.remove(idx + 1);
    lines[idx].text.push_str(&next.text);
    Some(Focus {
        line: idx,
        col: len,
    })
}

/// Tab / Shift+Tab: changes bullet indentation.
/// Returns `true` if anything changed.
pub fn change_indent(lines: &mut [Line], idx: usize, deeper: bool) -> bool {
    let Some(line) = lines.get_mut(idx) else {
        return false;
    };
    if line.kind != Kind::Bullet {
        return false;
    }
    if deeper && line.level < MAX_LEVEL {
        line.level += 1;
        true
    } else if !deeper && line.level > 0 {
        line.level -= 1;
        true
    } else {
        false
    }
}

/// Up/Down arrow from the first/last visual line of a line.
pub fn neighbor(lines: &[Line], idx: usize, down: bool, col: usize) -> Option<Focus> {
    let target = if down { idx + 1 } else { idx.checked_sub(1)? };
    let line = lines.get(target)?;
    Some(Focus {
        line: target,
        col: clamp_boundary(&line.text, col),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(kind: Kind, text: &str) -> Line {
        Line {
            kind,
            text: text.into(),
            level: 0,
        }
    }

    fn b(level: usize, text: &str) -> Line {
        Line {
            kind: Kind::Bullet,
            text: text.into(),
            level,
        }
    }

    #[test]
    fn text_round_trip() {
        let lines = vec![
            l(Kind::Title, "Title"),
            l(Kind::Normal, "- not a bullet"),
            b(0, "one"),
            l(Kind::Normal, ""),
        ];
        let text = lines_to_text(&lines);
        assert_eq!(text, "# Title\n\\- not a bullet\n- one\n");
        let back = text_to_lines(&text);
        assert_eq!(back, lines);
    }

    #[test]
    fn markdown_export_has_no_escaping() {
        let lines = vec![
            l(Kind::Title, "Title"),
            l(Kind::Normal, "- not escaped"),
            b(0, "one"),
            b(1, "nested"),
            l(Kind::Normal, "after the list"),
            b(0, "two"),
            l(Kind::Normal, ""),
            l(Kind::Normal, "end"),
        ];
        assert_eq!(
            lines_to_markdown(&lines),
            "# Title\n- not escaped\n- one\n  - nested\n\nafter the list\n- two\n\nend"
        );
    }

    #[test]
    fn nested_bullets_round_trip() {
        let lines = vec![b(0, "a"), b(1, "b"), b(2, "c"), l(Kind::Normal, "  - text")];
        let text = lines_to_text(&lines);
        assert_eq!(text, "- a\n  - b\n    - c\n\\  - text");
        let back = text_to_lines(&text);
        assert_eq!(back, lines);
    }

    #[test]
    fn file_round_trip() {
        let notes = vec![
            Note {
                created: 1,
                modified: 2,
                text: "é\nline 2".into(),
                folder: None,
            },
            Note {
                created: 3,
                modified: 4,
                text: String::new(),
                folder: None,
            },
        ];
        let back = decode(&encode(&[], &notes)).notes;
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].text, "é\nline 2");
        assert_eq!((back[0].created, back[0].modified), (1, 2));
        assert_eq!(back[1].text, "");
    }

    #[test]
    fn settings_round_trip() {
        let s = Settings {
            font_size: 18,
            notes_dir: Some("C:\\Users\\me\\personal=notes".into()),
        };
        assert_eq!(parse_settings(&format_settings(&s)), s);
        assert_eq!(parse_settings("font_size=999\n").font_size, MAX_FONT);
        assert_eq!(parse_settings("anything"), Settings::default());
    }

    #[test]
    fn enter_splits_and_continues_bullets() {
        let mut v = vec![b(1, "abcd")];
        assert_eq!(press_enter(&mut v, 0, 2), Some(Focus { line: 1, col: 0 }));
        assert_eq!(v, vec![b(1, "ab"), b(1, "cd")]);
    }

    #[test]
    fn enter_on_empty_bullet_outdents_then_leaves_list() {
        let mut v = vec![b(1, "")];
        press_enter(&mut v, 0, 0).unwrap();
        assert_eq!(v, vec![b(0, "")]);
        press_enter(&mut v, 0, 0).unwrap();
        assert_eq!(v, vec![l(Kind::Normal, "")]);
    }

    #[test]
    fn backspace_converts_then_merges() {
        let mut v = vec![l(Kind::Normal, "ab"), l(Kind::Title, "cd")];
        assert_eq!(
            backspace_at_start(&mut v, 1),
            Some(Focus { line: 1, col: 0 })
        );
        assert_eq!(v[1].kind, Kind::Normal);
        assert_eq!(
            backspace_at_start(&mut v, 1),
            Some(Focus { line: 0, col: 2 })
        );
        assert_eq!(v, vec![l(Kind::Normal, "abcd")]);
        assert_eq!(backspace_at_start(&mut v, 0), None);
    }

    #[test]
    fn backspace_on_nested_bullet_outdents_first() {
        let mut v = vec![b(1, "x")];
        assert!(backspace_at_start(&mut v, 0).is_some());
        assert_eq!(v, vec![b(0, "x")]);
        assert!(backspace_at_start(&mut v, 0).is_some());
        assert_eq!(v, vec![l(Kind::Normal, "x")]);
        assert_eq!(backspace_at_start(&mut v, 0), None);
    }

    #[test]
    fn indent_and_outdent() {
        let mut v = vec![b(0, "a"), l(Kind::Normal, "x")];
        assert!(change_indent(&mut v, 0, true));
        assert_eq!(v[0].level, 1);
        assert!(!change_indent(&mut v, 1, true)); // not a bullet
        assert!(change_indent(&mut v, 0, false));
        assert!(!change_indent(&mut v, 0, false)); // already at level 0
        for _ in 0..10 {
            change_indent(&mut v, 0, true);
        }
        assert_eq!(v[0].level, MAX_LEVEL);
    }

    #[test]
    fn markdown_shortcut_and_paste() {
        let mut v = vec![l(Kind::Normal, "")];
        assert_eq!(
            apply_edit(&mut v, 0, "# ", 2),
            Some(Focus { line: 0, col: 0 })
        );
        assert_eq!(v, vec![l(Kind::Title, "")]);

        let mut p = vec![l(Kind::Normal, "")];
        let f = apply_edit(&mut p, 0, "a\n# b\n  - c", 11).unwrap();
        assert_eq!(
            p,
            vec![l(Kind::Normal, "a"), l(Kind::Title, "b"), b(1, "c")]
        );
        assert_eq!(f, Focus { line: 2, col: 1 });
    }

    fn rec(created: i64, text: &str) -> Note {
        Note {
            created,
            modified: created,
            text: text.into(),
            folder: None,
        }
    }

    // --- Parsing and serialization ---------------------------------------

    #[test]
    fn parse_line_recognizes_markers() {
        assert_eq!(parse_line("# T"), l(Kind::Title, "T"));
        assert_eq!(parse_line("- a"), b(0, "a"));
        assert_eq!(parse_line("* a"), b(0, "a"));
        assert_eq!(parse_line("- "), b(0, ""));
        assert_eq!(parse_line("   - a"), b(1, "a")); // the odd space is ignored
        assert_eq!(parse_line("    - a"), b(2, "a"));
        let deep = format!("{}- a", " ".repeat(40));
        assert_eq!(parse_line(&deep), b(MAX_LEVEL, "a"));
    }

    #[test]
    fn parse_line_keeps_everything_else_as_normal_text() {
        for s in ["", "text", "#T", "-", "-a", "  # x", " text"] {
            assert_eq!(parse_line(s), l(Kind::Normal, s), "{s:?}");
        }
    }

    #[test]
    fn backslash_escapes_marker_lookalikes() {
        assert_eq!(parse_line("\\# x"), l(Kind::Normal, "# x"));
        assert_eq!(parse_line("\\- x"), l(Kind::Normal, "- x"));
        assert_eq!(parse_line("\\"), l(Kind::Normal, ""));
    }

    #[test]
    fn every_kind_of_line_survives_a_text_round_trip() {
        let texts = [
            "", "a", "a b", "- a", "* a", "# a", "#a", "-", "\\", "\\a", "\\- a", "  - a", " # a",
            "é",
        ];
        let mut lines = Vec::new();
        for t in texts {
            lines.push(l(Kind::Normal, t));
            lines.push(l(Kind::Title, t));
            for level in 0..=MAX_LEVEL {
                lines.push(b(level, t));
            }
        }
        for line in lines {
            let text = lines_to_text(std::slice::from_ref(&line));
            assert_eq!(text_to_lines(&text), vec![line.clone()], "{line:?}");
        }
    }

    #[test]
    fn lines_to_text_clamps_level_and_escapes_markers() {
        assert_eq!(
            lines_to_text(&[b(MAX_LEVEL + 3, "x")]),
            format!("{}- x", "  ".repeat(MAX_LEVEL))
        );
        assert_eq!(
            lines_to_text(&[l(Kind::Normal, "* x"), l(Kind::Normal, "#x")]),
            "\\* x\n#x"
        );
        assert_eq!(lines_to_text(&[]), "");
    }

    #[test]
    fn empty_text_is_one_empty_line() {
        assert_eq!(text_to_lines(""), vec![l(Kind::Normal, "")]);
        assert_eq!(text_to_lines("a\n\nb").len(), 3);
    }

    // --- Note --------------------------------------------------------------

    #[test]
    fn blank_note() {
        let note = Note::blank(42);
        assert_eq!((note.created, note.modified), (42, 42));
        assert!(note.is_blank());
        assert_eq!(note.title(), "");
        assert_eq!(note.lines(), vec![l(Kind::Normal, "")]);
    }

    #[test]
    fn title_is_the_first_non_empty_line_without_its_marker() {
        assert_eq!(rec(0, "\n \n# Hello\nworld").title(), "Hello");
        assert_eq!(rec(0, "  - item").title(), "item");
        assert_eq!(rec(0, "\\# literal").title(), "# literal");
    }

    #[test]
    fn blank_means_no_visible_text() {
        assert!(rec(0, "").is_blank());
        assert!(rec(0, "# \n- \n   ").is_blank());
        assert!(!rec(0, "# \n- x").is_blank());
    }

    // --- Settings ----------------------------------------------------------

    #[test]
    fn key_values_trims_and_skips_lines_without_equals() {
        let got: Vec<_> = key_values(" a = 1 \nnope\nb=x=y\n").collect();
        assert_eq!(got, vec![("a", "1"), ("b", "x=y")]);
    }

    #[test]
    fn settings_parsing_is_lenient() {
        assert_eq!(
            parse_settings("font_size=abc\nfont_size=-3\n"),
            Settings::default()
        );
        assert_eq!(parse_settings("font_size=1").font_size, MIN_FONT);
        assert_eq!(
            parse_settings(" font_size = 20 \n notes_dir = /tmp/x \n"),
            Settings {
                font_size: 20,
                notes_dir: Some("/tmp/x".into())
            }
        );
        assert_eq!(parse_settings("notes_dir=\n").notes_dir, None);
        assert_eq!(parse_settings("font_size=20\nfont_size=21").font_size, 21);
        assert_eq!(parse_settings("unknown=1\n=\n\n"), Settings::default());
    }

    #[test]
    fn format_settings_output() {
        assert_eq!(
            format_settings(&Settings::default()),
            format!("font_size={DEFAULT_FONT}\n")
        );
        let s = Settings {
            font_size: 12,
            notes_dir: Some("/a b".into()),
        };
        assert_eq!(format_settings(&s), "font_size=12\nnotes_dir=/a b\n");
    }

    // --- File format -------------------------------------------------------

    #[test]
    fn encode_layout() {
        assert_eq!(encode(&[], &Vec::<Note>::new()), b"NOTES1\n".to_vec());
        let note = Note {
            created: 1,
            modified: 2,
            text: "ab".into(),
            folder: None,
        };
        assert_eq!(encode(&[], &[note]), b"NOTES1\n1 2 2\nab\n".to_vec());
    }

    #[test]
    fn decode_rejects_unknown_data() {
        assert!(decode(b"").notes.is_empty());
        assert!(decode(b"garbage").notes.is_empty());
        assert!(decode(b"NOTES1\n").notes.is_empty());
    }

    #[test]
    fn decode_stops_at_the_first_damaged_record() {
        assert!(decode(b"NOTES1\nx y z\nabc\n").notes.is_empty());
        assert!(decode(b"NOTES1\n1 2\n").notes.is_empty());
        assert!(decode(b"NOTES1\n1 2 2\n\xff\xfe\n").notes.is_empty());

        // Truncated body: the first note is kept.
        let data = encode(&[], &[rec(1, "first"), rec(2, "second")]);
        let notes = decode(&data[..data.len() - 3]).notes;
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].text, "first");

        // Garbage after a valid record.
        let mut data = encode(&[], &[rec(1, "first")]);
        data.extend_from_slice(b"junk");
        assert_eq!(decode(&data).notes.len(), 1);
    }

    #[test]
    fn decode_tolerates_a_missing_final_newline() {
        let mut data = encode(&[], &[rec(1, "first"), rec(2, "second")]);
        data.pop();
        let notes = decode(&data).notes;
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[1].text, "second");
    }

    #[test]
    fn text_that_looks_like_a_record_header_round_trips() {
        let notes = vec![rec(-5, "1 2 3\nx"), rec(7, "after")];
        let back = decode(&encode(&[], &notes)).notes;
        assert_eq!(back.len(), 2);
        assert_eq!((back[0].created, back[0].text.as_str()), (-5, "1 2 3\nx"));
        assert_eq!(back[1].text, "after");
    }

    #[test]
    fn files_without_folders_stay_in_the_old_format() {
        let data = encode(&[], &[rec(1, "a")]);
        assert!(data.starts_with(b"NOTES1\n"));
    }

    #[test]
    fn folders_round_trip_and_filed_notes_keep_their_folder() {
        let folders = vec![
            Folder {
                id: 1,
                name: "Work".into(),
            },
            Folder {
                id: 7,
                name: "Perso é\n2".into(),
            },
        ];
        let mut filed = rec(2, "in work");
        filed.folder = Some(7);
        let data = encode(&folders, &[rec(1, "loose"), filed]);
        assert!(data.starts_with(b"NOTES2\n"));

        let back = decode(&data);
        assert_eq!(back.folders, folders);
        assert_eq!(back.notes.len(), 2);
        assert_eq!(back.notes[0].folder, None);
        assert_eq!(back.notes[1].folder, Some(7));
        assert_eq!(back.notes[1].text, "in work");
    }

    #[test]
    fn empty_folders_are_kept() {
        let folders = vec![Folder {
            id: 3,
            name: "Empty".into(),
        }];
        let back = decode(&encode(&folders, &[]));
        assert_eq!(back.folders, folders);
        assert!(back.notes.is_empty());
    }

    #[test]
    fn old_files_load_without_folders() {
        let store = decode(b"NOTES1\n1 2 2\nab\n");
        assert!(store.folders.is_empty());
        assert_eq!(store.notes.len(), 1);
        assert_eq!(store.notes[0].folder, None);
    }

    #[test]
    fn damaged_folder_records_stop_the_decoding() {
        assert!(decode(b"NOTES2\nF x 3\nabc\n").folders.is_empty());
        assert!(decode(b"NOTES2\nF 1 9\nabc\n").folders.is_empty());
        assert!(decode(b"NOTES2\n1 2 2 x\nab\n").notes.is_empty());
    }

    // --- Editing -----------------------------------------------------------

    #[test]
    fn clamp_boundary_never_splits_a_character() {
        assert_eq!(clamp_boundary("é", 1), 0);
        assert_eq!(clamp_boundary("é", 2), 2);
        assert_eq!(clamp_boundary("é", 9), 2);
        assert_eq!(clamp_boundary("", 3), 0);
        assert_eq!(clamp_boundary("aé", 2), 1);
    }

    #[test]
    fn apply_edit_ignores_an_unknown_line() {
        let mut v = vec![l(Kind::Normal, "a")];
        assert_eq!(apply_edit(&mut v, 3, "x", 1), None);
        assert_eq!(v, vec![l(Kind::Normal, "a")]);
    }

    #[test]
    fn apply_edit_plain_typing_only_updates_the_text() {
        let mut v = vec![b(1, "ab")];
        assert_eq!(apply_edit(&mut v, 0, "abc", 3), None);
        assert_eq!(v, vec![b(1, "abc")]);
    }

    #[test]
    fn markdown_shortcuts_only_apply_to_normal_lines() {
        let mut v = vec![l(Kind::Title, "")];
        assert_eq!(apply_edit(&mut v, 0, "- x", 3), None);
        assert_eq!(v, vec![l(Kind::Title, "- x")]);
    }

    #[test]
    fn markdown_shortcut_variants() {
        // (typed text, cursor, expected line, expected cursor column)
        let cases = [
            ("- ", 2, b(0, ""), 0),
            ("* ", 2, b(0, ""), 0),
            ("  - ", 4, b(1, ""), 0),
            ("- abc", 5, b(0, "abc"), 3),
            ("- abc", 1, b(0, "abc"), 0),
            ("# é", 4, l(Kind::Title, "é"), 2),
        ];
        for (typed, cursor, line, col) in cases {
            let mut v = vec![l(Kind::Normal, "")];
            assert_eq!(
                apply_edit(&mut v, 0, typed, cursor),
                Some(Focus { line: 0, col }),
                "{typed:?}"
            );
            assert_eq!(v, vec![line], "{typed:?}");
        }
    }

    #[test]
    fn multi_line_paste_in_the_middle_of_a_line() {
        // "XY" with "a\nb" pasted between X and Y.
        let mut v = vec![l(Kind::Normal, "")];
        assert_eq!(
            apply_edit(&mut v, 0, "Xa\nbY", 4),
            Some(Focus { line: 1, col: 1 })
        );
        assert_eq!(v, vec![l(Kind::Normal, "Xa"), l(Kind::Normal, "bY")]);
    }

    #[test]
    fn multi_line_paste_keeps_the_kind_of_the_first_line() {
        let mut v = vec![b(1, "")];
        assert_eq!(
            apply_edit(&mut v, 0, "a\nb", 3),
            Some(Focus { line: 1, col: 1 })
        );
        assert_eq!(v, vec![b(1, "a"), l(Kind::Normal, "b")]);
    }

    #[test]
    fn multi_line_paste_with_trailing_newline_and_crlf() {
        let mut v = vec![l(Kind::Normal, "")];
        assert_eq!(
            apply_edit(&mut v, 0, "a\n", 2),
            Some(Focus { line: 1, col: 0 })
        );
        assert_eq!(v, vec![l(Kind::Normal, "a"), l(Kind::Normal, "")]);

        for pasted in ["a\r\nb", "a\rb"] {
            let mut v = vec![l(Kind::Normal, "")];
            let f = apply_edit(&mut v, 0, pasted, pasted.len()).unwrap();
            assert_eq!(v, vec![l(Kind::Normal, "a"), l(Kind::Normal, "b")]);
            assert_eq!(f, Focus { line: 1, col: 1 });
        }
    }

    #[test]
    fn enter_in_the_middle_of_normal_and_title_lines() {
        let mut v = vec![l(Kind::Normal, "ab")];
        assert_eq!(press_enter(&mut v, 0, 2), Some(Focus { line: 1, col: 0 }));
        assert_eq!(v, vec![l(Kind::Normal, "ab"), l(Kind::Normal, "")]);

        let mut t = vec![l(Kind::Title, "abcd")];
        assert_eq!(press_enter(&mut t, 0, 2), Some(Focus { line: 1, col: 0 }));
        assert_eq!(t, vec![l(Kind::Title, "ab"), l(Kind::Normal, "cd")]);
    }

    #[test]
    fn enter_at_the_start_pushes_the_line_down() {
        let mut v = vec![b(1, "ab")];
        assert_eq!(press_enter(&mut v, 0, 0), Some(Focus { line: 1, col: 0 }));
        assert_eq!(v, vec![b(1, ""), b(1, "ab")]);
    }

    #[test]
    fn enter_never_splits_a_character() {
        let mut v = vec![l(Kind::Normal, "é")];
        press_enter(&mut v, 0, 1).unwrap();
        assert_eq!(v, vec![l(Kind::Normal, ""), l(Kind::Normal, "é")]);

        let mut w = vec![l(Kind::Normal, "aé")];
        press_enter(&mut w, 0, 2).unwrap();
        assert_eq!(w, vec![l(Kind::Normal, "a"), l(Kind::Normal, "é")]);
    }

    #[test]
    fn enter_on_an_empty_line_and_on_an_unknown_line() {
        let mut v = vec![l(Kind::Normal, "")];
        assert_eq!(press_enter(&mut v, 0, 0), Some(Focus { line: 1, col: 0 }));
        assert_eq!(v.len(), 2);
        assert_eq!(press_enter(&mut v, 9, 0), None);
    }

    #[test]
    fn backspace_merge_reports_the_cursor_in_bytes() {
        let mut v = vec![l(Kind::Normal, "é"), l(Kind::Normal, "x")];
        assert_eq!(
            backspace_at_start(&mut v, 1),
            Some(Focus { line: 0, col: 2 })
        );
        assert_eq!(v, vec![l(Kind::Normal, "éx")]);
    }

    #[test]
    fn backspace_merges_into_a_title_and_ignores_an_unknown_line() {
        let mut v = vec![l(Kind::Title, "ab"), l(Kind::Normal, "c")];
        assert_eq!(
            backspace_at_start(&mut v, 1),
            Some(Focus { line: 0, col: 2 })
        );
        assert_eq!(v, vec![l(Kind::Title, "abc")]);
        assert_eq!(backspace_at_start(&mut v, 5), None);
    }

    #[test]
    fn backspace_turns_a_title_at_the_top_into_normal_text() {
        let mut v = vec![l(Kind::Title, "x")];
        assert_eq!(
            backspace_at_start(&mut v, 0),
            Some(Focus { line: 0, col: 0 })
        );
        assert_eq!(v, vec![l(Kind::Normal, "x")]);
    }

    #[test]
    fn delete_merges_the_next_line_only_at_the_end() {
        let mut v = vec![l(Kind::Normal, "ab"), l(Kind::Title, "cd")];
        assert_eq!(delete_at_end(&mut v, 0, 1), None);
        assert_eq!(v.len(), 2);
        assert_eq!(delete_at_end(&mut v, 0, 2), Some(Focus { line: 0, col: 2 }));
        assert_eq!(v, vec![l(Kind::Normal, "abcd")]);
        assert_eq!(delete_at_end(&mut v, 0, 4), None); // last line
        assert_eq!(delete_at_end(&mut v, 7, 0), None); // unknown line
    }

    #[test]
    fn neighbor_moves_and_clamps_the_column() {
        let v = vec![l(Kind::Normal, "ab"), l(Kind::Normal, "é")];
        assert_eq!(neighbor(&v, 0, true, 1), Some(Focus { line: 1, col: 0 }));
        assert_eq!(neighbor(&v, 1, false, 2), Some(Focus { line: 0, col: 2 }));
        assert_eq!(neighbor(&v, 0, false, 0), None);
        assert_eq!(neighbor(&v, 1, true, 0), None);
        assert_eq!(neighbor(&v, 9, false, 0), None);
    }

    #[test]
    fn change_indent_ignores_an_unknown_line() {
        let mut v = vec![b(0, "a")];
        assert!(!change_indent(&mut v, 4, true));
    }
}
