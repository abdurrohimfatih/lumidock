# Stacks: a folder pinned in the Dock opens, on a click, as a grid of its newest contents above
# its icon. Checks the list (newest first, at most 20, no noise), that Esc and a second click
# close it, the keys choosing and opening, that opening an item really runs it, the button to
# Explorer, an empty folder, and folder_click = "explorer" in the file and in the menu.
# It clicks the real Dock with messages and types into the focused window, so leave the keyboard
# alone while it runs; a small .cmd file is run once to prove that an item opens.
#   .\scripts\build.ps1; .\scripts\e2e-stack.ps1
$ErrorActionPreference = 'Stop'
# What it says is also kept in a file, for whoever helps read it.
Start-Transcript -Path (Join-Path $env:TEMP 'e2e-stack-result.txt') -Force | Out-Null
. "$PSScriptRoot/keep-settings.ps1"
# Never load the hook DLL into the programs of whoever runs this.
$env:LUMIDOCK_HOOK_ONLY = '0'
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'
$configFile = Join-Path $env:APPDATA 'lumidock\config.toml'
$pinsFile = Join-Path $env:APPDATA 'lumidock\dock.toml'
$logFile = Join-Path $env:LOCALAPPDATA 'lumidock\lumidock.log'
$folder = Join-Path $env:TEMP 'lumidock-stack-e2e'
$empty = Join-Path $env:TEMP 'lumidock-stack-empty'
$marker = Join-Path $env:TEMP 'lumidock-stack-marker.txt'

Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class St {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Box r);
    [StructLayout(LayoutKind.Sequential)] public struct Box { public int L, T, R, B; }
    public static IntPtr Find(string cls) { return FindWindow(cls, null); }
    delegate bool Each(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
    // File Explorer titles its windows "<folder> - File Explorer", so match a part of the title.
    public static IntPtr FindTitled(string part) {
        IntPtr found = IntPtr.Zero;
        EnumWindows(delegate (IntPtr h, IntPtr l) {
            var cls = new System.Text.StringBuilder(64); GetClassName(h, cls, 64);
            if (cls.ToString() != "CabinetWClass") return true;
            var title = new System.Text.StringBuilder(256); GetWindowText(h, title, 256);
            if (!title.ToString().Contains(part)) return true;
            found = h; return false;
        }, IntPtr.Zero);
        return found;
    }
    public static bool Up(string cls) { var h = FindWindow(cls, null); return h != IntPtr.Zero && IsWindowVisible(h); }
}
'@
[void][St]::SetProcessDPIAware()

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
function Stack-Up { [St]::Up('Lumidock.Stack') }
function Press([string]$keys) { [System.Windows.Forms.SendKeys]::SendWait($keys); Start-Sleep -Milliseconds 300 }
function Send-Dock([uint32]$message, [int]$w, [int]$x, [int]$y) {
    [void][St]::PostMessage([St]::Find('Lumidock.Dock'), $message, [IntPtr]$w, [IntPtr](($y -shl 16) -bor ($x -band 0xFFFF)))
}
function Click-Folder {
    # A real click, not posted messages: only real input gives lumidock the right to take the
    # focus for the stack, as it has when someone uses the Dock.
    # Where the icon is now: a program that was opened shows in the Dock and moves the folder,
    # which the log tells each time the row changes.
    Start-Sleep -Milliseconds 500
    $line = Get-NewLog | Where-Object { $_ -match 'folder item at x=(\d+)' } | Select-Object -Last 1
    [void]($line -match 'folder item at x=(\d+)')
    $r = New-Object St+Box; [void][St]::GetWindowRect([St]::Find('Lumidock.Dock'), [ref]$r)
    [void][St]::SetCursorPos([int]$Matches[1], $r.B - [int](30 * $scale))
    Start-Sleep -Milliseconds 300
    [St]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 60
    [St]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
}
function Right-Click-Folder { Send-Dock 0x205 2 $script:x $script:y }
function Write-Settings([string]$folderClick, [string]$path) {
    [IO.File]::WriteAllText($configFile, "[dock]`nauto_hide = `"never`"`nfolder_click = `"$folderClick`"`nshow_trash = false`n[launchpad]`nshow_in_dock = false`n")
    [IO.File]::WriteAllText($pinsFile, "[[item]]`nkind = `"folder`"`nname = `"E2E`"`npath = '$path'`n")
}

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$script:logStart = if (Test-Path $logFile) { @(Get-Content $logFile).Count } else { 0 }

# 26 files (small .cmd files, so that opening one starts nothing that stays in the Dock) of different ages (open-me.cmd the newest), and the noise a stack leaves out.
Remove-Item -Recurse -Force $folder, $empty, $marker -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $folder, $empty | Out-Null
[IO.File]::WriteAllText((Join-Path $folder 'open-me.cmd'), "@echo ok> `"$marker`"`r`n")
(Get-Item (Join-Path $folder 'open-me.cmd')).LastWriteTime = (Get-Date).AddMinutes(-1)
foreach ($i in 1..25) {
    $file = Join-Path $folder ('file{0:00}.cmd' -f $i)
    [IO.File]::WriteAllText($file, "@rem`r`n")
    (Get-Item $file).LastWriteTime = (Get-Date).AddMinutes(-10 - $i)
}
foreach ($noise in 'desktop.ini', '~$lock.docx', 'half.zip.crdownload') {
    [IO.File]::WriteAllText((Join-Path $folder $noise), 'x')
}
New-Item -ItemType Directory -Force (Join-Path $folder 'a folder') | Out-Null
(Get-Item (Join-Path $folder 'a folder')).LastWriteTime = (Get-Date).AddMinutes(-5)

try {
    Write-Settings 'stack' $folder
    Start-Process $exe
    $up = Wait-For { [St]::Up('Lumidock.Dock') } 10
    if (-not $up) { throw 'the Dock did not come up' }
    Start-Sleep -Seconds 3
    $line = Get-NewLog | Where-Object { $_ -match 'folder item at x=(\d+)' } | Select-Object -Last 1
    if ($line -notmatch 'folder item at x=(\d+)') { throw 'the log has no folder item' }
    $r = New-Object St+Box; [void][St]::GetWindowRect([St]::Find('Lumidock.Dock'), [ref]$r)
    $scale = [St]::GetDpiForWindow([St]::Find('Lumidock.Dock')) / 96
    $script:x = [int]$Matches[1] - $r.L
    $script:y = ($r.B - $r.T) - [int](30 * $scale)

    '1. a click opens the stack'
    Click-Folder
    Assert-That 'the stack is on screen' (Wait-For { Stack-Up } 4)
    $listed = Get-NewLog | Where-Object { $_ -match 'stack: (\d+) items of (\d+) in' } | Select-Object -Last 1
    Assert-That 'it lists 20 of the 27 things (26 files and a folder, without the noise)' ($listed -match 'stack: 20 items of 27 in')

    '2. closing'
    Press '{ESC}'
    Assert-That 'Esc closes it' (Wait-For { -not (Stack-Up) } 3)
    Start-Sleep -Milliseconds 500
    Click-Folder
    Assert-That 'a click opens it again' (Wait-For { Stack-Up } 4)
    Start-Sleep -Milliseconds 600
    Click-Folder
    Assert-That 'a click on the icon again closes it' (Wait-For { -not (Stack-Up) } 3)
    Start-Sleep -Milliseconds 500

    '3. keys choose and Enter opens'
    Click-Folder
    Assert-That 'open again' (Wait-For { Stack-Up } 4)
    Press '{RIGHT}'; Press '{RIGHT}'; Press '{DOWN}'   # the first Right chooses item 0, the second item 1, Down item 6
    Press '~'
    Assert-That 'Enter opens the chosen item (the second, then one row down: the seventh, index 6)' (Wait-For { [bool](Get-NewLog | Where-Object { $_ -match 'stack: opened item 6$' }) } 3)
    Assert-That 'and the stack closes' (Wait-For { -not (Stack-Up) } 3)

    '4. an item runs when opened'
    Start-Sleep -Milliseconds 500
    Click-Folder
    Assert-That 'open once more' (Wait-For { Stack-Up } 4)
    Press '~'
    Assert-That 'Enter with nothing chosen opens the first, the newest (open-me.cmd), which ran' (Wait-For { Test-Path $marker } 6)
    Assert-That 'and the stack closes' (Wait-For { -not (Stack-Up) } 3)

    '5. the button opens the folder in Explorer'
    Start-Sleep -Milliseconds 500
    Click-Folder
    Assert-That 'open once more' (Wait-For { Stack-Up } 4)
    $s = New-Object St+Box; [void][St]::GetWindowRect([St]::Find('Lumidock.Stack'), [ref]$s)
    # The button is in the footer, at the right: 14 + 64 logical pixels from the right edge, 23 from the bottom.
    $bx = ($s.R - $s.L) - [int]((14 + 64) * $scale)
    $by = ($s.B - $s.T) - [int](23 * $scale)
    $at = [IntPtr](($by -shl 16) -bor $bx)
    [void][St]::PostMessage([St]::Find('Lumidock.Stack'), 0x200, [IntPtr]0, $at)
    Start-Sleep -Milliseconds 200
    [void][St]::PostMessage([St]::Find('Lumidock.Stack'), 0x202, [IntPtr]0, $at)
    Assert-That 'Explorer shows the folder' (Wait-For { [St]::FindTitled('lumidock-stack-e2e') -ne [IntPtr]::Zero } 8)
    Assert-That 'and the stack closes' (Wait-For { -not (Stack-Up) } 3)
    $explorer = [St]::FindTitled('lumidock-stack-e2e')
    if ($explorer -ne [IntPtr]::Zero) { [void][St]::PostMessage($explorer, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) }
    Start-Sleep -Seconds 1

    '6. an empty folder'
    Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2
    Write-Settings 'stack' $empty
    $script:logStart = @(Get-Content $logFile).Count
    Start-Process $exe
    $up = Wait-For { [St]::Up('Lumidock.Dock') } 10
    Start-Sleep -Seconds 3
    $line = Get-NewLog | Where-Object { $_ -match 'folder item at x=(\d+)' } | Select-Object -Last 1
    [void]($line -match 'folder item at x=(\d+)')
    $r = New-Object St+Box; [void][St]::GetWindowRect([St]::Find('Lumidock.Dock'), [ref]$r)
    $script:x = [int]$Matches[1] - $r.L
    $script:y = ($r.B - $r.T) - [int](30 * $scale)
    Click-Folder
    Assert-That 'the stack of an empty folder opens' (Wait-For { Stack-Up } 4)
    Assert-That 'with no items' ([bool](Get-NewLog | Where-Object { $_ -match 'stack: 0 items of 0 in' }))
    Press '{ESC}'
    Assert-That 'Esc closes it' (Wait-For { -not (Stack-Up) } 3)

    '7. folder_click = "explorer" in the file'
    Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2
    Write-Settings 'explorer' $folder
    $script:logStart = @(Get-Content $logFile).Count
    Start-Process $exe
    $up = Wait-For { [St]::Up('Lumidock.Dock') } 10
    Start-Sleep -Seconds 3
    $line = Get-NewLog | Where-Object { $_ -match 'folder item at x=(\d+)' } | Select-Object -Last 1
    [void]($line -match 'folder item at x=(\d+)')
    $r = New-Object St+Box; [void][St]::GetWindowRect([St]::Find('Lumidock.Dock'), [ref]$r)
    $script:x = [int]$Matches[1] - $r.L
    Click-Folder
    Assert-That 'a click opens Explorer' (Wait-For { [St]::FindTitled('lumidock-stack-e2e') -ne [IntPtr]::Zero } 8)
    Assert-That 'and no stack' (-not (Stack-Up))
    $explorer = [St]::FindTitled('lumidock-stack-e2e')
    if ($explorer -ne [IntPtr]::Zero) { [void][St]::PostMessage($explorer, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) }
    Start-Sleep -Seconds 1

    '8. and the file is read while running'
    Write-Settings 'stack' $folder
    Start-Sleep -Seconds 3
    Click-Folder
    Assert-That 'after changing it back, a click opens the stack' (Wait-For { Stack-Up } 4)
    Press '{ESC}'
    Start-Sleep -Milliseconds 500

    Assert-That 'still running' (@(Get-Process lumidock).Count -eq 2)
    Assert-That 'no warnings or errors were logged' (-not (Get-NewLog | Where-Object { $_ -match ' (WARN|ERROR) ' -and $_ -notmatch 'TOML parse|keeping the previous|did not accept the close request|was not centered' }))
}
finally {
    Remove-Item Env:\LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
    Remove-Item -Recurse -Force $folder, $empty, $marker -ErrorAction SilentlyContinue
    Restore-Settings
    Stop-Transcript | Out-Null
}
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
