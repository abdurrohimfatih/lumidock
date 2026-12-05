# Hot corners: the pointer rests in a corner of the primary monitor and the corner's action
# happens (Spotlight, Launchpad, show the desktop). Checks the delay, that passing through does
# nothing, that an action happens once until the pointer has left, that a button held down
# (dragging a window) does not count, and that the settings follow the file while running.
# It moves the real mouse pointer and, for the desktop corner, shows and brings back the
# desktop, so leave the mouse alone while it runs. Also clicks through the Settings window's
# Hot Corners page.
#   .\scripts\build.ps1; .\scripts\e2e-hotcorners.ps1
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
using System.Runtime.InteropServices;
using System.Text;
public static class Hc {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    public static IntPtr Find(string cls) { return FindWindow(cls, null); }
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    public static bool Up(string cls) { var h = FindWindow(cls, null); return h != IntPtr.Zero && IsWindowVisible(h); }
    public static string ForegroundClass() { var s = new StringBuilder(128); GetClassName(GetForegroundWindow(), s, 128); return s.ToString(); }
}
'@
[void][Hc]::SetProcessDPIAware()

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
function Get-NewLog { Get-Content $logFile | Select-Object -Skip $script:logStart }
function Wait-For([scriptblock]$condition, [int]$seconds = 3) {
    for ($i = 0; $i -lt $seconds * 10; $i++) {
        if (& $condition) { return $true }
        Start-Sleep -Milliseconds 100
    }
    [bool](& $condition)
}
function Set-Corners([string]$body) {
    [IO.File]::WriteAllText($configFile, "[dock]`nauto_hide = `"never`"`n[hotcorners]`n$body`n")
}
$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$corner = @{
    top_left     = @($screen.Left, $screen.Top)
    top_right    = @(($screen.Right - 1), $screen.Top)
    bottom_left  = @($screen.Left, ($screen.Bottom - 1))
    bottom_right = @(($screen.Right - 1), ($screen.Bottom - 1))
}
function Go([string]$name) { [void][Hc]::SetCursorPos($corner[$name][0], $corner[$name][1]) }
function Away { [void][Hc]::SetCursorPos(($screen.Left + $screen.Width / 2), ($screen.Top + $screen.Height / 2)) }
# Logical coordinates inside the settings window.
function Click-Settings([double]$x, [double]$y) {
    $h = [Hc]::Find('Lumidock.Settings')
    $scale = [Hc]::GetDpiForWindow($h) / 96
    $at = [IntPtr](([int]($y * $scale) -shl 16) -bor [int]($x * $scale))
    [void][Hc]::PostMessage($h, 0x201, [IntPtr]1, $at)
    [void][Hc]::PostMessage($h, 0x202, [IntPtr]0, $at)
}
function Press([string]$keys) { [System.Windows.Forms.SendKeys]::SendWait($keys); Start-Sleep -Milliseconds 400 }

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$script:logStart = if (Test-Path $logFile) { @(Get-Content $logFile).Count } else { 0 }
try {
    Set-Corners "top_left = `"spotlight`"`nbottom_right = `"launchpad`"`nbottom_left = `"desktop`"`ndelay_ms = 300"
    Start-Process $exe
    $up = Wait-For { [Hc]::Up('Lumidock.Dock') } 10
    if (-not $up) { throw 'the Dock did not come up' }
    Start-Sleep -Seconds 2
    Away

    '1. resting in a corner does its action'
    Go 'top_left'
    Assert-That 'top left opens Spotlight' (Wait-For { [Hc]::Up('Lumidock.Spotlight') } 3)
    Assert-That 'it was logged' ([bool](Get-NewLog | Where-Object { $_ -match 'hot corner TopLeft: Spotlight' }))

    '2. once, until the pointer has left'
    Press '{ESC}'
    Assert-That 'Esc closes Spotlight' (Wait-For { -not [Hc]::Up('Lumidock.Spotlight') } 3)
    Start-Sleep -Milliseconds 1000
    Assert-That 'staying in the corner does not open it again' (-not [Hc]::Up('Lumidock.Spotlight'))
    Away; Start-Sleep -Milliseconds 300
    Go 'top_left'
    Assert-That 'leaving and coming back does' (Wait-For { [Hc]::Up('Lumidock.Spotlight') } 3)
    Press '{ESC}'
    Away; Start-Sleep -Milliseconds 300

    '3. passing through does nothing'
    foreach ($i in 1..4) { Go 'top_left'; Start-Sleep -Milliseconds 80; Away; Start-Sleep -Milliseconds 80 }
    Start-Sleep -Milliseconds 600
    Assert-That 'a quick pass through the corner opens nothing' (-not [Hc]::Up('Lumidock.Spotlight'))
    Go 'top_right'
    Start-Sleep -Milliseconds 800
    Assert-That 'a corner with no action does nothing' (-not [Hc]::Up('Lumidock.Spotlight') -and -not [Hc]::Up('Lumidock.Launchpad'))
    Away

    '4. another corner, another action'
    Go 'bottom_right'
    Assert-That 'bottom right opens Launchpad' (Wait-For { [Hc]::Up('Lumidock.Launchpad') } 3)
    Press '{ESC}'
    Assert-That 'Esc closes it' (Wait-For { -not [Hc]::Up('Lumidock.Launchpad') } 3)
    Away; Start-Sleep -Milliseconds 300

    '5. a button held down (dragging a window) does not count'
    [Hc]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)    # left button down
    Go 'top_left'
    Start-Sleep -Milliseconds 900
    Assert-That 'nothing opens while a button is down' (-not [Hc]::Up('Lumidock.Spotlight'))
    [Hc]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)    # left button up, still in the corner
    Start-Sleep -Milliseconds 900
    Assert-That 'and not after letting go in the corner either' (-not [Hc]::Up('Lumidock.Spotlight'))
    Away; Start-Sleep -Milliseconds 300

    '6. the desktop corner shows the desktop, and again brings it back'
    $before = [Hc]::ForegroundClass()
    Go 'bottom_left'
    Assert-That 'the desktop comes to the front' (Wait-For { $c = [Hc]::ForegroundClass(); $c -ne $before -and $c -match 'Progman|WorkerW|Shell_TrayWnd' } 4)
    Away; Start-Sleep -Milliseconds 600
    Go 'bottom_left'
    Assert-That 'the next time the windows come back' (Wait-For { [Hc]::ForegroundClass() -eq $before } 4)
    Away; Start-Sleep -Milliseconds 300

    '7. the delay is the one in the file'
    Set-Corners "top_left = `"spotlight`"`ndelay_ms = 1200"
    Start-Sleep -Seconds 2
    Go 'top_left'
    Start-Sleep -Milliseconds 700
    Assert-That 'not yet after 0.7 s with a delay of 1.2 s' (-not [Hc]::Up('Lumidock.Spotlight'))
    Assert-That 'but after it' (Wait-For { [Hc]::Up('Lumidock.Spotlight') } 3)
    Press '{ESC}'
    Away; Start-Sleep -Milliseconds 300

    '8. switching the corners off while running'
    Set-Corners "top_left = `"none`""
    Start-Sleep -Seconds 2
    Go 'top_left'
    Start-Sleep -Milliseconds 1500
    Assert-That 'no corner does anything once none is set' (-not [Hc]::Up('Lumidock.Spotlight'))
    Away
    Set-Corners "top_left = `"spotlight`"`ndelay_ms = 300"
    Start-Sleep -Seconds 2
    Go 'top_left'
    Assert-That 'and setting one again starts the watching again' (Wait-For { [Hc]::Up('Lumidock.Spotlight') } 3)
    Press '{ESC}'
    Away

    '9. the Settings window has a page for it'
    Set-Corners "top_left = `"none`"`ndelay_ms = 300"
    Start-Sleep -Seconds 2
    Start-Process $exe -ArgumentList '--settings' -Wait
    Assert-That 'Settings opens' (Wait-For { [Hc]::Up('Lumidock.Settings') } 5)
    # The fifth page's name is at x = 76, y = 238 (a page every 34 from y = 68); the first row's
    # five choices are 68 wide and end at x = 672, so Spotlight is centred at 638.
    Click-Settings 76 238
    Start-Sleep -Milliseconds 600
    Click-Settings 638 75
    Start-Sleep -Milliseconds 1500
    Assert-That 'choosing Spotlight for the top left is written to the file' ([IO.File]::ReadAllText($configFile) -match '(?m)^top_left = "spotlight"')
    # The delay slider's track runs from x = 470 to 606 on the fifth row.
    Click-Settings 470 259
    Start-Sleep -Milliseconds 1500
    Assert-That 'the shortest delay is written' ([IO.File]::ReadAllText($configFile) -match '(?m)^delay_ms = 100')
    [void][Hc]::PostMessage([Hc]::Find('Lumidock.Settings'), 0x100, [IntPtr]0x1B, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 600
    Away; Start-Sleep -Milliseconds 300
    Go 'top_left'
    Assert-That 'and the running program acts on it' (Wait-For { [Hc]::Up('Lumidock.Spotlight') } 3)
    Press '{ESC}'
    Away

    Assert-That 'still running' (@(Get-Process lumidock).Count -eq 2)
    Assert-That 'no warnings or errors were logged' (-not (Get-NewLog | Where-Object { $_ -match ' (WARN|ERROR) ' -and $_ -notmatch 'TOML parse|keeping the previous|did not accept the close request|was not centered' }))
}
finally {
    [Hc]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
    Remove-Item Env:\LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
    Restore-Settings
}
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
