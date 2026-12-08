# End-to-end test of the menu bar without touching the mouse: reserved space, hosting
# a tray icon of our own, passing clicks on, opening and closing a menu.
#   cargo build --release; .\scripts\e2e-bar.ps1
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/keep-settings.ps1"
# Not whatever the user has switched off: the test starts from the defaults (the real
# settings come back at the end), except that tray icons stay on the bar, not behind the arrow.
[IO.File]::WriteAllText((Join-Path $env:APPDATA 'lumidock/config.toml'), "# Sembunyikan taskbar Windows selama lumidock berjalan.`n[general]`nhide_taskbar = true`n[menubar]`ntray_overflow = false`n")
# Tests never load the hook DLL into the programs of whoever runs them.
$env:LUMIDOCK_HOOK_ONLY = '0'
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'
$configFile = Join-Path $env:APPDATA 'lumidock\config.toml'
$logFile = Join-Path $env:LOCALAPPDATA 'lumidock\lumidock.log'

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class Win {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern IntPtr GetShellWindow();
    [DllImport("user32.dll")] static extern bool SystemParametersInfo(uint a, uint b, ref Rect r, uint c);
    public static int WorkTop() { var r = new Rect(); SystemParametersInfo(0x30, 0, ref r, 0); return r.T; }
    public static int WorkLeft() { var r = new Rect(); SystemParametersInfo(0x30, 0, ref r, 0); return r.L; }
    [StructLayout(LayoutKind.Sequential)] struct Bar { public int size; public IntPtr hwnd; public uint msg; public uint edge; public Rect rc; public IntPtr lparam; }
    [DllImport("shell32.dll")] static extern IntPtr SHAppBarMessage(uint message, ref Bar data);
    // A strip along the left edge, as some other program might reserve one.
    public static void ReserveLeft(IntPtr hwnd, int width, int screenHeight) {
        var bar = new Bar(); bar.size = Marshal.SizeOf(typeof(Bar)); bar.hwnd = hwnd;
        SHAppBarMessage(0, ref bar);
        bar.edge = 0; bar.rc.L = 0; bar.rc.T = 0; bar.rc.R = width; bar.rc.B = screenHeight;
        SHAppBarMessage(2, ref bar); bar.rc.R = bar.rc.L + width; SHAppBarMessage(3, ref bar);
    }
    public static void Release(IntPtr hwnd) { var bar = new Bar(); bar.size = Marshal.SizeOf(typeof(Bar)); bar.hwnd = hwnd; SHAppBarMessage(1, ref bar); }
    public static uint OwnerOf(string cls) { uint pid; GetWindowThreadProcessId(FindWindow(cls, null), out pid); return pid; }
    public static bool Found(IntPtr h) { return h != IntPtr.Zero; }
}
"@
[void][Win]::SetProcessDPIAware()

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
function Wait-Pumping([int]$milliseconds) {
    $end = (Get-Date).AddMilliseconds($milliseconds)
    while ((Get-Date) -lt $end) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 20 }
}
function Get-NewLog { Get-Content $logFile | Select-Object -Skip $script:logStart }
function Get-TrayLine { Get-NewLog | Where-Object { $_ -match '\] tray: ' } | Select-Object -Last 1 }
function Get-Bar { [Win]::FindWindow('Lumidock.MenuBar', [NullString]::Value) }
# Window messages, sent only to lumidock's own windows.
function Send-Click([int]$x, [uint32]$message) {
    $at = [IntPtr]((17 -shl 16) -bor $x)
    [void][Win]::PostMessage((Get-Bar), $message, [IntPtr]::Zero, $at)
}

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$savedConfig = if (Test-Path $configFile) { [IO.File]::ReadAllText($configFile) } else { $null }
$script:logStart = if (Test-Path $logFile) { @(Get-Content $logFile).Count } else { 0 }
$topBefore = [Win]::WorkTop()
$explorer = 0; [void][Win]::GetWindowThreadProcessId([Win]::GetShellWindow(), [ref]$explorer)
$icon = $null

try {
    Start-Process $exe
    Wait-Pumping 4000
    $dock = (Get-CimInstance Win32_Process -Filter "Name='lumidock.exe'" | Where-Object { $_.CommandLine -notmatch '--watchdog' }).ProcessId

    '1. space at the top'
    Assert-That 'work area starts below the bar' ([Win]::WorkTop() -gt $topBefore + 20)
    Assert-That 'tray messages come to lumidock first' ([Win]::OwnerOf('Shell_TrayWnd') -eq $dock)
    Assert-That 'bar window found' ([Win]::Found((Get-Bar)))

    '2. a new tray icon appears and receives clicks'
    $script:clicks = @()
    $icon = New-Object System.Windows.Forms.NotifyIcon
    $icon.Icon = [System.Drawing.SystemIcons]::Information
    $icon.Text = 'lumidock test icon'
    $icon.add_MouseClick({ param($s, $e) $script:clicks += "click:$($e.Button)" })
    $icon.add_MouseDoubleClick({ param($s, $e) $script:clicks += "double:$($e.Button)" })
    $icon.Visible = $true
    Wait-Pumping 2000
    $line = Get-TrayLine
    Assert-That 'icon shown in the bar' ("$line" -match 'powershell\.exe@(\d+)')
    if ($line -match 'powershell\.exe@(\d+)') {
        $x = [int]$Matches[1]
        Send-Click $x 0x202
        Wait-Pumping 1200
        Assert-That 'left click delivered' ($script:clicks -contains 'click:Left')
        Send-Click $x 0x205
        Wait-Pumping 800
        Assert-That 'right click delivered' ($script:clicks -contains 'click:Right')
        Send-Click $x 0x202
        Start-Sleep -Milliseconds 100
        Send-Click $x 0x202
        Wait-Pumping 1000
        Assert-That 'two quick clicks arrive as a double click' ($script:clicks -contains 'double:Left')
    }
    $icon.Visible = $false
    Wait-Pumping 1500
    Assert-That 'removed icon disappears' ((Get-TrayLine) -notmatch 'powershell\.exe')

    '3. system menu opens and closes'
    # A program must be active: on the desktop the name is only a label.
    $front = New-Object System.Windows.Forms.Form
    $front.Text = 'lumidock bar test'
    $front.Show(); $front.Activate()
    Wait-Pumping 1500
    Send-Click 25 0x202
    Wait-Pumping 1200
    $popup = [Win]::FindWindow('Lumidock.Popup', [NullString]::Value)
    Assert-That 'menu is open' ([Win]::IsWindowVisible($popup))
    # The program name starts right after the logo. Switching used to close the new menu.
    Send-Click 60 0x202
    Wait-Pumping 1200
    Assert-That 'clicking another title switches menus' ([Win]::IsWindowVisible($popup))
    Send-Click 60 0x202
    Wait-Pumping 800
    Assert-That 'clicking the same title closes it' (-not [Win]::IsWindowVisible($popup))
    Send-Click 25 0x202
    Wait-Pumping 1200
    # Escape. No entry is ever chosen: the menu holds the power actions.
    [void][Win]::PostMessage($popup, 0x100, [IntPtr]0x1B, [IntPtr]::Zero)
    Wait-Pumping 800
    Assert-That 'Escape closes it' (-not [Win]::IsWindowVisible($popup))
    $front.Close()

    '4. another program can still reserve space'
    $leftBefore = [Win]::WorkLeft()
    $other = New-Object System.Windows.Forms.Form
    $other.FormBorderStyle = 'None'; $other.StartPosition = 'Manual'; $other.ShowInTaskbar = $false
    $other.SetBounds(0, 200, 60, 200); $other.Show()
    [Win]::ReserveLeft($other.Handle, 60, [System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Height)
    Wait-Pumping 2000
    Assert-That 'its strip is honoured' ([Win]::WorkLeft() -ge $leftBefore + 50)
    [Win]::Release($other.Handle); $other.Close()
    Wait-Pumping 1500
    Assert-That 'and released again' ([Win]::WorkLeft() -eq $leftBefore)

    '5. turning the bar off and on'
    [IO.File]::WriteAllText($configFile, "[menubar]`nenabled = false`n")
    Wait-Pumping 2500
    Assert-That 'space released' ([Win]::WorkTop() -eq $topBefore)
    Assert-That 'tray handed back to Explorer' ([Win]::OwnerOf('Shell_TrayWnd') -eq $explorer)
    [IO.File]::WriteAllText($configFile, "[menubar]`nenabled = true`n")
    Wait-Pumping 3000
    Assert-That 'space reserved again' ([Win]::WorkTop() -gt $topBefore + 20)

    '6. quit'
    Start-Process $exe -ArgumentList '--quit' -Wait
    Wait-Pumping 2000
    Assert-That 'processes exited' (-not (Get-Process lumidock -ErrorAction SilentlyContinue))
    Assert-That 'work area restored' ([Win]::WorkTop() -eq $topBefore)
    Assert-That 'tray handed back to Explorer' ([Win]::OwnerOf('Shell_TrayWnd') -eq $explorer)
}
finally {
    Remove-Item Env:LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    if ($icon) { $icon.Visible = $false; $icon.Dispose() }
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Stop-Process -Name lumidock -Force; Start-Sleep -Seconds 2 }
    Start-Process $exe -ArgumentList '--restore-taskbar' -Wait
    if ($null -ne $savedConfig) { [IO.File]::WriteAllText($configFile, $savedConfig) }
    Restore-Settings
}

'--- warnings and errors logged during the run'
Get-NewLog | Where-Object { $_ -match ' (ERROR|WARN) ' }
'--- last tray line'
Get-TrayLine
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
