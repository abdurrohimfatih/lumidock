# Stage 6: Genie (status 30 November 2026)

The animation when a window is minimized and restored: `genie` (default), `scale`, or `system`
(the Windows animation, no DLL).

## How it works

| Part | Contents |
|---|---|
| `crates\hook` (`lumidock_hook.dll`) | goes into other apps; only sends "this window is about to be minimized/restored" and then waits at most 1.5 seconds |
| `crates\hook-host32` | installs the 32-bit DLL for 32-bit apps; exits by itself when lumidock exits |
| `app\genie\server.rs` | a dedicated thread: captures the window, briefly turns off the built-in animation, draws the animation |
| `app\genie\hooks.rs` | chooses which threads get the DLL |
| `app\genie\store.rs` | pictures of minimized windows (half resolution for large windows, compressed, 12 MB at most) for the restore animation |
| `ui\warp.rs`, `ui\capture.rs`, `ui\sprite.rs` | the animation shape, window capture, the click-through overlay window |

## How the window picture is taken

The app is not asked to draw, and nothing appears on the screen:

1. DWM draws a thumbnail of the window in a lumidock window that sits far outside the screen
2. Windows.Graphics.Capture (a software Direct3D device) reads that hidden window

The first picture takes about 130-200 ms; the hidden window and the capture of it are then kept
(`ui\capture.rs`), and the next ones take about 40-50 ms for a maximized 1920x1080 window
(measured on battery; setting up the capture was most of the time). A frame is only accepted if
it was drawn after the request, because an empty one may still be waiting. The hidden window
refuses to be moved, so that it cannot come into view. What is not used, and why:

| Method | Problem |
|---|---|
| `PrintWindow` | right before minimize, browsers give a black picture, and Store apps (Settings) give an accent-colored splash screen |
| Graphics.Capture directly on the window | there is no frame for a window that is being minimized |
| Copying the thumbnail from the screen | the copy has to be shown: it flickers, especially on `Win+D` |

Checked in full on Calculator and Brave.

## When it is captured

| Event | Capturer |
|---|---|
| Minimize via the button or the Dock | the DLL, `WH_CBT` / `HCBT_MINMAX` (before anything moves) |
| Restore (including via a second `Win+D`) | the DLL, `WH_CBT` / `HCBT_MINMAX` |
| `Win+D`, `Win+M` | the keyboard monitor in lumidock (`app\genie\keys.rs`) |

Several windows can animate at once (at most 6). A restore in the middle of a minimize reverses
the animation. While an animation runs, the Dock is shown even when auto-hide is on, so the
window is seen going into its icon.

## Win+D and the keyboard monitor

`Win+D` does not notify the windows before it acts: by the time the news arrives, the window is
already considered minimized, Store apps show a splash screen, and File Explorer redraws. So
lumidock installs a **low-level keyboard hook**: when `Win+D` or `Win+M` is pressed, the
frontmost window is photographed and covered with its picture, and only then is the key passed on
to Windows. Only the front window is animated.

**Every keystroke in your session passes through that hook.** The code only checks for D and M
while the Windows key is held, passes everything on unchanged, stores or logs nothing, and runs
on its own thread so that other keystrokes are not delayed. Antivirus software may find it
suspicious. Turn it off with `animate_show_desktop = false` (`Win+D` then uses the Windows
animation).

After `Win+D`, an "always on top" state that suddenly appears on windows in the Dock is removed
again: during testing, Zed was left in that state several times. The cause is not known.

A three-finger swipe on the touchpad does not go through the keyboard, so it uses the Windows
animation.

## DLL safety rules

- Installed only on the threads of windows that are in the Dock, never globally
- Never on: games (Steam, Epic, Riot, Xbox folders), programs in `[windows] exclude`,
  Administrator programs
- lumidock hangs: the app still minimizes/restores after about 1.5 seconds
- lumidock dies: Windows releases the hook by itself, the app is immediately normal
- Excluded from animation: full-screen windows and windows that refuse capture

## Decisions that differ from the plan

- **The warp is computed on the CPU, not with Direct3D.** The genie shape can be computed per
  pixel row: smooth edges, no waiting for a GPU device and no GPU memory. Split across at most
  4 cores
- **No injection is not enough.** Moving DWM thumbnail slices gives jagged edges at about 32 fps
  (`spikes\src\bin\genie_slices.rs`)
- The built-in animation is turned off from the lumidock process, not from inside the app

## If the animation feels laggy

Each animation leaves a line in the log:

`animation timing: minimize 1920x1040, ready in 150 ms (picture 120 ms), 25 frames in 410 ms,
longest gap 34 ms, per frame 6.0 ms to draw and 5.0 ms to show, on battery`

| Part | Meaning |
|---|---|
| `ready in` | from the request to the picture being up, before anything moves; `picture` is the part spent taking it (restore: unpacking it) |
| `frames in` | the movement itself; at 60 Hz a smooth one has about 25 frames in 0.42 s |
| `longest gap` | the longest wait between two frames; much over 17 ms (at 60 Hz) is a visible jump |
| `to draw`, `to show` | CPU time per frame for computing it and for handing it to Windows |

## If the animation does not appear

The reason is recorded in the log: `no animation for <program>: <reason>`.

| Reason | Meaning |
|---|---|
| `no picture from when it was minimized` | minimized before lumidock started, or the minimize had no animation |
| `full screen or protected` | full screen, or the window refuses capture |
| `it has no dock icon` | a dialog or tool window |
| `too many at once` | 6 animations are already running |

Games are not hooked, so they are not logged. A program that runs as administrator while
lumidock does not (Task Manager, Services, Registry Editor) is logged as
`no animation for <program>: it runs as administrator and lumidock does not`.

**Why administrator programs have no animation.** Windows (UIPI) accepts `SetWindowsHookEx` for
such a thread but never loads the DLL into it, so nothing announces the minimize or restore;
this used to be logged as "hooked" although nothing happened (measured with Task Manager and
Services: no `minimize animation` line, against one for an ordinary window). DWM also refuses
`DWMWA_TRANSITIONS_FORCEDISABLED` for such a window (`E_HANDLE`), so the built-in animation
cannot be switched off from here either. Running lumidock as administrator would lift both
limits, but it has other costs (drag and drop from ordinary programs stops working) and is not
done. Clicking their Dock icon still minimizes and restores them, without the animation.

## Limitations

- Smoothness, measured on a laptop on battery with a maximized 1920x1080 window: about
  11 ms per window per frame (5.7 ms compute, 5.4 ms display). One window comes close to
  60 fps; four at once drop to about 20 fps
- Maximized windows are drawn only over the work area: File Explorer and Store apps report a
  frame 9 pixels taller, under the menu bar
- After a restore, the picture is held for 150 ms and then fades for 100 ms so the window has
  time to draw itself
- Memory rises briefly during animation (peak 106 MB with four maximized windows), then returns
  to about 31 MB
- The app is delayed before it is minimized: about 0.08-0.09 seconds on battery, and up to 0.2 for
  the first one or two after lumidock starts. Keeping the capture ready costs about 10 MB of
  memory (42 instead of 32 MB, idle)
- Only windows that have an icon in the Dock; the animation goes toward a Dock at the bottom edge
- The DLL is not signed; antivirus or anti-cheat software may find it suspicious

## Building

`.\scripts\build.ps1` (64-bit and 32-bit). `cargo build --release` alone does not update the
32-bit part.

## Verification

`scripts\e2e-genie.ps1`, on test windows only (64-bit and 32-bit, through
`LUMIDOCK_HOOK_ONLY`): minimize/restore, maximized, two windows at once, a restore in the middle
of a minimize, lumidock frozen, turned off via config, and killed. With `-ShowDesktop` it also
runs a real `Win+D` (making sure only Windows animates it).
`scripts\e2e-flicker.ps1` samples the screen to make sure there is no flicker. The other tests
do not load the DLL into any program.

The animation starts about 0.16-0.17 seconds after the minimize request (measured on battery).

**Not tested:** displays with a different scale, games, and antivirus software.
