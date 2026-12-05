# End-to-end test of the settings window, of what happens while a program is full screen,
# and of a display change. A test window covers the whole screen for a few seconds.
# Only that window's process may be hooked, and the settings are restored afterwards.
#   .\scripts\build.ps1; .\scripts\e2e-settings.ps1
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/keep-settings.ps1"
# Not whatever the user has switched off: the test starts from the defaults (the real
# settings come back at the end).
[IO.File]::WriteAllText((Join-Path $env:APPDATA 'lumidock/config.toml'), "# Sembunyikan taskbar Windows selama lumidock berjalan.`n[general]`nhide_taskbar = true`n")
# Never load the hook DLL into the programs of whoever runs this.
$env:LUMIDOCK_HOOK_ONLY = '0'
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'
$configFile = Join-Path $env:APPDATA 'lumidock\config.toml'
$logFile = Join-Path $env:LOCALAPPDATA 'lumidock\lumidock.log'

Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Win {
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int command);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
}
'@
[void][Win]::SetProcessDPIAware()

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
function Get-NewLog { Get-Content $logFile | Select-Object -Skip $script:logStart }
function Measure-Log([string]$pattern) { @(Get-NewLog | Where-Object { $_ -match $pattern }).Count }
function Get-Window([string]$class) { [Win]::FindWindow($class, [NullString]::Value) }
function Test-Visible([string]$class) { $h = Get-Window $class; $h -ne [IntPtr]::Zero -and [Win]::IsWindowVisible($h) }
# Logical coordinates inside the settings window (700 wide). The pages are a column at the left,
# one every 34 from y = 68; the rows are 46 high from y = 52, with their controls ending at x = 672.
function Click-Settings([double]$x, [double]$y) {
    $h = Get-Window 'Lumidock.Settings'
    $scale = [Win]::GetDpiForWindow($h) / 96
    $at = [IntPtr](([int]($y * $scale) -shl 16) -bor [int]($x * $scale))
    [void][Win]::PostMessage($h, 0x201, [IntPtr]1, $at)
    [void][Win]::PostMessage($h, 0x202, [IntPtr]0, $at)
}
function Start-TestWindow([string]$title, [string]$extra) {
    $code = "Add-Type -AssemblyName System.Windows.Forms, System.Drawing; Add-Type 'using System.Runtime.InteropServices; public static class P { [DllImport(`"user32.dll`")] public static extern bool SetProcessDPIAware(); }'; [void][P]::SetProcessDPIAware(); `$f = New-Object Windows.Forms.Form; `$f.Text = '$title'; $extra [Windows.Forms.Application]::Run(`$f)"
    $process = Start-Process powershell -ArgumentList '-NoProfile', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))) -WindowStyle Hidden -PassThru
    $window = [IntPtr]::Zero
    for ($i = 0; $i -lt 100 -and $window -eq [IntPtr]::Zero; $i++) {
        Start-Sleep -Milliseconds 100
        $window = [Win]::FindWindow([NullString]::Value, $title)
    }
    # The hidden console passes its "hidden" on to the first window; show it properly.
    [void][Win]::ShowWindowAsync($window, 5)
    Start-Sleep -Milliseconds 400
    @{ Process = $process; Window = $window }
}
# A background process may take the foreground right after a key press.
function Set-Front([IntPtr]$window) {
    [Win]::keybd_event(0x11, 0, 0, [IntPtr]::Zero); [void][Win]::SetForegroundWindow($window); [Win]::keybd_event(0x11, 0, 2, [IntPtr]::Zero)
}

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$script:logStart = if (Test-Path $logFile) { @(Get-Content $logFile).Count } else { 0 }
$full = $null
# An icon theme for the "Icon theme" row. The "!" sorts it first among the user's own themes.
$themesDir = Join-Path $env:APPDATA 'lumidock\themes'
$themeCount = @(Get-ChildItem $themesDir -Directory -ErrorAction SilentlyContinue).Count
$testTheme = Join-Path $themesDir '!E2E'
New-Item -ItemType Directory -Force (Join-Path $testTheme 'icons') | Out-Null
[IO.File]::WriteAllBytes((Join-Path $testTheme 'icons\explorer.png'), [Convert]::FromBase64String('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=='))
try {
    Start-Process $exe
    Start-Sleep -Seconds 4

    'settings window'
    [Win]::keybd_event(0x11, 0, 0, [IntPtr]::Zero); [Win]::keybd_event(0x11, 0, 2, [IntPtr]::Zero)
    Start-Process $exe -ArgumentList '--settings' -Wait
    Start-Sleep -Milliseconds 1500
    Assert-That 'opens from the command line' (Test-Visible 'Lumidock.Settings')
    Assert-That 'the dock lists it as a running app' ([bool](Get-NewLog | Where-Object { $_ -match 'dock: .* lumidock\(1\)' }))
    # The "Glass" tab (fifth page): "Dock color" (fifth row) set to Blue, "Menu bar color"
    # (sixth row) to Purple.
    Click-Settings 76 204
    Start-Sleep -Milliseconds 500
    Click-Settings 476 259
    Start-Sleep -Milliseconds 1500
    Click-Settings 532 305
    Start-Sleep -Milliseconds 1500
    $text = [IO.File]::ReadAllText($configFile)
    Assert-That 'the dock color is written under [dock]' ($text -match '(?s)\[dock\][^\[]*\ncolor = "#1E64E6"')
    Assert-That 'the menu bar color is written under [menubar]' ($text -match '(?s)\[menubar\][^\[]*\ncolor = "#7A3CCB"')
    # "Dock outline" (seventh row) off, "Outline color" (eighth row) Black.
    Click-Settings 652 351
    Start-Sleep -Milliseconds 1500
    Click-Settings 532 397
    Start-Sleep -Milliseconds 1500
    $text = [IO.File]::ReadAllText($configFile)
    Assert-That 'the outline switch is written' ($text -match '(?m)^border = false')
    Assert-That 'the outline color is written' ($text -match '(?m)^border_color = "#000000"')
    # "Transparent glass" (first row) off.
    Click-Settings 652 75
    Start-Sleep -Milliseconds 1500
    Assert-That 'the transparency switch is written' ([IO.File]::ReadAllText($configFile) -match '(?m)^transparency_enabled = false')
    # The "Dock" tab, then the "Show Recycle Bin" switch (sixth row).
    Click-Settings 76 102
    Start-Sleep -Milliseconds 500
    $reloads = Measure-Log 'config reloaded'
    Click-Settings 652 305
    Start-Sleep -Milliseconds 1500
    $text = [IO.File]::ReadAllText($configFile)
    Assert-That 'a switch is written to config.toml' ($text -match '(?m)^show_trash = false')
    Assert-That 'the comments are still there' ($text -match 'Sembunyikan taskbar Windows selama')
    Assert-That 'and the running program applies it' ((Measure-Log 'config reloaded') -eq $reloads + 1)
    Click-Settings 652 305
    Start-Sleep -Milliseconds 1500
    Assert-That 'switching back writes it back' ([IO.File]::ReadAllText($configFile) -match '(?m)^show_trash = true')
    # The tenth row, "Icon theme": "Off", then the themes (three at most), ours the first.
    # The choices are as wide as the longest name needs (6 px a letter and 14), at least 210 px
    # shared, and end at x = 672.
    $names = @(Get-ChildItem $themesDir, (Join-Path $PSScriptRoot '..\target\release\themes') -Directory -ErrorAction SilentlyContinue | Sort-Object Name -Unique | Select-Object -First 3 | ForEach-Object { $_.Name })
    $letters = ($names | ForEach-Object { [Math]::Min($_.Length, 7) + $(if ($_.Length -gt 7) { 1 } else { 0 }) } | Measure-Object -Maximum).Maximum
    $segments = 1 + $names.Count
    $each = [Math]::Max([Math]::Floor(210 / $segments), 6 * [Math]::Max(3, $letters) + 14)
    Click-Settings (672 - $each * $segments + $each * 1.5) 489
    Start-Sleep -Milliseconds 1500
    Assert-That 'the icon theme choice is written' ([IO.File]::ReadAllText($configFile) -match '(?m)^icon_theme = "!E2E"')
    Assert-That 'and the program looks for the theme' ([bool](Get-NewLog | Where-Object { $_ -match 'icon theme' }))
    [void][Win]::PostMessage((Get-Window 'Lumidock.Settings'), 0x100, [IntPtr]0x1B, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 500
    Assert-That 'Escape closes it' (-not (Test-Visible 'Lumidock.Settings'))
    Start-Sleep -Milliseconds 1000
    $last = Get-NewLog | Where-Object { $_ -match 'INFO .*dock: Launchpad' } | Select-Object -Last 1
    Assert-That 'and the dock drops it again' ($last -notmatch 'lumidock\(')
    Start-Process $exe -ArgumentList '--quit' -Wait
    Start-Sleep -Seconds 2

    'a program in full screen'
    $full = Start-TestWindow 'lumidock full screen' '$f.FormBorderStyle = "None"; $f.StartPosition = "Manual"; $f.Bounds = [Windows.Forms.Screen]::PrimaryScreen.Bounds; $f.BackColor = [Drawing.Color]::Black;'
    $plain = Start-TestWindow 'lumidock plain window' '$f.StartPosition = "Manual"; $f.SetBounds(100, 100, 400, 300);'
    $env:LUMIDOCK_HOOK_ONLY = "$($full.Process.Id),$($plain.Process.Id)"
    Set-Front $plain.Window
    $script:logStart = @(Get-Content $logFile).Count
    Start-Process $exe
    Start-Sleep -Seconds 4
    Assert-That 'dock and menu bar are there' ((Test-Visible 'Lumidock.Dock') -and (Test-Visible 'Lumidock.MenuBar'))
    Set-Front $full.Window
    Start-Sleep -Seconds 2
    Assert-That 'the test window is in front' ([Win]::GetForegroundWindow() -eq $full.Window)
    Assert-That 'dock and menu bar are gone' (-not (Test-Visible 'Lumidock.Dock') -and -not (Test-Visible 'Lumidock.MenuBar'))
    Assert-That 'the keyboard watch is off' ((Measure-Log 'full screen: keyboard watch off') -ge 1)
    Assert-That 'the full screen program got no DLL' ((Measure-Log "hooked a window thread of (32-bit )?process $($full.Process.Id)\b") -eq 0)
    Assert-That 'the ordinary one did' ((Measure-Log "hooked a window thread of (32-bit )?process $($plain.Process.Id)\b") -eq 1)
    Stop-Process -Id $full.Process.Id -Force
    Set-Front $plain.Window
    Start-Sleep -Seconds 2
    Assert-That 'dock and menu bar are back' ((Test-Visible 'Lumidock.Dock') -and (Test-Visible 'Lumidock.MenuBar'))
    Assert-That 'the keyboard watch is on again' ((Measure-Log 'full screen over: keyboard watch on') -ge 1)

    'the display changes'
    [void][Win]::PostMessage((Get-Window 'Lumidock.Controller'), 0x7E, [IntPtr]32, [IntPtr]((1080 -shl 16) -bor 1920))
    Start-Sleep -Seconds 2
    Assert-That 'handled' ((Measure-Log 'display changed') -ge 1)
    Assert-That 'still running, dock in place' ((Test-Visible 'Lumidock.Dock') -and @(Get-Process lumidock).Count -eq 2)
}
finally {
    Remove-Item Env:\LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
    if ($full) { Stop-Process -Id $full.Process.Id -Force -ErrorAction SilentlyContinue }
    if ($plain) { Stop-Process -Id $plain.Process.Id -Force -ErrorAction SilentlyContinue }
    Restore-Settings
    Remove-Item -LiteralPath $testTheme -Recurse -Force -ErrorAction SilentlyContinue
    if (-not $themeCount) { Remove-Item -LiteralPath $themesDir -Force -ErrorAction SilentlyContinue }
}

'--- warnings and errors logged during the run'
Get-NewLog | Where-Object { $_ -match ' (ERROR|WARN) ' }
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
