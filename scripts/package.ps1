# Zips what Lumidock needs at run time from target\release into dist\. Run build.ps1 first.
#   .\scripts\package.ps1              # version from Cargo.toml
#   .\scripts\package.ps1 -Version 0.1.0
param([string]$Version)
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    if (-not $Version) {
        $line = Select-String -Path 'Cargo.toml' -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
        if (-not $line) { throw 'no version in Cargo.toml' }
        $Version = $line.Matches[0].Groups[1].Value
    }
    $rel = 'target\release'
    $files = 'lumidock.exe', 'lumidock_hook.dll', 'lumidock_hook32.dll', 'lumidock-hook32.exe'
    foreach ($f in $files) {
        if (-not (Test-Path "$rel\$f")) { throw "$rel\$f is missing; run scripts\build.ps1 first" }
    }
    if (-not (Test-Path "$rel\themes")) { throw "$rel\themes is missing; run scripts\build.ps1 first" }

    $name = "lumidock-v$Version-win64"
    $stage = Join-Path 'dist' $name
    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
    New-Item -ItemType Directory -Path $stage -Force | Out-Null
    foreach ($f in $files) { Copy-Item "$rel\$f" $stage }
    Copy-Item "$rel\themes" $stage -Recurse
    Copy-Item 'README.md', 'LICENSE' $stage

    $zip = "dist\$name.zip"
    if (Test-Path $zip) { Remove-Item $zip -Force }
    Compress-Archive -Path $stage -DestinationPath $zip
    Remove-Item $stage -Recurse -Force
    $zip
}
finally {
    Pop-Location
}
