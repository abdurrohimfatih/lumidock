# Dot-sourced by tests that overwrite the settings. The originals are kept on disk, not
# just in memory: a test that is interrupted (closed window, Ctrl+C, a pipe that stops
# reading) never reaches its clean-up, and the next test run puts the originals back.
$script:settingsFiles = 'config.toml', 'dock.toml' |
    ForEach-Object { Join-Path $env:APPDATA "lumidock\$_" }

# Puts back what the last backup holds, and removes the backup.
function Restore-Settings {
    foreach ($file in $script:settingsFiles) {
        $backup = "$file.before-test"
        if (Test-Path -LiteralPath $backup) {
            Move-Item -LiteralPath $backup -Destination $file -Force
        }
    }
}

# Left over from an interrupted run: those are the real settings.
Restore-Settings
foreach ($file in $script:settingsFiles) {
    if (Test-Path -LiteralPath $file) {
        Copy-Item -LiteralPath $file -Destination "$file.before-test" -Force
    }
}
