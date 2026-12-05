# Stage 10: Hot corners (status 5 December 2026)

Rest the pointer in a corner of the screen and something happens, as on macOS.

## Using it

Off until a corner is given an action: in Settings > Hot Corners (four rows of five choices and
a delay), or in `config.toml`:

```
[hotcorners]
top_left = "spotlight"
top_right = "none"
bottom_left = "desktop"
bottom_right = "launchpad"
delay_ms = 300
```

| Action | What it does |
|---|---|
| `none` | nothing (the default for every corner) |
| `spotlight` | opens or closes Spotlight (needs `[spotlight] enabled`) |
| `launchpad` | opens or closes Launchpad |
| `desktop` | shows or hides the desktop, as `Win+D` |
| `task_view` | Windows' Task View, as `Win+Tab` |

Lock and sleep are not offered on purpose: a corner is easy to touch by accident, and those
cost something to undo.

`delay_ms` is how long the pointer must rest in the corner. An action happens once; to do it
again, leave the corner and come back. The file is read while lumidock runs.

## What counts as a corner

- The pointer within 4 pixels of both edges of a monitor, with no monitor beyond it. Where two
  monitors meet, the pointer is going through, so the seam is not a corner; the outer corners of
  the pair are. A shorter monitor next to a taller one leaves the taller one's corner open below
  it.
- **Not while a mouse button is held down.** Dragging a window into a corner (to snap it) is not
  a gesture, and letting go there does not set it off either: the pointer has to leave the
  corner first.
- **Not while a window is in full screen** (a game, a video), which keeps its corners.
- The top corners lie under the menu bar. The top right is also where `close_corner` closes a
  maximized window by clicking; a rest is not a click, so they do not interfere, but
  the corner action can fire while you are aiming at the click. Give the top right an action
  only if you want that.

## How it works

`app\corners.rs` has the arithmetic, with no Windows calls and so tested on its own: `at` says
which corner a point is in (given the monitors' rectangles), and `Dwell` counts how long, fires
once, and can be told that a corner is spent for now. `app\app.rs` looks at the pointer with a
timer every 100 ms, only while some corner has an action, and does the action. The rectangles of
the monitors are read again after every display change.

## Not done

- One delay for all corners; no modifier key ("only with Ctrl held"); no corner of one monitor
  that differs from another's: the four are the corners of the whole screen.
- No lock, sleep or screen saver actions, and no custom command.
- The pointer is looked at 10 times a second while a corner has an action; the cost is small but
  not nothing. With every corner at `none` it is not looked at at all.
- **Not seen on two monitors.** The seam and negative-coordinate cases are unit-tested only; the
  end-to-end script ran on one monitor.

## Verification

`cargo test` (the corner arithmetic on one and two monitors including negative coordinates and
seams, the dwell counter, the settings), `scripts\e2e-hotcorners.ps1` (23 checks on a real
screen: a rest in a corner does its action, once; leaving and returning does it again; passing
through, a corner without an action, and a held button do nothing; the desktop corner shows the
desktop and the next rest brings the windows back; the delay follows the file; switching the
corners off and on while running; choosing a corner and the delay in the Settings window). It moves the real pointer and shows the desktop, so leave the
mouse alone while it runs.

## The Settings window changed with it

Five choices per row did not fit the old window, whose pages were tabs along the top. The pages
are now a column at the left (General, Dock, Menu Bar, Windows, Glass, Hot Corners) and the rows
are to the right of it, so the window is wider (700 instead of 480 logical pixels) and not as
tall. A row of choices is as wide as its longest word needs, at least 210 px, and the label keeps
at least 120 px next to it (both are tested); a switch takes only its own width, so the notes
under the labels are cut off later than before. `scripts\e2e-settings.ps1` clicks at the new
places.
