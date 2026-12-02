# The question asked before a restart, shut down or sign out. It is opened at start-up
# (IMDOCK_PREVIEW_DIALOG) and only ever cancelled here, by Escape and by a click on Cancel:
# the test must never restart anybody's computer, and checks that nothing was started.
#   .\scripts\build.ps1; .\scripts\e2e-dialog.ps1
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/keep-settings.ps1"
# Never load the hook DLL into the programs of whoever runs this.
$env:IMDOCK_HOOK_ONLY = '0'
$exe = Join-Path $PSScriptRoot '..\target\release\im-dock.exe'
$logFile = Join-Path $env:LOCALAPPDATA 'im-dock\im-dock.log'

Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Win {
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
}
'@
[void][Win]::SetProcessDPIAware()

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
function Get-NewLog { Get-Content $logFile | Select-Object -Skip $script:logStart }
function Get-Dialog { [Win]::FindWindow('ImDock.Dialog', [NullString]::Value) }
function Test-DialogShown { $d = Get-Dialog; $d -ne [IntPtr]::Zero -and [Win]::IsWindowVisible($d) }
# Starts im-dock with the question for `$action` already on screen.
function Start-WithDialog([string]$action) {
    $env:IMDOCK_PREVIEW_DIALOG = $action
    Start-Process $exe
    Start-Sleep -Seconds 4
    Remove-Item Env:\IMDOCK_PREVIEW_DIALOG -ErrorAction SilentlyContinue
}
function Stop-ImDock {
    if (Get-Process im-dock -ErrorAction SilentlyContinue) { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
}

if (Get-Process im-dock -ErrorAction SilentlyContinue) { throw 'im-dock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'MyDockFinder is running; quit it first' }
$script:logStart = if (Test-Path $logFile) { @(Get-Content $logFile).Count } else { 0 }
$startedAt = Get-Date
try {
    'restart: Escape cancels'
    Start-WithDialog 'restart'
    Assert-That 'the question is on screen' (Test-DialogShown)
    [void][Win]::PostMessage((Get-Dialog), 0x100, [IntPtr]0x1B, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 800
    Assert-That 'Escape closes it' (-not (Test-DialogShown))
    Stop-ImDock

    'shut down: a click on Cancel cancels'
    Start-WithDialog 'shutdown'
    Assert-That 'the question is on screen' (Test-DialogShown)
    # Logical coordinates of the left-hand button: the card is 264 wide, with 22 on each side,
    # and the buttons start 186 down and are 30 high.
    $dialog = Get-Dialog
    $scale = [Win]::GetDpiForWindow($dialog) / 96
    $at = [IntPtr](([int](200 * $scale) -shl 16) -bor [int](70 * $scale))
    [void][Win]::PostMessage($dialog, 0x202, [IntPtr]::Zero, $at)
    Start-Sleep -Milliseconds 800
    Assert-That 'Cancel closes it' (-not (Test-DialogShown))
    Stop-ImDock

    'sign out: a click beside the buttons does nothing'
    Start-WithDialog 'signout'
    $dialog = Get-Dialog
    [void][Win]::PostMessage($dialog, 0x202, [IntPtr]::Zero, [IntPtr](([int](100 * $scale) -shl 16) -bor [int](130 * $scale)))
    Start-Sleep -Milliseconds 800
    Assert-That 'the question stays' (Test-DialogShown)
    [void][Win]::PostMessage($dialog, 0x100, [IntPtr]0x1B, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 500
    Assert-That 'and Escape still closes it' (-not (Test-DialogShown))

    'nothing was done'
    Assert-That 'no shutdown.exe was started' (-not (Get-Process shutdown -ErrorAction SilentlyContinue | Where-Object { $_.StartTime -ge $startedAt }))
    Assert-That 'no warnings or errors were logged' (-not (Get-NewLog | Where-Object { $_ -match ' (WARN|ERROR) ' -and $_ -notmatch 'did not get the focus' }))
}
finally {
    Remove-Item Env:\IMDOCK_HOOK_ONLY, Env:\IMDOCK_PREVIEW_DIALOG -ErrorAction SilentlyContinue
    Stop-ImDock
    Restore-Settings
}
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
