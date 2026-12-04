# Stage 8: Multiple monitors (status 4 December 2026)

**Written and tested on a computer with one monitor.** Everything below that needs a second
monitor is covered by unit tests of the geometry, by running with `displays = "all"` on one
monitor, and by reading the code, but it has not been seen on two monitors. See "Not verified".

## What it does

`[general] displays` (Settings > General > "Dock on"):

- `"primary"` (default): as before. One Dock and one menu bar, on the primary monitor.
- `"all"`: every monitor has a Dock. Every monitor except the primary one also has a reduced
  menu bar.

Changing it while lumidock runs adds or removes the extra Docks and bars at once.

**The Docks are mirrors.** They show the same pins, the same running programs and the same
icons. Pinning, unpinning or reordering in one is seen in all (they share `dock.toml`). Each
has its own auto-hide, magnification, preview and menu state, and its own scale (DPI).

**The extra menu bars are reduced:** the logo, the menus of the active program, and the clock.
The tray icons, the status icons (Wi-Fi, volume, battery, ...) and the Control Center stay on
the main bar. They belong to one owner, and there can be only one tray host. A color that
follows the window (`color = "window"`) applies to the main bar only; the others keep the
plain theme.

## How it works

| Piece | Where |
|---|---|
| Asking Windows about monitors (position, work area, DPI, which is primary) | `shell\monitors.rs` |
| One `Dock` per monitor, kept in step with the monitors | `app\dock\docks.rs` (`Docks`) |
| The reduced bars | `app\menubar\mod.rs` (`MenuBar::new` with a monitor), `app\app.rs` (`sync_bars`) |

- `shell::monitors` is the only place that asks Windows about monitors. Everything else uses
  its `Monitor { rect, work, dpi, primary }`, in virtual-screen pixels. A monitor left of or
  above the primary one has negative coordinates, so nothing may assume the screen starts at
  (0, 0).
- A `Dock` is a complete dock for one monitor (window, layout, hover and preview state). `App`
  holds a `Docks`, which passes settings, pins, icons and window lists on to every Dock and
  hands each event to the Dock it came from. Mouse and preview events carry the handle of their
  window, and each Dock's timers are the usual IDs plus `slot * 100` (`TIMER_STRIDE`), so Docks
  do not answer each other's timers.
- The scale of a Dock or bar is the DPI of its monitor, read before the window has moved
  there. (It used to be the window's own, which is stale at that point.)
- A fullscreen window hides a Dock or bar only if it covers that bar's own monitor. A Dock in
  auto-hide mode "smart" tucks away only under a window that overlaps it.
- Drop-down menus open on the monitor of the place they were asked from. Launchpad, Settings
  and the Restart / Shut Down / Sign Out question open on the monitor the pointer is on. Window
  previews belong to their Dock.
- The minimize and restore animation aims at the Dock on the monitor the window is on, or at
  the first Dock if that monitor has none.

## Plugging and unplugging

Windows reports a change of monitors as several `WM_DISPLAYCHANGE` messages. lumidock waits
until 500 ms have passed without one (`DISPLAY_QUIET_MS`), then, in order:

1. closes menus, Launchpad and Settings,
2. adds the Docks and bars for monitors that appeared and removes those of monitors that are
   gone (`monitors::changes`, a tested pure function), then lays out all of them again,
3. hides Explorer's taskbars once more, since a new monitor gets a new one.

New Docks are made before the old ones are dropped. One that cannot be made is logged and
skipped; there is always at least one Dock, and a failure in one step does not stop the next.
The primary monitor changing is treated like any other change: the Dock of the new primary
monitor takes the first place, and the main bar follows the primary monitor.

The log says `display changed: N monitor(s)`, `dock for the monitor at (x, y), WxH` and
`menu bar for the monitor at (x, y)`.

## Not done, and not verified

- **Nothing here has run on two monitors.** Especially: that the Docks and bars lie where they
  should with negative coordinates, mixed DPI (two monitors with different scale), the
  taskbar of a new monitor being hidden in time, unplugging the monitor that holds an open
  menu, sleep and wake with a monitor that goes dark, and a change of which monitor is primary.
- `e2e-multimon.ps1` checks all of that on a computer with two monitors. On one it runs only
  the counts, and the two-monitor part of the script has never been executed.
- The Docks are not independent: no different pins, icon size or auto-hide per monitor, and no
  "windows of this monitor only" in a Dock's running indicators.
- The extra bars have no tray, no Control Center, and no clock settings of their own. The
  color that follows the window works on the main bar only.
- Launchpad, Settings and Control Center are one window each, opened on one monitor at a time.
- `e2e-bar.ps1`, `e2e-barcolor.ps1` and `e2e-launchpad.ps1` fail on the computer this was
  written on, and failed in the same way before this stage. They do not tell anything about
  multiple monitors.

## Verification

`cargo test` (monitor order and distance, the add/remove plan, the Dock timer IDs, the
`displays` setting), `scripts\e2e-dock.ps1`, `e2e-settings.ps1`, `e2e-dockclick.ps1`,
`e2e-dialog.ps1`, `e2e-bardesktop.ps1` and `e2e-multimon.ps1` on one monitor; five
`WM_DISPLAYCHANGE` messages 80 ms apart give one `display changed` line.

`e2e-dock.ps1` fails "dock tucks away" while the mouse pointer rests on the Dock (a Dock in use
does not hide). Keep the pointer elsewhere while it runs.
