# Bundled icon themes

Every folder here is one icon theme. `scripts\build.ps1` copies the contents of this folder to
`target\release\themes`, next to `lumidock.exe`, so the theme shows up in Settings > Dock >
Icon theme. A theme that is not chosen changes nothing: `icon_theme` is empty by default.

## Contents

**Default**: self-made macOS-style icons (squircle tiles with a soft gradient; the folder and
Recycle Bin stand free). It covers Launchpad (`pad`), Explorer, Windows Settings
(`systemsettings`), terminals (`windowsterminal`, `cmd`, `powershell`, `pwsh`), folder, and the
empty/full Recycle Bin, each with a `_dark` variant for the Recycle Bin. Other programs keep
their original icons.

Changing the images: edit the SVGs in `Default\source\`, then run `Default\source\render.ps1`
(needs Edge or Chrome) and commit the resulting PNGs in `Default\icons\`.

## Structure

```
assets\themes\
  Name\
    icons\
      explorer.png        # for explorer.exe
      explorer_dark.png   # dark mode variant (optional)
      pad.png             # Launchpad
      trash_empty.png     # empty Recycle Bin
      trash_full.png      # full Recycle Bin
      folder.png          # folder
```

- File name = the `.exe` name without the extension, case-insensitive.
- `*_mask.png` files are skipped. Programs that are not in the theme keep their original icon.
- The `icons` folder may be left out: PNGs directly in the theme folder are read too.
- Users can add their own themes in `%APPDATA%\lumidock\themes`.

## Content rules

Only self-made or clearly licensed assets. Do not include icons from other dock themes, icons
owned by Apple, or logos of branded apps. Keep the source (for example SVG) in
`Name\source\` so it is easy to change; the app does not read that folder.
