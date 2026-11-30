# Screenshots the dock over a plain backdrop of our own, so nothing else on the
# desktop ends up in the picture. Starts and stops im-dock.
#   .\scripts\screenshot.ps1 -Out dock.png
#   .\scripts\screenshot.ps1 -Out magnified.png -Pointer -150
param(
    [Parameter(Mandatory)][string]$Out,
    # Magnify as if the pointer were this many logical pixels from the centre.
    [Nullable[int]]$Pointer,
    [int]$Height = 220,
    [switch]$Light
)
$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot '..\target\release\im-dock.exe'
if (Get-Process im-dock -ErrorAction SilentlyContinue) { throw 'im-dock is already running' }

Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Win {
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point p);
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
$backdrop.SetBounds(0, $screen.Height - $Height, $screen.Width, $Height)
$backdrop.add_Paint({
    param($form, $e)
    $area = $form.ClientRectangle
    $from, $to = if ($Light) { 'LightSkyBlue', 'PeachPuff' } else { 'MidnightBlue', 'DarkMagenta' }
    $brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush($area, [System.Drawing.Color]::$from, [System.Drawing.Color]::$to, 0.0)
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
    if ($null -ne $Pointer) { $env:IMDOCK_PREVIEW_POINTER = "$Pointer" }
    Start-Process $exe
    Wait-Pumping 4000

    $bitmap = New-Object System.Drawing.Bitmap $screen.Width, $Height
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen(0, $screen.Height - $Height, 0, 0, $bitmap.Size)
    $bitmap.Save($Out)
    $graphics.Dispose(); $bitmap.Dispose()

    # Which window takes the mouse where: the dock only where it draws something.
    $middle = [int]($screen.Width / 2)
    "window at dock centre:    $([Win]::ClassAt($middle, $screen.Height - 40))"
    "window high above dock:   $([Win]::ClassAt($middle, $screen.Height - $Height + 5))"
    "window at bottom corner:  $([Win]::ClassAt(20, $screen.Height - 20))"
}
finally {
    Remove-Item Env:\IMDOCK_PREVIEW_POINTER -ErrorAction SilentlyContinue
    Start-Process $exe -ArgumentList '--quit' -Wait
    Wait-Pumping 1500
    $backdrop.Close()
}
"saved $Out"
