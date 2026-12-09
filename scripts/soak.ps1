# Soak test: for -Minutes, keeps minimizing and restoring two test windows (64 and
# 32-bit), opening Launchpad and the settings, reloading the settings and announcing
# display changes, and watches whether memory, handles, GDI/USER objects or threads keep
# growing (threads are counted after 4 minutes of rest). Windows appear on screen all the time: run it while you are away. Only the
# test windows are hooked; the settings are restored afterwards.
#   .\scripts\build.ps1; .\scripts\soak.ps1 -Minutes 120
param([int]$Minutes = 30)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/keep-settings.ps1"
# Not whatever the user has switched off: the test starts from the defaults (the real
# settings come back at the end).
[IO.File]::WriteAllText((Join-Path $env:APPDATA 'lumidock/config.toml'), "# Sembunyikan taskbar Windows selama lumidock berjalan.`n[general]`nhide_taskbar = true`n")
$env:LUMIDOCK_HOOK_ONLY = '0'
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'
$configFile = Join-Path $env:APPDATA 'lumidock\config.toml'
$logFile = Join-Path $env:LOCALAPPDATA 'lumidock\lumidock.log'
$oldLogFile = Join-Path $env:LOCALAPPDATA 'lumidock\lumidock.old.log'
$keptLogFile = Join-Path $env:LOCALAPPDATA 'lumidock\lumidock.before-soak.log'
$dumps = Join-Path $env:LOCALAPPDATA 'lumidock\crash'

Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Win {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int command);
    [DllImport("user32.dll")] public static extern int GetGuiResources(IntPtr process, int flags);
}
'@
function Start-TestWindow([string]$powershell, [string]$title, [int]$left) {
    $code = "Add-Type -AssemblyName System.Windows.Forms, System.Drawing; `$f = New-Object Windows.Forms.Form; `$f.Text = '$title'; `$f.StartPosition = 'Manual'; `$f.SetBounds($left, 120, 500, 350); `$f.BackColor = [Drawing.Color]::SteelBlue; [Windows.Forms.Application]::Run(`$f)"
    $process = Start-Process $powershell -ArgumentList '-NoProfile', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))) -WindowStyle Hidden -PassThru
    $window = [IntPtr]::Zero
    for ($i = 0; $i -lt 100 -and $window -eq [IntPtr]::Zero; $i++) {
        Start-Sleep -Milliseconds 100
        $window = [Win]::FindWindow([NullString]::Value, $title)
    }
    [void][Win]::ShowWindowAsync($window, 5)
    @{ Process = $process; Window = $window }
}
function Send-Command($test, [int]$command) { [void][Win]::PostMessage($test.Window, 0x112, [IntPtr]$command, [IntPtr]::Zero) }
function Get-Sample($process) {
    $process.Refresh()
    [pscustomobject]@{
        Minute  = [math]::Round(((Get-Date) - $started).TotalMinutes, 1)
        Private = [math]::Round($process.PrivateMemorySize64 / 1MB, 1)
        Handles = $process.HandleCount
        Gdi     = [Win]::GetGuiResources($process.Handle, 0)
        User    = [Win]::GetGuiResources($process.Handle, 1)
        Threads = $process.Threads.Count
    }
}
function Get-Median($values) { $sorted = @($values | Sort-Object); $sorted[[int][math]::Floor($sorted.Count / 2)] }

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
# The log turns over to lumidock.old.log once it passes 1 MB, when a process starts, and the
# running dock goes on writing to the file it has open. So start from an empty log (the old
# one is kept as lumidock.before-soak.log) and read both files afterwards.
$older = @($oldLogFile, $logFile | Where-Object { Test-Path $_ })
if ($older) { Get-Content $older | Set-Content $keptLogFile -Encoding utf8; Remove-Item $older }
function Get-SoakLog { @($oldLogFile, $logFile | Where-Object { Test-Path $_ } | ForEach-Object { Get-Content $_ }) }
$dumpsBefore = @(Get-ChildItem $dumps -ErrorAction SilentlyContinue).Count
$tests = @()
$samples = @()
$problems = @()
try {
    $tests = @(
        (Start-TestWindow "$env:WINDIR\System32\WindowsPowerShell\v1.0\powershell.exe" 'lumidock soak 64' 150),
        (Start-TestWindow "$env:WINDIR\SysWOW64\WindowsPowerShell\v1.0\powershell.exe" 'lumidock soak 32' 700)
    )
    $env:LUMIDOCK_HOOK_ONLY = ($tests | ForEach-Object { $_.Process.Id }) -join ','
    Start-Process $exe
    Start-Sleep -Seconds 5
    $main = Get-Process lumidock | Sort-Object { $_.PrivateMemorySize64 } -Descending | Select-Object -First 1
    $started = Get-Date
    $cycle = 0
    $plain = [IO.File]::ReadAllText($configFile)
    while (((Get-Date) - $started).TotalMinutes -lt $Minutes) {
        $cycle++
        foreach ($test in $tests) {
            Send-Command $test 0xF020; Start-Sleep -Milliseconds 900
            Send-Command $test 0xF120; Start-Sleep -Milliseconds 1100
        }
        Start-Process $exe -ArgumentList '--launchpad' -Wait; Start-Sleep -Milliseconds 900
        Start-Process $exe -ArgumentList '--launchpad' -Wait; Start-Sleep -Milliseconds 600
        if ($cycle % 3 -eq 0) {
            Start-Process $exe -ArgumentList '--settings' -Wait; Start-Sleep -Milliseconds 900
            [void][Win]::PostMessage([Win]::FindWindow('Lumidock.Settings', [NullString]::Value), 0x100, [IntPtr]0x1B, [IntPtr]::Zero)
        }
        if ($cycle % 4 -eq 0) {
            $size = if ($cycle % 8 -eq 0) { 52 } else { 56 }
            [IO.File]::WriteAllText($configFile, "$plain`n[dock]`nicon_size = $size`n")
            Start-Sleep -Milliseconds 800
        }
        if ($cycle % 5 -eq 0) {
            [void][Win]::PostMessage([Win]::FindWindow('Lumidock.Controller', [NullString]::Value), 0x7E, [IntPtr]32, [IntPtr]((1080 -shl 16) -bor 1920))
        }
        Start-Sleep -Seconds 1
        if ($main.HasExited) { $problems += 'lumidock stopped'; break }
        $sample = Get-Sample $main
        $samples += $sample
        if ($cycle -eq 1 -or $cycle % 5 -eq 0) { "{0,6} min  private {1,6} MB  handles {2,4}  gdi {3,3}  user {4,3}  threads {5,2}" -f $sample.Minute, $sample.Private, $sample.Handles, $sample.Gdi, $sample.User, $sample.Threads }
    }
    "$cycle cycles, $($cycle * 2) minimizes and restores"
    # Windows keeps pool threads (capture, WinRT) while the work goes on and lets them go
    # when it stops, so the thread count is judged after the program has rested, not under load.
    $rest = @()
    for ($i = 0; $i -lt 8; $i++) { Start-Sleep -Seconds 30; $rest += (Get-Sample $main) }
    "threads under load {0}, after 4 minutes of rest {1}" -f (Get-Median ($samples | Select-Object -Last 5).Threads), (Get-Median ($rest | Select-Object -Last 3).Threads)
    $new = Get-SoakLog
    $minimized = @($new -match 'minimize animation$').Count
    $restored = @($new -match 'restore animation').Count
    "animations: $minimized minimize, $restored restore"
    # A few may be missed while the settings reload; half missing means one program is not hooked.
    if ($minimized -lt $cycle * 1.8 -or $restored -lt $cycle * 1.8) { $problems += "only $minimized and $restored of $($cycle * 2) animated" }
    foreach ($test in $tests) { $test.Process.Refresh(); if ($test.Process.HasExited) { $problems += 'a test program stopped' } }

    # Compare the start, once everything has been used, with the end.
    if ($samples.Count -ge 10) {
        $early = $samples | Select-Object -Skip 4 -First 5
        $late = $samples | Select-Object -Last 5
        $rested = $rest | Select-Object -Last 3
        foreach ($check in @(@('Private', 15), @('Handles', 120), @('Gdi', 40), @('User', 40), @('Threads', 6))) {
            $name, $allowed = $check
            $end = if ($name -eq 'Threads') { Get-Median $rested.$name } else { Get-Median $late.$name }
            $growth = $end - (Get-Median $early.$name)
            "{0,-8} {1,6} -> {2,6}" -f $name, (Get-Median $early.$name), $end
            if ($growth -gt $allowed) { $problems += "$name grew by $growth" }
        }
    }
    else { $problems += 'too short to judge (run at least 3 minutes)' }
}
finally {
    Remove-Item Env:\LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
    foreach ($test in $tests) { Stop-Process -Id $test.Process.Id -Force -ErrorAction SilentlyContinue }
    Restore-Settings
}

$errors = @(Get-SoakLog | Where-Object { $_ -match ' ERROR ' })
if ($errors) { $problems += "$($errors.Count) error(s) in the log"; $errors | Select-Object -First 5 }
if (@(Get-ChildItem $dumps -ErrorAction SilentlyContinue).Count -gt $dumpsBefore) { $problems += 'a crash dump was written' }
if ($problems) { "FAILED: " + ($problems -join '; '); exit 1 }
'soak test passed'
