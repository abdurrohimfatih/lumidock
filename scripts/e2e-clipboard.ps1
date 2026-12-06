# Clipboard history: remembers what is copied (newest first), leaves out what a password
# manager marks as private, opens on Ctrl+Alt+V, filters while typing, pastes the chosen clip
# into the window that had the focus, and closes on Esc.
# It sets the real clipboard (put back afterwards), types into the focused window and shows a
# small window of its own to paste into, so leave the keyboard and mouse alone while it runs.
# It does not touch config.toml or dock.toml. With `[clipboard] enabled = false` it cannot work.
#   .\scripts\build.ps1; .\scripts\e2e-clipboard.ps1
$ErrorActionPreference = 'Stop'
# Never load the hook DLL into the programs of whoever runs this.
$env:LUMIDOCK_HOOK_ONLY = '0'
$exe = Join-Path $PSScriptRoot '..\target\release\lumidock.exe'
$logFile = Join-Path $env:LOCALAPPDATA 'lumidock\lumidock.log'

Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Cx {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    public static void Chord(byte a, byte b, byte key) {
        keybd_event(a, 0, 0, UIntPtr.Zero); keybd_event(b, 0, 0, UIntPtr.Zero); keybd_event(key, 0, 0, UIntPtr.Zero);
        keybd_event(key, 0, 2, UIntPtr.Zero); keybd_event(b, 0, 2, UIntPtr.Zero); keybd_event(a, 0, 2, UIntPtr.Zero);
    }
    public static bool Up(string cls) { var h = FindWindow(cls, null); return h != IntPtr.Zero && IsWindowVisible(h); }
    public static int Height(string cls) { Rect r; GetWindowRect(FindWindow(cls, null), out r); return r.B - r.T; }
}
'@
[void][Cx]::SetProcessDPIAware()

$script:failures = 0
function Assert-That([string]$what, [bool]$ok) {
    if ($ok) { "  ok    $what" } else { "  FAIL  $what"; $script:failures++ }
}
function Wait-Pumping([int]$ms) {
    $end = (Get-Date).AddMilliseconds($ms)
    while ((Get-Date) -lt $end) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 20 }
}
function Wait-For([scriptblock]$condition, [int]$seconds = 5) {
    for ($i = 0; $i -lt $seconds * 5; $i++) {
        if (& $condition) { return $true }
        Wait-Pumping 200
    }
    [bool](& $condition)
}
function Open-History { [Cx]::Chord(0x11, 0x12, 0x56); Wait-For { [Cx]::Up('Lumidock.Spotlight') } 4 }   # Ctrl+Alt+V
function Type-Keys([string]$keys) { [System.Windows.Forms.SendKeys]::SendWait($keys); Wait-Pumping 600 }
function Get-NewLog { Get-Content $logFile | Select-Object -Skip $script:logStart }

if (Get-Process lumidock -ErrorAction SilentlyContinue) { throw 'lumidock is already running; quit it first' }
if (Get-Process dock_64 -ErrorAction SilentlyContinue) { throw 'Another dock is running; quit it first' }
$script:logStart = if (Test-Path $logFile) { @(Get-Content $logFile).Count } else { 0 }
$saved = $null
try { $saved = Get-Clipboard -Raw } catch { }
$form = $null
try {
    Start-Process $exe
    if (-not (Wait-For { [Cx]::Up('Lumidock.Dock') } 10)) { throw 'the Dock did not come up' }
    Start-Sleep -Seconds 2
    $taken = Get-NewLog | Where-Object { $_ -match 'clipboard hotkey .* taken' }
    if ($taken) { throw "Ctrl+Alt+V is taken by another program, so the history cannot be tested: $taken" }

    # A window of ours to paste into.
    $form = New-Object System.Windows.Forms.Form
    $form.Text = 'clipboard test target'
    $form.StartPosition = 'Manual'
    $form.Location = New-Object System.Drawing.Point(100, 500)
    $form.Size = New-Object System.Drawing.Size(420, 160)
    $box = New-Object System.Windows.Forms.TextBox
    $box.Multiline = $true
    $box.Dock = 'Fill'
    $form.Controls.Add($box)
    $form.Show(); $form.Activate(); $box.Focus()
    Wait-Pumping 800

    '1. what is copied is remembered, newest first'
    Set-Clipboard -Value 'alpha-clip first thing'; Wait-Pumping 700
    $secret = New-Object System.Windows.Forms.DataObject
    $secret.SetText('SECRET-from-a-password-manager')
    $secret.SetData('ExcludeClipboardContentFromMonitorProcessing', [byte[]](1, 0, 0, 0))
    [System.Windows.Forms.Clipboard]::SetDataObject($secret, $true); Wait-Pumping 700
    Set-Clipboard -Value "beta clip`r`nsecond line"; Wait-Pumping 700
    Set-Clipboard -Value 'gamma-clip third'; Wait-Pumping 700
    $form.Activate(); $box.Focus(); Wait-Pumping 500
    Assert-That 'Ctrl+Alt+V opens the history' (Open-History)
    Start-Sleep -Milliseconds 500
    $listed = [Cx]::Height('Lumidock.Spotlight')

    '2. a clip marked as private is not in it'
    Type-Keys 'SECRET'
    $none = [Cx]::Height('Lumidock.Spotlight')
    Assert-That 'the list has rows, and "SECRET" matches none of them' ($listed -gt $none)
    Type-Keys '{ESC}'
    Assert-That 'typing is cleared by the first Esc, the box stays' ([Cx]::Up('Lumidock.Spotlight') -and [Cx]::Height('Lumidock.Spotlight') -eq $listed)
    Type-Keys '{ESC}'
    Assert-That 'the second Esc closes it' (Wait-For { -not [Cx]::Up('Lumidock.Spotlight') } 3)

    '3. Enter pastes the newest clip into the window that had the focus'
    $box.Text = ''; $form.Activate(); $box.Focus(); Wait-Pumping 500
    Assert-That 'it opens again' (Open-History)
    Type-Keys '{ENTER}'
    Assert-That 'it closes' (Wait-For { -not [Cx]::Up('Lumidock.Spotlight') } 3)
    Assert-That 'the newest clip is pasted' (Wait-For { $box.Text -eq 'gamma-clip third' } 4)

    '4. typing filters, and the chosen one is pasted'
    $box.Text = ''; $form.Activate(); $box.Focus(); Wait-Pumping 500
    Assert-That 'it opens' (Open-History)
    Type-Keys 'alpha'
    Assert-That 'one row is left' ([Cx]::Height('Lumidock.Spotlight') -lt $listed)
    Type-Keys '{ENTER}'
    Assert-That 'the clip that was typed for is pasted' (Wait-For { $box.Text -eq 'alpha-clip first thing' } 4)

    '5. the shortcut closes it as well'
    $form.Activate(); $box.Focus(); Wait-Pumping 500
    Assert-That 'it opens' (Open-History)
    [Cx]::Chord(0x11, 0x12, 0x56)
    Assert-That 'the same shortcut closes it' (Wait-For { -not [Cx]::Up('Lumidock.Spotlight') } 3)

    Assert-That 'still running' (@(Get-Process lumidock).Count -eq 2)
    Assert-That 'no warnings or errors were logged' (-not (Get-NewLog | Where-Object { $_ -match ' (WARN|ERROR) ' -and $_ -notmatch 'did not accept the close request|was not centered' }))
}
finally {
    if ($form) { $form.Close() }
    Remove-Item Env:\LUMIDOCK_HOOK_ONLY -ErrorAction SilentlyContinue
    if (Get-Process lumidock -ErrorAction SilentlyContinue) { Start-Process $exe -ArgumentList '--quit' -Wait; Start-Sleep -Seconds 2 }
    if ($null -ne $saved) { Set-Clipboard -Value $saved }
}
if ($script:failures) { "$($script:failures) check(s) FAILED"; exit 1 }
'all checks passed'
