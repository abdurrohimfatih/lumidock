# On the desktop the menu bar names no program and has no menus ("Desktop", not clickable).
# A window of our test and the desktop take the focus in turn; the log says when the bar
# decides that the desktop is what is active.
#   .\scripts\build.ps1; .\scripts\e2e-bardesktop.ps1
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
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int command);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
}
'@

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
function Get-NewLog { Get-Content $logFile | Select-Object -Skip $script:logStart }
# A click on the bar at logical x, which is what the bar itself receives.
function Send-Click([int]$x) {
    $bar = [Win]::FindWindow('Lumidock.MenuBar', [NullString]::Value)
    $at = [IntPtr]((17 -shl 16) -bor $x)
    [void][Win]::PostMessage($bar, 0x202, [IntPtr]::Zero, $at)
}
function Test-PopupOpen { $p = [Win]::FindWindow('Lumidock.Popup', [NullString]::Value); $p -ne [IntPtr]::Zero -and [Win]::IsWindowVisible($p) }
# What the bar last decided: "desktop", "left the desktop" or nothing yet.
function Get-State {
    $line = Get-NewLog | Where-Object { $_ -match 'menu bar: (desktop|left the desktop)' } | Select-Object -Last 1
    if ($line -match 'menu bar: (desktop|left the desktop)') { $Matches[1] } else { '' }
}
# A background process may take the foreground right after a key press.
function Set-Front([IntPtr]$window) {
    [Win]::keybd_event(0x11, 0, 0, [IntPtr]::Zero); [void][Win]::SetForegroundWindow($window); [Win]::keybd_event(0x11, 0, 2, [IntPtr]::Zero)
}
function Start-TestWindow([string]$title) {
    $code = "Add-Type -AssemblyName System.Windows.Forms; `$f = New-Object Windows.Forms.Form; `$f.Text = '$title'; `$f.StartPosition = 'Manual'; `$f.SetBounds(300, 200, 600, 400); [Windows.Forms.Application]::Run(`$f)"
    $process = Start-Process powershell -ArgumentList '-NoProfile', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))) -WindowStyle Hidden -PassThru
    $window = [IntPtr]::Zero
    for ($i = 0; $i -lt 150 -and $window -eq [IntPtr]::Zero; $i++) {
        Start-Sleep -Milliseconds 100
        $window = [Win]::FindWindow([NullString]::Value, $title)
    }
    [void][Win]::ShowWindowAsync($window, 5)
    Start-Sleep -Milliseconds 400
    @{ Process = $process; Window = $window }
}

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$script:logStart = if (Test-Path $logFile) { @(Get-Content $logFile).Count } else { 0 }
$test = $null
try {
    [IO.File]::WriteAllText($configFile, "[dock]`nauto_hide = `"never`"`n")
    Start-Process $exe
    Start-Sleep -Seconds 4
    $test = Start-TestWindow 'lumidock desktop test'

    'a window is active'
    Set-Front $test.Window
    Start-Sleep -Seconds 2
    Assert-That 'it is the active window' ([Win]::GetForegroundWindow() -eq $test.Window)
    Assert-That 'the bar does not call that the desktop' ((Get-State) -ne 'desktop')

    'the desktop is active'
    $desktop = [Win]::FindWindow('Progman', [NullString]::Value)
    Assert-That 'the desktop window exists' ($desktop -ne [IntPtr]::Zero)
    Set-Front $desktop
    Start-Sleep -Seconds 2
    Assert-That 'the bar notes the desktop' ((Get-State) -eq 'desktop')
    # The name starts right after the logo: it is only a label.
    Send-Click 60
    Start-Sleep -Milliseconds 1000
    Assert-That 'clicking "Desktop" opens nothing' (-not (Test-PopupOpen))
    # The menus come after the name; one of these positions is on "File".
    $opened = $false
    foreach ($x in 120, 135, 150, 165, 180) {
        Send-Click $x
        Start-Sleep -Milliseconds 900
        if (Test-PopupOpen) { $opened = $true; break }
    }
    Assert-That 'a desktop menu opens (File, View or Go)' $opened
    $popup = [Win]::FindWindow('Lumidock.Popup', [NullString]::Value)
    [void][Win]::PostMessage($popup, 0x100, [IntPtr]0x1B, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 800
    Assert-That 'Escape closes it' (-not (Test-PopupOpen))

    'back to the window'
    Set-Front $test.Window
    Start-Sleep -Seconds 2
    Assert-That 'the window is active again' ([Win]::GetForegroundWindow() -eq $test.Window)
    Assert-That 'and it leaves the desktop' ((Get-State) -eq 'left the desktop')
    Set-Front $desktop
    Start-Sleep -Seconds 2
    Assert-That 'and the desktop again is noted anew' ((Get-State) -eq 'desktop')
    Assert-That 'no warnings or errors were logged' (-not (Get-NewLog | Where-Object { $_ -match ' (WARN|ERROR) ' -and $_ -notmatch 'TOML parse|keeping the previous|did not get the focus' }))
}
finally {
    Remove-Item Env:\LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    if ($test) { Stop-Process -Id $test.Process.Id -Force -ErrorAction SilentlyContinue }
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
    Restore-Settings
}
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
