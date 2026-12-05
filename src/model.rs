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
}

impl Note {
    pub fn blank(now: i64) -> Self {
        Note {
            created: now,
            modified: now,
            text: String::new(),
        }
    }

    pub fn lines(&self) -> Vec<Line> {
        self.text.split('\n').map(parse_line).collect()
    }

    /// A note is blank if all of its lines are empty (excluding markers).
    pub fn is_blank(&self) -> bool {
        self.text
            .split('\n')
            .map(parse_line)
            .all(|l| l.text.trim().is_empty())
    }

    /// Text of the first non-empty line (displayed in the history list).
    pub fn title(&self) -> String {
        self.text
            .split('\n')
            .map(parse_line)
            .map(|l| l.text)
            .find(|t| !t.trim().is_empty())
            .unwrap_or_default()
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

/// `key=value` format, one per line. Lenient: unknown lines are ignored.
pub fn parse_settings(s: &str) -> Settings {
    let mut st = Settings::default();
    for line in s.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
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

/// Recognizes a title (`# `) or a bullet (`- ` / `* `, preceded by spaces:
/// two spaces = one nesting level).
fn parse_marker(s: &str) -> Option<Line> {
    if let Some(t) = s.strip_prefix("# ") {
        return Some(Line {
            kind: Kind::Title,
            text: t.to_owned(),
            level: 0,
        });
    }
    let rest = s.trim_start_matches(' ');
    let spaces = s.len() - rest.len();
    let t = rest
        .strip_prefix("- ")
        .or_else(|| rest.strip_prefix("* "))?;
    Some(Line {
        kind: Kind::Bullet,
        text: t.to_owned(),
        level: (spaces / 2).min(MAX_LEVEL),
    })
}

fn normal(text: &str) -> Line {
    Line {
        kind: Kind::Normal,
        text: text.to_owned(),
        level: 0,
    }
}

/// Parses a stored line: a leading `\` escapes normal text that
/// would otherwise look like a marker.
pub fn parse_line(s: &str) -> Line {
    parse_marker(s).unwrap_or_else(|| normal(s.strip_prefix('\\').unwrap_or(s)))
}

/// Parses a pasted line: no `\` escaping.
fn parse_pasted(s: &str) -> Line {
    parse_marker(s).unwrap_or_else(|| normal(s))
}

fn looks_like_marker(t: &str) -> bool {
    let rest = t.trim_start_matches(' ');
    t.starts_with("# ") || rest.starts_with("- ") || rest.starts_with("* ") || t.starts_with('\\')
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

// ---------------------------------------------------------------------------
// File format (zero dependencies):
//   "NOTES1\n" followed, for each note, by:
//   "<created> <modified> <byte length>\n<text>\n"
// ---------------------------------------------------------------------------

pub fn encode<'a>(notes: impl IntoIterator<Item = &'a Note>) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"NOTES1\n");
    for n in notes {
        out.extend_from_slice(
            format!("{} {} {}\n", n.created, n.modified, n.text.len()).as_bytes(),
        );
        out.extend_from_slice(n.text.as_bytes());
        out.push(b'\n');
    }
    out
}

/// Lenient: stops at the first unreadable record and keeps the rest.
pub fn decode(data: &[u8]) -> Vec<Note> {
    let mut notes = Vec::new();
    let Some(mut rest) = data.strip_prefix(b"NOTES1\n") else {
        return notes;
    };
    while !rest.is_empty() {
        let Some(nl) = rest.iter().position(|&b| b == b'\n') else {
            break;
        };
        let Ok(header) = std::str::from_utf8(&rest[..nl]) else {
            break;
        };
        let mut it = header.split_whitespace();
        let (Some(c), Some(m), Some(l)) = (it.next(), it.next(), it.next()) else {
            break;
        };
        let (Ok(created), Ok(modified), Ok(len)) =
            (c.parse::<i64>(), m.parse::<i64>(), l.parse::<usize>())
        else {
            break;
        };
        let body = &rest[nl + 1..];
        if body.len() < len {
            break;
        }
        let Ok(text) = std::str::from_utf8(&body[..len]) else {
            break;
        };
        notes.push(Note {
            created,
            modified,
            text: text.to_owned(),
        });
        rest = &body[len..];
        if let Some(r) = rest.strip_prefix(b"\n") {
            rest = r;
        }
    }
    notes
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
    if lines[idx].kind == Kind::Normal {
        if let Some(m) = parse_marker(new_text) {
            let marker = new_text.len() - m.text.len();
            let col = clamp_boundary(&m.text, cursor.saturating_sub(marker));
            lines[idx] = m;
            return Some(Focus { line: idx, col });
        }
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
    let at = clamp_boundary(&line.text, cursor);
    if at == 0 && !line.text.is_empty() {
        // Enter at the start of a line: insert an empty line above.
        lines.insert(
            idx,
            Line {
                kind: next_kind,
                text: String::new(),
                level: next_level,
            },
        );
        return Some(Focus {
            line: idx + 1,
            col: 0,
        });
    }
    let tail = line.text.split_off(at);
    lines.insert(
        idx + 1,
        Line {
            kind: next_kind,
            text: tail,
            level: next_level,
        },
    );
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
        let back: Vec<Line> = text.split('\n').map(parse_line).collect();
        assert_eq!(back, lines);
    }

    #[test]
    fn nested_bullets_round_trip() {
        let lines = vec![b(0, "a"), b(1, "b"), b(2, "c"), l(Kind::Normal, "  - text")];
        let text = lines_to_text(&lines);
        assert_eq!(text, "- a\n  - b\n    - c\n\\  - text");
        let back: Vec<Line> = text.split('\n').map(parse_line).collect();
        assert_eq!(back, lines);
    }

    #[test]
    fn file_round_trip() {
        let notes = vec![
            Note {
                created: 1,
                modified: 2,
                text: "é\nline 2".into(),
            },
            Note {
                created: 3,
                modified: 4,
                text: String::new(),
            },
        ];
        let back = decode(&encode(&notes));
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
}
