# End-to-end test of dock behaviour that needs no mouse input. Starts lumidock, opens a
# test window of its own, edits config.toml and dock.toml (restored afterwards).
#   cargo build --release; .\scripts\e2e-dock.ps1
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/keep-settings.ps1"
# Tests never load the hook DLL into the programs of whoever runs them.
$env:LUMIDOCK_HOOK_ONLY = '0'
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'
$configFile = Join-Path $env:APPDATA 'lumidock\config.toml'
$dockFile = Join-Path $env:APPDATA 'lumidock\dock.toml'
$logFile = Join-Path $env:LOCALAPPDATA 'lumidock\lumidock.log'

Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Win {
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point p);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern bool SystemParametersInfo(uint a, uint b, ref Rect r, uint c);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    public static string ClassAt(int x, int y) {
        var p = new Point(); p.X = x; p.Y = y; var s = new StringBuilder(128);
        GetClassName(WindowFromPoint(p), s, 128); return s.ToString();
    }
    public static int WorkBottom() { var r = new Rect(); SystemParametersInfo(0x30, 0, ref r, 0); return r.B; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out Rect r);
    public static int HeightOf(IntPtr h) { Rect r; GetWindowRect(h, out r); return r.B - r.T; }
}
"@
[void][Win]::SetProcessDPIAware()
$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$middle = [int]($screen.Width / 2)

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
function Wait-Pumping([int]$milliseconds) {
    $end = (Get-Date).AddMilliseconds($milliseconds)
    while ((Get-Date) -lt $end) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 20 }
}
function Get-NewLog { Get-Content $logFile | Select-Object -Skip $script:logStart }
function Get-LastRow { Get-NewLog | Where-Object { $_ -match '\] dock: ' } | Select-Object -Last 1 }
function Get-ErrorLines { Get-NewLog | Where-Object { $_ -match ' (ERROR|WARN) ' } }
function Set-Dock([string]$autoHide) {
    [IO.File]::WriteAllText($configFile, "[dock]`nauto_hide = `"$autoHide`"`n")
    Wait-Pumping 2500
}

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$savedConfig = if (Test-Path $configFile) { [IO.File]::ReadAllText($configFile) } else { $null }
$savedDock = if (Test-Path $dockFile) { [IO.File]::ReadAllText($dockFile) } else { $null }
$script:logStart = if (Test-Path $logFile) { @(Get-Content $logFile).Count } else { 0 }
$workBefore = [Win]::WorkBottom()
$form = $null

try {
    Start-Process $exe
    Wait-Pumping 4000
    $savedDock = [IO.File]::ReadAllText($dockFile)

    '1. window list follows the desktop'
    $before = Get-LastRow
    Assert-That 'dock row logged' ([bool]$before)
    $form = New-Object System.Windows.Forms.Form
    $form.Text = 'lumidock test'
    $form.StartPosition = 'Manual'
    $form.SetBounds(40, 40, 400, 300)
    $form.Show()
    Wait-Pumping 1500
    # The item is named after the program, e.g. "Windows PowerShell 5.1(1)".
    Assert-That 'new window adds an item' ((Get-LastRow) -match 'PowerShell[^|]*\(\d+\)')
    $form.Close()
    Wait-Pumping 1500
    Assert-That 'closing it removes the item' ((Get-LastRow) -notmatch 'PowerShell')

    '2. auto_hide = always'
    Set-Dock 'always'
    Assert-That 'tucked: dock centre passes clicks through' ([Win]::ClassAt($middle, $screen.Height - 40) -ne 'Lumidock.Dock')
    Assert-That 'tucked: screen edge still belongs to the dock' ([Win]::ClassAt($middle, $screen.Height - 1) -eq 'Lumidock.Dock')

    '3. auto_hide = never'
    Set-Dock 'never'
    Assert-That 'space reserved for the dock' ([Win]::WorkBottom() -lt $screen.Height - 40)
    Assert-That 'dock takes clicks at its centre' ([Win]::ClassAt($middle, $screen.Height - 40) -eq 'Lumidock.Dock')
    Assert-That 'screen corner is not the dock' ([Win]::ClassAt(10, $screen.Height - 40) -ne 'Lumidock.Dock')
    Assert-That 'area high above the dock is not the dock' ([Win]::ClassAt($middle, $screen.Height - 200) -ne 'Lumidock.Dock')

    '4. right click opens the dock menu'
    # Sent to the dock's own window; nothing in the menu is ever chosen.
    $dockWindow = [Win]::FindWindow('Lumidock.Dock', [NullString]::Value)
    $at = [IntPtr]((([Win]::HeightOf($dockWindow) - 40) -shl 16) -bor $middle)
    [void][Win]::PostMessage($dockWindow, 0x205, [IntPtr]::Zero, $at)
    Wait-Pumping 1200
    $popup = [Win]::FindWindow('Lumidock.Popup', [NullString]::Value)
    Assert-That 'menu is open' ([Win]::IsWindowVisible($popup))
    [void][Win]::PostMessage($popup, 0x100, [IntPtr]0x1B, [IntPtr]::Zero)
    Wait-Pumping 800
    Assert-That 'Escape closes it' (-not [Win]::IsWindowVisible($popup))

    '5. auto_hide = smart under a maximized window'
    Set-Dock 'smart'
    Assert-That 'reservation released' ([Win]::WorkBottom() -ge $screen.Height - 2)
    $form = New-Object System.Windows.Forms.Form
    $form.Text = 'lumidock test'
    $form.WindowState = 'Maximized'
    $form.Show(); $form.Activate()
    Wait-Pumping 2000
    if ([Win]::GetForegroundWindow() -eq $form.Handle) {
        Assert-That 'dock tucks away' ([Win]::ClassAt($middle, $screen.Height - 40) -ne 'Lumidock.Dock')
    } else {
        '  skip  Windows did not give the test window the focus'
    }
    $form.Close()
    Wait-Pumping 1000

    '6. dock.toml hot reload'
    [IO.File]::WriteAllText($dockFile, $savedDock + "`n[[item]]`nkind = `"separator`"`n")
    Wait-Pumping 2000
    Assert-That 'edit picked up' ([bool](Get-NewLog | Where-Object { $_ -match 'dock\.toml reloaded' }))
    [IO.File]::WriteAllText($dockFile, 'not toml [')
    Wait-Pumping 1500
    Assert-That 'broken dock.toml does not stop the app' (@(Get-Process lumidock).Count -eq 2)
    [IO.File]::WriteAllText($dockFile, $savedDock)
    Wait-Pumping 1500

    '7. quit'
    Start-Process $exe -ArgumentList '--quit' -Wait
    Wait-Pumping 2000
    Assert-That 'processes exited' (-not (Get-Process lumidock -ErrorAction SilentlyContinue))
    Assert-That 'work area restored' ([Win]::WorkBottom() -eq $workBefore)
}
finally {
    Remove-Item Env:LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    if ($form) { $form.Close() }
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Stop-Process -Name lumidock -Force; Start-Sleep -Seconds 2 }
    Start-Process $exe -ArgumentList '--restore-taskbar' -Wait
    if ($null -ne $savedConfig) { [IO.File]::WriteAllText($configFile, $savedConfig) }
    if ($null -ne $savedDock) { [IO.File]::WriteAllText($dockFile, $savedDock) }
    Restore-Settings
}

'--- warnings and errors logged during the run'
Get-ErrorLines
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
