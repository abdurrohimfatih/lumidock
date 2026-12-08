# End-to-end test of Launchpad and window previews without touching the mouse.
# Launches Character Map (and ends that instance), pins it and restores dock.toml, and
# closes a test window of its own through the preview.
#   cargo build --release; .\scripts\e2e-launchpad.ps1
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/keep-settings.ps1"
# Not whatever the user has switched off: the test starts from the defaults (the real
# settings come back at the end).
[IO.File]::WriteAllText((Join-Path $env:APPDATA 'lumidock/config.toml'), "# Sembunyikan taskbar Windows selama lumidock berjalan.`n[general]`nhide_taskbar = true`n")
# Tests never load the hook DLL into the programs of whoever runs them.
$env:LUMIDOCK_HOOK_ONLY = '0'
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'
$dockFile = Join-Path $env:APPDATA 'lumidock\dock.toml'
$logFile = Join-Path $env:LOCALAPPDATA 'lumidock\lumidock.log'

Add-Type -AssemblyName System.Windows.Forms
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
$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
function Wait-Pumping([int]$milliseconds) {
    $end = (Get-Date).AddMilliseconds($milliseconds)
    while ((Get-Date) -lt $end) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 20 }
}
function Get-NewLog { Get-Content $logFile | Select-Object -Skip $script:logStart }
function Get-Window([string]$class) { [Win]::FindWindow($class, [NullString]::Value) }
function Test-Visible([string]$class) { [Win]::IsWindowVisible((Get-Window $class)) }
function Send-To([string]$class, [uint32]$message, [int]$w, [int]$x = 0, [int]$y = 0) {
    [void][Win]::PostMessage((Get-Window $class), $message, [IntPtr]$w, [IntPtr](($y -shl 16) -bor $x))
}
function Send-Text([string]$text) {
    foreach ($c in $text.ToCharArray()) { Send-To 'Lumidock.Launchpad' 0x102 ([int]$c) }
    Wait-Pumping 900
}
function Press([string]$class, [int]$key) { Send-To $class 0x100 $key; Wait-Pumping 700 }
function Toggle-Launchpad { Start-Process $exe -ArgumentList '--launchpad' -Wait; Wait-Pumping 1500 }

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$script:logStart = if (Test-Path $logFile) { @(Get-Content $logFile).Count } else { 0 }
$savedDock = [IO.File]::ReadAllText($dockFile)
$mapsBefore = @(Get-Process charmap -ErrorAction SilentlyContinue | ForEach-Object Id)
$form = $null

try {
    Start-Process $exe
    Wait-Pumping 4000

    '1. open and close'
    Toggle-Launchpad
    Assert-That 'opens from the command line' (Test-Visible 'Lumidock.Launchpad')
    Wait-Pumping 2500
    Assert-That 'applications listed' ([bool](Get-NewLog | Where-Object { $_ -match 'launchpad: \d{2,} applications' }))
    Toggle-Launchpad
    Assert-That 'closes the same way' (-not (Test-Visible 'Lumidock.Launchpad'))

    '2. the dock icon opens it'
    $line = Get-NewLog | Where-Object { $_ -match 'launchpad item at x=' } | Select-Object -Last 1
    if ($line -match 'launchpad item at x=(\d+)') {
        $x = [int]$Matches[1]
        $r = New-Object Win+Rect; [void][Win]::GetWindowRect((Get-Window 'Lumidock.Dock'), [ref]$r)
        $y = ($r.B - $r.T) - 40
        Send-To 'Lumidock.Dock' 0x201 1 $x $y
        Send-To 'Lumidock.Dock' 0x202 0 $x $y
        Wait-Pumping 1500
        Assert-That 'click opens Launchpad' (Test-Visible 'Lumidock.Launchpad')
    } else { Assert-That 'dock reports the Launchpad item' $false }

    '3. typing filters, Escape clears and then closes'
    Send-Text 'zzzzqq'
    Press 'Lumidock.Launchpad' 0x1B
    Assert-That 'first Escape only clears the search' (Test-Visible 'Lumidock.Launchpad')
    Press 'Lumidock.Launchpad' 0x1B
    Assert-That 'second Escape closes' (-not (Test-Visible 'Lumidock.Launchpad'))

    '3b. a sideways two-finger swipe turns exactly one page'
    function Swipe-Pages([uint32]$message, [int]$delta) {
        # Many small steps, as a precision touchpad sends them.
        foreach ($i in 1..12) {
            $w = [IntPtr]([long]($delta -band 0xFFFF) -shl 16)
            [void][Win]::PostMessage((Get-Window 'Lumidock.Launchpad'), $message, $w, [IntPtr]::Zero)
        }
        Wait-Pumping 700
    }
    function Get-Pages { @(Get-NewLog | Where-Object { $_ -match 'launchpad page (\d+)' } | ForEach-Object { [regex]::Match($_, 'launchpad page (\d+)').Groups[1].Value }) -join ',' }
    Toggle-Launchpad
    Wait-Pumping 1500
    Swipe-Pages 0x20E 25
    Assert-That "swipe forward: page 2 (turned to: $(Get-Pages))" ((Get-Pages) -eq '2')
    Swipe-Pages 0x20E -25
    Assert-That "swipe back: page 1 (turned to: $(Get-Pages))" ((Get-Pages) -eq '2,1')
    Swipe-Pages 0x20A -25
    Assert-That "vertical swipe still works (turned to: $(Get-Pages))" ((Get-Pages) -eq '2,1,2')
    Toggle-Launchpad

    '4. pin from the context menu'
    Toggle-Launchpad
    Send-Text 'character map'
    $scale = [Win]::GetDpiForWindow((Get-Window 'Lumidock.Launchpad')) / 96
    function Px([double]$v) { [int][math]::Round($v * $scale, [MidpointRounding]::AwayFromZero) }
    # The middle of the first cell, as in launchpad\grid.rs.
    $side = [int][math]::Round($screen.Width * 0.07)
    $top = (Px 44) + (Px 36) + (Px 28)
    $width = $screen.Width - 2 * $side
    $height = $screen.Height - $top - (Px 56)
    $columns = [math]::Min(8, [math]::Max(3, [math]::Floor($width / (Px 160))))
    $rows = [math]::Min(6, [math]::Max(2, [math]::Floor($height / (Px 124))))
    $cx = [int]($side + $width / $columns / 2)
    $cy = [int]($top + $height / $rows / 2)
    Send-To 'Lumidock.Launchpad' 0x205 0 $cx $cy
    Wait-Pumping 1200
    Assert-That 'menu opens over Launchpad' ((Test-Visible 'Lumidock.Popup') -and (Test-Visible 'Lumidock.Launchpad'))
    # Up twice from nothing: past "Change Icon..." (last, and its file window would block the
    # rest of the test) to "Keep in Dock".
    Press 'Lumidock.Popup' 0x26
    Press 'Lumidock.Popup' 0x26
    Press 'Lumidock.Popup' 0x0D
    Wait-Pumping 800
    Assert-That 'application pinned' ([IO.File]::ReadAllText($dockFile) -match '(?i)character map')
    if (Test-Visible 'Lumidock.Launchpad') { Toggle-Launchpad }

    '5. Enter launches the first match'
    Toggle-Launchpad
    Send-Text 'character map'
    Press 'Lumidock.Launchpad' 0x0D
    Wait-Pumping 2500
    $started = @(Get-Process charmap -ErrorAction SilentlyContinue | Where-Object { $mapsBefore -notcontains $_.Id })
    Assert-That 'Character Map started' ($started.Count -ge 1)
    Assert-That 'Launchpad closed' (-not (Test-Visible 'Lumidock.Launchpad'))
    $started | Stop-Process

    Start-Process $exe -ArgumentList '--quit' -Wait
    Wait-Pumping 2000

    '6. window preview'
    $form = New-Object System.Windows.Forms.Form
    $form.Text = 'lumidock test'
    $form.SetBounds(80, 80, 500, 300)
    $script:closed = $false
    $form.add_FormClosed({ $script:closed = $true })
    $form.Show()
    $env:LUMIDOCK_PREVIEW_ITEM = 'PowerShell'
    Start-Process $exe
    Wait-Pumping 4000
    Assert-That 'resting on an icon shows the preview' (Test-Visible 'Lumidock.Preview')
    $line = Get-NewLog | Where-Object { $_ -match 'previewing an item with' } | Select-Object -Last 1
    if ($line -match 'at x=(\d+)') {
        # The pointer travels up from the icon towards the preview: this used to close it.
        $iconX = [int]$Matches[1]
        $r = New-Object Win+Rect; [void][Win]::GetWindowRect((Get-Window 'Lumidock.Dock'), [ref]$r)
        $scale = [Win]::GetDpiForWindow((Get-Window 'Lumidock.Dock')) / 96
        $above = ($r.B - $r.T) - [int](14 * $scale) - [int](80 * $scale) - 8
        Send-To 'Lumidock.Dock' 0x200 0 $iconX $above
        Start-Sleep -Milliseconds 120
        Assert-That 'moving up from the icon keeps the preview' (Test-Visible 'Lumidock.Preview')
        Send-To 'Lumidock.Dock' 0x200 0 $iconX (($r.B - $r.T) - 30)
        Start-Sleep -Milliseconds 120
        Assert-That 'and moving back onto the icon does too' (Test-Visible 'Lumidock.Preview')
    } else { Assert-That 'preview position logged' $false }
    $line = Get-NewLog | Where-Object { $_ -match 'previewing an item with' } | Select-Object -Last 1
    if ($line -match 'with 1 window') {
        $scale = [Win]::GetDpiForWindow((Get-Window 'Lumidock.Preview')) / 96
        # The close button of the only card, as in dock\preview.rs.
        $closeX = (Px 8) + (Px 220) - (Px 8) - [int]((Px 20) / 2)
        $closeY = (Px 8) + [int]((Px 8) / 2) + [int]((Px 24) / 2)
        Assert-That 'the preview is still open for the click' (Test-Visible 'Lumidock.Preview')
        Send-To 'Lumidock.Preview' 0x202 0 $closeX $closeY
        Wait-Pumping 2000
        Assert-That 'its close button closes the window' $script:closed
        Assert-That 'preview goes away with its last window' (-not (Test-Visible 'Lumidock.Preview'))
    } else {
        '  skip  other PowerShell windows are open; not closing anything'
    }
}
finally {
    Remove-Item Env:LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    Remove-Item Env:\LUMIDOCK_PREVIEW_ITEM -ErrorAction SilentlyContinue
    if ($form) { $form.Close() }
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Stop-Process -Name lumidock -Force; Start-Sleep -Seconds 2 }
    Start-Process $exe -ArgumentList '--restore-taskbar' -Wait
    [IO.File]::WriteAllText($dockFile, $savedDock)
    Restore-Settings
}

'--- warnings and errors logged during the run'
Get-NewLog | Where-Object { $_ -match ' (ERROR|WARN) ' }
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
