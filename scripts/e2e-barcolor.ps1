# The menu bar can take the colour along the top of the active window ("window" in
# [menubar] color). Maximized windows of known colours are brought forward in turn; the log
# says which colour the bar took.
#   .\scripts\build.ps1; .\scripts\e2e-barcolor.ps1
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
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int command);
    [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int index);
    [DllImport("user32.dll")] public static extern int SetWindowLong(IntPtr h, int index, int value);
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
# The last colour the bar reported taking, as red, green and blue.
function Get-BarColor {
    $line = Get-NewLog | Where-Object { $_ -match 'menu bar follows the window: #([0-9A-F]{6})' } | Select-Object -Last 1
    if ($line -match '#([0-9A-F]{6})') {
        $hex = $Matches[1]
        return @([Convert]::ToInt32($hex.Substring(0, 2), 16), [Convert]::ToInt32($hex.Substring(2, 2), 16), [Convert]::ToInt32($hex.Substring(4, 2), 16))
    }
    $null
}
function Test-Near($found, $r, $g, $b) {
    $null -ne $found -and [Math]::Abs($found[0] - $r) -le 8 -and [Math]::Abs($found[1] - $g) -le 8 -and [Math]::Abs($found[2] - $b) -le 8
}
# A background process may take the foreground right after a key press.
function Set-Front([IntPtr]$window) {
    [Win]::keybd_event(0x11, 0, 0, [IntPtr]::Zero); [void][Win]::SetForegroundWindow($window); [Win]::keybd_event(0x11, 0, 2, [IntPtr]::Zero)
}
# Only a maximized window gives the bar its colour. It needs a sizing frame (WS_THICKFRAME),
# or one that covers the screen counts as full screen, like a game.
function Show-Maximized([IntPtr]$window) {
    $style = [Win]::GetWindowLong($window, -16) -bor 0x00040000 -bor 0x00010000
    [void][Win]::SetWindowLong($window, -16, $style)
    [void][Win]::ShowWindowAsync($window, 3)
}
# A window without a title bar and of one colour, so that its top strip has exactly that colour.
function Start-ColorWindow([string]$title, [int]$r, [int]$g, [int]$b, [string]$bounds) {
    $code = "Add-Type -AssemblyName System.Windows.Forms, System.Drawing; Add-Type 'using System.Runtime.InteropServices; public static class P { [DllImport(`"user32.dll`")] public static extern bool SetProcessDPIAware(); }'; [void][P]::SetProcessDPIAware(); `$f = New-Object Windows.Forms.Form; `$f.Text = '$title'; `$f.FormBorderStyle = 'None'; `$f.StartPosition = 'Manual'; `$f.BackColor = [Drawing.Color]::FromArgb($r, $g, $b); `$f.SetBounds($bounds); [Windows.Forms.Application]::Run(`$f)"
    $process = Start-Process powershell -ArgumentList '-NoProfile', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))) -WindowStyle Hidden -PassThru
    $window = [IntPtr]::Zero
    for ($i = 0; $i -lt 150 -and $window -eq [IntPtr]::Zero; $i++) {
        Start-Sleep -Milliseconds 100
        $window = [Win]::FindWindow([NullString]::Value, $title)
    }
    Show-Maximized $window
    Start-Sleep -Milliseconds 400
    @{ Process = $process; Window = $window }
}

# A window like most: a coloured title bar, and a light body below it that must not count.
function Start-TitledWindow([string]$title, [int]$r, [int]$g, [int]$b, [string]$bounds) {
    $code = "Add-Type -AssemblyName System.Windows.Forms, System.Drawing; Add-Type 'using System.Runtime.InteropServices; public static class P { [DllImport(`"user32.dll`")] public static extern bool SetProcessDPIAware(); }'; [void][P]::SetProcessDPIAware(); `$f = New-Object Windows.Forms.Form; `$f.Text = '$title'; `$f.FormBorderStyle = 'None'; `$f.StartPosition = 'Manual'; `$f.BackColor = [Drawing.Color]::FromArgb(235, 235, 240); `$p = New-Object Windows.Forms.Panel; `$p.Dock = 'Top'; `$p.Height = 120; `$p.BackColor = [Drawing.Color]::FromArgb($r, $g, $b); `$f.Controls.Add(`$p); `$f.SetBounds($bounds); [Windows.Forms.Application]::Run(`$f)"
    $process = Start-Process powershell -ArgumentList '-NoProfile', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))) -WindowStyle Hidden -PassThru
    $window = [IntPtr]::Zero
    for ($i = 0; $i -lt 150 -and $window -eq [IntPtr]::Zero; $i++) {
        Start-Sleep -Milliseconds 100
        $window = [Win]::FindWindow([NullString]::Value, $title)
    }
    Show-Maximized $window
    Start-Sleep -Milliseconds 400
    @{ Process = $process; Window = $window }
}

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$script:logStart = if (Test-Path $logFile) { @(Get-Content $logFile).Count } else { 0 }
$red = $null
$blue = $null
$titled = $null
try {
    [IO.File]::WriteAllText($configFile, "[menubar]`ncolor = `"window`"`n[dock]`nauto_hide = `"never`"`n")
    Start-Process $exe
    Start-Sleep -Seconds 4

    'a red window comes forward'
    $red = Start-ColorWindow 'lumidock red' 200 30 60 '300, 200, 700, 400'
    Set-Front $red.Window
    Start-Sleep -Seconds 3
    Assert-That 'it is the active window' ([Win]::GetForegroundWindow() -eq $red.Window)
    $found = Get-BarColor
    Assert-That "the bar took its colour ($($found -join ','))" (Test-Near $found 200 30 60)

    'a blue window comes forward'
    $blue = Start-ColorWindow 'lumidock blue' 30 90 200 '900, 300, 700, 400'
    Set-Front $blue.Window
    Start-Sleep -Seconds 3
    $found = Get-BarColor
    Assert-That "the bar changed to its colour ($($found -join ','))" (Test-Near $found 30 90 200)

    'back to the red window'
    Set-Front $red.Window
    Start-Sleep -Seconds 3
    $found = Get-BarColor
    Assert-That "and back again ($($found -join ','))" (Test-Near $found 200 30 60)

    'a window with a title bar and a light body'
    $titled = Start-TitledWindow 'lumidock titled' 176 68 196 '500, 300, 800, 400'
    Set-Front $titled.Window
    Start-Sleep -Seconds 3
    $found = Get-BarColor
    Assert-That "the bar takes the title bar, not a mix with the body ($($found -join ','))" (Test-Near $found 176 68 196)

    'the settings window of our own does not change it'
    Start-Process $exe -ArgumentList '--settings' -Wait
    Start-Sleep -Seconds 2
    $before = @(Get-NewLog | Where-Object { $_ -match 'menu bar follows the window' }).Count
    Start-Sleep -Seconds 2
    $after = @(Get-NewLog | Where-Object { $_ -match 'menu bar follows the window' }).Count
    Assert-That 'the bar keeps the colour while Settings is active' ($before -eq $after)
    Assert-That 'no warnings or errors were logged' (-not (Get-NewLog | Where-Object { $_ -match ' (WARN|ERROR) ' -and $_ -notmatch 'TOML parse|keeping the previous' }))
}
finally {
    Remove-Item Env:\LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    if ($red) { Stop-Process -Id $red.Process.Id -Force -ErrorAction SilentlyContinue }
    if ($blue) { Stop-Process -Id $blue.Process.Id -Force -ErrorAction SilentlyContinue }
    if ($titled) { Stop-Process -Id $titled.Process.Id -Force -ErrorAction SilentlyContinue }
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
    Restore-Settings
}
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
