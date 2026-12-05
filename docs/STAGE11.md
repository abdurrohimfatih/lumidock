# Stage 11: Stacks (status 5 December 2026)

A folder pinned in the Dock opens as a grid of its newest contents above its icon, as a stack
does on macOS.

## Using it

Drop a folder on the Dock to pin it (as before), then click it. The stack shows the 20 newest
files and folders in it, five to a row, with the folder's name and "20 of 134" in the footer.

| Do | What happens |
|---|---|
| click an item, or `Enter` | opens it (a folder opens in Explorer) and closes the stack |
| move the pointer, arrow keys, `Tab`, `Home`, `End` | choose an item |
| `Enter` with nothing chosen | opens the newest item |
| "Open in Explorer" (footer) | opens the folder itself |
| `Esc`, a click elsewhere, or a second click on the icon | closes the stack |

`folder_click` under `[dock]` is `"stack"` (the default) or `"explorer"` (a click opens the folder
in Explorer, as before). Settings > Dock > Folder click does the same. The right-click menu of a
folder always offers both **Show as Stack** and **Open in Explorer**.

Left out of the list: hidden and system items, `desktop.ini`, `Thumbs.db`, Office lock files
(`~$...`), and downloads that are not finished (`.crdownload`, `.part`, `.partial`, `.tmp`,
`.download`). They are not counted in "of N" either. Newest means last modified; items with the
same time are ordered by name.

## How it works

| Part | Contents |
|---|---|
| `app\stack\listing.rs` | reads a folder: the newest items first, without the noise, and how many there are. Pure apart from the disk, tested on temporary folders |
| `app\stack\loader.rs` | a thread per opening that lists the folder and then fetches each item's picture (`shell::apps::icon`, which gives a picture's own thumbnail and the file type's icon for the rest) |
| `app\stack\mod.rs` | the glass window (`Lumidock.Stack`): layout, placement, choosing, opening; the grid is shown when the list arrives and the pictures fill in after it |
| `app\dock\mod.rs` | `show_stack` hands the app an `Anchor` (the middle of the icon and the line to stand on, found the same way as for window previews); the click, the menu and `folder_click` |

The window takes the focus, so clicking anywhere else closes it. A folder that cannot be read
(gone, no access) is opened in Explorer instead, which says what is wrong.

## Not done

- **Not seen on a real screen yet.** `scripts\e2e-stack.ps1` is written (clicks the Dock with
  messages, checks the list of 20 of 27 with the noise left out, Esc, the second click, the keys,
  that an item really runs, the button, an empty folder, `folder_click` in the file) but has not
  been run: it was not allowed to change the real settings and run a test file. The unit tests
  (the list, the layout, the placement on a screen with negative coordinates, the arrow keys on
  a grid with a short last row) and clippy pass. Run it with the Dock closed and the keyboard left
  alone: `.\scripts\e2e-stack.ps1`. It overwrites `config.toml` and `dock.toml` and puts them
  back at the end (`keep-settings.ps1`); to leave the real ones alone, point `APPDATA` and
  `LOCALAPPDATA` at an empty folder first.
- No fan, no list view, no sorting by name, kind or date added; one size (20 items, five columns).
- The Dock icon of a folder is the plain folder icon, not a picture of what is inside.
- No dragging items out of the stack, no right-click menu on an item, no Quick Look.
- Pictures are file-type icons and, for pictures, the image itself; other files (documents,
  videos) do not get a preview.
- The stack is not tied to the Dock's hiding: with auto-hide on, the Dock may tuck away under it.
