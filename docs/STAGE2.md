# Stage 2: Dock (status 30 November 2026)

## Done

- Pins + running apps, indicators, magnification, name labels, uniform macOS-style icons
- Click: open, show, minimize, or switch between windows; middle click: new window
- Right-click menu (windows, pin/unpin, administrator, file location, close all, separator)
- Drag to reorder, drag out to unpin
- Drop files from Explorer: pin a program/folder, open a file with an app, send to the Recycle Bin
- Recycle Bin, bounce animation when opening an app
- Auto-hide `never` / `smart` / `always`, hidden while an app is full screen

## Not done

- Folders as a grid/fan (folders currently open in Explorer)
- Dock on the left, right, or top; multiple monitors (monitors: done in stage 8, see STAGE8.md)
- Glass-style menus (currently the built-in Windows menus)
- Launchpad (stage 5)

## Verified automatically

`cargo test`, `scripts\e2e-dock.ps1`, `scripts\e2e-taskbar.ps1`, `scripts\screenshot.ps1`.

Idle 20 seconds: 32.8 MB private (two processes), CPU 0%, 687 handles, 23 threads.

## Magnification smoothness

Report: the icon magnification is choppy. Three causes, now fixed:

1. The name label was redrawn on the mouse-move path: p95 14.8 ms (one 60 Hz frame = 16.7 ms).
   The label is now a visual in the Dock window, drawn beforehand. p95 0.36 ms.
2. The implicit animation was repeated on every mouse move, so icons lagged behind. Now the
   animation only runs on enter, leave, and drag.
3. The position formula shifted the whole Dock by about 2.4 px each time the cursor crossed a gap
   between icons. The new formula is guarded by the tests `edges_hold_still...` and
   `no_sudden_steps`.

Smoothness on screen cannot be measured automatically; it has to be judged by eye.

## Not verified (needs a real mouse)

Clicks, hover movement, menus, drag to reorder, file drop, bounce on open, the Recycle Bin icon
switching between full/empty, light theme, DPI scale changes.

## Watching: glass sometimes solid black

The backdrop brush host renders black, so the glass is only a tint color over black.

- At 9:47 the `glass` prototype rendered the blur correctly; around 10:36 the exact same
  prototype rendered black. So it is not a code change.
- Accent policy 3/4/5 (DWM's own blur) is also black.
- Windows reports that transparency is on, energy saver is off, and composition effects are
  supported and fast. The app cannot detect this condition.
- At 10:58, with the charger plugged in, the blur rendered normally again with no change to the
  glass code. Strong suspicion: Windows does not render the blur on low battery. Not yet proven
  by unplugging the charger again.

How to check: `cargo run --release -p spikes --bin backdrop`, then look at
`spikes\out\backdrop-.png`. The colored line should appear blurred inside the box.
