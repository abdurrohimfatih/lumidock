# Clicking a dock icon to minimize and to bring back: the preview closes, and the dock
# shows while the window moves, even when set to hide always. Mouse messages are posted
# to the dock; your pointer is not moved (keep it away from the bottom of the screen). Only a window of this script is hooked.
#   .\scripts\build.ps1; .\scripts\e2e-dockclick.ps1
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/keep-settings.ps1"
# Never load the hook DLL into the programs of whoever runs this.
$env:LUMIDOCK_HOOK_ONLY = '0'
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'
$configFile = Join-Path $env:APPDATA 'lumidock\config.toml'
$logFile = Join-Path $env:LOCALAPPDATA 'lumidock\lumidock.log'

Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Win {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern int GetWindowRgnBox(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int command);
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
function Get-Dock { [Win]::FindWindow('Lumidock.Dock', [NullString]::Value) }
function Test-Preview { $h = [Win]::FindWindow('Lumidock.Preview', [NullString]::Value); $h -ne [IntPtr]::Zero -and [Win]::IsWindowVisible($h) }
# How tall the part of the dock window that takes the mouse is: a sliver when tucked away.
function Get-DockReach { $r = New-Object Win+Rect; [void][Win]::GetWindowRgnBox((Get-Dock), [ref]$r); $r.B - $r.T }
function Send-Dock([uint32]$message, [int]$w, [int]$x, [int]$y) {
    [void][Win]::PostMessage((Get-Dock), $message, [IntPtr]$w, [IntPtr](($y -shl 16) -bor ($x -band 0xFFFF)))
}
function Move-OnIcon { Send-Dock 0x200 0 $script:x $script:y }
function Click-Icon { Send-Dock 0x201 1 $script:x $script:y; Send-Dock 0x202 0 $script:x $script:y }
function Leave-Dock { Send-Dock 0x2A3 0 0 0 }

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$logStart = if (Test-Path $logFile) { @(Get-Content $logFile).Count } else { 0 }
$test = $null
try {
    [IO.File]::WriteAllText($configFile, "[dock]`nauto_hide = `"always`"`nmagnification = false`n[windows]`nminimize_ms = 900`n")
    $code = 'Add-Type -AssemblyName System.Windows.Forms; $f = New-Object Windows.Forms.Form; $f.Text = "lumidock click test"; $f.SetBounds(200,150,640,400); [Windows.Forms.Application]::Run($f)'
    $test = Start-Process powershell -ArgumentList '-NoProfile', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))) -WindowStyle Hidden -PassThru
    $window = [IntPtr]::Zero
    for ($i = 0; $i -lt 100 -and $window -eq [IntPtr]::Zero; $i++) {
        Start-Sleep -Milliseconds 100
        $window = [Win]::FindWindow([NullString]::Value, 'lumidock click test')
    }
    [void][Win]::ShowWindowAsync($window, 5)
    $env:LUMIDOCK_HOOK_ONLY = "$($test.Id)"
    $env:LUMIDOCK_PREVIEW_ITEM = 'PowerShell'
    Start-Process $exe
    Start-Sleep -Seconds 4
    $line = Get-Content $logFile | Select-Object -Skip $logStart | Where-Object { $_ -match 'previewing an item with' } | Select-Object -Last 1
    if ($line -notmatch 'with 1 window\(s\) at x=(\d+)') { throw "other PowerShell windows are open ($line)" }
    $screenX = [int]$Matches[1]
    $r = New-Object Win+Rect; [void][Win]::GetWindowRect((Get-Dock), [ref]$r)
    $scale = [Win]::GetDpiForWindow((Get-Dock)) / 96
    $script:x = $screenX - $r.L
    $script:y = ($r.B - $r.T) - [int](30 * $scale)

    Assert-That 'the preview opened by the test is there' (Test-Preview)

    # In front, as it would be for someone using it. (Ctrl, not Alt: Alt would leave the
    # window in its menu, ignoring commands.)
    if ([Win]::GetForegroundWindow() -ne $window) {
        [Win]::keybd_event(0x11, 0, 0, [IntPtr]::Zero); [void][Win]::SetForegroundWindow($window); [Win]::keybd_event(0x11, 0, 2, [IntPtr]::Zero)
        Start-Sleep -Milliseconds 400
    }

    'clicking the icon'
    Move-OnIcon
    Click-Icon
    Start-Sleep -Milliseconds 100
    Assert-That 'closes the preview' (-not (Test-Preview))
    Start-Sleep -Milliseconds 1800
    Assert-That 'no preview comes up meanwhile' (-not (Test-Preview))
    Assert-That 'and minimizes the window' ([Win]::IsIconic($window))
    [void][Win]::PostMessage($window, 0x112, [IntPtr]0xF120, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 2000

    'the dock shows while a window moves, although set to hide always'
    Leave-Dock
    Start-Sleep -Milliseconds 2000
    Assert-That "tucked away at rest (reach $(Get-DockReach) px)" ((Get-DockReach) -lt 10)
    [void][Win]::PostMessage($window, 0x112, [IntPtr]0xF020, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 500
    Assert-That "shown while minimizing (reach $(Get-DockReach) px)" ((Get-DockReach) -gt 40)
    Start-Sleep -Milliseconds 2000
    Assert-That "tucked away again (reach $(Get-DockReach) px)" ((Get-DockReach) -lt 10)
    [void][Win]::PostMessage($window, 0x112, [IntPtr]0xF120, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 500
    Assert-That "shown while bringing it back (reach $(Get-DockReach) px)" ((Get-DockReach) -gt 40)
    Start-Sleep -Milliseconds 2500
    Assert-That "and tucked away after (reach $(Get-DockReach) px)" ((Get-DockReach) -lt 10)
}
finally {
    Remove-Item Env:\LUMIDOCK_HOOK_ONLY, Env:\LUMIDOCK_PREVIEW_ITEM -ErrorAction SilentlyContinue
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
    if ($test) { Stop-Process -Id $test.Id -Force -ErrorAction SilentlyContinue }
    Restore-Settings
}
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
