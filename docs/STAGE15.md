# Stage 15: badges in the Dock (status 7 December 2026)

A red dot on the corner of an icon in the Dock when a program asks for attention, as on macOS:
a chat program with a new message, a terminal whose command is done, an installer that wants an
answer. The dot goes when the window comes to the front.

## Using it

Nothing to do: a window that flashes in the taskbar (`FlashWindowEx`, which programs use for
exactly this) gets the dot on its app's icon, whether the app is pinned or only running. Any of an
app's windows may ask; the dot stays until one of them has been brought to the front, or the window
that asked is closed. The window in front asks for nothing (it is already being looked at).

Off in Settings > Windows > Badges in the Dock, or `badges = false` under `[dock]`.

## What it does not do

It is a dot, not a number. The numbers of a messenger (`3` unread) come to Windows another way: a
program hands a small overlay picture to the taskbar of Explorer (`ITaskbarList3::SetOverlayIcon`),
and Explorer keeps it for itself, so a program that replaces the taskbar cannot read it. A dot for
"asks for attention" is what Windows tells every program that wants to know.

Windows' own toast notifications are not read either (they need a packaged program).

## How it works

| Part | Contents |
|---|---|
| `app\app.rs` | registers the controller window as a shell hook window (`RegisterShellHookWindow`); the `SHELLHOOK` message with `HSHELL_FLASH` (0x8006) becomes `Command::WindowFlashed(hwnd)`, and a window coming to the front (`ForegroundChanged`) clears its dot |
| `app\dock\mod.rs: flashed, attended` | the set of windows asking for attention; dead windows are dropped at each refresh; the dot shows when any window of the icon's app is in the set and `badges` is on |
| `app\dock\view.rs: badge` | a visual on the top right corner of the icon, in the same container as the picture, so it bounces and magnifies with it |
| `ui\gfx.rs: badge` | the red dot with a thin white rim |
| `common\config.rs`, `settings\model.rs` | `[dock] badges`, and the toggle (on the Windows page: the Dock page has no row left) |

`HSHELL_REDRAW` (a flash that ended, or a new title) is ignored on purpose: a messenger changes its
title while it flashes, and the dot would go and come back.

## Tested

- Unit: the setting is on by default, `false` turns it off, a wrong type is an error; every
  Settings page still fits (202 tests).
- `scripts\e2e-badge.ps1` (passes; it opens two windows of its own and reads the Dock's pixels, no
  pointer or keys): a flashing window gets a dot, bringing it to front removes it, the window in
  front gets none, closing the window removes it, `badges = false` gives none.
- By eye: the dot sits on the top right corner of the icon, over the icon, with a white rim.

Not tested: a real messenger or terminal asking for attention (only `FlashWindowEx` from a test
window); two monitors (each Dock gets the message and shows its own dots).

## Ideas left

A bounce until looked at (macOS does), a dot in Launchpad, the count of windows asking, and
reading Explorer's overlay icons by UI Automation (fragile: it works on the taskbar only while the
taskbar is shown).

## Hide and Hide Others (same stage)

The right-click menu of a running app in the Dock has **Hide** (minimizes every window of the app
that is in view) and **Hide Others** (the same for every other app). Each is greyed out when there
is nothing to put away. Clicking an icon brings its windows back as before. It is `SC_MINIMIZE`
posted to the windows, so the minimize animation applies.

The choice of windows is pure and tested (`dock\model.rs: to_hide, to_hide_others`); the menu rows
and the action are in `dock\mod.rs`. Not run on a screen: the menu needs the pointer, and the e2e
scripts that move it are for the user to run. A shortcut (macOS has Cmd+H) is not done: Windows
keys are mostly taken, and the keyboard watch is only for `Win+D` and `Win+M`.

## A browser's private window (same stage)

Right-click a browser in the Dock, as in the Start menu: **New Window** and **New Incognito
Window** (**New InPrivate Window** for Edge, **New Private Window** for Firefox), whether the
browser is pinned or only running. They are the browser started again with `--new-window` and
`--incognito` (`--inprivate`, `-new-window`, `-private-window`), after the arguments the pin has
(a profile, say). Chrome, Brave, Chromium, Vivaldi, Edge and Firefox are known, by program name
(`dock\jump.rs`). A web app of a browser (WhatsApp Web) does not get them.

Why a fixed list: the tasks other programs show in the Start menu are written by those programs
into undocumented binary files (`%APPDATA%\Microsoft\Windows\Recent\CustomDestinations`), named by a
hash of the application ID that could not be reproduced here (several CRC-64 variants tried
against the files on this machine). Reading the recent *documents* of a program is possible
(`IApplicationDocumentLists`) but only for programs with an explicit application ID; of the
programs on this machine only Explorer had any, so it was not built.

Tested: the lists and the arguments (unit). Not tried on a screen: the menu needs the pointer.
