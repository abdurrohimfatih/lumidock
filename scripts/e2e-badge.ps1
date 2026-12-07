# Badges: a window that flashes to ask for attention gets a red dot on its Dock icon, and the dot
# goes when the window comes to the front; the icon hops for a few seconds when it asks. With `badges = false` there is no dot.
# It runs lumidock on a configuration of its own (APPDATA and LOCALAPPDATA point to a temporary
# folder), so config.toml and dock.toml are not touched. It opens two windows of its own and
# looks at the pixels of the Dock; it does not move the pointer or type.
#   .\scripts\build.ps1; .\scripts\e2e-badge.ps1
$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'

Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type -ReferencedAssemblies System.Drawing @'
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
public static class Bd {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] public struct Flash { public uint Size; public IntPtr Hwnd; public uint Flags; public uint Count; public uint Timeout; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] static extern bool FlashWindowEx(ref Flash f);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    public static bool Up(string c) { var h = FindWindow(c, null); return h != IntPtr.Zero && IsWindowVisible(h); }
    public static int[] RectOf(string c) { Rect r; GetWindowRect(FindWindow(c, null), out r); return new[] { r.L, r.T, r.R, r.B }; }
    // FLASHW_ALL | FLASHW_TIMERNOFG: until the window is in front.
    public static void FlashUntilSeen(IntPtr h) { var f = new Flash(); f.Size = (uint)Marshal.SizeOf(f); f.Hwnd = h; f.Flags = 3 | 12; FlashWindowEx(ref f); }
    // Windows only lets the program in front hand the front on; a tap on Alt makes this one that.
    public static void ToFront(IntPtr h) {
        keybd_event(0x12, 0, 0, UIntPtr.Zero); keybd_event(0x12, 0, 2, UIntPtr.Zero);
        SetForegroundWindow(h);
    }
    // The highest row of the area that has the red of the badge, or -1.
    public static int RedTop(int x, int y, int w, int h) {
        using (var bmp = new Bitmap(w, h))
        {
            using (var g = Graphics.FromImage(bmp)) g.CopyFromScreen(x, y, 0, 0, bmp.Size);
            var d = bmp.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
            var bytes = new byte[d.Stride * h];
            Marshal.Copy(d.Scan0, bytes, 0, bytes.Length);
            bmp.UnlockBits(d);
            for (int row = 0; row < h; row++)
                for (int col = 0; col < w; col++) {
                    int i = row * d.Stride + col * 4;
                    int b = bytes[i], gr = bytes[i + 1], r = bytes[i + 2];
                    if (r > 235 && gr > 35 && gr < 85 && b > 25 && b < 75) return row;
                }
            return -1;
        }
    }
    // How many pixels of the area are the red of the badge.
    public static int Reds(int x, int y, int w, int h) {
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
                    int b = bytes[i], gr = bytes[i + 1], r = bytes[i + 2];
                    if (r > 235 && gr > 35 && gr < 85 && b > 25 && b < 75) n++;
                }
            return n;
        }
    }
}
'@
[void][Bd]::SetProcessDPIAware()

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
function New-TestWindow([string]$title, [int]$x) {
    $form = New-Object System.Windows.Forms.Form
    $form.Text = $title
    $form.StartPosition = 'Manual'
    $form.SetBounds($x, 120, 360, 240)
    $form.Show()
    $form
}
# The red the Dock shows now, in the whole of the Dock window.
function Get-Reds {
    $dock = [Bd]::RectOf('Lumidock.Dock')
    [Bd]::Reds($dock[0], $dock[1], $dock[2] - $dock[0], $dock[3] - $dock[1])
}

# How high the red dot sits now in the Dock window: it hops while an app asks for attention.
function Get-RedTop {
    $dock = [Bd]::RectOf('Lumidock.Dock')
    [Bd]::RedTop($dock[0], $dock[1], $dock[2] - $dock[0], $dock[3] - $dock[1])
}

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }

$root = Join-Path $env:TEMP "lumidock-e2e-badge-$PID"
$savedAppData = $env:APPDATA; $savedLocal = $env:LOCALAPPDATA
New-Item -ItemType Directory -Force "$root\appdata\lumidock", "$root\local" | Out-Null
"[dock]`nauto_hide = `"never`"`n" | Set-Content "$root\appdata\lumidock\config.toml"
Set-Content "$root\appdata\lumidock\dock.toml" ''

$env:APPDATA = "$root\appdata"; $env:LOCALAPPDATA = "$root\local"
# Never load the hook DLL into the programs of whoever runs this.
$env:LUMIDOCK_HOOK_ONLY = '0'
$a = $null; $b = $null
function Stop-Lumidock { Start-Process $exe -ArgumentList '--quit' -Wait; Wait-Pumping 1.5 }
try {
    Start-Process $exe
    if (-not (Wait-For { [Bd]::Up('Lumidock.Dock') } 10)) { throw 'the Dock did not come up' }
    $a = New-TestWindow 'lumidock badge test A' 80
    $b = New-TestWindow 'lumidock badge test B' 520
    Wait-Pumping 2
    [Bd]::ToFront($b.Handle)
    Wait-Pumping 1
    $base = Get-Reds

    '1. a window that flashes gets a red dot'
    [Bd]::FlashUntilSeen($a.Handle)
    Assert-That 'the dot shows' (Wait-For { (Get-Reds) - $base -gt 20 } 4)
    $tops = @(); for ($i = 0; $i -lt 24; $i++) { $tops += Get-RedTop; Wait-Pumping 0.1 }
    $seen = $tops | Where-Object { $_ -ge 0 }
    Assert-That 'the icon hops while it asks' (($seen | Measure-Object -Maximum -Minimum | ForEach-Object { $_.Maximum - $_.Minimum }) -ge 8)
    Wait-Pumping 2
    $still = @(); for ($i = 0; $i -lt 6; $i++) { $still += Get-RedTop; Wait-Pumping 0.15 }
    Assert-That 'it stops hopping and the dot stays' (($still | Select-Object -Unique).Count -eq 1 -and $still[0] -ge 0)

    '2. the dot goes when the window comes to the front'
    [Bd]::ToFront($a.Handle)
    Assert-That 'the window is in front' (Wait-For { [Bd]::GetForegroundWindow() -eq $a.Handle } 3)
    Assert-That 'the dot is gone' (Wait-For { (Get-Reds) - $base -le 20 } 4)

    '3. the window in front asks for nothing'
    [Bd]::FlashUntilSeen($a.Handle)
    Wait-Pumping 1.5
    Assert-That 'no dot for the window being looked at' ((Get-Reds) - $base -le 20)

    '4. a window that is closed takes its dot with it'
    [Bd]::ToFront($b.Handle)
    Wait-Pumping 1
    [Bd]::FlashUntilSeen($a.Handle)
    Assert-That 'the dot shows again' (Wait-For { (Get-Reds) - $base -gt 20 } 4)
    $a.Close(); $a = $null
    Assert-That 'the dot is gone with the window' (Wait-For { (Get-Reds) - $base -le 20 } 4)

    '5. badges = false: no dot'
    $b.Close(); $b = $null
    Stop-Lumidock
    "[dock]`nauto_hide = `"never`"`nbadges = false`n" | Set-Content "$root\appdata\lumidock\config.toml"
    Start-Process $exe
    if (-not (Wait-For { [Bd]::Up('Lumidock.Dock') } 10)) { throw 'the Dock did not come up the second time' }
    $a = New-TestWindow 'lumidock badge test A' 80
    $b = New-TestWindow 'lumidock badge test B' 520
    Wait-Pumping 2
    [Bd]::ToFront($b.Handle)
    Wait-Pumping 1
    $base = Get-Reds
    [Bd]::FlashUntilSeen($a.Handle)
    Wait-Pumping 2
    Assert-That 'a flashing window gets no dot' ((Get-Reds) - $base -le 20)
}
finally {
    Stop-Lumidock
    foreach ($f in $a, $b) { if ($f) { $f.Close() } }
    $env:APPDATA = $savedAppData; $env:LOCALAPPDATA = $savedLocal
    Remove-Item Env:LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force $root -ErrorAction SilentlyContinue
}
if ($script:failures) { "$($script:failures) failed"; exit 1 }
'all passed'
