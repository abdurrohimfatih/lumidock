# Stage 16: the virtual desktop in the menu bar (status 7 December 2026)

The name of the virtual desktop that is showing (`Desktop 2`, or the name the user gave it) sits in
the right side of the menu bar, left of the tray icons. A click opens a menu:

```
  Desktop 1
✓ Desktop 2
  Work
  ----------
  New Desktop
  Close This Desktop
```

A name moves to that desktop; `New Desktop` makes one (and Windows goes to it); `Close This Desktop`
closes the one showing (its windows move to the desktop next to it; greyed out when it is the only
one). Off in Settings > Menu Bar > Desktops, or `spaces = false` under `[menubar]`. Only the main
bar has it, as with the tray.

## What it does not do

Moving a window to another desktop is not offered. Windows has no stable public way for one program
to move another program's window (`IVirtualDesktopManager::MoveWindowToDesktop` refuses windows of
other programs, and the interface that allows it changes with every Windows build). Task View
(`Win+Tab`) still does it.

## How it works

| Part | Contents |
|---|---|
| `shell\spaces.rs: read` | the list (`VirtualDesktopIDs`), the one showing (`CurrentVirtualDesktop`) and the names given (`Desktops\{guid}\Name`), all under `HKCU\...\Explorer\VirtualDesktops`. The decoding is pure and tested |
| `shell\spaces.rs: go_to, create, close_current` | the shortcuts Windows offers: `Ctrl+Win+Left/Right` once per step (220 ms apart, as Windows drops keys while it slides), `Ctrl+Win+D`, `Ctrl+Win+F4` |
| `app\menubar` | `Id::Space` segment, `space_menu`, the `Action`s; read again whenever the active window changes (switching desktop changes it), each minute and when the setting changes |

The registry is Explorer's own bookkeeping, not a promise: if a Windows build stops writing it,
the segment simply does not show (`read` gives `None`) and nothing else is affected.

## Tested

- Unit: decoding of the GUIDs and the list, names (blank = numbered), an unknown current desktop,
  the steps between two desktops, that the shortcuts parse, the cut of a long name, the setting
  (204 + 47 tests). On this machine `read` gives `Desktop 1`, one desktop.

Not tested: **everything that changes desktops** (switching, making, closing, and the bar following
a switch made with `Ctrl+Win+Arrow`): doing it moves the user's windows out of view, so it is for the
user to try. Also not seen: two monitors (only the main bar shows it), and a renamed desktop.

## Ideas left

Next/previous desktop by scrolling over the segment, a number instead of the name when it is long,
and moving windows if Windows ever offers a stable way.
