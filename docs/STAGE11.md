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

## Order and view

Right-click a folder in the Dock: **Sort by** (Date Modified, Name, Kind) and **View as** (Grid,
List), the current ones marked with a tick. Each is kept for that folder in `dock.toml` and the
stack opens at once to show the change:

```
[[item]]
kind = "folder"
name = "Projects"
path = 'D:\Projects'
sort = "name"     # "date" (the default: last changed first), "name" or "kind"
view = "list"     # "grid" (the default) or "list"
```

A default is not written to the file, so a folder you never changed looks as it did.

| Sort | Order |
|---|---|
| Date Modified | the newest first |
| Name | alphabetical, case does not matter, and numbers count as numbers (`file2` before `file10`) |
| Kind | folders first, then by file type (extension), each kind by name |

The order is chosen among **all** the items of the folder and then the first ones are shown, so
"Name" shows the first alphabetically, not the first of the newest. Items that are equal (a copied
batch has one time) are ordered by name, so the order does not move. A list shows 14 items, in
one narrow column with a small picture and the name; the arrow keys, Enter, the pointer and Esc
work as in the grid. The folder's pile icon in the Dock always shows the three newest, whatever
the order.

Left out of the list: hidden and system items, `desktop.ini`, `Thumbs.db`, Office lock files
(`~$...`), and downloads that are not finished (`.crdownload`, `.part`, `.partial`, `.tmp`,
`.download`). They are not counted in "of N" either. Newest means last modified; items with the
same time are ordered by name.

## Pinning by dragging

A folder (or a program) is pinned by dragging it from Explorer onto the Dock. The Dock is an OLE
drop target (`app\dock\droptarget.rs`), so it knows about a drag on the way in and not only about
the drop: a Dock that is hidden comes up when files are dragged to the edge of the screen where
it lies, the icons part to leave a gap where the pin would go, and the gap follows the pointer.
There is no gap over the Recycle Bin (a drop there discards the files) nor over an app when the
files are not things that can be pinned (a drop there opens them with that app). If the drag
leaves, the gap closes and the Dock hides again. `OleInitialize` is called at start-up for this;
if it fails, or the target cannot be registered, the Dock falls back to plain `DragAcceptFiles`
(a drop works, but a hidden Dock does not come up). **Not yet seen working.** What was checked
is that the target registers without a warning in the log, and that the code builds and its
pieces are tested; a real drag from Explorer, and the gap, were not watched by anyone. There is
no end-to-end script for it because a drag cannot be made safely from a script.

## The icon of the folder

With `stack_icon = true` (the default; Settings > Dock > Stack icon) a pinned folder's icon in the
Dock is a pile of the pictures of its three newest files, the newest on top, each a little turned,
with a soft shadow, instead of the plain folder icon. A subfolder counts as a file; a file that has
a picture of its own (a photo) shows it. An empty folder, or one that cannot be read, keeps the
plain icon, and so does a folder whose icon comes from the icon theme (a theme's `folder.png` is
not covered by files).

The pile is made on a thread of its own (`app\dock\pile.rs`): it lists the folder, asks the shell
for the three pictures and lays them on a 256-pixel square. Until that is done the plain icon
shows, and the icon changes when the pile is ready. A folder is looked at again when the Dock is
refreshed and it was last looked at more than 20 seconds ago; the pile is made again only if its
three newest names or times differ, so a download that finishes shows in the icon within about
half a minute. The folder is not watched.

## How it works

| Part | Contents |
|---|---|
| `app\stack\listing.rs` | reads a folder: the newest items first, without the noise, and how many there are. Pure apart from the disk, tested on temporary folders |
| `app\stack\loader.rs` | a thread per opening that lists the folder and then fetches each item's picture (`shell::apps::icon`, which gives a picture's own thumbnail and the file type's icon for the rest) |
| `app\stack\mod.rs` | the glass window (`Lumidock.Stack`): layout, placement, choosing, opening; the grid is shown when the list arrives and the pictures fill in after it |
| `app\dock\pile.rs` | the pile for the icon of a folder: the picture laid from three pictures (pure, tested) and the background threads that make them |
| `app\dock\mod.rs` | `show_stack` hands the app an `Anchor` (the middle of the icon and the line to stand on, found the same way as for window previews); the click, the menu and `folder_click` |

The window takes the focus, so clicking anywhere else closes it. A folder that cannot be read
(gone, no access) is opened in Explorer instead, which says what is wrong.

## Verification

`cargo test` (the list of a folder on temporary folders, the layout, the placement including
negative coordinates, the arrow keys on a grid with a short last row, `folder_click`), clippy, and
`scripts\e2e-stack.ps1` (21 checks, run on a real screen with real clicks): a click opens the stack
and it lists 20 of the 27 things in a folder (the noise left out); Esc and a second click on the
icon close it; Right, Right, Down and Enter open the seventh item; Enter with nothing chosen runs
the newest item (a small `.cmd` writes a marker file); the footer button opens the folder in
Explorer; an empty folder opens an empty stack; `folder_click = "explorer"` opens Explorer and no
stack, and the file is read while running. It moves the real pointer and types, so leave the
mouse and keyboard alone while it runs; it overwrites `config.toml` and `dock.toml` and puts them
back (`keep-settings.ps1`). Two things the script had to learn: only a real mouse click gives
lumidock the right to take the focus for the stack (a posted message did not, and the log said
"the stack did not get the focus"), and a program that is opened shows in the Dock and moves the
folder's icon, so the position is read again from the log before each click.

## Not done

- **Looks not judged.** The behaviour is checked on a real screen, but nobody has yet looked at the
  grid itself (spacing, text, how it sits on the glass) on the author's screen or at another scale.
  Only one monitor was used, at one scale.
- No fan view. A stack is a grid of up to 20 items (five columns) or a list of up to 14, and its
  order is one of three; nothing else (no sizes, no sorting by size, no folders-first switch, no
  settings for all folders at once: it is chosen folder by folder).
- The folder is not watched: its pile follows a change within about half a minute, when the Dock
  next refreshes. Each Dock (one per monitor) looks for itself.
- **Order and view were seen on one screen at one scale**, with sixteen files and two folders:
  a list by name, a grid by kind, the menu with its ticks, and a choice from the menu (by keys)
  written to `dock.toml` and shown at once. `e2e-stack.ps1` was not run again after that change
  (its log patterns still match the new line, which now ends with the order and view).
- **The look of the pile was seen once**, on one screen and one scale, with a photo, a text file
  and a table; a folder of documents or of programs has not been looked at.
- No dragging items out of the stack, no right-click menu on an item, no Quick Look.
- Pictures are file-type icons and, for pictures, the image itself; other files (documents,
  videos) do not get a preview.
- The stack is not tied to the Dock's hiding: with auto-hide on, the Dock may tuck away under it.
