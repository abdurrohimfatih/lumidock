# One Dock and one menu bar on the primary monitor, or on every monitor with
# `[general] displays = "all"`; the latter is switched on and off while lumidock runs.
# What only makes sense with two monitors (each bar and dock on its own monitor, a menu opening
# on the monitor it was asked on) is skipped on a computer with one; the counts are checked
# everywhere. Keep the mouse pointer off the Dock while this runs.
#   .\scripts\build.ps1; .\scripts\e2e-multimon.ps1
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/keep-settings.ps1"
# Never load the hook DLL into the programs of whoever runs this.
$env:LUMIDOCK_HOOK_ONLY = '0'
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'
$configFile = Join-Path $env:APPDATA 'lumidock\config.toml'
$logFile = Join-Path $env:LOCALAPPDATA 'lumidock\lumidock.log'

Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Win {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    delegate bool EnumProc(IntPtr h, IntPtr p);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr p);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    // Handles of the visible top-level windows of a class.
    public static List<IntPtr> Of(string cls) {
        var found = new List<IntPtr>();
        EnumWindows((h, p) => {
            var s = new StringBuilder(128);
            GetClassName(h, s, 128);
            if (s.ToString() == cls && IsWindowVisible(h)) found.Add(h);
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static int[] RectOf(IntPtr h) { Rect r; GetWindowRect(h, out r); return new[] { r.L, r.T, r.R, r.B }; }
}
'@
[void][Win]::SetProcessDPIAware()

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
function Get-NewLog { Get-Content $logFile | Select-Object -Skip $script:logStart }
function Wait-For([scriptblock]$condition, [int]$seconds = 8) {
    for ($i = 0; $i -lt $seconds * 5; $i++) {
        if (& $condition) { return $true }
        Start-Sleep -Milliseconds 200
    }
    [bool](& $condition)
}
function Set-Displays([string]$value) {
    [IO.File]::WriteAllText($configFile, "[general]`ndisplays = `"$value`"`n[dock]`nauto_hide = `"never`"`n")
}
function Count-Of([string]$cls) { @([Win]::Of($cls)).Count }
# Whether the window's rectangle lies inside the monitor's.
function Is-Within($window, $monitor) {
    $r = [Win]::RectOf($window)
    $m = $monitor.Bounds
    $r[0] -ge $m.Left - 1 -and $r[1] -ge $m.Top - 1 -and $r[2] -le $m.Right + 1 -and $r[3] -le $m.Bottom + 1
}

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$monitors = @([System.Windows.Forms.Screen]::AllScreens)
"$($monitors.Count) monitor(s)"
$script:logStart = if (Test-Path $logFile) { @(Get-Content $logFile).Count } else { 0 }
try {
    '1. displays = "primary"'
    Set-Displays 'primary'
    Start-Process $exe
    Assert-That 'the Dock is up' (Wait-For { (Count-Of 'Lumidock.Dock') -ge 1 })
    Start-Sleep -Seconds 2
    Assert-That 'one Dock' ((Count-Of 'Lumidock.Dock') -eq 1)
    Assert-That 'one menu bar' ((Count-Of 'Lumidock.MenuBar') -eq 1)
    $primary = $monitors | Where-Object { $_.Primary } | Select-Object -First 1
    $dock = [Win]::Of('Lumidock.Dock') | Select-Object -First 1
    $bar = [Win]::Of('Lumidock.MenuBar') | Select-Object -First 1
    Assert-That 'the Dock is on the primary monitor' (Is-Within $dock $primary)
    Assert-That 'the menu bar is on the primary monitor' (Is-Within $bar $primary)

    '2. displays = "all", while running'
    Set-Displays 'all'
    Assert-That 'a Dock for every monitor' (Wait-For { (Count-Of 'Lumidock.Dock') -eq $monitors.Count })
    Assert-That 'a menu bar for every monitor' (Wait-For { (Count-Of 'Lumidock.MenuBar') -eq $monitors.Count })
    Assert-That 'still two processes (no second tray host or watchdog)' (@(Get-Process lumidock).Count -eq 2)
    if ($monitors.Count -ge 2) {
        $docks = [Win]::Of('Lumidock.Dock')
        $bars = [Win]::Of('Lumidock.MenuBar')
        foreach ($monitor in $monitors) {
            $name = "$($monitor.Bounds.Width)x$($monitor.Bounds.Height) at $($monitor.Bounds.X),$($monitor.Bounds.Y)"
            Assert-That "a Dock lies within the monitor $name" ([bool]($docks | Where-Object { Is-Within $_ $monitor }))
            Assert-That "a menu bar lies within the monitor $name" ([bool]($bars | Where-Object { Is-Within $_ $monitor }))
        }

        '3. a menu opens on the monitor it was asked on'
        $other = $monitors | Where-Object { -not $_.Primary } | Select-Object -First 1
        $bar = $bars | Where-Object { Is-Within $_ $other } | Select-Object -First 1
        $opened = $null
        foreach ($x in 12, 18, 24, 30, 36) {
            [void][Win]::PostMessage($bar, 0x202, [IntPtr]::Zero, [IntPtr]((17 -shl 16) -bor $x))
            Start-Sleep -Milliseconds 900
            $opened = [Win]::Of('Lumidock.Popup') | Select-Object -First 1
            if ($opened) { break }
        }
        Assert-That 'the logo menu of the other monitor opens' ([bool]$opened)
        if ($opened) {
            Assert-That 'and lies within that monitor' (Is-Within $opened $other)
            [void][Win]::PostMessage($opened, 0x100, [IntPtr]0x1B, [IntPtr]::Zero)
            Start-Sleep -Milliseconds 800
        }
    } else {
        '  skip  one monitor: where each Dock and bar lies, and menus on the other monitor'
    }

    '4. displays = "primary" again, while running'
    Set-Displays 'primary'
    Assert-That 'one Dock again' (Wait-For { (Count-Of 'Lumidock.Dock') -eq 1 })
    Assert-That 'one menu bar again' (Wait-For { (Count-Of 'Lumidock.MenuBar') -eq 1 })
    Assert-That 'still running' (@(Get-Process lumidock).Count -eq 2)

    Assert-That 'no warnings or errors were logged' (-not (Get-NewLog | Where-Object { $_ -match ' (WARN|ERROR) ' -and $_ -notmatch 'TOML parse|keeping the previous' }))
}
finally {
    Remove-Item Env:\LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
    Restore-Settings
}
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
