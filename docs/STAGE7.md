# Stage 7: Polish (status 1 December 2026)

## Settings window

- Opened from the logo menu, the Dock right-click menu ("Settings…"), or `lumidock.exe --settings`
- General, Dock, Menu Bar, Windows tabs; a button opens `config.toml`
- Only edits `config.toml` (with `toml_edit`, so comments and layout are kept); the program
  applies it through the existing folder watcher. Sliders are written when released
- What is not in the window (clock format, menu bar height, hidden lists, shortcuts, `exclude`)
  is changed in the file

## Start with Windows

Task Scheduler, a task named `lumidock`, for this user only and without admin rights
(`shell\autostart.rs`): triggered at logon, normal priority, keeps running on battery, no time
limit. The task runs `lumidock.exe --startup`, which first waits for the Explorer taskbar.
Also through `lumidock.exe --autostart on` / `off`.

- The task points to the `.exe` that was used when it was turned on. If the project folder is
  moved, turn it off and on again
- Turn off the autostart of any other dock or taskbar replacement, or the two will fight over
  the taskbar

## Full screen, games, and displays

- A full-screen app in front: the Dock and menu bar disappear, **the keyboard monitor is
  released**
- Windows that are already full screen when first seen do not get the DLL
- Resolution or scale changes: the stored window pictures are discarded, Settings and Launchpad
  are closed, the Dock and menu bar are laid out again

## Multiple displays

Added in stage 8: see [STAGE8.md](STAGE8.md). By default the Dock and menu bar are still on the primary display only.

## Fixes

A plain `cargo build` used to overwrite the 32-bit helper with the 64-bit version of the same
name, so 32-bit apps silently stopped animating. The output names are now distinct, and lumidock
logs a warning if the helper dies.

**The Dock stuttered as the cursor entered** (especially from the side): the icon positions, the
size, and the glass box were each launched separately by Windows and repeated on every cursor
move, so they never arrived together. Now only the magnification strength changes over time
(150 ms, also on exit), and on every screen frame the whole row is computed from it
(`dock\layout.rs: ramp, scaled`; `Dock::frame`). Measured: 17 ms between frames.

**The Dock could not be summoned while an app was open** ("smart" auto-hide mode): a large
window with the "always on top" state can cover the Dock, including the trigger line at the
bottom edge. Now the Dock brings itself back to the front (`shell\zorder.rs`), like the Windows
taskbar. Small always-on-top windows (notch widgets, clocks) are left alone, and a window that
insists is left alone after 3 times. This cause was reproduced with a test window; whether it is
what happened in your case is not certain. If it happens again, the log records
`dock: was covered by a window of <name>` if that really is the cause.

**The close button in the preview did not close the window:** Windows (build 26300) silently
discards an `SC_CLOSE` sent from a background process. `WM_CLOSE` is used now.

Tests that used to depend on your settings (a disabled Launchpad or Recycle Bin made them fail)
now use their own settings.

## Verification

- `scripts\e2e-settings.ps1`: Settings writes the file and it is applied, full screen, a
  simulated `WM_DISPLAYCHANGE`
- `scripts\e2e-dockontop.ps1`: the Dock stays reachable while a large always-on-top window exists
- Autostart tested with a temporary task (`LUMIDOCK_TASK_NAME`): created, run by Task Scheduler,
  deleted
- `scripts\soak.ps1 -Minutes N`: minimize/restore 64 and 32-bit, Launchpad, Settings, reloading
  settings, display changes

7-minute endurance result (45 cycles): handles 753 to 767, GDI 45, USER 45 to 46, threads 24, no
leaks. A 3.5-minute repeat: 52 of 52 minimizes and restores animated.

| Metric (idle) | Result | Target |
|---|---|---|
| Private memory (lumidock + watchdog) | 32 MB | under 50 MB |
| CPU | 0.007% | under 0.05% |
| Handles | 633 (+139 watchdog) | under 800 |

Under constant use (the endurance test), memory moves between 43-54 MB, occasionally above the
50 MB target.

**Not tested:** multi-hour endurance runs, autostart after a real restart, sleep and resume,
a real resolution or scale change, games, and antivirus software.

## Additions after Stage 7

**Built-in icons that slipped through "Uniform icon shape" (Word, Excel, OneNote, Clock):**
free-form icons (a sheet with a badge, a stopwatch) fill their bounding box up to 90%, so they
were considered "full box" and only had their corners clipped. Now an icon is considered full box
only if all four corners are filled too (`ui\mask.rs: corners_solid`); otherwise it gets a white
tile like the other icons. Of the 128 apps in the Start menu, 25 stay full box (Claude, Photos,
Zed, and the like), all of them genuinely square.

**Icon themes** (`shell\icon_theme.rs`, `[dock] icon_theme`): `""` is off; otherwise a folder
name in `themes\` (next to `lumidock.exe`, then `%APPDATA%\lumidock\themes`), or a folder path.
Settings > Dock > Icon theme shows Off and the first three themes. File name = the `.exe` name
without the extension; `pad` for Launchpad, `Trash_Empty` and `Trash_Full` for the Recycle Bin,
`folder` for folders; `_dark` for dark mode. The bundled themes: `assets\themes`, copied to
`target\release\themes` by `scripts\build.ps1`; only self-made assets may go in.
The theme is also used in the Launchpad grid (`launchpad\loader.rs`): desktop programs are looked
up by the `.exe` name behind their entry, Store apps by the program written in their package
manifest (`shell\apps.rs: package_program`, e.g. `CalculatorApp.exe`), then by the last word of
the package name (`Microsoft.WindowsTerminal` becomes `windowsterminal`). An entry that only runs
`explorer.exe` (a folder shortcut) is not treated as File Explorer. Theme images are used as they
are, without a uniform tile.

PNG images from the shell arrive with straight alpha, not premultiplied: nearly transparent edge
pixels showed up bright (specks in Launchpad, white corners on the Recycle Bin). They are now
converted (`shell\apps.rs: premultiply_if_straight`).

`cargo check -p shell` on its own failed because the `Win32_System_Ole` feature was only
satisfied through another crate; it is now listed in `shell\Cargo.toml`.

**Dock and menu bar glass color** (`[dock] color`, `[menubar] color`, `ui\theme.rs: Theme::tinted`):
`"#RRGGBB"` replaces the base glass color; its alpha still comes from the transparency slider.
The text and dot colors follow the brightness of the color (dark on a light color, white on a
dark one). Only the Dock (including window previews) and the menu bar are colored; Launchpad,
panels, and menus keep the theme color. A value that is not hex is rejected like any other typo,
and the previous setting is kept. Settings only offers five quick choices; free colors go through
the file.

**Two glass sliders** (`[appearance] transparency` and `blur`): Color transparency sets how solid
the base glass color is (as before), and Blur adds a D2D Gaussian blur on top of the DWM backdrop
(`ui\effect.rs`, standard deviation 0 to 24 px; `Theme::blur`). The built-in Windows blur stays
the lower limit: 0.0 adds no effect (at no cost), and there is no way to reduce the DWM blur.
Applies to all glass windows (Dock, menu bar, Launchpad, panels, menus); `GlassWindow::set_theme`
recreates the brush when the value changes.

**Not proven visually:** on the development PC (dark mode), the glass shows solid black on the
test background, so the blur difference is not visible in screenshots. What is proven: the effect
is created without errors, the values are written and reloaded, and all tests pass.

**The Settings window appears in the Dock** while open, like other apps, with a gear icon drawn
by ourselves (`Gfx::settings_icon`; `lumidock.exe` has no icon). Three conditions: the window is
given a title and the `WS_EX_APPWINDOW` style (`GlassWindow::set_listed`), the window scanner no
longer skips it (`LISTED_OWN_CLASSES` in `shell\tasks.rs`; our other windows are still skipped),
and the Dock is asked to rescan when Settings opens or closes, because events from our own
process are discarded (`WINEVENT_SKIPOWNPROCESS`). Not tested: clicking its icon to bring
Settings to the front, and its window preview (a composition window may be blank in the
thumbnail).

**The Glass tab in Settings:** all the glass settings are gathered in one tab (General is back to
three rows): the `transparency_enabled` toggle (off: fully solid glass color) and `blur_enabled`
(off: the DWM backdrop is hidden, so the desktop shows sharp behind the color), the transparency
and blur sliders, the Dock and menu bar colors, and the Dock outline. `Theme` now carries
`backdrop`.

**Dock outline** (`[dock] border`, `border_color`, `border_width`; `GlassWindow::set_edge_style`):
with no color it stays the white gradient sheen as before, with a color it becomes a plain line.
Thickness 0.5-4 px in physical pixels, and the line is always drawn inside the glass edge.
Dock only; the other glass windows (previews, Launchpad, panels) are unchanged.

**Menu bar follows the window color** (`[menubar] color = "window"`): when the active window
changes or moves, lumidock copies a thin strip (8 logical px, starting 3 px below the top edge of
that window, below the menu bar and without rounded corners) from the already composed screen
(`ui\capture.rs: screen_color`, one small `BitBlt`), takes the **median** of each channel, and
hands it to `MenuBar::retint`. The strip is deliberately thin and uses the median: a 32 px strip
with an average reached into menu rows or toolbars below the title bar (VLC: the menu bar looked
lighter than its title bar, and different again between maximized and normal windows), and an
average is also pulled by text and buttons. Guarded by `scripts\e2e-barcolor.ps1` with a window
with a colored title bar over a light body. The color moves smoothly (350 ms, a DWM animation),
and the text is redrawn only when it has to switch between dark and light. No polling: the
triggers are only a change of the active window (read twice, 150 ms and 700 ms later, because
a window that has just come forward may not have finished drawing) and a move of the active
window (400 ms afterwards).

The menu bar glass is fully solid in this mode (`Theme::solid`: alpha 255, no backdrop), because
transparency would show the blurred wallpaper and dull the color.

Limits: what is read is what is visible on screen, so another window covering the strip is read
too; content that is scrolled or replaced without the window moving does not trigger a re-read;
copy-protected video may read as black. A difference under 5 per channel is ignored to avoid
flicker. With no window (desktop) or a full-screen window, the bar goes back to the theme color;
lumidock's own windows (menus, Settings) do not change the color. Tested with
`scripts\e2e-barcolor.ps1`.

**Desktop in the menu bar** (`MenuBar::follow`, `tasks::is_desktop`): when the desktop is active
(the last window was minimized, or Show desktop), focus falls on `Progman`/`WorkerW`. `program_of`
used to ignore it, so the bar kept the name and menus of the last app. Now the bar marks
`desktop`: the name becomes "Desktop", the app menus (File, Edit, ...) are removed, and "Desktop"
is only a label (`hit` does not match it, so there is no hover highlight or menu). The logo menu
and the right side stay, as on macOS. After the last window disappears, the bar is re-read by
`TIMER_REFRESH`. Tested with `scripts\e2e-bardesktop.ps1`.

**Desktop menus**: next to "Desktop" are three menus that do not type shortcuts into any window
(`MenuBar::desktop_menu`, `shell\desktop.rs`): **File** (New Folder and New Text Document in the
Desktop folder with a free name like "New folder (2)", Open Desktop Folder, Empty Recycle Bin…),
**View** (Hide/Show Desktop Icons through command `0x7402` to `SHELLDLL_DefView`, with the state
read from the visibility of `SysListView32`; Change Wallpaper…; Display Settings…) and **Go**
(This PC, Documents, Downloads, Pictures, Music, Videos, Recycle Bin through `shell:` URIs). New
items are announced to the shell with `SHChangeNotify` so they show on the desktop immediately.

**The taskbar after lumidock exits** (`taskbar::verify_after_exit`, called by the watchdog 1.2
seconds after the main process ends): records the taskbar's position, its cloak state (DWM), and
the `DesktopWindowContentBridge` window that draws it (Windows 11), and if the taskbar or its
contents are not really shown on the monitor, shows it again (`ShowWindow`, `HWND_TOPMOST`) and
then refreshes it by briefly turning auto-hide on and off, like changing the option in Settings.
Skipped if another copy of lumidock is running. Manual emergency recovery:
`lumidock.exe --restore-taskbar`.

**macOS-style confirmation dialogs** (`crates\app\src\dialog.rs`): Restart, Shut Down, and Sign
Out in the logo menu no longer use the Windows `MessageBox` (which blocks the main loop and looks
like Windows). Now a glass card appears in the middle of the screen (slightly above center) with
an icon, a bold title that wraps (`Gfx::paragraph`), one explanatory sentence, and two capsule
buttons: Cancel and the default blue button. Return picks the blue button, Escape cancels, and
hover highlights the buttons. It does not close itself when it loses focus (like a macOS alert).
Lock and Sleep still act immediately without asking. For screenshots and tests:
`LUMIDOCK_PREVIEW_DIALOG=restart|shutdown|signout` opens it at start
(`scripts\screenshot.ps1 -Dialog restart`), and `scripts\e2e-dialog.ps1` only cancels and makes
sure no `shutdown.exe` is run.

**Sleep on a Modern Standby computer** (`shell\session.rs`): `SetSuspendState(false, ...)` asks
for S3, which does not exist on S0 low power idle computers, so Windows falls back to hibernate
(waking needs the power button, the manufacturer logo shows; the Kernel-Power log records "Sleep
Reason: Application API" and "The driver \Driver\ACPI ... stopped the power transition").
`NtInitiatePowerAction` with the parameters we tried gives the same behavior or `0xC000000D`.
What works: lock the screen (`LockWorkStation`) and then send `WM_SYSCOMMAND`/`SC_MONITORPOWER`
(2 = off) to `Shell_TrayWnd`; the log records "The system is entering Modern Standby, Reason:
SC_MONITORPOWER" and a keyboard press is enough to wake it. Used when `GetPwrCapabilities`
reports `AoAc` without S3 (start log: `sleep: modern standby ...`); otherwise it stays
`SetSuspendState`.
