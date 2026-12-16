# Light-Notes

Lightweight application similar to Apple Notes, coded in Rust, AI-generated.
The goal is to have the smallest impact on RAM usage and only strictly necessary features, no account needed.

```bash
cargo run --release      # run
cargo test               # editing logic tests
```

## Notes

- **+ button**: new note. If the current note is empty, it stays on it.
- **Click on a note** in the history: opens it. The history is sorted from most recently modified to oldest.
- **Delete** (top bar of the editor): deletes the open note, after confirmation. The deletion is saved immediately.
- A note left empty is discarded when you leave it and is never saved.
- Automatic saving 0.8 s after the last edit and on exit.

## Folders

- **New folder button** (next to **+**): asks for a name, then opens the new folder. Names are unique (case-insensitive).
- **Folder selector** (under the title of the history): "All notes" or one folder. In "All notes", each note shows its folder after its date.
- **+ button** inside a folder creates the note in that folder.
- **Folder selector in the top bar of the editor**: files the open note in a folder, or takes it out ("No folder"). If the note leaves the folder being browsed, the list follows it.
- **Pencil / trash buttons** (shown next to the selector when a folder is selected): rename the folder, or delete it. Deleting a folder never deletes its notes: they just are no longer filed.

## Line Types

Each line is a heading, normal text, or a bullet point. You change the type by typing at the beginning of the line:

| Typed at the beginning of the line | Result |
|---|---|
| `# ` (hash + space) | heading |
| `- ` or `* ` (hyphen or asterisk + space) | bullet point |

## Keys

| Key | Effect |
|---|---|
| **Enter** | Splits the line at the cursor. After a bullet point, the new line is a bullet point of the same level; after a heading, it is normal text. |
| **Enter** on an empty bullet point | Outdents one level, then exits the list (normal text). |
| **Enter** at the beginning of a line | Inserts an empty line above. |
| **Tab** on a bullet point | Indents the bullet point (up to 4 levels). |
| **Shift+Tab** on a bullet point | Outdents the bullet point by one level. |
| **Backspace** at the beginning of a line | Nested bullet point: outdents one level. Heading or bullet point: reverts to normal text. Normal text: merges with the previous line. |
| **Delete** at the end of a line | Merges the next line into this one. |
| **↑ / ↓** | Moves to the previous / next line, from the first / last visual line of a wrapped line. |
| **Paste** multi-line text | One note line per pasted line; `# `, `- `, and indented bullet points (two spaces per level) are recognized. |

Other shortcuts (selection, copy, cut, undo, etc.) are the default Slint text input ones.
Since each line is a separate text input, Undo works line by line.

## Settings (button at the bottom of the history)

- **Note font size**: from 10 to 32 px (15 by default). Headings scale proportionally. The effect is immediate.
- **Notes folder**: enter a path then click **Apply** (or leave empty / **Default folder**).
  - If the folder already contains a `notes.dat`, its notes are loaded.
  - Otherwise, your current notes are copied there.
  - The old folder is never modified or deleted.

Settings are stored in `settings.conf`, always in the default folder
(`%APPDATA%\light-notes` on Windows, `~/.local/share/light-notes` on Linux,
`~/Library/Application Support/light-notes` on macOS).

## Notes File Format

Custom dependency-free text file: `NOTES1`, then for each note a header line
`<created> <modified> <length in bytes>` followed by the text. In the text, `# ` marks a heading and `- ` a bullet point
(preceded by two spaces per indentation level); a leading `\` escapes a normal line that would otherwise start
with one of these markers.

As soon as there is a folder, the file starts with `NOTES2` instead: folder records `F <id> <length in bytes>` followed by
the name come first, and each note header gets a fourth field, the id of its folder (`0` for none). Without any folder
the file stays `NOTES1`, so versions that predate folders can still read it. Older versions cannot read `NOTES2`:
back up the file before going back to one.

# License

GPL-3.0 - see LICENSE.
