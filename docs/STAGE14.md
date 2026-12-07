# Stage 14: Quick Look (status 7 December 2026)

A look at a file without opening it, as on macOS: a window in the middle of the screen shows what
the file looks like, or what it says, with its name, kind and size under it.

## Using it

| Where | Keys | What happens |
|---|---|---|
| a stack (click a pinned folder) | `Space` on the chosen item | the Quick Look comes up; `Space` again ends it |
| | arrow keys, `Tab`, `Home`, `End` | the look follows the chosen item |
| | `Esc` | the first one ends the look, the second closes the stack |
| Spotlight (a file found by name) | `Ctrl+Y` | the Quick Look comes up for the chosen file; `Ctrl+Y` again ends it |
| | Up, Down, Tab, typing | the look follows the chosen row, and ends if the row is not a file |
| | `Esc` | the first one ends the look; then it is as before (clear the text, close) |

`Space` is not used in Spotlight because it is for typing. Nothing is chosen in a stack until a key
or the pointer chooses an item, and `Space` with nothing chosen does nothing. Opening an item,
closing the stack or Spotlight, or a change of monitors ends the look.

What it shows:

| The file | Shown as |
|---|---|
| a picture, a PDF, a video, an Office document (whatever the shell can make a thumbnail of) | that thumbnail, as large as the screen allows (at most 70% across and 62% down) and never larger than it is, with its proportions |
| text (`.txt`, `.md`, `.json`, `.toml`, code, logs, ... and files of an unknown kind that plainly are text) | its first 40 lines or 3,000 characters in a monospace font, on a page as high as the lines need |
| anything else (a program, an archive, a file with no thumbnail) | the icon of its kind, 160 pixels, centred |
| a folder | its icon |

Under it: the name (the middle of a very long one is cut) and `PNG file · 251 KB` (`Folder` for a folder).

## How it works

| Part | Contents |
|---|---|
| `app\quicklook\content.rs` | what is read from the disk: the text of a file (and whether it is text), the size in Explorer's words, the two lines under the picture. Tested on temporary files |
| `app\quicklook\mod.rs` | the glass window `Lumidock.QuickLook`, and the arithmetic of where things lie (pure, tested: sizes, the page of text, the place on a screen at any scale) |
| `shell\apps.rs: thumbnail` | the shell's thumbnail of a file (`SIIGBF_THUMBNAILONLY`), `None` when it has none |
| `ui\gfx.rs: picture, text_block` | a picture scaled to a rectangle, and several lines of text from the top left |
| `app\stack`, `app\spotlight` | the keys, and telling the application which file to show (`Command::QuickLook`) |

The window never takes the keyboard focus (`WS_EX_NOACTIVATE`) and lets the pointer through to
what lies under it (`HTTRANSPARENT`), so the stack or Spotlight that asked for it keeps both and the
look follows its choice. The file is read, and its thumbnail made, on a thread of its own per
request; while that runs the old look stays, and an answer to an older request is dropped. It is
on the monitor under the pointer, at that monitor's scale.

## Verification

`cargo test` (the text of a file and what is not text, the sizes, the arrangement of the window at
scales from 1 to 2 including a screen that is not at the origin, the lines on a page, the name
cut), clippy. On a real screen, on a configuration of its own, by hand and by screenshots: a
picture (proportions, caption), a source file (monospace, wrapped long line, page as high as the
text), a binary file (its icon), `Space` and the arrow keys in a stack, the two Escs, and `Ctrl+Y`
on a file found in Spotlight.

`scripts\e2e-quicklook.ps1` covers the same with checks. **It has not been run**: it moves the real
pointer, clicks the Dock and types, and was not started without the owner's say-so. It runs on a
temporary configuration (so `config.toml` and `dock.toml` are not touched) and makes one file in
Documents and removes it.

## Not done

- No Quick Look for a file picked in Explorer, in the Dock's stack by pointer alone, in Launchpad or
  on the desktop; and no mouse: clicking the window does nothing.
- No video playing, no paging through a PDF, no zoom, no editing, no sharing: it is a still look.
- Which files have a thumbnail is what Windows says; a PDF or a document has one only if a
  preview handler is installed for it. Without one it shows the icon.
- A text file is read as UTF-8 (a UTF-8 byte order mark is dropped); a file in another encoding is
  shown as what it makes of those bytes, or as an icon if it is of an unknown kind.
- Seen on one screen at one scale.
