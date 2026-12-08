# Spotlight: opens on its shortcut (Alt+Space), shows sums, conversions and commands, copies a
# result, closes on Esc and when it loses the focus, asks before restarting, and follows
# `[spotlight] enabled` while lumidock runs.
# It types into the focused window and uses the real clipboard (put back afterwards), so leave
# the keyboard and mouse alone while it runs.
#   .\scripts\build.ps1; .\scripts\e2e-spotlight.ps1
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
public static class Sp {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
    public static void Click() { mouse_event(2, 0, 0, 0, UIntPtr.Zero); mouse_event(4, 0, 0, 0, UIntPtr.Zero); }
    public static void Chord(byte mod, byte key) {
        keybd_event(mod, 0, 0, UIntPtr.Zero); keybd_event(key, 0, 0, UIntPtr.Zero);
        keybd_event(key, 0, 2, UIntPtr.Zero); keybd_event(mod, 0, 2, UIntPtr.Zero);
    }
    public static IntPtr Find(string cls) { return FindWindow(cls, null); }
    public static bool Up(string cls) { var h = Find(cls); return h != IntPtr.Zero && IsWindowVisible(h); }
    public static int[] RectOf(string cls) { Rect r; GetWindowRect(Find(cls), out r); return new[] { r.L, r.T, r.R, r.B }; }
}
'@
[void][Sp]::SetProcessDPIAware()

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
function Get-NewLog { Get-Content $logFile | Select-Object -Skip $script:logStart }
function Wait-For([scriptblock]$condition, [int]$seconds = 5) {
    for ($i = 0; $i -lt $seconds * 5; $i++) {
        if (& $condition) { return $true }
        Start-Sleep -Milliseconds 200
    }
    [bool](& $condition)
}
function Open-Spotlight { [Sp]::Chord(0x12, 0x20); Wait-For { [Sp]::Up('Lumidock.Spotlight') } 3 }  # Alt+Space
function Press([string]$keys) { [System.Windows.Forms.SendKeys]::SendWait($keys); Start-Sleep -Milliseconds 500 }
function Set-Spotlight([bool]$enabled, [string]$more = "web_search = `"`"`n") {
    $value = if ($enabled) { 'true' } else { 'false' }
    # No web search but where it is tested: its row would answer Enter with the browser.
    [IO.File]::WriteAllText($configFile, "[dock]`nauto_hide = `"never`"`n[spotlight]`nenabled = $value`n$more")
}
function Set-Clip([string]$text) { Set-Clipboard -Value $text }

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$script:logStart = if (Test-Path $logFile) { @(Get-Content $logFile).Count } else { 0 }
$clipboard = Get-Clipboard -Raw
try {
    Set-Spotlight $true
    Start-Process $exe
    if (-not (Wait-For { [Sp]::Up('Lumidock.Dock') } 10)) { throw 'the Dock did not come up' }
    Start-Sleep -Seconds 2
    # Off the Dock and any other window of ours.
    [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point(700, 300)
    $taken = Get-NewLog | Where-Object { $_ -match 'spotlight hotkey .* taken' }
    if ($taken) { throw "Alt+Space is taken by another program, so Spotlight cannot be tested: $taken" }

    '1. the shortcut opens it, in the middle of the primary monitor'
    Assert-That 'Alt+Space opens Spotlight' (Open-Spotlight)
    $r = [Sp]::RectOf('Lumidock.Spotlight')
    $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    Assert-That 'it lies within the primary monitor' ($r[0] -ge $screen.Left -and $r[2] -le $screen.Right -and $r[1] -ge $screen.Top -and $r[3] -le $screen.Bottom)
    # The empty bar leaves room on its right for the round buttons.
    $emptyLeft, $emptyRight = $r[0], $r[2]
    Assert-That 'the buttons stand beside the empty bar' ([Sp]::Up('Lumidock.SpotlightButton'))
    Assert-That 'it is in the upper half' ($r[1] -lt $screen.Top + $screen.Height / 2)
    $empty = $r[3] - $r[1]
    Assert-That 'it has the keyboard focus' ([Sp]::GetForegroundWindow() -eq [Sp]::Find('Lumidock.Spotlight'))

    '1b. a click on the first button keeps the box open and lists the apps'
    # It stands a gap (10 of the 56 the bar is high) to the right of the bar.
    $x = [int]($r[2] + $empty * 10 / 56 + $empty / 2)
    [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point($x, [int]($r[1] + $empty / 2))
    Start-Sleep -Milliseconds 500
    [Sp]::Click()
    Start-Sleep -Seconds 2
    Assert-That 'it stays open with the focus' ([Sp]::Up('Lumidock.Spotlight') -and [Sp]::GetForegroundWindow() -eq [Sp]::Find('Lumidock.Spotlight'))
    $listed = [Sp]::RectOf('Lumidock.Spotlight')
    Assert-That 'rows appear without typing' (($listed[3] - $listed[1]) -gt $empty)
    [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point(700, 300)
    Press '{ESC}'
    $back = [Sp]::RectOf('Lumidock.Spotlight')
    Assert-That 'Esc goes back to the empty bar' ([Sp]::Up('Lumidock.Spotlight') -and ($back[3] - $back[1]) -eq $empty)

    '2. a sum grows the box, and Enter copies the result'
    Set-Clip 'untouched'
    Press '2{+}2*3'
    $r = [Sp]::RectOf('Lumidock.Spotlight')
    Assert-That 'a row appears under the line' (($r[3] - $r[1]) -gt $empty)
    $middle = ($r[0] + $r[2]) / 2
    Assert-That 'with text it is horizontally centered' ([math]::Abs($middle - ($screen.Left + $screen.Width / 2)) -le 2)
    Assert-That 'it grew to the right, over the room of the buttons' ($r[0] -eq $emptyLeft -and $r[2] -gt $emptyRight)
    Assert-That 'and the buttons are gone' (-not [Sp]::Up('Lumidock.SpotlightButton'))
    Press '{ENTER}'
    Assert-That 'Spotlight closes' (Wait-For { -not [Sp]::Up('Lumidock.Spotlight') } 3)
    Assert-That '2+2*3 is 8 on the clipboard' ((Get-Clipboard -Raw).Trim() -eq '8')

    '3. a unit conversion'
    Assert-That 'it opens again' (Open-Spotlight)
    Press '5 km in mi'
    Press '{ENTER}'
    Assert-That '5 km in mi is on the clipboard' ((Get-Clipboard -Raw).Trim() -eq '3.106855961')

    '4. a lone number is no sum, and Esc clears before it closes'
    Set-Clip 'untouched'
    Assert-That 'it opens again' (Open-Spotlight)
    Press '42'
    Assert-That 'the box has no row for a lone number' (([Sp]::RectOf('Lumidock.Spotlight'))[3] - ([Sp]::RectOf('Lumidock.Spotlight'))[1] -eq $empty)
    Press '{ENTER}'
    Assert-That 'Enter with nothing to do leaves it open and copies nothing' ([Sp]::Up('Lumidock.Spotlight') -and (Get-Clipboard -Raw).Trim() -eq 'untouched')
    Press '2{+}2'
    Press '{ESC}'
    Assert-That 'the first Esc clears the text and keeps it open' ([Sp]::Up('Lumidock.Spotlight') -and (([Sp]::RectOf('Lumidock.Spotlight'))[3] - ([Sp]::RectOf('Lumidock.Spotlight'))[1] -eq $empty))
    Press '{ESC}'
    Assert-That 'the second Esc closes it' (Wait-For { -not [Sp]::Up('Lumidock.Spotlight') } 3)

    '5. the shortcut closes it again'
    Assert-That 'it opens' (Open-Spotlight)
    [Sp]::Chord(0x12, 0x20)
    Assert-That 'the same shortcut closes it' (Wait-For { -not [Sp]::Up('Lumidock.Spotlight') } 3)

    '6. a command that needs a question asks it first'
    Assert-That 'it opens' (Open-Spotlight)
    Press 'restart'
    Press '{ENTER}'
    Assert-That 'Spotlight closes' (Wait-For { -not [Sp]::Up('Lumidock.Spotlight') } 3)
    Assert-That 'the Restart question is up, nothing restarts without it' (Wait-For { [Sp]::Up('Lumidock.Dialog') } 3)
    Press '{ESC}'
    Assert-That 'Esc cancels it' (Wait-For { -not [Sp]::Up('Lumidock.Dialog') } 3)

    '7. it closes when it loses the focus'
    Assert-That 'it opens' (Open-Spotlight)
    $other = New-Object System.Windows.Forms.Form
    $other.Text = 'lumidock-e2e-spotlight'
    $other.StartPosition = 'Manual'
    $other.Location = New-Object System.Drawing.Point(40, 600)
    $other.Size = New-Object System.Drawing.Size(240, 120)
    $other.Show()
    $other.Activate()
    $closed = Wait-For { -not [Sp]::Up('Lumidock.Spotlight') } 3
    $other.Close()
    Assert-That 'taking the focus elsewhere closes it' $closed

    '8. off while running: the shortcut is let go'
    Set-Spotlight $false
    Start-Sleep -Seconds 2
    [Sp]::Chord(0x12, 0x20); Start-Sleep -Milliseconds 800
    Assert-That 'Alt+Space does nothing with Spotlight off' (-not [Sp]::Up('Lumidock.Spotlight'))
    Set-Spotlight $true
    Start-Sleep -Seconds 2
    Assert-That 'and works again when it is turned back on' (Open-Spotlight)
    Press '{ESC}'
    Assert-That 'closed again' (Wait-For { -not [Sp]::Up('Lumidock.Spotlight') } 3)

    '9. files: a file in Documents is found by name, and not when files are turned off'
    $probe = Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'lumidock-e2e-quokka.txt'
    Set-Content -Path $probe -Value 'probe'
    try {
        # Older than a minute, the list is made again at the next opening; so wait for it.
        Start-Sleep -Seconds 61
        Assert-That 'it opens' (Open-Spotlight)
        Start-Sleep -Seconds 2
        Press 'e2equokka'
        $r = [Sp]::RectOf('Lumidock.Spotlight')
        Assert-That 'the file is found: a row appears under the line' (($r[3] - $r[1]) -gt $empty)
        Press '{ESC}{ESC}'
        Assert-That 'closed' (Wait-For { -not [Sp]::Up('Lumidock.Spotlight') } 3)
        Set-Spotlight $true "files = false`nweb_search = `"`"`n"
        Start-Sleep -Seconds 2
        Assert-That 'it opens with files off' (Open-Spotlight)
        Press 'e2equokka'
        $r = [Sp]::RectOf('Lumidock.Spotlight')
        Assert-That 'and the same name finds nothing' (($r[3] - $r[1]) -eq $empty)
        Press '{ESC}{ESC}'
        Assert-That 'closed again' (Wait-For { -not [Sp]::Up('Lumidock.Spotlight') } 3)
    }
    finally {
        Remove-Item $probe -ErrorAction SilentlyContinue
    }

    '10. with web search on, a name nothing matches is offered to the web'
    # Never Enter here: it would open the browser.
    Set-Spotlight $true "files = false`n"
    Start-Sleep -Seconds 2
    Assert-That 'it opens' (Open-Spotlight)
    Press 'e2equokka'
    $r = [Sp]::RectOf('Lumidock.Spotlight')
    Assert-That 'a row for the web appears' (($r[3] - $r[1]) -gt $empty)
    Press '{ESC}{ESC}'
    Assert-That 'closed' (Wait-For { -not [Sp]::Up('Lumidock.Spotlight') } 3)

    Assert-That 'still running' (@(Get-Process lumidock).Count -eq 2)
    Assert-That 'no warnings or errors were logged' (-not (Get-NewLog | Where-Object { $_ -match ' (WARN|ERROR) ' -and $_ -notmatch 'TOML parse|keeping the previous|did not accept the close request|was not centered' }))
}
finally {
    Remove-Item Env:\LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
    if ($null -ne $clipboard) { Set-Clipboard -Value $clipboard }
    Restore-Settings
}
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
