# Stage 15: badges in the Dock (status 7 December 2026)

A red dot on the corner of an icon in the Dock when a program asks for attention, as on macOS:
a chat program with a new message, a terminal whose command is done, an installer that wants an
answer. The dot goes when the window comes to the front.

## Using it

Nothing to do: a window that flashes in the taskbar (`FlashWindowEx`, which programs use for
exactly this) gets the dot on its app's icon, whether the app is pinned or only running. Any of an
app's windows may ask; the dot stays until one of them has been brought to the front, or the window
that asked is closed. The window in front asks for nothing (it is already being looked at).

Off in Settings > Windows > Badges in the Dock, or `badges = false` under `[dock]` (this turns off the dots on Downloads too, see below).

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

## Downloads under way (same stage)

The icon of the Downloads folder, when it is pinned in the Dock, gets a **blue dot** while a download
is under way into it and a **green dot** when that is finished, until the folder is opened (a click
for the stack, or Show as Stack, or Open in Explorer). A new download takes the green dot away.
`badges = false` turns it off.

A download under way is a half-written file the browser leaves in the folder: `.crdownload`
(Chrome, Edge, Brave, Opera and the others built on them), `.part` (Firefox), `.opdownload`,
`.download`, `.partial`. Programs that write the file whole at the end (some download managers) are
not seen. There is no progress ring: a browser does not write the size of the whole file where a
program can read it, so how far along a download is cannot be known. Only that one is under way.

How it works: `shell\downloads.rs` is a thread that waits for the folder to change
(`FindFirstChangeNotificationW`, so no polling), looks 0.5 s later (a download changes its file all
the time) and says when the number of half-written files changes (`WM_APP + 16`); `dock\mod.rs:
sync_downloads, downloads_badge` starts it when the Downloads folder is pinned and ends it when not.
The badge is the same visual as the attention dot (`ui\gfx.rs: badge`, now with a colour).

Tested: `shell\downloads` against real files in a temporary folder (counting, the watch firing on a
new and a renamed file, ending on drop) and `scripts\e2e-downloads.ps1` (passes: blue while a
`.crdownload` exists, green after it is renamed, green gone when a new one starts, none with
`badges = false`). It names a temporary folder as the Downloads folder with
`LUMIDOCK_DOWNLOADS_DIR`, so the real one is not touched. Not tried: a real browser download, and
the click that clears the green dot (it needs the pointer).

## Launchpad: the menu of the Start menu (same stage)

Right-click an app in Launchpad and, between "Run as Administrator" and "Keep in Dock", come the
entries Windows itself offers for that app in the Start menu: **Open file location**, **Open new
window** (Brave, Zed, ...), **Uninstall**, **Pin to Start** / **Unpin from Start**, and whatever else
the app has. They are asked of the shell (`IContextMenu` of the app's item in `shell:AppsFolder`),
so they differ per app, are in the user's language, and are carried out by Windows: Open file
location opens the folder of the app's Start menu shortcut (as the Start menu does), Uninstall of a
Store app asks for confirmation, Uninstall of a desktop program opens Windows' own list. An app for
which Windows offers none of them (AMD Software here has Uninstall and Pin to Start only) shows what
it has. Launchpad closes first, so what Windows asks does not lie under it.

Left out, because Launchpad has its own: Open and Run as administrator. Also left out: Create
shortcut, and entries with a submenu or greyed out.

`shell\appmenu.rs: entries, invoke`; `launchpad\mod.rs` (`MenuAction::Verb`). Tested: reading the
entries of real apps (Brave, Zed, Claude, Calculator, Notepad, Explorer, AMD Software), the menu
drawn in Launchpad (screenshot, with the click posted to the window), and one entry carried out for
real (Open file location of Zed opened Explorer at its Start menu folder; the test is `#[ignore]`d
because it opens a window). Not carried out: Uninstall and Pin to Start, on purpose.

Browsers get one more entry there, as in the Dock: **New Incognito Window** (Chrome, Brave, Chromium,
Vivaldi), **New InPrivate Window** (Edge) or **New Private Window** (Firefox), right under Run as
Administrator. ("Open new window" next to it is Windows' own entry and stays.) It is started like the
Dock's task, from the program the Start menu shortcut points at. A browser's web apps (WhatsApp Web
and the like, whose shortcut has `--app-id=`) do not get it. Checked on screen in the real
Launchpad (Brave); the window itself was not opened.

## The Dock menu takes the Start menu's entries too

The right-click menu of an app in the Dock now has, after Show File Location, what Windows offers
for that app in the Start menu: **Uninstall**, **Pin to Start** / **Unpin from Start**, and what the
app adds itself. Same source as Launchpad's (`shell\appmenu.rs`). Left out because the Dock has its own:
Open file location (Show File Location goes to the program itself, also for an app that is only
running) and Open new window (New Window / the browsers' tasks).

The app has to be found in the apps folder first: by its pin, if it came from Launchpad (target
`shell:AppsFolder\...`); else by the program it starts, matched against the Start menu entries
(`appmenu::id_for_exe`, listed once and again after a minute when one is missed); else by the ids
the pin or the windows carry. An app with no Start menu entry (a program that was only run once)
shows none of these. Checked on screen with the real Dock (Brave: Uninstall, Unpin from Start); not
carried out, as that changes the system.

## The icon hops when an app asks for attention

An app that flashes (the red dot above) also hops for a few seconds (about five hops, 3.3 s), the
way an app being opened does, and then the dot stays until the window is looked at. It uses the
launch bounce (`View::set_bouncing`), kept apart from it (`calling`, not `launching`) since an app that
asks has windows and a launching one has none. Coming to the front ends it at once. It follows the
"Badges in the Dock" setting; with that off there is neither dot nor hop. A window in front, and an app
in a Dock that is tucked away, do not hop.

`scripts\e2e-badge.ps1` checks it: the dot's height varies while the app asks, then is still. (The
run needs the screen on and unlocked: it reads pixels.)
