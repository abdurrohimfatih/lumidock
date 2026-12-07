# Downloads: the icon of a pinned Downloads folder gets a blue dot while a download is under way
# (a half-written file such as `x.zip.crdownload`) and a green one when it has finished; with
# `badges = false` it gets none.
# It runs lumidock on a configuration of its own (APPDATA and LOCALAPPDATA point to a temporary
# folder), and names a temporary folder as the Downloads folder (LUMIDOCK_DOWNLOADS_DIR), so
# nothing is written to the real one. It reads the pixels of the Dock; it does not move the
# pointer or type.
#   .\scripts\build.ps1; .\scripts\e2e-downloads.ps1
$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'

Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type -ReferencedAssemblies System.Drawing @'
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
public static class Dl {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
    public static bool Up(string c) { var h = FindWindow(c, null); return h != IntPtr.Zero && IsWindowVisible(h); }
    public static int[] RectOf(string c) { Rect r; GetWindowRect(FindWindow(c, null), out r); return new[] { r.L, r.T, r.R, r.B }; }
    // How many pixels of the area are close to this colour.
    public static int Near(int x, int y, int w, int h, int cr, int cg, int cb) {
        using (var bmp = new Bitmap(w, h))
        {
            using (var g = Graphics.FromImage(bmp)) g.CopyFromScreen(x, y, 0, 0, bmp.Size);
            var d = bmp.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
            var bytes = new byte[d.Stride * h];
            Marshal.Copy(d.Scan0, bytes, 0, bytes.Length);
            bmp.UnlockBits(d);
            int n = 0;
            for (int row = 0; row < h; row++)
                for (int col = 0; col < w; col++) {
                    int i = row * d.Stride + col * 4;
                    if (Math.Abs(bytes[i + 2] - cr) < 14 && Math.Abs(bytes[i + 1] - cg) < 14 && Math.Abs(bytes[i] - cb) < 14) n++;
                }
            return n;
        }
    }
}
'@
[void][Dl]::SetProcessDPIAware()

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
function Wait-Pumping([double]$seconds) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 20 }
}
function Wait-For([scriptblock]$condition, [int]$seconds = 5) {
    for ($i = 0; $i -lt $seconds * 5; $i++) {
        if (& $condition) { return $true }
        Wait-Pumping 0.2
    }
    [bool](& $condition)
}
function Get-Dots([int]$r, [int]$g, [int]$b) {
    $dock = [Dl]::RectOf('Lumidock.Dock')
    [Dl]::Near($dock[0], $dock[1], $dock[2] - $dock[0], $dock[3] - $dock[1], $r, $g, $b)
}
function Get-Blue { Get-Dots 10 132 255 }
function Get-Green { Get-Dots 48 209 88 }

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }

$root = Join-Path $env:TEMP "lumidock-e2e-downloads-$PID"
$downloads = Join-Path $root 'Downloads'
$savedAppData = $env:APPDATA; $savedLocal = $env:LOCALAPPDATA
New-Item -ItemType Directory -Force "$root\appdata\lumidock", "$root\local", $downloads | Out-Null
Set-Content "$root\appdata\lumidock\dock.toml" @"
[[item]]
kind = "folder"
name = "Downloads"
path = '$downloads'
"@
function Set-Config([string]$extra) { "[dock]`nauto_hide = `"never`"`n$extra`n" | Set-Content "$root\appdata\lumidock\config.toml" }
Set-Config ''

$env:APPDATA = "$root\appdata"; $env:LOCALAPPDATA = "$root\local"
$env:LUMIDOCK_DOWNLOADS_DIR = $downloads
# Never load the hook DLL into the programs of whoever runs this.
$env:LUMIDOCK_HOOK_ONLY = '0'
function Stop-Lumidock { Start-Process $exe -ArgumentList '--quit' -Wait; Wait-Pumping 1.5 }
try {
    Start-Process $exe
    if (-not (Wait-For { [Dl]::Up('Lumidock.Dock') } 10)) { throw 'the Dock did not come up' }
    Wait-Pumping 2
    $blue = Get-Blue; $green = Get-Green

    '1. a download under way gives the folder a blue dot'
    Set-Content "$downloads\setup.zip.crdownload" 'x'
    Assert-That 'the blue dot shows' (Wait-For { (Get-Blue) - $blue -gt 20 } 5)
    Assert-That 'and no green one yet' ((Get-Green) - $green -le 20)

    '2. a finished download gives a green dot'
    Rename-Item "$downloads\setup.zip.crdownload" 'setup.zip'
    Assert-That 'the green dot shows' (Wait-For { (Get-Green) - $green -gt 20 } 5)
    Assert-That 'and the blue one is gone' ((Get-Blue) - $blue -le 20)

    '3. a new download takes the green dot away'
    Set-Content "$downloads\next.iso.part" 'x'
    Assert-That 'blue again, green gone' (Wait-For { (Get-Blue) - $blue -gt 20 -and (Get-Green) - $green -le 20 } 5)
    Remove-Item "$downloads\next.iso.part"

    '4. badges = false: no dot at all'
    Stop-Lumidock
    Remove-Item "$downloads\*" -Force
    Set-Config 'badges = false'
    Start-Process $exe
    if (-not (Wait-For { [Dl]::Up('Lumidock.Dock') } 10)) { throw 'the Dock did not come up the second time' }
    Wait-Pumping 2
    $blue = Get-Blue
    Set-Content "$downloads\again.zip.crdownload" 'x'
    Wait-Pumping 2.5
    Assert-That 'no blue dot' ((Get-Blue) - $blue -le 20)
}
finally {
    Stop-Lumidock
    $env:APPDATA = $savedAppData; $env:LOCALAPPDATA = $savedLocal
    Remove-Item Env:LUMIDOCK_HOOK_ONLY, Env:LUMIDOCK_DOWNLOADS_DIR -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force $root -ErrorAction SilentlyContinue
}
if ($script:failures) { "$($script:failures) failed"; exit 1 }
'all passed'
