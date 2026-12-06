# Stage 13: Clipboard history (status 6 December 2026)

Lumidock remembers the text that was copied lately, and a shortcut opens the list so that one
of them can be pasted again.

## Using it

`Ctrl+Alt+V` opens the history in the Spotlight box (it says "Clipboard History" where the
search says "Spotlight Search"). The same shortcut, Esc or taking the focus elsewhere closes it.

| Do | What happens |
|---|---|
| open it | the newest eight clips, newest first, each with its first line and how long ago (`5 min`, `2 h`, and `3 lines` when there are several) |
| type | keeps the clips that have every word you typed, in any case |
| Up, Down, Tab, the pointer | choose a row |
| Enter, or a click | puts that clip on the clipboard, gives the focus back to the window that had it and presses `Ctrl+V` there |
| Esc | clears what was typed; closes when there is nothing |

It can also be reached from Spotlight (`Alt+Space`): type `clipboard` for **Clipboard History**,
or `clear clipboard` for **Clear Clipboard History**, which forgets everything.

```
[clipboard]
enabled = true          # false: nothing is remembered at all
hotkey = "ctrl+alt+v"   # empty for none
max_items = 30          # 5 to 200
```

Also Settings > General > Clipboard history. Both follow the file while lumidock runs. If another
program has the shortcut, the log says `clipboard hotkey ... is taken by another program`.

## What is kept, and what is not

- **Memory only.** Nothing is written to disk. The history is gone when lumidock quits, and
  when it is turned off (the moment `enabled` becomes false, or **Clear Clipboard History**).
- Text only. Pictures, files and other formats are not remembered.
- Blank text and anything over 20,000 characters is left out.
- What a program marks as private is left out: a copy that carries the format
  `ExcludeClipboardContentFromMonitorProcessing`, or `CanIncludeInClipboardHistory` set to 0 (what
  password managers and Windows' own history use). Programs that do not mark their copies are
  remembered like any other, so **a password copied from one that does not mark it is in the
  list** until it is pushed out or cleared.
- A text that is copied again moves to the front instead of appearing twice. The oldest go when
  there are more than `max_items`.
- Lumidock reads the clipboard once per change, when Windows says it changed
  (`AddClipboardFormatListener`), not on a timer.

## How it works

| Part | Contents |
|---|---|
| `app\clip_history.rs` | the list: what is kept and what is not, order, size, the title and age of a row. Pure, tested |
| `shell\clipboard.rs` | `read_for_history` (the text, unless it is marked private; tries a few times if another program has the clipboard) |
| `app\spotlight` | `show_clipboard` opens the box as the history; `engine::clipboard_hits` filters the rows; `Action::Paste` puts the clip on the clipboard and gives back the focus, and the application presses `Ctrl+V` 150 ms later |
| `app\app.rs` | the clipboard listener, the shortcut, starting and stopping it with the setting |

The log says `clipboard history: pressing Ctrl+V` when it pastes, never what.

## Verification

`cargo test` (the list: order, doubles, blank and huge, the size bounds, clearing; the rows'
titles and ages; the filter; the config), clippy, and `scripts\e2e-clipboard.ps1` (14 checks on a
real screen, with a window of its own to paste into): the three clips come in newest first, a
clip marked as private is not in the list, Esc clears and then closes, Enter pastes the newest
clip and a typed filter pastes the one it names, and the shortcut closes it. It uses the real
clipboard (put back) and does not touch `config.toml`. It was also looked at in a screenshot.

One run, the very first, ended with the right clip on the clipboard but nothing pasted into the
window; the same code then pasted correctly in the next eight runs, and the cause was not found.
If a paste ever does nothing, the clip is still on the clipboard: press `Ctrl+V`.

## Not done

- No clips of pictures or files, no pinning, no deleting a single clip (only all of them), no
  history that survives quitting.
- Only the newest eight rows show; older ones are reached by typing.
- Windows' own history (`Win+V`) is not used or replaced.
- It cannot paste into a program running as administrator (Windows refuses the key press); the
  clip is on the clipboard then.
- The shortcut `Ctrl+Alt+V` is taken from any program that used it. Some keyboard layouts treat
  `Ctrl+Alt` as `AltGr`; change `hotkey` there.
