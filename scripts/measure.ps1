# Memory, handles, threads and idle CPU of running processes.
#   .\scripts\measure.ps1                      # lumidock
#   .\scripts\measure.ps1 -Name explorer       # any other process, for comparison
param(
    [string[]]$Name = @('lumidock'),
    [int]$Seconds = 10
)

$processes = Get-Process -Name $Name -ErrorAction SilentlyContinue
if (-not $processes) { Write-Output "not running: $($Name -join ', ')"; exit 1 }

$cores = [Environment]::ProcessorCount
$before = @{}
foreach ($p in $processes) { $before[$p.Id] = $p.TotalProcessorTime.TotalMilliseconds }
Start-Sleep -Seconds $Seconds

$rows = foreach ($p in $processes) {
    $p.Refresh()
    if ($p.HasExited) { continue }
    $used = $p.TotalProcessorTime.TotalMilliseconds - $before[$p.Id]
    [pscustomobject]@{
        Name         = $p.ProcessName
        Id           = $p.Id
        'Private MB' = [math]::Round($p.PrivateMemorySize64 / 1MB, 1)
        'WS MB'      = [math]::Round($p.WorkingSet64 / 1MB, 1)
        Handles      = $p.HandleCount
        Threads      = $p.Threads.Count
        'CPU %'      = [math]::Round(100 * $used / ($Seconds * 1000 * $cores), 3)
    }
}
$rows | Format-Table -AutoSize
"total private: {0} MB" -f ($rows | Measure-Object 'Private MB' -Sum).Sum
