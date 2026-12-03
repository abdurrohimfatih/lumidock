# End-to-end test of the minimize/restore animation and the hook DLL, above all that a
# program keeps working when lumidock hangs or dies. Only two windows of this script are
# hooked (LUMIDOCK_HOOK_ONLY), one 64-bit and one 32-bit; no other program gets the DLL.
#   .\scripts\build.ps1; .\scripts\e2e-genie.ps1
# With -ShowDesktop it also presses Win+D twice, which shows your desktop for a moment.
param([switch]$ShowDesktop)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/keep-settings.ps1"
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'
$configFile = Join-Path $env:APPDATA 'lumidock\config.toml'
$logFile = Join-Path $env:LOCALAPPDATA 'lumidock\lumidock.log'

Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Win {
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int index);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr GetProp(IntPtr h, string name);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
    public struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int command);
    [DllImport("ntdll.dll")] public static extern int NtSuspendProcess(IntPtr process);
    [DllImport("ntdll.dll")] public static extern int NtResumeProcess(IntPtr process);
}
'@
[void][Win]::SetProcessDPIAware()

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
function Get-NewLog { Get-Content $logFile | Select-Object -Skip $script:logStart }
function Measure-Log([string]$pattern) { @(Get-NewLog | Where-Object { $_ -match $pattern }).Count }
function Send-Command([IntPtr]$window, [int]$command) {
    [void][Win]::PostMessage($window, 0x112, [IntPtr]$command, [IntPtr]::Zero)
}
function Hide-Window([IntPtr]$window) { Send-Command $window 0xF020 }
function Show-Again([IntPtr]$window) { Send-Command $window 0xF120 }
# Whether lumidock has the window's own animations switched off.
function Test-Marked([IntPtr]$window) { [Win]::GetProp($window, 'Lumidock.NoTransitions') -ne [IntPtr]::Zero }
function Test-Sprite { [Win]::FindWindow('LumidockSprite', [NullString]::Value) -ne [IntPtr]::Zero }
# Whether Windows has moved the window away: it counts as minimized a moment earlier.
function Test-Parked([IntPtr]$window) {
    $rect = New-Object Win+RECT
    [void][Win]::GetWindowRect($window, [ref]$rect)
    $rect.Left -le -30000
}
function Send-WinD {
    [Win]::keybd_event(0x5B, 0, 0, [IntPtr]::Zero)
    [Win]::keybd_event(0x44, 0, 0, [IntPtr]::Zero)
    [Win]::keybd_event(0x44, 0, 2, [IntPtr]::Zero)
    [Win]::keybd_event(0x5B, 0, 2, [IntPtr]::Zero)
}
# A background process may take the foreground right after a key press. (Ctrl: Alt would
# leave the window in its menu.)
function Set-Front([IntPtr]$window) {
    if ([Win]::GetForegroundWindow() -eq $window) { return }
    [Win]::keybd_event(0x11, 0, 0, [IntPtr]::Zero); [void][Win]::SetForegroundWindow($window); [Win]::keybd_event(0x11, 0, 2, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 400
}
# Milliseconds until the window is (or is no longer) minimized.
function Measure-State([IntPtr]$window, [bool]$minimized) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    while ((Test-Parked $window) -ne $minimized -and $watch.ElapsedMilliseconds -lt 5000) { Start-Sleep -Milliseconds 5 }
    $watch.ElapsedMilliseconds
}
function Get-Pixel([int]$x, [int]$y) {
    $bitmap = New-Object System.Drawing.Bitmap 1, 1
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($x, $y, 0, 0, $bitmap.Size)
    $color = $bitmap.GetPixel(0, 0)
    $graphics.Dispose(); $bitmap.Dispose()
    $color
}
# Asked of a PowerShell of the same bitness, which sees all of the process's modules.
function Test-Loaded([string]$powershell, [int]$process) {
    [bool](& $powershell -NoProfile -Command "(Get-Process -Id $process).Modules.ModuleName -match 'lumidock_hook'")
}

function Start-TestWindow([string]$powershell, [string]$title) {
    $code = @"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type 'using System.Runtime.InteropServices; public static class P { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }'
[void][P]::SetProcessDPIAware()
`$form = New-Object Windows.Forms.Form
`$form.Text = '$title'
`$form.StartPosition = 'Manual'
`$form.SetBounds(300, 150, 700, 450)
`$form.BackColor = [Drawing.Color]::FromArgb(0, 200, 0)
`$form.TopMost = `$true
[Windows.Forms.Application]::Run(`$form)
"@
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))
    $process = Start-Process $powershell -ArgumentList '-NoProfile', '-EncodedCommand', $encoded -WindowStyle Hidden -PassThru
    $window = [IntPtr]::Zero
    for ($i = 0; $i -lt 100 -and $window -eq [IntPtr]::Zero; $i++) {
        Start-Sleep -Milliseconds 100
        $window = [Win]::FindWindow([NullString]::Value, $title)
    }
    if ($window -eq [IntPtr]::Zero) { throw "no window '$title'" }
    # The hidden console passes its "hidden" on to the first window; show it properly.
    [void][Win]::ShowWindowAsync($window, 5)
    Start-Sleep -Milliseconds 300
    @{ Process = $process; Window = $window; Title = $title }
}

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$script:logStart = if (Test-Path $logFile) { @(Get-Content $logFile).Count } else { 0 }
$savedConfig = [IO.File]::ReadAllBytes($configFile)
$settings = "[dock]`nicon_size = 32`nmagnification = false`n[windows]`nminimize_ms = 900`n"
$tests = @()

try {
    [IO.File]::WriteAllText($configFile, $settings)
    $tests = @(
        (Start-TestWindow "$env:WINDIR\System32\WindowsPowerShell\v1.0\powershell.exe" 'lumidock genie 64'),
        (Start-TestWindow "$env:WINDIR\SysWOW64\WindowsPowerShell\v1.0\powershell.exe" 'lumidock genie 32')
    )
    $env:LUMIDOCK_HOOK_ONLY = ($tests | ForEach-Object { $_.Process.Id }) -join ','
    Start-Process $exe
    Start-Sleep -Seconds 4
    Assert-That 'both windows are hooked' ((Measure-Log 'hooked a window thread') -eq 2)
    Assert-That 'the 32-bit helper runs' ([bool](Get-Process lumidock-hook32 -ErrorAction SilentlyContinue))
    Assert-That 'their own animations are left on' (-not (Test-Marked $tests[0].Window) -and -not (Test-Marked $tests[1].Window))

    foreach ($test in $tests) {
        $bits = $test.Title.Substring($test.Title.Length - 2)
        "$bits-bit program"
        $window = $test.Window
        Show-Again $window; Start-Sleep -Milliseconds 700
        # One round first: a restored window comes to the front, which the picture check
        # needs (a background process cannot raise windows any other way).
        Hide-Window $window; Start-Sleep -Milliseconds 1600
        Show-Again $window; Start-Sleep -Milliseconds 1900
        $restoresBefore = Measure-Log 'restore animation'
        $minimizes = Measure-Log 'minimize animation$'
        Hide-Window $window
        $watch = [Diagnostics.Stopwatch]::StartNew()
        while (-not ((Test-Sprite) -and [Win]::IsIconic($window)) -and $watch.ElapsedMilliseconds -lt 1000) { Start-Sleep -Milliseconds 5 }
        $delay = $watch.ElapsedMilliseconds
        Assert-That "animating within 0.4 s of the request (after $delay ms)" ($delay -lt 400)
        $seen = Get-Pixel 650 230
        Assert-That "the animation shows the window's picture (green=$($seen.G) red=$($seen.R))" ($seen.G -gt 150 -and $seen.R -lt 80)
        Start-Sleep -Milliseconds 1500
        Assert-That 'minimize was announced' ((Measure-Log 'minimize animation$') -eq $minimizes + 1)
        Assert-That 'the overlay is gone afterwards' (-not (Test-Sprite))
        $folder = if ($bits -eq '32') { 'SysWOW64' } else { 'System32' }
        Assert-That 'the DLL is loaded in it' (Test-Loaded "$env:WINDIR\$folder\WindowsPowerShell\v1.0\powershell.exe" $test.Process.Id)

        Show-Again $window
        Start-Sleep -Milliseconds 300
        Assert-That 'restore animates before the window returns' ((Test-Sprite) -and [Win]::IsIconic($window))
        Start-Sleep -Milliseconds 1700
        Assert-That 'restored, overlay gone' ((-not [Win]::IsIconic($window)) -and -not (Test-Sprite))
        Assert-That 'restore was announced' ([bool](Measure-Log 'restore animation'))
    }

    $first = $tests[0].Window
    $main = Get-Process lumidock | Where-Object { (Get-CimInstance Win32_Process -Filter "ProcessId=$($_.Id)").CommandLine -notmatch '--watchdog' }

    'restore the way the dock does it, and a maximized window'
    [void][Win]::ShowWindowAsync($first, 3)
    Start-Sleep -Milliseconds 800
    $restores = Measure-Log 'restore animation'
    Hide-Window $first; Start-Sleep -Milliseconds 1700
    [void][Win]::ShowWindowAsync($first, 9)
    Start-Sleep -Milliseconds 300
    Assert-That 'animating' ((Test-Sprite) -and [Win]::IsIconic($first))
    Start-Sleep -Milliseconds 1700
    Assert-That 'back, still maximized' ([Win]::IsZoomed($first) -and (Measure-Log 'restore animation') -eq $restores + 1)
    [void][Win]::ShowWindowAsync($first, 1)
    Start-Sleep -Milliseconds 800

    'two windows at the same moment'
    $second = $tests[1].Window
    foreach ($w in $first, $second) { Show-Again $w }
    Start-Sleep -Milliseconds 1500
    $minimizes = Measure-Log 'minimize animation$'
    $restores = Measure-Log 'restore animation'
    Hide-Window $first; Hide-Window $second
    Start-Sleep -Milliseconds 2000
    Assert-That 'both animate while minimizing' ((Measure-Log 'minimize animation$') -eq $minimizes + 2)
    Show-Again $first; Show-Again $second
    Start-Sleep -Milliseconds 3000
    Assert-That 'both animate back' ((Measure-Log 'restore animation') -eq $restores + 2)
    Assert-That 'both are back, no overlay left' (-not (Test-Parked $first) -and -not (Test-Parked $second) -and -not (Test-Sprite))

    'restored while still on its way down'
    $restores = Measure-Log 'restore animation'
    Hide-Window $first; Start-Sleep -Milliseconds 400
    Show-Again $first; Start-Sleep -Milliseconds 1800
    Assert-That 'turns around and comes back' ((Measure-Log 'restore animation') -eq $restores + 1 -and -not (Test-Parked $first) -and -not (Test-Sprite))

    if ($ShowDesktop) {
        'Win+D'
        Set-Front $first
        Assert-That 'the test window is in front' ([Win]::GetForegroundWindow() -eq $first)
        $minimizes = Measure-Log 'minimize animation$'
        $restores = Measure-Log 'restore animation'
        Send-WinD
        Start-Sleep -Milliseconds 350
        Assert-That 'animating while the desktop appears' (Test-Sprite)
        Start-Sleep -Milliseconds 2200
        Assert-That 'only the front window animates down' ((Measure-Log 'minimize animation$') -eq $minimizes + 1)
        Assert-That 'both are minimized' ((Test-Parked $first) -and (Test-Parked $second))
        Send-WinD; Start-Sleep -Milliseconds 3500
        Assert-That 'and only that one animates back' ((Measure-Log 'restore animation') -eq $restores + 1)
        Assert-That 'both are back, no overlay left' (-not (Test-Parked $first) -and -not (Test-Parked $second) -and -not (Test-Sprite))
    }

    'lumidock hangs'
    [void][Win]::NtSuspendProcess($main.Handle)
    try {
        Hide-Window $first
        $took = Measure-State $first $true
        Assert-That "the program still minimizes (after ${took} ms)" ($took -lt 2000)
        Show-Again $first
        $took = Measure-State $first $false
        Assert-That "and restores (after ${took} ms)" ($took -lt 2000)
    }
    finally {
        [void][Win]::NtResumeProcess($main.Handle)
    }
    Start-Sleep -Seconds 1
    Assert-That 'nothing left over once it resumes' (-not (Test-Sprite))

    'switched off in the settings'
    [IO.File]::WriteAllText($configFile, "$settings`minimize_effect = `"system`"`n")
    Start-Sleep -Seconds 2
    $minimizes = Measure-Log 'minimize animation$'
    Hide-Window $first; Start-Sleep -Milliseconds 800
    Assert-That 'no animation, still minimizes' ([Win]::IsIconic($first) -and (Measure-Log 'minimize animation$') -eq $minimizes)
    Assert-That 'their own animations are back' (-not (Test-Marked $tests[0].Window) -and -not (Test-Marked $tests[1].Window))
    Assert-That 'the 32-bit helper is gone' (-not (Get-Process lumidock-hook32 -ErrorAction SilentlyContinue))
    Show-Again $first; Start-Sleep -Milliseconds 800

    'lumidock is killed'
    [IO.File]::WriteAllText($configFile, $settings)
    Start-Sleep -Seconds 3
    Hide-Window $first; Start-Sleep -Milliseconds 1500
    Show-Again $first; Start-Sleep -Milliseconds 1800
    Assert-That 'animating again after switching back on' ((Measure-Log 'minimize animation$') -eq $minimizes + 1)
    Stop-Process -Id $main.Id -Force
    Start-Sleep -Seconds 2
    Assert-That 'the watchdog gave the windows their own animations back' (-not (Test-Marked $tests[0].Window) -and -not (Test-Marked $tests[1].Window))
    foreach ($test in $tests) {
        $bits = $test.Title.Substring($test.Title.Length - 2)
        Hide-Window $test.Window
        $took = Measure-State $test.Window $true
        Show-Again $test.Window
        $back = Measure-State $test.Window $false
        Assert-That "$bits-bit program minimizes and restores at once (${took} ms, ${back} ms)" ($took -lt 500 -and $back -lt 500)
        $test.Process.Refresh()
        Assert-That "$bits-bit program is alive" (-not $test.Process.HasExited)
    }
    Assert-That 'the 32-bit helper ended with lumidock' (-not (Get-Process lumidock-hook32 -ErrorAction SilentlyContinue))
}
finally {
    Remove-Item Env:\LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Stop-Process -Name lumidock -Force; Start-Sleep -Seconds 2 }
    Start-Process $exe -ArgumentList '--restore-taskbar' -Wait
    [IO.File]::WriteAllBytes($configFile, $savedConfig)
    Restore-Settings
    foreach ($test in $tests) { Stop-Process -Id $test.Process.Id -Force -ErrorAction SilentlyContinue }
}

'--- warnings and errors logged during the run'
Get-NewLog | Where-Object { $_ -match ' (ERROR|WARN) ' }
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
