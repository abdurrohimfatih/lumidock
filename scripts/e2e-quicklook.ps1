# Quick Look: Space on an item of a stack looks at the file without opening it, the arrow keys
# change what is shown, the first Esc ends the look and the second closes the stack; and Ctrl+Y
# does the same for a file found in Spotlight.
# It runs lumidock on a configuration of its own (APPDATA and LOCALAPPDATA point to a temporary
# folder), so config.toml and dock.toml are not touched. It makes a small folder in %TEMP% and one
# file in Documents (removed afterwards), moves the real pointer, clicks the Dock and types, so
# leave the mouse and keyboard alone while it runs.
#   .\scripts\build.ps1; .\scripts\e2e-quicklook.ps1
$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'

Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Qk {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, UIntPtr e);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    public static void Click(int x, int y) {
        SetCursorPos(x, y); System.Threading.Thread.Sleep(400);
        mouse_event(2, 0, 0, 0, UIntPtr.Zero); mouse_event(4, 0, 0, 0, UIntPtr.Zero);
    }
    public static void Chord(byte mod, byte key) {
        keybd_event(mod, 0, 0, UIntPtr.Zero); keybd_event(key, 0, 0, UIntPtr.Zero);
        keybd_event(key, 0, 2, UIntPtr.Zero); keybd_event(mod, 0, 2, UIntPtr.Zero);
    }
    public static bool Up(string c) { var h = FindWindow(c, null); return h != IntPtr.Zero && IsWindowVisible(h); }
    public static int[] RectOf(string c) { Rect r; GetWindowRect(FindWindow(c, null), out r); return new[] { r.L, r.T, r.R, r.B }; }
}
'@
[void][Qk]::SetProcessDPIAware()

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
function Wait-Pumping([double]$seconds) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 20 }
}
function Wait-For([scriptblock]$condition, [int]$seconds = 5) {
    for ($i = 0; $i -lt $seconds * 5; $i++) {
        if (& $condition) { return $true }
        Wait-Pumping 0.2
    }
    [bool](& $condition)
}
function Type-Keys([string]$keys) { [System.Windows.Forms.SendKeys]::SendWait($keys); Wait-Pumping 0.7 }

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }

$root = Join-Path $env:TEMP "lumidock-e2e-quicklook-$PID"
$files = Join-Path $root 'Look'
$probe = Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'lumidock-e2e-quokkaql.txt'
$savedAppData = $env:APPDATA; $savedLocal = $env:LOCALAPPDATA
New-Item -ItemType Directory -Force "$root\appdata\lumidock", "$root\local", $files | Out-Null
$bmp = New-Object System.Drawing.Bitmap 800, 500
$g = [System.Drawing.Graphics]::FromImage($bmp); $g.Clear([System.Drawing.Color]::SteelBlue)
$bmp.Save("$files\a-picture.png")
Set-Content "$files\b-text.txt" "a line`nanother line"
[IO.File]::WriteAllBytes("$files\c-data.bin", [byte[]](0..255))
@"
[[item]]
kind = "folder"
name = "Look"
path = '$files'
sort = "name"
view = "list"
"@ | Set-Content "$root\appdata\lumidock\dock.toml"
"[dock]`nauto_hide = `"never`"`n" | Set-Content "$root\appdata\lumidock\config.toml"
Set-Content $probe "text of the probe`nsecond line"

$env:APPDATA = "$root\appdata"; $env:LOCALAPPDATA = "$root\local"
# Never load the hook DLL into the programs of whoever runs this.
$env:LUMIDOCK_HOOK_ONLY = '0'
$log = "$root\local\lumidock\lumidock.log"
try {
    Start-Process $exe
    if (-not (Wait-For { [Qk]::Up('Lumidock.Dock') } 10)) { throw 'the Dock did not come up' }
    Wait-Pumping 2
    $x = $null
    for ($t = 0; $t -lt 10 -and -not $x; $t++) {
        $line = Get-Content $log -ErrorAction SilentlyContinue | Where-Object { $_ -match 'folder item at x=(\d+)' } | Select-Object -Last 1
        if ($line -match 'x=(\d+)') { $x = [int]$Matches[1] } else { Wait-Pumping 1 }
    }
    if (-not $x) { throw 'the folder is not in the Dock' }
    $dock = [Qk]::RectOf('Lumidock.Dock')

    '1. Space on an item of a stack looks at it'
    [Qk]::Click($x, $dock[3] - 40)
    Assert-That 'a click on the folder opens its stack' (Wait-For { [Qk]::Up('Lumidock.Stack') } 4)
    if (-not [Qk]::Up('Lumidock.Stack')) { throw 'the stack did not open; sending no keys' }
    Type-Keys ' '
    Assert-That 'Space with nothing chosen looks at nothing' (-not [Qk]::Up('Lumidock.QuickLook'))
    Type-Keys '{DOWN}'
    Type-Keys ' '
    Assert-That 'Space on the first item (a picture) brings the Quick Look up' (Wait-For { [Qk]::Up('Lumidock.QuickLook') } 4)
    $picture = [Qk]::RectOf('Lumidock.QuickLook')
    Assert-That 'the stack is still open under it' ([Qk]::Up('Lumidock.Stack'))

    '2. the arrow keys change what is shown'
    Type-Keys '{DOWN}'
    Wait-Pumping 1.5
    $text = [Qk]::RectOf('Lumidock.QuickLook')
    Assert-That 'a text file is another shape than a picture' (($text[2] - $text[0]) -ne ($picture[2] - $picture[0]) -or ($text[3] - $text[1]) -ne ($picture[3] - $picture[1]))
    Type-Keys '{DOWN}'
    Assert-That 'a file with nothing to see is still looked at' ([Qk]::Up('Lumidock.QuickLook'))

    '3. Esc ends the look first and closes the stack second'
    Type-Keys '{ESC}'
    Assert-That 'the first Esc takes the Quick Look away' (Wait-For { -not [Qk]::Up('Lumidock.QuickLook') } 3)
    Assert-That 'and leaves the stack' ([Qk]::Up('Lumidock.Stack'))
    Type-Keys '{DOWN}'
    Type-Keys ' '
    Type-Keys ' '
    Assert-That 'Space again ends it too' (Wait-For { -not [Qk]::Up('Lumidock.QuickLook') } 3)
    Type-Keys ' '
    Assert-That 'and brings it back' (Wait-For { [Qk]::Up('Lumidock.QuickLook') } 3)
    Type-Keys '{ESC}'
    Type-Keys '{ESC}'
    Assert-That 'the second Esc closes the stack' (Wait-For { -not [Qk]::Up('Lumidock.Stack') } 3)

    '4. the stack closing takes the look with it'
    [Qk]::Click($x, $dock[3] - 40)
    Assert-That 'the stack opens again' (Wait-For { [Qk]::Up('Lumidock.Stack') } 4)
    Type-Keys '{DOWN}'
    Type-Keys ' '
    Assert-That 'a look is up' (Wait-For { [Qk]::Up('Lumidock.QuickLook') } 3)
    # A second click on the icon closes the stack; the look goes with it.
    [Qk]::Click($x, $dock[3] - 40)
    Assert-That 'a second click on the icon closes both' (Wait-For { -not [Qk]::Up('Lumidock.QuickLook') -and -not [Qk]::Up('Lumidock.Stack') } 4)

    '5. Ctrl+Y on a file found in Spotlight'
    [Qk]::Chord(0x12, 0x20)   # Alt+Space
    Assert-That 'Spotlight opens' (Wait-For { [Qk]::Up('Lumidock.Spotlight') } 4)
    if (-not [Qk]::Up('Lumidock.Spotlight')) { throw 'Spotlight did not open; sending no keys' }
    Type-Keys 'e2equokkaql'
    Wait-Pumping 1
    Type-Keys '^y'
    Assert-That 'Ctrl+Y brings the Quick Look up' (Wait-For { [Qk]::Up('Lumidock.QuickLook') } 4)
    Type-Keys '{ESC}'
    Assert-That 'the first Esc takes it away' (Wait-For { -not [Qk]::Up('Lumidock.QuickLook') } 3)
    Assert-That 'and leaves Spotlight' ([Qk]::Up('Lumidock.Spotlight'))
    Type-Keys '^y'
    Type-Keys '{ESC}'
    Type-Keys '{ESC}'
    Type-Keys '{ESC}'
    Assert-That 'Spotlight closes in the end' (Wait-For { -not [Qk]::Up('Lumidock.Spotlight') } 3)

    Assert-That 'still running' (@(Get-Process lumidock).Count -eq 2)
    $bad = Get-Content $log | Where-Object { $_ -match ' (WARN|ERROR) ' -and $_ -notmatch 'did not accept the close request|was not centered|taskbar' }
    Assert-That 'no warnings or errors were logged' (-not $bad)
}
finally {
    Remove-Item Env:\LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
    $env:APPDATA = $savedAppData; $env:LOCALAPPDATA = $savedLocal
    Remove-Item $probe -ErrorAction SilentlyContinue
    Remove-Item $root -Recurse -Force -ErrorAction SilentlyContinue
}
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
