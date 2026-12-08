# Stage 9: Spotlight (status 4 December 2026)

A box in the upper middle of the screen, opened with a shortcut, where typing finds an app,
does a sum, converts a unit or runs a command.

## Using it

`Alt+Space` opens it on the monitor the pointer is on; the same shortcut, Esc, or taking the
focus elsewhere closes it. Up, Down and Tab choose a row (the pointer chooses too), Enter or a
click does it. Esc clears the text first, then leaves the kind searched (see below), and closes
only when there is neither.

## Looks (8 December 2026)

Drawn in the manner of macOS Tahoe. Empty, it is a capsule with a blinking cursor and, beside
it, three round glass buttons. With text, the bar takes their room, completes the chosen title
after the text (`calc|ulator — Open`, or `— Title` when the title does not start with it), shows
that item's picture at its end, and lists rows of a picture, a name and a second line.

| Button | Shortcut | Lists |
|---|---|---|
| Applications | `Ctrl+1` | every app, by name |
| Files | `Ctrl+2` | the 50 files changed last; typing finds up to 50 files and folders, from one letter on |
| Actions | `Ctrl+3` | every command |

Without file search there is no Files button, and Actions is `Ctrl+2`. A list longer than eight
rows scrolls with the keys or the wheel. Backspace on an empty bar leaves the kind too. In the
list of actions **nothing is chosen until two letters are typed** (or Up, Down or the pointer
chooses), so that Enter alone cannot lock or sleep. There is no clipboard button: Windows has
`Win+V`.

| Type | Shows | Enter |
|---|---|---|
| `12*(3+4)`, `sqrt(2)^3`, `200*10%` | the value | copies the number |
| `5 km in mi`, `30 c to f`, `2 gb as mb` | the converted value | copies the number |
| part of an app's name, a later word, or initials (`vsc`) | the app, with its own icon | starts it |
| `lock`, `sleep`, `restart`, `shut down`, `sign out`, `empty trash`, `windows settings`, `lumidock settings`, `launchpad`, `quit lumidock` | the command | does it |
| part of a file or folder name (two characters or more) | up to three files, under the apps, with the folder they are in | opens it; `Ctrl+Enter` shows it in Explorer |
| the start of a word of a settings page (`bluetooth`, `wallpaper`, `vpn`) | up to three pages of Windows Settings | opens the page |
| a web address (`example.com`, `docs.rs/serde`, `localhost:3000`, `http://...`) | the address, first (after an app or file of that very name) | opens it in the browser |
| anything of two characters or more that is not a sum | last, a search of the web | opens it in the browser |

An address needs a dot and an ending of two letters or more, `localhost`, an IPv4 address, or a
scheme; `https://` is put before a domain, `http://` before `localhost` and numbers. Common file
endings (`report.pdf`, `node.js`) are not taken for domains unless `www.` or a path says so.
It does not depend on `web_search`. There is no list of real endings, so a mistyped one is
still offered.

Settings pages are a fixed list (`app\spotlight\pages.rs`) with their `ms-settings:` addresses,
matched only at the start of a word, and also listed under Actions once two letters are typed.
The web search goes to `web_search` under `[spotlight]` (default Google, `{}` marks where the
text goes, empty for none; only `http` and `https` addresses are opened). Nothing is sent while
typing, and there are no suggestions from the web.

A sum or conversion comes first, then apps and commands ranked together by the same search
Launchpad uses: names that start with the text, then words that start with it, then the rest,
then initials. At most eight rows.

- A lone number (`42`) or constant (`pi`) is not a sum; it would only echo what was typed.
- Restart, Shut Down and Sign Out ask first, with the same question as the menus. Lock and
  Sleep do not.
- **Commands appear only from two typed characters on**, so that one letter and Enter can never
  put the computer to sleep or quit lumidock. One letter shows apps only.
- Apps hidden from Launchpad (`[launchpad] hidden`) are not found here either.

## Files

From two typed characters on, the box also finds files and folders **by name** in Desktop,
Documents, Downloads, Pictures, Videos and Music (wherever Windows has put them, OneDrive
included) and in the folders listed under `folders`. It shows at most three, below the apps and
commands, newest first among equal matches: a name that starts with the text, then one with a
word that starts with it, then one that contains it. Several words (`report 2024`) must all be in
the name. The row names the place (`Documents\Work`, from the user profile on) and shows the
file's own picture. A sum or a conversion shows no files.

It is lumidock's own list, not the Windows Search index (which can be off, or not cover a
folder): a thread of low priority walks the folders level by level when the box opens, if the
list is older than a minute, and keeps at most 60,000 entries (the deepest are cut off) down to
8 levels. It leaves out hidden and system items, the bookkeeping of Windows and Office, and does
not enter `node_modules`, `.git`, `.venv` and the like (they are listed, their contents are
not). The list is rebuilt, not watched, so a file made in the last minute may be missing; the
next opening finds it. Names only: nothing inside the files is read.

```
[spotlight]
files = true            # false: no file search, and the list is dropped
folders = ['D:\Work']    # more folders to search
```

Also Settings > General > Spotlight files.

## Calculator

Numbers use a point for the decimals. Operators `+ - * / ^ %` and `mod`, also `×`, `÷` and `−`.
`^` groups to the right and binds tighter than a minus (`-2^2` is -4, `2^3^2` is 512); `%`
after a number divides it by 100 (`200*10%` is 20); `mod` is the remainder. Functions `sqrt`,
`cbrt`, `abs`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan` (radians), `ln`, `log` (base 10),
`log2`, `exp`, `floor`, `ceil`, `round`; constants `pi` and `e`. Parentheses nest. The result
shows at most ten significant digits, without rounding noise (`0.1+0.2` is `0.3`), and uses an
exponent only for the very large and the very small. Anything that does not parse, or has no
finite value (`1/0`, `sqrt(-1)`), is simply not a sum. It is a small hand-written parser; there
is no `eval`.

## Units

Length, mass, time, data, volume, area, speed and temperature, joined by `in`, `to`, `as`, `=`
or `->`, with the number apart from the unit or stuck to it (`5km in mi`). `kb`, `mb`, `gb` and
`tb` are decimal (1000), `kib`, `mib`, `gib` and `tib` binary (1024). Units of different kinds
do not convert. A comma may be the decimal mark.

## Settings

```
[spotlight]
enabled = true
hotkey = "alt+space"   # empty for none
```

Also Settings > General > Spotlight. Both follow the file while lumidock runs: turning it off
lets the shortcut go at once. If another program (PowerToys Run, Flow Launcher) already has
`Alt+Space`, registering fails and the log says
`spotlight hotkey alt+space is taken by another program`; choose another one.

## How it works

| Piece | Where |
|---|---|
| Sums | `app\spotlight\calc.rs` |
| Unit conversion | `app\spotlight\units.rs` |
| What to show for the text (pure) | `app\spotlight\engine.rs` |
| The window: drawing, keys, pointer, icons | `app\spotlight\mod.rs` |
| Copying | `shell\clipboard.rs` |

- `engine::find(query, app names)` returns the rows, each with the action Enter takes: start
  the app at an index, copy a text, or run a command. The window only draws them and does the
  first two; a command is handed back to the application, which closes Spotlight first and then
  does it (so a question or Settings opens over what was behind, not over Spotlight).
- The box is a focusable glass window like Launchpad's, `Lumidock.Spotlight`. It grows and
  shrinks with its rows; the top and the left edge stay where they are. Each round button is a
  glass window of its own (`Lumidock.SpotlightButton`) that never takes the focus, so that
  pressing one does not close the box.
- The list of apps comes from the same background loader as Launchpad's, started when the box
  opens (the previous list serves until the new one is there) and stopped when it closes. App
  pictures come from the same loader, with the icon theme and the pictures chosen by the user,
  and a glyph stands in until one arrives. Pictures are kept between openings and dropped when
  the theme, the scale or the chosen pictures change.
- The pointer only chooses a row when it moves: a window that grows under a resting pointer
  does not take the choice away from the keyboard.
- Multiple monitors: it opens on the monitor under the pointer, at that monitor's scale. See
  [STAGE8.md](STAGE8.md) for what is verified of that.

## Not done

- **Files by name only**, from a list made by walking the folders (see Files), not from the
  Windows Search index; no contents, no other drives unless listed in `folders`, no tags or dates
  in the query, no filter by kind.
- No history, no web suggestions, no clipboard paste into the box (Ctrl+V), no moving the
  cursor inside the text; Backspace deletes from the end.
- The commands are a fixed list; there are no user commands or plug-ins.
- The calculator has no variables, no previous answer, no currency (it would need the network).

## Verification

`cargo test` (the parser and its formatting, every unit kind, the ranking, the one-letter rule,
the layout), `scripts\e2e-spotlight.ps1` (28 checks on a real screen: the shortcut, position,
focus, a sum and a conversion copied to the clipboard, Esc twice, the shortcut closing it, the
Restart question and its cancellation, closing on a lost focus, and turning it off and on while
running), and looking at screenshots of the box with apps, a sum and a conversion. Files were tried by hand on a real screen (a file made for the purpose was found, shown with
its picture and opened with Enter); `e2e-spotlight.ps1` has a step 9 for them (it waits a minute
for the list to age, so the whole run is longer).

The script types into the focused window and uses the real clipboard (put back afterwards), so
leave the keyboard and mouse alone while it runs. It stops with a message if `Alt+Space` is
taken by another program.

The Tahoe looks were seen in screenshots over a plain backdrop (empty bar, a typed name, the
lists of apps, files and actions), on one monitor, dark theme. Each button was clicked with a
sent mouse click (at first the click closed the box: a button must answer `MA_NOACTIVATE`).
The light theme was seen the same way. The wheel was tried with sent notches and with small
touchpad-like steps (not with a real touchpad); this found that in v0.4.0 the choice stayed on a
row scrolled out of sight, where Enter still acted on it, and that small steps did nothing.
Both are fixed: the choice moves with the list, and steps add up. The checks of
`e2e-spotlight.ps1` about position were changed to match, and a step 1b clicks a button; the
script has not been run since.
