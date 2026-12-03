# End-to-end test of peeking at a window from its preview, above all that the desktop
# always comes back. Only windows of this script are looked at. The screen goes into
# peek mode twice, for a few seconds.
#   cargo build --release; .\scripts\e2e-peek.ps1
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/keep-settings.ps1"
# Tests never load the hook DLL into the programs of whoever runs them.
$env:LUMIDOCK_HOOK_ONLY = '0'
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'
$configFile = Join-Path $env:APPDATA 'lumidock\config.toml'
$logFile = Join-Path $env:LOCALAPPDATA 'lumidock\lumidock.log'

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type 'using System.Runtime.InteropServices; public static class Dpi { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }'
[void][Dpi]::SetProcessDPIAware()

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
function Wait-Pumping([int]$milliseconds) {
    $end = (Get-Date).AddMilliseconds($milliseconds)
    while ((Get-Date) -lt $end) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 20 }
}
function Get-NewLog { Get-Content $logFile | Select-Object -Skip $script:logStart }
function New-Window([System.Drawing.Color]$color) {
    $form = New-Object System.Windows.Forms.Form
    $form.StartPosition = 'Manual'
    $form.SetBounds(200, 150, 640, 400)
    $form.BackColor = $color
    $form
}
# Which of the two test windows is visible in the middle of their shared area.
function Get-Seen {
    $bitmap = New-Object System.Drawing.Bitmap 1, 1
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen(520, 380, 0, 0, $bitmap.Size)
    $c = $bitmap.GetPixel(0, 0)
    $graphics.Dispose(); $bitmap.Dispose()
    if ($c.G -gt 100 -and $c.R -lt 100) { 'target' } elseif ($c.R -gt 200 -and $c.G -lt 60) { 'cover' } else { 'something else' }
}

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$script:logStart = if (Test-Path $logFile) { @(Get-Content $logFile).Count } else { 0 }
$savedConfig = [IO.File]::ReadAllBytes($configFile)
$target = $null
$cover = $null

try {
    # A small dock stays clear of a pointer resting near the bottom of the screen.
    [IO.File]::WriteAllText($configFile, "[dock]`nicon_size = 32`nmagnification = false`n")
    $target = New-Window ([System.Drawing.Color]::SeaGreen)
    $target.Text = 'lumidock test'
    $target.Show()
    $cover = New-Window ([System.Drawing.Color]::Red)
    $cover.FormBorderStyle = 'None'
    $cover.ShowInTaskbar = $false
    $cover.TopMost = $true
    $cover.Show()
    Wait-Pumping 800
    Assert-That 'the test window starts out covered' ((Get-Seen) -eq 'cover')

    $env:LUMIDOCK_PREVIEW_ITEM = 'PowerShell'
    $env:LUMIDOCK_PREVIEW_PEEK = '1'

    '1. peek, then a normal exit'
    Start-Process $exe
    Wait-Pumping 4000
    $line = Get-NewLog | Where-Object { $_ -match 'previewing an item with' } | Select-Object -Last 1
    if ($line -notmatch 'with 1 window') { throw "other PowerShell windows are open; not peeking ($line)" }
    Assert-That 'peek started' ([bool](Get-NewLog | Where-Object { $_ -match 'peek on' }))
    Assert-That "the covered window is shown (sees: $(Get-Seen))" ((Get-Seen) -eq 'target')
    Start-Process $exe -ArgumentList '--quit' -Wait
    Wait-Pumping 2500
    Assert-That "desktop back after quitting (sees: $(Get-Seen))" ((Get-Seen) -eq 'cover')

    '2. peek, then the application is killed'
    Start-Process $exe
    Wait-Pumping 4000
    Assert-That "peeking (sees: $(Get-Seen))" ((Get-Seen) -eq 'target')
    $main = Get-CimInstance Win32_Process -Filter "Name='lumidock.exe'" | Where-Object { $_.CommandLine -notmatch '--watchdog' }
    Stop-Process -Id $main.ProcessId -Force
    Wait-Pumping 3000
    Assert-That "watchdog brought the desktop back (sees: $(Get-Seen))" ((Get-Seen) -eq 'cover')
}
finally {
    Remove-Item Env:LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    Remove-Item Env:\LUMIDOCK_PREVIEW_ITEM, Env:\LUMIDOCK_PREVIEW_PEEK -ErrorAction SilentlyContinue
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Stop-Process -Name lumidock -Force; Start-Sleep -Seconds 2 }
    # Whatever happened: no peek left behind, taskbar back.
    Start-Process $exe -ArgumentList '--restore-taskbar' -Wait
    [IO.File]::WriteAllBytes($configFile, $savedConfig)
    Restore-Settings
    if ($cover) { $cover.Close() }
    if ($target) { $target.Close() }
}

'--- warnings and errors logged during the run'
Get-NewLog | Where-Object { $_ -match ' (ERROR|WARN) ' }
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
