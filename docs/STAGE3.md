# Stage 3: Menu bar (status 30 November 2026)

## Done

- Logo menu: About This PC, Settings, Store, Task Manager, Sleep, Restart, Shut Down,
  Lock, Sign Out (the last three, being dangerous, ask for confirmation)
- Name of the active app together with its menus. The menu items are shortcuts typed into the
  active window; there are built-in profiles for browsers, Explorer, and a general one; they can
  be replaced through `%APPDATA%\lumidock\menus.toml` (format: `crates\app\src\menubar\menus.toml`)
- Clock/date, battery, volume (scroll: adjust, right-click: mute), network, Bluetooth,
  input language (when there is more than one), search
- Tray icons: left, right, middle, and double click; tooltips; `hidden_tray` to hide them
- Tray icons are kept behind a down-arrow button (`tray_overflow`, on by default); clicking the
  arrow opens a glass window with a grid of icons (`overflow.rs`). `pinned_tray` leaves chosen
  icons directly in the menu bar
- Glass-style menus (also used by the Dock), usable with arrows/Enter/Esc
- The bar is hidden while an app is full screen

## Clicking the status icons

Since stage 4 they open the Control Center (see STAGE4.md). The clock opens the Windows
notification panel (Win+N), the search icon opens Windows search (Win+S).

Not done: media/lyrics indicator in the bar (the media part came in [STAGE12](STAGE12.md); lyrics did not).

## How the tray works

`shell::tray` creates a `Shell_TrayWnd` window on its own thread, records the `Shell_NotifyIcon`
calls, then forwards all messages to the real taskbar. No injection.

Because that window sits in front of explorer, **AppBar** messages (from lumidock and from other
apps) pass through here too. Windows puts the answer in shared memory owned by the process that
owns the window, which explorer cannot open; without translation, screen space reservations fail
silently. `forward_appbar` copies it into explorer's memory and back.
Guarded by `scripts\e2e-bar.ps1`.

The volume, network, and battery icons from explorer are filtered out because the menu bar has
its own.

## Verified automatically

`cargo test`, `scripts\e2e-bar.ps1`, `scripts\e2e-dock.ps1`, `scripts\e2e-taskbar.ps1`.

Idle 30 seconds: 34.8 MB private (two processes), CPU 0%, 766 handles, 22 threads.

## Not verified

- With real tray apps: whether all icons appear and their menus are right. Apps that ask for
  their icon's position (`Shell_NotifyIconGetRect`) still get the real taskbar's position, so
  their popups may appear below the screen.
- The tray icons of apps running as Administrator may refuse clicks.
- Shortcuts from the app menu on real programs.
- Power actions (never run by the tests), Win+N/A/S, hover between menus, light theme.

## Note: blur and battery

On this PC the glass blur only renders when the charger is plugged in (observed twice in each
state). On battery, the glass shows as a solid tint. The cause on the Windows side is not known.
