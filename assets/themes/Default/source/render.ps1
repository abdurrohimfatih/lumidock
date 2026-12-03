# Draws source\*.svg into ..\icons\*.png (512 px, transparent) with Edge or Chrome, which
# must be installed. Run it after changing an SVG, and commit the pictures with it.
#   .\assets\themes\Default\source\render.ps1
$ErrorActionPreference = 'Stop'
$source = $PSScriptRoot
$icons = Join-Path $source '..\icons'
$browser = @(
    "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe",
    "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe",
    "$env:ProgramFiles\Google\Chrome\Application\chrome.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $browser) { throw 'Edge or Chrome is needed to draw the pictures' }
New-Item -ItemType Directory -Force $icons | Out-Null
$userData = Join-Path ([IO.Path]::GetTempPath()) 'lumidock-render'

foreach ($svg in Get-ChildItem $source -Filter *.svg) {
    $png = Join-Path $icons ($svg.BaseName + '.png')
    Remove-Item $png -ErrorAction SilentlyContinue
    & $browser --headless --disable-gpu --hide-scrollbars --no-first-run "--user-data-dir=$userData" `
        --default-background-color=00000000 --window-size=512,512 "--screenshot=$png" `
        ([Uri]$svg.FullName).AbsoluteUri | Out-Null
    # The browser may exit before the picture is written.
    for ($i = 0; $i -lt 100 -and -not (Test-Path $png); $i++) { Start-Sleep -Milliseconds 100 }
    if (-not (Test-Path $png)) { throw "no picture for $($svg.Name)" }
    Start-Sleep -Milliseconds 300
    "  $($svg.BaseName).png"
}

# The terminal's picture stands for the other shells too.
foreach ($name in 'cmd', 'powershell', 'pwsh') {
    Copy-Item (Join-Path $icons 'windowsterminal.png') (Join-Path $icons "$name.png") -Force
}
