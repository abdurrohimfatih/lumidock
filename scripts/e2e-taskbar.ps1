# End-to-end safety test: the Windows taskbar must come back however lumidock ends.
# Hides and restores your real taskbar several times (about 40 seconds).
#   cargo build --release; .\scripts\e2e-taskbar.ps1
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/keep-settings.ps1"
# Tests never load the hook DLL into the programs of whoever runs them.
$env:LUMIDOCK_HOOK_ONLY = '0'
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'
$stateFile = Join-Path $env:LOCALAPPDATA 'lumidock\taskbar-state'
$configFile = Join-Path $env:APPDATA 'lumidock\config.toml'

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class Bar {
    [StructLayout(LayoutKind.Sequential)] struct Data { public int size; public IntPtr hwnd; public uint msg; public uint edge; public int l, t, r, b; public IntPtr lparam; }
    [DllImport("shell32.dll")] static extern IntPtr SHAppBarMessage(uint message, ref Data data);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern IntPtr GetShellWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    // lumidock hosts tray icons in a window of the same class: only Explorer's counts.
    public static bool Visible() {
        uint explorer, pid; GetWindowThreadProcessId(GetShellWindow(), out explorer);
        for (var h = FindWindowEx(IntPtr.Zero, IntPtr.Zero, "Shell_TrayWnd", null); h != IntPtr.Zero; h = FindWindowEx(IntPtr.Zero, h, "Shell_TrayWnd", null)) {
            GetWindowThreadProcessId(h, out pid);
            if (pid == explorer) return IsWindowVisible(h);
        }
        throw new InvalidOperationException("Explorer taskbar not found");
    }
    public static int State() { var d = new Data(); d.size = Marshal.SizeOf(typeof(Data)); return (int)SHAppBarMessage(4, ref d); }
}
"@

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
function Get-Dock([switch]$Watchdog) {
    Get-CimInstance Win32_Process -Filter "Name='lumidock.exe'" |
        Where-Object { ($_.CommandLine -match '--watchdog') -eq [bool]$Watchdog }
}
function Start-Dock { Start-Process $exe; Start-Sleep -Seconds 3 }
function Stop-Dock { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
function Test-Hidden([string]$when) {
    Assert-That "$when : taskbar hidden" (-not [Bar]::Visible())
    Assert-That "$when : auto-hide on" ([Bar]::State() -band 1)
}
function Test-Restored([string]$when, [int]$original) {
    Assert-That "$when : taskbar visible" ([Bar]::Visible())
    Assert-That "$when : auto-hide setting back to $original" ([Bar]::State() -eq $original)
    Assert-That "$when : state file removed" (-not (Test-Path $stateFile))
}

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$original = [Bar]::State()
$savedConfig = if (Test-Path $configFile) { [IO.File]::ReadAllText($configFile) } else { $null }

try {
    '1. start'
    Start-Dock
    Test-Hidden 'running'
    Assert-That 'main process and watchdog exist' (@(Get-Dock).Count -eq 1 -and @(Get-Dock -Watchdog).Count -eq 1)
    Start-Process $exe -Wait
    Assert-That 'second instance exits by itself' (@(Get-Dock).Count -eq 1)

    '2. config hot reload'
    [IO.File]::WriteAllText($configFile, "[general]`nhide_taskbar = false`n")
    Start-Sleep -Seconds 2
    Test-Restored 'hide_taskbar=false' $original
    [IO.File]::WriteAllText($configFile, "this is not toml [")
    Start-Sleep -Seconds 1
    Assert-That 'broken config does not stop the app' (@(Get-Dock).Count -eq 1)
    [IO.File]::WriteAllText($configFile, "[general]`nhide_taskbar = true`n")
    Start-Sleep -Seconds 2
    Test-Hidden 'hide_taskbar=true'

    '3. force kill the main process'
    Stop-Process -Id (Get-Dock).ProcessId -Force
    Start-Sleep -Seconds 3
    Test-Restored 'after kill' $original
    Assert-That 'watchdog exited' (-not (Get-Process lumidock -ErrorAction SilentlyContinue))

    '4. normal quit'
    Start-Dock
    Test-Hidden 'running again'
    Stop-Dock
    Test-Restored 'after --quit' $original
    Assert-That 'all processes exited' (-not (Get-Process lumidock -ErrorAction SilentlyContinue))

    '5. both processes killed, then recovery'
    Start-Dock
    Stop-Process -Id (Get-Dock -Watchdog).ProcessId -Force
    Stop-Process -Id (Get-Dock).ProcessId -Force
    Start-Sleep -Seconds 1
    Assert-That 'state file survives' (Test-Path $stateFile)
    Start-Process $exe -ArgumentList '--restore-taskbar' -Wait
    Start-Sleep -Seconds 1
    Test-Restored 'after --restore-taskbar' $original

    '6. next start recovers a stale state'
    Start-Dock
    Stop-Process -Id (Get-Dock -Watchdog).ProcessId -Force
    Stop-Process -Id (Get-Dock).ProcessId -Force
    Start-Dock
    Test-Hidden 'restarted over stale state'
    Stop-Dock
    Test-Restored 'original setting not lost' $original
}
finally {
    Remove-Item Env:LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Stop-Process -Name lumidock -Force; Start-Sleep -Seconds 1 }
    Start-Process $exe -ArgumentList '--restore-taskbar' -Wait
    if ($null -ne $savedConfig) { [IO.File]::WriteAllText($configFile, $savedConfig) }
    elseif (Test-Path $configFile) { Remove-Item $configFile }
    Restore-Settings
}

if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
