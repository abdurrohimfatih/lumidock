# Stage 5: Window previews and Launchpad (status 30 November 2026)

## Window previews

- Appear when the cursor rests 450 ms on the icon of an app that has windows; moving to another
  icon switches after the cursor rests 180 ms there
- The path from the icon up to the preview does not close or replace the preview: the area above
  the icon, the gaps between icons, and the top part of the neighboring icon are ignored
  (`dock/preview.rs: aim`)
- Live thumbnails are drawn by Windows itself (`DwmRegisterThumbnail`), at most 8 windows
- Click: show the window. The ✕ button or middle click: close the window
- Minimized windows are shown too: Windows keeps their last picture
  (prototype: `spikes\src\bin\minimized.rs`)
- **Peek:** resting the cursor 400 ms on a card shows the real window on the screen, like the
  Windows taskbar; moving to another card switches at once; the cursor leaving the preview
  brings the desktop back. Settings `[dock] peek`, `peek_delay_ms`
- Peek uses `dwmapi.dll` export number 113, which is **undocumented** (`shell\peek.rs`). Peek
  stays active even if the process that started it dies, so it is also turned off by the
  watchdog, `--restore-taskbar`, and when the app is started again. Guarded by
  `scripts\e2e-peek.ps1`
- All lumidock windows are excluded from peek
- After an icon is clicked, its preview stays quiet until the cursor moves to another icon or
  leaves the Dock
- Settings: `[dock] previews`, `preview_delay_ms`

## Launchpad

- Opened from the leftmost icon in the Dock, the logo menu, `Ctrl+Alt+Space`, or
  `lumidock.exe --launchpad`
- Apps come from `shell:AppsFolder` (Start menu); web links and uninstallers are filtered out
- Type to search (prefix, word start, middle, initials such as "vsc"), Enter launches
- Arrows to select, PageUp/PageDown, the mouse wheel, or a two-finger swipe (horizontal or
  vertical) to change page: one swipe, one page (`scroll.rs`)
- Esc clears the search, then closes
- Right-click: open, run as administrator, keep in Dock
- Icons are loaded on a separate thread only for the page being viewed, and released 60 seconds
  after closing
- Settings: `[launchpad] show_in_dock`, `hotkey`, `hidden`

Not done: folders, reordering by drag, sourcing from desktop icons.

## Verification

`scripts\e2e-launchpad.ps1`: open/close (command line and Dock icon), search, swipe pages, pin to
the Dock, launching Character Map, previews (including the cursor moving up from the icon) and
their close button.

Memory (two processes): 34 MB at start, 43 MB with Launchpad open, about 41-42 MB after closing
and ten open-close cycles. Idle CPU 0.02% or less.

Not yet tested with a real mouse/keyboard: the hover delays, moving from an icon to its preview,
the `Ctrl+Alt+Space` shortcut, scrolling between pages.
