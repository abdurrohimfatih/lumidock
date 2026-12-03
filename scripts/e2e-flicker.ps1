# Looks for flicker around the minimize animation. A green test window lies over a red
# one; the screen is sampled rapidly where they overlap. The picture of the window behind
# must never show through while the front one is still there.
# With -ShowDesktop it also presses Win+D, which shows your desktop for a moment.
#   .\scripts\build.ps1; .\scripts\e2e-flicker.ps1
param([switch]$ShowDesktop)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/keep-settings.ps1"
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'
$configFile = Join-Path $env:APPDATA 'lumidock\config.toml'

Add-Type -AssemblyName System.Drawing
Add-Type -ReferencedAssemblies System.Drawing @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
public static class Look {
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int command);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);

    // Colours seen at (x, y) for `milliseconds` after posting `command` (0: Win+D), as
    // the order in which they changed: G green, R red, - anything else.
    public static string Watch(IntPtr window, int command, int x, int y, int milliseconds) {
        var seen = new System.Text.StringBuilder();
        var detail = new System.Text.StringBuilder();
        var samples = 0;
        using (var bitmap = new Bitmap(1, 1))
        using (var graphics = Graphics.FromImage(bitmap)) {
            if (command == 0) {
                keybd_event(0x5B, 0, 0, IntPtr.Zero); keybd_event(0x44, 0, 0, IntPtr.Zero);
                keybd_event(0x44, 0, 2, IntPtr.Zero); keybd_event(0x5B, 0, 2, IntPtr.Zero);
            } else {
                PostMessage(window, 0x112, (IntPtr)command, IntPtr.Zero);
            }
            var clock = Stopwatch.StartNew();
            while (clock.ElapsedMilliseconds < milliseconds) {
                graphics.CopyFromScreen(x, y, 0, 0, bitmap.Size);
                var c = bitmap.GetPixel(0, 0);
                var now = c.G > 150 && c.R < 80 && c.B < 80 ? 'G' : c.R > 150 && c.G < 60 && c.B < 60 ? 'R' : '-';
                if (seen.Length == 0 || seen[seen.Length - 1] != now) {
                    seen.Append(now);
                    detail.AppendFormat(" {0}:{1}ms#{2:X2}{3:X2}{4:X2}", now, clock.ElapsedMilliseconds, c.R, c.G, c.B);
                }
                samples++;
            }
        }
        return seen + " (" + samples + " samples):" + detail;
    }
}
'@
[void][Look]::SetProcessDPIAware()

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
function Start-TestWindow([string]$title, [string]$rgb) {
    $code = @"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type 'using System.Runtime.InteropServices; public static class P { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }'
[void][P]::SetProcessDPIAware()
`$form = New-Object Windows.Forms.Form
`$form.Text = '$title'
`$form.StartPosition = 'Manual'
`$form.SetBounds(300, 150, 700, 450)
`$form.BackColor = [Drawing.Color]::FromArgb($rgb)
[Windows.Forms.Application]::Run(`$form)
"@
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))
    $process = Start-Process powershell -ArgumentList '-NoProfile', '-EncodedCommand', $encoded -WindowStyle Hidden -PassThru
    $window = [IntPtr]::Zero
    for ($i = 0; $i -lt 100 -and $window -eq [IntPtr]::Zero; $i++) {
        Start-Sleep -Milliseconds 100
        $window = [Look]::FindWindow([NullString]::Value, $title)
    }
    if ($window -eq [IntPtr]::Zero) { throw "no window '$title'" }
    [void][Look]::ShowWindowAsync($window, 5)
    Start-Sleep -Milliseconds 300
    @{ Process = $process; Window = $window }
}
# Both windows up, green in front, both above whatever else is open. A background process
# cannot raise windows, but a window restored from minimized comes to the front.
function Reset-Windows {
    foreach ($w in $back.Window, $front.Window) {
        [void][Look]::PostMessage($w, 0x112, [IntPtr]0xF020, [IntPtr]::Zero)
        Start-Sleep -Milliseconds 1100
        [void][Look]::PostMessage($w, 0x112, [IntPtr]0xF120, [IntPtr]::Zero)
        Start-Sleep -Milliseconds 1400
    }
}

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$savedConfig = [IO.File]::ReadAllBytes($configFile)
$back = $null
$front = $null
try {
    [IO.File]::WriteAllText($configFile, "[dock]`nicon_size = 32`nmagnification = false`n[windows]`nminimize_ms = 600`n")
    $back = Start-TestWindow 'lumidock flicker back' '220, 0, 0'
    $front = Start-TestWindow 'lumidock flicker front' '0, 200, 0'
    $env:LUMIDOCK_HOOK_ONLY = "$($back.Process.Id),$($front.Process.Id)"
    Start-Process $exe
    Start-Sleep -Seconds 4

    Reset-Windows
    $seen = [Look]::Watch($front.Window, 0xF020, 650, 230, 900)
    Assert-That "minimizing the front window: green, then what is behind - $seen" ($seen -match '^G-?R ')
    Start-Sleep -Milliseconds 600
    $seen = [Look]::Watch($front.Window, 0xF120, 650, 230, 1200)
    Assert-That "restoring it: red, then green for good - $seen" ($seen -match '^R-?G ')

    Reset-Windows
    $seen = [Look]::Watch($back.Window, 0xF020, 650, 230, 900)
    Assert-That "minimizing the window behind: nothing shows through - $seen" ($seen -match '^G ')

    if ($ShowDesktop) {
        Reset-Windows
        if ([Look]::GetForegroundWindow() -ne $front.Window) {
            [Look]::keybd_event(0x11, 0, 0, [IntPtr]::Zero); [void][Look]::SetForegroundWindow($front.Window); [Look]::keybd_event(0x11, 0, 2, [IntPtr]::Zero)
            Start-Sleep -Milliseconds 400
        }
        $seen = [Look]::Watch([IntPtr]::Zero, 0, 650, 230, 1500)
        Assert-That "Win+D: green, then what is behind, never back and forth - $seen" ($seen -match '^G-?(R-?)? |^G-R?-? ')
        Start-Sleep -Milliseconds 800
        $seen = [Look]::Watch([IntPtr]::Zero, 0, 650, 230, 1800)
        Assert-That "Win+D again: green comes back and stays - $seen" ($seen -match '^[-R]*G ')
        Start-Sleep -Seconds 2
    }
}
finally {
    Remove-Item Env:\LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
    [IO.File]::WriteAllBytes($configFile, $savedConfig)
    Restore-Settings
    foreach ($w in $back, $front) { if ($w) { Stop-Process -Id $w.Process.Id -Force -ErrorAction SilentlyContinue } }
}
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
