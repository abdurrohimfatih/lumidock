# Lumidock

A macOS-style replacement for the Windows taskbar (Dock, menu bar, Control Center, Launchpad, window previews, genie animation).

This program used to be called im-dock. On first run, Lumidock copies the contents of
`%APPDATA%\im-dock` (settings, pins, icons, themes) to `%APPDATA%\lumidock` and replaces the
`im-dock` autostart task with `lumidock` if it was enabled. The old folder is not deleted.

**Status:** Stage 15 (badges in the Dock), Stage 14 (Quick Look), Stage 12 (now playing in the menu bar), Stage 11 (stacks), Stage 10 (hot corners), Stage 9 (Spotlight). Stage 8 (multiple monitors) is experimental: it was written and tested on one monitor only. What is done, what is not, and notes: [docs/STAGE15.md](docs/STAGE15.md), [STAGE14](docs/STAGE14.md), [STAGE12](docs/STAGE12.md), [STAGE11](docs/STAGE11.md), [STAGE10](docs/STAGE10.md), [STAGE9](docs/STAGE9.md), [STAGE8](docs/STAGE8.md), [STAGE7](docs/STAGE7.md), [STAGE6](docs/STAGE6.md), [STAGE5](docs/STAGE5.md), [STAGE4](docs/STAGE4.md), [STAGE3](docs/STAGE3.md), [STAGE2](docs/STAGE2.md).

## Running

Close any other dock or taskbar replacement that is running.

```
.\scripts\build.ps1
.\target\release\lumidock.exe
```

First time only: `rustup target add i686-pc-windows-msvc` (for 32-bit apps).

Settings: logo menu > lumidock Settings, or `lumidock.exe --settings`. Start with Windows is
turned on there (or with `lumidock.exe --autostart on`); turn off the autostart of any other
dock.

The minimize animation loads a small DLL into the apps that are in the Dock. To turn it off, put
this in `config.toml`:

```
[windows]
minimize_effect = "system"
```

So that `Win+D` and `Win+M` are animated too, lumidock watches the keyboard: every keystroke
passes through its monitor, which only checks for those two shortcuts and stores nothing. Turn
it off with `animate_show_desktop = false` under `[windows]`.

Newly opened windows are centered on the screen automatically (the work area between the menu
bar and the Dock), once only: windows that already existed when lumidock started, maximized or
full-screen windows, and windows the user moved afterwards are left alone. Turn it off in
Settings > Windows or with `center_new = false` under `[windows]`; programs in `exclude` and
Steam/Epic/Riot games are skipped.

Icon themes: put a theme folder in `themes\` (next to `lumidock.exe`, or in
`%APPDATA%\lumidock\themes`), e.g. `themes\Name\icons\explorer.png`, then choose it in Settings >
Dock > Icon theme, or set `icon_theme = "Name"` under `[dock]`. Lumidock reads the PNGs straight
from that folder (they are not copied). Icons are looked up by program name (`explorer.png` for
`explorer.exe`), with a `_dark` variant for dark mode; `pad.png` for Launchpad, `trash_empty.png`
and `trash_full.png` for the Recycle Bin, `folder.png` for folders. Programs that are not in the
theme keep their original icon, and an icon you chose yourself in `dock.toml` takes precedence.
The theme also applies to the Launchpad grid (Store apps are looked up by the program in their
package manifest, e.g. `calculatorapp.png`, then by the last word of the package name, e.g.
`windowsterminal.png`).
Settings shows the first three themes; for any other, or a folder outside `themes\`, write its
name or path in `icon_theme`. The bundled themes live in `assets\themes` and are copied to
`themes\` by `scripts\build.ps1` (see [assets/themes/README.md](assets/themes/README.md)).
Included: `Default`, self-made icons for Launchpad, Explorer, Settings, terminal, folder, and
Recycle Bin. `icon_theme` is empty by default, so a theme has to be chosen.

Launchpad: right-click an app for what the Start menu offers for it: Open file location, Open new window,
Uninstall, Pin to Start (as Windows lists them for that app), besides Open, Run as Administrator, Keep in
Dock and Change Icon. The Dock menu of an app has Uninstall and Pin to Start the same way. See [docs/STAGE15.md](docs/STAGE15.md).

Per-app icons: right-click an app in the Dock or in Launchpad > Change Icon…, pick an image
(PNG, JPG, BMP, or ICO); Reset Icon brings back the original icon. This choice overrides the
icon theme and `icon` in `dock.toml`, and applies to the same app in both the Dock and Launchpad.
It is stored in `icons.toml` (app name = image path; the image is not copied, so do not delete or
move it). Chrome/Edge/Brave web apps are told apart by their ID, not by the browser program.

Settings > Glass holds all the glass settings. The Transparent glass toggle (off = solid glass)
and Blur (off = no blurred backdrop, the desktop shows sharp behind the color); the Color
transparency slider (how solid or clear the background color is) and Blur amount
(`[appearance] blur`, 0.0-1.0). Blur adds blurriness on top of the built-in Windows blur, so
0.0 is the same as the built-in blur; Windows offers no way to reduce it.

Dock and menu bar glass color: Settings > Glass > Dock color / Menu bar color (Default, Blue,
Purple, Pink, Green), or `color = "#RRGGBB"` under `[dock]` and `[menubar]` for any other color.
Empty = theme color. How solid or clear it is still follows the transparency slider; the text
automatically turns dark or light to match the color.

Multiple monitors (experimental): by default the Dock and menu bar are on the primary monitor only. Settings >
General > Dock on > All displays, or `displays = "all"` under `[general]`, gives every monitor a
Dock (a mirror: same pins, same programs) and every monitor but the primary one a reduced menu
bar (logo, menus, clock; the tray, status icons and Control Center stay on the main bar). It
switches while lumidock runs, and monitors can be plugged in and out. Launchpad, Settings and the
Restart/Shut Down question open on the monitor the pointer is on. This has not yet been seen on
two monitors; see [docs/STAGE8.md](docs/STAGE8.md).

Spotlight: `Alt+Space` opens a search bar in the upper middle of the screen, in the manner of
macOS Tahoe. Round buttons beside the empty bar (or `Ctrl+1` to `Ctrl+3`) list apps, files or
actions alone. Type part of an app's
name to start it, a sum (`12*(3+4)`) or a conversion (`5 km in mi`) to get the answer, which Enter
copies, a command (`lock`, `sleep`, `restart`, `empty trash`, ...), or a page of Windows Settings
(`bluetooth`, `wifi`, `display`, ...). A web address (`example.com`) is opened in your browser as
it is. The last row searches the web in your browser; nothing is
sent before you choose it (`web_search` under `[spotlight]` sets the address, empty for none).
Esc clears, then closes.
Turn it off in Settings > General or with `enabled = false` under `[spotlight]`; change the
shortcut with `hotkey` there (empty for none). If another program has `Alt+Space`, the log says
so. It also finds files and folders by name (two characters or more; `Ctrl+Enter` shows one in Explorer; turn it off with `files = false`); see [docs/STAGE9.md](docs/STAGE9.md).

Hot corners: rest the pointer in a corner of the screen to open Spotlight or Launchpad, show
the desktop, or open Task View. Off until a corner is chosen in Settings > Hot Corners, or `top_left`, `top_right`, `bottom_left` or
`bottom_right` under `[hotcorners]` is set (to `spotlight`, `launchpad`, `desktop` or `task_view`);
`delay_ms` is how long to rest. Not while a mouse button is held down or a window is in full
screen. See [docs/STAGE10.md](docs/STAGE10.md).

Stacks: a folder pinned in the Dock (drop it there) opens, on a click, as a grid of its 20 newest
items above its icon; Enter or a click opens one, "Open in Explorer" opens the folder, Esc closes.
Settings > Dock > Folder click, or `folder_click = "explorer"` under `[dock]`, brings back opening
it in Explorer; the right-click menu of the folder has both. Right-click a folder to sort its stack by date, name or kind and to show it as a grid or a list. The icon of the folder is a pile of its three newest files (`stack_icon = false` or Settings > Dock > Stack icon for the plain one). See
[docs/STAGE11.md](docs/STAGE11.md).

Quick Look: `Space` on a chosen item of a stack, or `Ctrl+Y` on a file found in Spotlight, shows
the file in the middle of the screen without opening it (its thumbnail, or the start of its text,
with its name, kind and size); the arrow keys change the file, `Esc` ends it. See
[docs/STAGE14.md](docs/STAGE14.md).

Badges: a program whose window flashes to ask for attention gets a red dot on the corner of its
icon in the Dock, until the window comes to the front. A dot only, not a count of unread messages
(Windows keeps those to the taskbar of Explorer). Turn it off in Settings > Windows or with
`badges = false` under `[dock]`. The menu of a browser in the Dock has New Window and New Incognito Window
(New InPrivate in Edge, New Private in Firefox). The menu of a running app also has Hide and Hide Others
(minimize its windows, or those of every other app). A pinned Downloads folder shows a blue dot while
something downloads into it and a green one when it is done. See [docs/STAGE15.md](docs/STAGE15.md).

Now playing: the song that Windows says is playing shows in the menu bar (`Title — Artist`, with a
note); a click opens a small panel with the song and its buttons (previous, play/pause, next). Turn it off in Settings > Menu Bar
> Now playing or with `now_playing = false` under `[menubar]`. See [docs/STAGE12.md](docs/STAGE12.md).

Quit: logo menu > Quit lumidock, or `Ctrl+Alt+Shift+Q`, or `lumidock.exe --quit`.

If the Windows taskbar does not come back: `.\target\release\lumidock.exe --restore-taskbar`

## Files

| Location | Contents |
|---|---|
| `%APPDATA%\lumidock\config.toml` | settings, applied as soon as they are saved |
| `%APPDATA%\lumidock\dock.toml` | the list of pins, in order from the left |
| `%APPDATA%\lumidock\icons.toml` | chosen per-app icons (managed through the right-click menu) |
| `%APPDATA%\lumidock\menus.toml` | custom app menus (optional) |
| `%LOCALAPPDATA%\lumidock\lumidock.log` | log |
| `%LOCALAPPDATA%\lumidock\crash\` | minidumps |

## Development

```
cargo test
cargo clippy --workspace --all-targets
.\scripts\e2e-taskbar.ps1   # hides/restores the real taskbar
.\scripts\e2e-dock.ps1      # Dock behavior without a mouse
.\scripts\e2e-bar.ps1       # menu bar, tray, screen space
.\scripts\e2e-bardesktop.ps1 # menu bar while the desktop is active ("Desktop", no menus)
.\scripts\e2e-dialog.ps1    # Restart/Shut Down/Sign Out dialogs (only cancelled)
.\scripts\e2e-panel.ps1     # Control Center (changes the brightness, then restores it)
.\scripts\e2e-launchpad.ps1 # Launchpad and window previews
.\scripts\e2e-peek.ps1      # peek from a preview, and the desktop always comes back
.\scripts\e2e-genie.ps1     # minimize animation and the hook DLL, test windows only
.\scripts\e2e-flicker.ps1   # no flicker on minimize/restore
.\scripts\e2e-dockclick.ps1 # clicking a Dock icon: preview closes, Dock shows during the animation
.\scripts\e2e-settings.ps1  # Settings window, full screen, display changes
.\scripts\e2e-multimon.ps1 # one Dock and bar per monitor (the two-monitor checks need two)
.\scripts\e2e-spotlight.ps1 # Spotlight: shortcut, sums, conversions, copying (types, uses the clipboard)
.\scripts\e2e-hotcorners.ps1 # hot corners (moves the pointer, shows the desktop)
.\scripts\e2e-stack.ps1     # stacks (clicks the Dock, runs a small test file; changes the settings and puts them back)
.\scripts\e2e-quicklook.ps1 # Quick Look (own temporary configuration; moves the pointer, clicks the Dock, types)
.\scripts\soak.ps1 -Minutes 120 # endurance test; run it while the computer is left alone
cargo test -p system --test hardware -- --ignored --nocapture --test-threads=1
.\scripts\measure.ps1       # RAM, handles, threads, idle CPU
```

`crates/common` (config, log), `crates/shell` (taskbar, windows, tray), `crates/system`
(battery, volume, network, Bluetooth, clock), `crates/ui` (glass rendering),
`crates/app` (`lumidock.exe` and the watchdog), `crates/hook` and `crates/hook-host32` (animation
DLL), `spikes` (Stage 0 prototypes, see [docs/STAGE0.md](docs/STAGE0.md)).

The MSVC toolchain is chosen with `rustup override`. Do not add a `rust-toolchain.toml`.

### Releasing

A GitHub Release is built by `.github/workflows/release.yml` when a `v*` tag is pushed.

1. Raise `version` in the root `Cargo.toml` (for example `0.2.0`) and commit it.
2. Push the commit and the tag, which must be `v` plus that version:
   ```
   git push origin main
   git tag v0.2.0
   git push origin v0.2.0
   ```
3. Watch the run in the Actions tab. It runs `cargo test`, builds the 64-bit and 32-bit parts
   with `scripts\build.ps1`, packs `lumidock-v0.2.0-win64.zip` with `scripts\package.ps1`, and
   creates the release with the notes in `docs\releases\v0.2.0.md`, or else notes generated from
   the commits.

The workflow fails if the tag and the `Cargo.toml` version differ, so a wrong number is never
released. To try the zip locally: `.\scripts\build.ps1`, then `.\scripts\package.ps1` (writes to
`dist\`). If a release has to be redone, delete the release on GitHub, then the tag
(`git tag -d v0.2.0` and `git push origin :refs/tags/v0.2.0`), and tag again.

Dock outline: Settings > Glass > Dock outline (on/off), Outline color, and Outline thickness,
or `border`, `border_color` ("#RRGGBB"; empty = the default white sheen), and `border_width`
(0.5-4 pixels) under `[dock]`. Glass toggles: `transparency_enabled` and `blur_enabled` under
`[appearance]`.

Menu bar that follows the window: Settings > Glass > Menu bar color > Window, or
`color = "window"` under `[menubar]`. The color is taken from the top strip of the frontmost
maximized window, even if the active window is smaller (for example a file dialog); with no
maximized window, the menu bar looks as it does on the desktop. The color changes smoothly and
the text automatically turns dark or light. In this mode the menu bar glass is fully solid (no
wallpaper showing through), so it matches the window exactly; Color transparency and Blur do
not apply to it.

When the desktop is active (no window open), the menu bar only shows "Desktop" with no app
menus and cannot be clicked, as on macOS. Next to it are the File (new folder or document,
Empty Recycle Bin), View (hide desktop icons, wallpaper, display settings) and Go (This PC,
Documents, Downloads, ...) menus.

## License

MIT, see [LICENSE](LICENSE). This covers the bundled icon theme too.
