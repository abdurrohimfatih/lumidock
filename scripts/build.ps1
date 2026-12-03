# Builds everything into target\release, including the 32-bit hook that animates 32-bit
# programs. Needs once: rustup target add i686-pc-windows-msvc
#   .\scripts\build.ps1
Push-Location (Join-Path $PSScriptRoot '..')
try {
    cargo build --release
    if ($LASTEXITCODE) { throw 'build failed' }
    cargo build --release --target i686-pc-windows-msvc -p hook -p hook-host32
    if ($LASTEXITCODE) { throw '32-bit build failed' }
    $from = 'target\i686-pc-windows-msvc\release'
    Copy-Item "$from\lumidock_hook.dll" 'target\release\lumidock_hook32.dll' -Force -ErrorAction Stop
    # Renamed: a plain `cargo build` must not be able to put a 64-bit one in its place.
    Copy-Item "$from\lumidock-hookhost.exe" 'target\release\lumidock-hook32.exe' -Force -ErrorAction Stop
    # The bundled icon themes go beside the program (without their SVG sources); themes the
    # user has put there stay. Robocopy answers 8 and above only for a failure.
    $themes = 'target\release\themes'
    robocopy 'assets\themes' $themes /E /XD source /XF README.md /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -ge 8) { throw 'copying the themes failed' }
    $global:LASTEXITCODE = 0
    'built target\release\lumidock.exe with 64-bit and 32-bit hooks and the bundled themes'
}
finally {
    Pop-Location
}
