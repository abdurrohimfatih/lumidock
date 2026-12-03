# Screenshots the dock over a plain backdrop of our own, so nothing else on the
# desktop ends up in the picture. Starts and stops lumidock.
#   .\scripts\screenshot.ps1 -Out dock.png
#   .\scripts\screenshot.ps1 -Out magnified.png -Pointer -150
param(
    [Parameter(Mandatory)][string]$Out,
    # Magnify as if the pointer were this many logical pixels from the centre.
    [Nullable[int]]$Pointer,
    [int]$Height = 220,
    [switch]$Light,
    # Capture the top of the screen (menu bar) instead of the bottom (dock).
    [switch]$Top,
    # Open the menu of the bar segment at this screen x (physical pixels).
    [Nullable[int]]$MenuAt,
    # Click a status icon by name (Controls, Network, Volume, Battery, Bluetooth).
    # Names of networks and devices are replaced while this is used.
    [string]$Status,
    # Open Launchpad (application names replaced).
    [switch]$Launchpad,
    # Open a test window and show its preview above the dock.
    [switch]$Preview,
    # Minimize the test window before previewing it.
    [switch]$Minimized
    ,
    # Show the restart, shutdown or sign-out question in the middle of the screen
    # (restart, shutdown, signout). Nothing is ever confirmed.
    [string]$Dialog
)
$ErrorActionPreference = 'Stop'
# Tests never load the hook DLL into the programs of whoever runs them.
$env:LUMIDOCK_HOOK_ONLY = '0'
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'
if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running' }

Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Win {
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point p);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    public static string ClassAt(int x, int y) {
        var p = new Point(); p.X = x; p.Y = y; var s = new StringBuilder(128);
        GetClassName(WindowFromPoint(p), s, 128); return s.ToString();
    }
}
"@
[void][Win]::SetProcessDPIAware()
$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds

$backdrop = New-Object System.Windows.Forms.Form
$backdrop.FormBorderStyle = 'None'
$backdrop.StartPosition = 'Manual'
$backdrop.ShowInTaskbar = $false
$backdrop.TopMost = $true
$centre = $null
if ($Dialog) { $Height = $screen.Height; $centre = New-Object System.Drawing.Rectangle ([int]($screen.Width / 2 - 260)), ([int]($screen.Height / 2 - 250)), 520, 440 }
$from = if ($Top) { 0 } else { $screen.Height - $Height }
$backdrop.SetBounds(0, $from, $screen.Width, $Height)
$backdrop.add_Paint({
    param($form, $e)
    $area = $form.ClientRectangle
    $first, $second = if ($Light) { 'LightSkyBlue', 'PeachPuff' } else { 'MidnightBlue', 'DarkMagenta' }
    $brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush($area, [System.Drawing.Color]::$first, [System.Drawing.Color]::$second, 0.0)
    $e.Graphics.FillRectangle($brush, $area)
    for ($x = 0; $x -lt $area.Width; $x += 90) { $e.Graphics.FillRectangle([System.Drawing.Brushes]::Goldenrod, $x, 0, 24, $area.Height) }
    $brush.Dispose()
})

function Wait-Pumping([int]$milliseconds) {
    $end = (Get-Date).AddMilliseconds($milliseconds)
    while ((Get-Date) -lt $end) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 20 }
}

try {
    $backdrop.Show()
    Wait-Pumping 500
    if ($null -ne $Pointer) { $env:LUMIDOCK_PREVIEW_POINTER = "$Pointer" }
    if ($Status -or $Launchpad) { $env:LUMIDOCK_REDACT = '1' }
    if ($Dialog) { $env:LUMIDOCK_PREVIEW_DIALOG = $Dialog }
    if ($Preview) {
        # Our own window, listed by the taskbar, is what gets previewed: nothing of the user's.
        $sample = New-Object System.Windows.Forms.Form
        $sample.Text = 'lumidock test window'
        $sample.StartPosition = 'Manual'
        $sample.SetBounds(80, 80, 640, 400)
        $sample.BackColor = [System.Drawing.Color]::SeaGreen
        $label = New-Object System.Windows.Forms.Label
        $label.Text = 'Jendela uji lumidock'
        $label.Font = New-Object System.Drawing.Font('Segoe UI', 28)
        $label.ForeColor = [System.Drawing.Color]::White
        $label.AutoSize = $true
        $label.Location = New-Object System.Drawing.Point(60, 140)
        $sample.Controls.Add($label)
        $sample.Show()
        Wait-Pumping 800
        if ($Minimized) { $sample.WindowState = 'Minimized'; Wait-Pumping 800 }
        $env:LUMIDOCK_PREVIEW_ITEM = 'PowerShell'
    }
    Start-Process $exe
    Wait-Pumping 4000
    if ($Launchpad) {
        Start-Process $exe -ArgumentList '--launchpad' -Wait
        Wait-Pumping 6000
    }
    if ($Preview) {
        $log = Get-Content (Join-Path $env:LOCALAPPDATA 'lumidock\lumidock.log') | Where-Object { $_ -match 'previewing an item with' } | Select-Object -Last 1
        # More than our test window would mean someone's own console is in the preview.
        if ($log -notmatch 'with 1 window') { throw "not capturing: the preview holds more than the test window ($log)" }
    }
    if ($null -ne $MenuAt) {
        $bar = [Win]::FindWindow('Lumidock.MenuBar', [NullString]::Value)
        [void][Win]::PostMessage($bar, 0x202, [IntPtr]::Zero, [IntPtr]((17 -shl 16) -bor $MenuAt))
        Wait-Pumping 1200
    }

    if ($Status) {
        $log = Get-Content (Join-Path $env:LOCALAPPDATA 'lumidock\lumidock.log') | Where-Object { $_ -match 'menu bar: ' } | Select-Object -Last 1
        if ($log -notmatch "$Status@(\d+)") { throw "no $Status icon on the bar" }
        $bar = [Win]::FindWindow('Lumidock.MenuBar', [NullString]::Value)
        [void][Win]::PostMessage($bar, 0x202, [IntPtr]::Zero, [IntPtr]((17 -shl 16) -bor [int]$Matches[1]))
        # Networks and devices take a few seconds to list.
        Wait-Pumping 6000
    }

    $bitmap = New-Object System.Drawing.Bitmap $screen.Width, $Height
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen(0, $from, 0, 0, $bitmap.Size)
    if ($centre) {
        $cropped = $bitmap.Clone($centre, $bitmap.PixelFormat)
        $bitmap.Dispose(); $bitmap = $cropped
    }
    $bitmap.Save($Out)
    $graphics.Dispose(); $bitmap.Dispose()

    # Which window takes the mouse where: the dock only where it draws something.
    $middle = [int]($screen.Width / 2)
    "window at dock centre:    $([Win]::ClassAt($middle, $screen.Height - 40))"
    "window high above dock:   $([Win]::ClassAt($middle, $screen.Height - $Height + 5))"
    "window at bottom corner:  $([Win]::ClassAt(20, $screen.Height - 20))"
}
finally {
    Remove-Item Env:LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    Remove-Item Env:\LUMIDOCK_PREVIEW_POINTER, Env:\LUMIDOCK_PREVIEW_ITEM -ErrorAction SilentlyContinue
    Start-Process $exe -ArgumentList '--quit' -Wait
    Wait-Pumping 1500
    if ($sample) { $sample.Close() }
    $backdrop.Close()
}
"saved $Out"
