# End-to-end test of the control center without touching the mouse: opening, switching
# pages, closing, and one real control: the brightness slider (the brightness is put back).
# Radios, the Windows theme, volume and media are never touched.
#   cargo build --release; .\scripts\e2e-panel.ps1
$ErrorActionPreference = 'Stop'
# Tests never load the hook DLL into the programs of whoever runs them.
$env:LUMIDOCK_HOOK_ONLY = '0'
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'
$logFile = Join-Path $env:LOCALAPPDATA 'lumidock\lumidock.log'

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class Win {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
}
"@
[void][Win]::SetProcessDPIAware()

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
function Get-NewLog { Get-Content $logFile | Select-Object -Skip $script:logStart }
# Was this the page opened most recently?
function Test-Opened([string]$page) {
    [bool](Get-NewLog | Where-Object { $_ -match 'panel open: ' } | Select-Object -Last 1 | Where-Object { $_ -match "panel open: $page" })
}
function Get-Window([string]$class) { [Win]::FindWindow($class, [NullString]::Value) }
function Get-PanelVisible { [Win]::IsWindowVisible((Get-Window 'Lumidock.Panel')) }
function Get-PanelHeight { $r = New-Object Win+Rect; [void][Win]::GetWindowRect((Get-Window 'Lumidock.Panel'), [ref]$r); $r.B - $r.T }
function Send-To([string]$class, [uint32]$message, [int]$x, [int]$y, [int]$w = 0) {
    [void][Win]::PostMessage((Get-Window $class), $message, [IntPtr]$w, [IntPtr](($y -shl 16) -bor $x))
}
function Click-Status([string]$name) {
    Send-To 'Lumidock.MenuBar' 0x202 $script:status[$name] 17
    Start-Sleep -Milliseconds 900
}
function Press-Escape { [void][Win]::PostMessage((Get-Window 'Lumidock.Panel'), 0x100, [IntPtr]0x1B, [IntPtr]::Zero); Start-Sleep -Milliseconds 700 }
function Get-Brightness { (Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness | Select-Object -First 1).CurrentBrightness }
function Set-Brightness([int]$percent) {
    $methods = Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods | Select-Object -First 1
    [void](Invoke-CimMethod -InputObject $methods -MethodName WmiSetBrightness -Arguments @{ Timeout = [uint32]1; Brightness = [byte]$percent })
}

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$script:logStart = if (Test-Path $logFile) { @(Get-Content $logFile).Count } else { 0 }
$brightness = try { Get-Brightness } catch { $null }

try {
    Start-Process $exe
    Start-Sleep -Seconds 4
    $line = Get-NewLog | Where-Object { $_ -match 'menu bar: ' } | Select-Object -Last 1
    $script:status = @{}
    foreach ($m in [regex]::Matches($line, '(\w+)@(\d+)')) { $script:status[$m.Groups[1].Value] = [int]$m.Groups[2].Value }

    '1. open and close'
    Click-Status 'Controls'
    Assert-That 'control center opens' (Get-PanelVisible)
    Click-Status 'Controls'
    Assert-That 'the same icon closes it' (-not (Get-PanelVisible))

    '2. status icons open their own page'
    Click-Status 'Network'
    Assert-That 'Wi-Fi page' (Test-Opened 'Wifi')
    Click-Status 'Volume'
    Assert-That 'switches to the sound page' ((Test-Opened 'Sound') -and (Get-PanelVisible))
    Press-Escape
    Assert-That 'Escape goes back to the overview first' (Get-PanelVisible)
    Press-Escape
    Assert-That 'Escape again closes' (-not (Get-PanelVisible))

    '3. the brightness slider changes the real brightness'
    if ($null -eq $brightness) {
        '  skip  this display has no controllable brightness'
    } else {
        Click-Status 'Controls'
        Start-Sleep -Seconds 5
        $scale = [Win]::GetDpiForWindow((Get-Window 'Lumidock.Panel')) / 96
        function Px([double]$v) { [int][math]::Round($v * $scale, [MidpointRounding]::AwayFromZero) }
        # Same arithmetic as panel\widgets.rs: tiles, round buttons, then the slider card.
        $card = (Px 12) + (Px 56) + (Px 10) + (Px 64) + (Px 10)
        $y = $card + (Px 60) - (Px 10) - [int]((Px 22) / 2)
        $from = (Px 12) + (Px 10) + (Px 22) / 2
        $to = (Px 12) + (Px 320) - 2 * (Px 12) - (Px 10) - (Px 22) / 2
        $target = if ($brightness -gt 50) { 40 } else { 60 }
        $x = [int]($from + ($target / 100) * ($to - $from))
        Send-To 'Lumidock.Panel' 0x201 $x $y 1
        Send-To 'Lumidock.Panel' 0x202 $x $y
        Start-Sleep -Seconds 2
        $now = Get-Brightness
        Assert-That "asked for $target %, Windows reports $now %" ([math]::Abs($now - $target) -le 2)
        Press-Escape
        Set-Brightness $brightness
        Start-Sleep -Seconds 1
        "  (brightness put back to $(Get-Brightness) %)"
    }

    '4. quit with the panel open'
    Click-Status 'Controls'
    Start-Process $exe -ArgumentList '--quit' -Wait
    Start-Sleep -Seconds 2
    Assert-That 'processes exited' (-not (Get-Process lumidock -ErrorAction SilentlyContinue))
}
finally {
    Remove-Item Env:LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Stop-Process -Name lumidock -Force; Start-Sleep -Seconds 2 }
    Start-Process $exe -ArgumentList '--restore-taskbar' -Wait
    if ($null -ne $brightness -and (Get-Brightness) -ne $brightness) { Set-Brightness $brightness }
}

'--- warnings and errors logged during the run'
Get-NewLog | Where-Object { $_ -match ' (ERROR|WARN) ' }
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
