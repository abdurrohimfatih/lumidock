# The dock must stay reachable when a large window of another program is "always on
# top": the pointer at the bottom edge still has to land on the dock. A test window that
# is always on top covers the lower part of the screen for a few seconds.
#   .\scripts\build.ps1; .\scripts\e2e-dockontop.ps1
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/keep-settings.ps1"
# Never load the hook DLL into the programs of whoever runs this.
$env:LUMIDOCK_HOOK_ONLY = '0'
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'
$configFile = Join-Path $env:APPDATA 'lumidock\config.toml'

Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Win {
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point p);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint flags);
    [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int index);
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int command);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
    public static IntPtr At(int x, int y) { var p = new Point(); p.X = x; p.Y = y; return GetAncestor(WindowFromPoint(p), 2); }
}
'@
[void][Win]::SetProcessDPIAware()

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
$width = [Win]::GetSystemMetrics(0)
$height = [Win]::GetSystemMetrics(1)
function Test-DockReachable { [Win]::At([int]($width / 2), $height - 1) -eq [Win]::FindWindow('Lumidock.Dock', [NullString]::Value) }
# A background process may take the foreground right after a key press.
function Set-Front([IntPtr]$window) {
    [Win]::keybd_event(0x11, 0, 0, [IntPtr]::Zero); [void][Win]::SetForegroundWindow($window); [Win]::keybd_event(0x11, 0, 2, [IntPtr]::Zero)
}
# WinForms' own TopMost is ignored for background processes; the style given when the
# window is created is not.
function Start-OnTopWindow([string]$title, [string]$bounds) {
    $code = @"
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing 'using System.Windows.Forms; public class OnTop : Form { protected override CreateParams CreateParams { get { var p = base.CreateParams; p.ExStyle |= 8; return p; } } }'
Add-Type 'using System.Runtime.InteropServices; public static class P { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }'
[void][P]::SetProcessDPIAware()
`$f = New-Object OnTop
`$f.Text = '$title'
`$f.StartPosition = 'Manual'
`$f.FormBorderStyle = 'Sizable'
`$f.SetBounds($bounds)
[System.Windows.Forms.Application]::Run(`$f)
"@
    $process = Start-Process powershell -ArgumentList '-NoProfile', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))) -WindowStyle Hidden -PassThru
    $window = [IntPtr]::Zero
    for ($i = 0; $i -lt 150 -and $window -eq [IntPtr]::Zero; $i++) {
        Start-Sleep -Milliseconds 100
        $window = [Win]::FindWindow([NullString]::Value, $title)
    }
    [void][Win]::ShowWindowAsync($window, 5)
    Start-Sleep -Milliseconds 400
    @{ Process = $process; Window = $window }
}

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$large = $null
$small = $null
try {
    [IO.File]::WriteAllText($configFile, "[dock]`nauto_hide = `"smart`"`n")
    Start-Process $exe
    Start-Sleep -Seconds 4

    'a large window that is always on top'
    $large = Start-OnTopWindow 'lumidock on top' "0, 100, $width, $($height - 100)"
    Assert-That 'it really is always on top' ([bool]([Win]::GetWindowLong($large.Window, -20) -band 8))
    Set-Front $large.Window
    Start-Sleep -Seconds 2
    Assert-That 'it is the active window' ([Win]::GetForegroundWindow() -eq $large.Window)
    Assert-That 'the bottom edge still reaches the dock' (Test-DockReachable)
    Stop-Process -Id $large.Process.Id -Force
    $large = $null
    Start-Sleep -Seconds 1

    'a window that becomes always on top while already active'
    # It pins itself a few seconds after opening, with no other change at all.
    $pin = '$t = New-Object Windows.Forms.Timer; $t.Interval = 5000; $t.add_Tick({ $t.Stop(); [void][P]::SetWindowPos($f.Handle, [IntPtr](-1), 0, 0, 0, 0, 0x13) }); $t.Start();'
    $code = "Add-Type -AssemblyName System.Windows.Forms; Add-Type 'using System; using System.Runtime.InteropServices; public static class P { [DllImport(`"user32.dll`")] public static extern bool SetProcessDPIAware(); [DllImport(`"user32.dll`")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int cx, int cy, uint f); }'; [void][P]::SetProcessDPIAware(); `$f = New-Object Windows.Forms.Form; `$f.Text = 'lumidock pins later'; `$f.StartPosition = 'Manual'; `$f.SetBounds(0, 100, $width, $($height - 100)); $pin [Windows.Forms.Application]::Run(`$f)"
    $process = Start-Process powershell -ArgumentList '-NoProfile', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))) -WindowStyle Hidden -PassThru
    $large = @{ Process = $process; Window = [IntPtr]::Zero }
    for ($i = 0; $i -lt 100 -and $large.Window -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 100; $large.Window = [Win]::FindWindow([NullString]::Value, 'lumidock pins later') }
    [void][Win]::ShowWindowAsync($large.Window, 5)
    Start-Sleep -Milliseconds 500
    Set-Front $large.Window
    Start-Sleep -Seconds 1
    Assert-That 'not on top yet' (-not ([Win]::GetWindowLong($large.Window, -20) -band 8))
    Start-Sleep -Seconds 6
    Assert-That 'now it is' ([bool]([Win]::GetWindowLong($large.Window, -20) -band 8))
    Assert-That 'the bottom edge still reaches the dock' (Test-DockReachable)
    Stop-Process -Id $large.Process.Id -Force
    $large = $null
    Start-Sleep -Seconds 1

    'a small window that is always on top (a gadget) is left in front'
    $small = Start-OnTopWindow 'lumidock gadget' "$([int]($width / 2) - 150), $($height - 200), 300, 200"
    Set-Front $small.Window
    Start-Sleep -Seconds 2
    Assert-That 'the dock does not push itself over it' (-not (Test-DockReachable))
}
finally {
    Remove-Item Env:\LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    if ($large) { Stop-Process -Id $large.Process.Id -Force -ErrorAction SilentlyContinue }
    if ($small) { Stop-Process -Id $small.Process.Id -Force -ErrorAction SilentlyContinue }
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
    Restore-Settings
}
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
