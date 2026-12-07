# SPDX-License-Identifier: Apache-2.0
<#
.SYNOPSIS
Time the built-in gte scorer under several thread policies on a quiet machine.

.DESCRIPTION
Runs `airksvc --verify-workbench-scoring-threads` once per processor-affinity
mask and keeps each JSON report, the processor load observed before it and the
busiest other processes. A mask limits the whole process to the given logical
processors, which approximates a laptop with fewer cores. The diagnostic checks
every policy against the frozen INT8 witness; this script changes no setting.

Each run waits until the mean total processor use over -QuietSeconds of
one-second samples is below -QuietPercent. If the machine does not become quiet within -QuietWaitSeconds
the script stops without measuring.

.EXAMPLE
pwsh -NoProfile -File scripts/workbench-scoring/measure-threads.ps1 `
  -Service target/release-local/airksvc.exe -Out temp/cpu-only/threads `
  -Policies '1x1,1x2,1x4,1x8,2x2,2x4' -Affinity @('all','0xFFFF','0xFF')
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $Service,
    [Parameter(Mandatory)] [string] $Out,
    [string] $Policies = '1x1,1x2,1x4,1x6,1x8,1x16,2x2,2x4,4x1,4x2,1x4s,2x2s',
    [string] $Tokens = '128,256,512',
    [int] $Runs = 10,
    [string[]] $Affinity = @('all'),
    [double] $QuietPercent = 10,
    [int] $QuietSeconds = 60,
    [int] $QuietWaitSeconds = 900
)
$ErrorActionPreference = 'Stop'
$Service = (Resolve-Path -LiteralPath $Service).Path
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$Out = (Resolve-Path -LiteralPath $Out).Path
$logical = [Environment]::ProcessorCount
# A list given as an array, or with spaces, becomes one comma-separated argument.
$Policies = (@($Policies) -split '[ ,]+' | Where-Object { $_ }) -join ','
$Tokens = (@($Tokens) -split '[ ,]+' | Where-Object { $_ }) -join ','

function Get-BusyProcesses {
    # Processor seconds used by each process over a two-second window.
    $before = @{}
    foreach ($process in Get-Process) { $before[$process.Id] = $process.TotalProcessorTime.TotalSeconds }
    Start-Sleep -Seconds 2
    Get-Process | ForEach-Object {
        if ($before.ContainsKey($_.Id)) {
            [pscustomobject]@{
                name = $_.ProcessName; id = $_.Id
                percent_of_machine = [math]::Round(($_.TotalProcessorTime.TotalSeconds - $before[$_.Id]) / 2 / $logical * 100, 2)
            }
        }
    } | Where-Object percent_of_machine -gt 0.2 | Sort-Object percent_of_machine -Descending | Select-Object -First 12
}

function Wait-Quiet {
    # Quiet means the mean of one-second samples over the window is below the
    # limit. Single samples can spike; the largest one is recorded with it.
    $deadline = (Get-Date).AddSeconds($QuietWaitSeconds)
    while ((Get-Date) -lt $deadline) {
        $values = @((Get-Counter '\Processor(_Total)\% Processor Time' -SampleInterval 1 -MaxSamples $QuietSeconds).CounterSamples |
            ForEach-Object { [double] $_.CookedValue })
        $mean = ($values | Measure-Object -Average).Average
        if ($values.Count -ge $QuietSeconds -and $mean -lt $QuietPercent) {
            return [pscustomobject]@{
                seconds = $values.Count
                percent_mean = [math]::Round($mean, 2)
                percent_max = [math]::Round(($values | Measure-Object -Maximum).Maximum, 2)
            }
        }
    }
    return $null
}

foreach ($mask in $Affinity) {
    $name = if ($mask -eq 'all') { 'all' } else { $mask.ToLowerInvariant() }
    $quiet = Wait-Quiet
    $others = @(Get-BusyProcesses)
    if (-not $quiet) {
        [pscustomobject]@{ affinity = $mask; quiet = $false; busy_processes = $others } |
            ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $Out "$name.not-quiet.json")
        throw "Processor use did not stay below $QuietPercent percent for $QuietSeconds seconds; nothing was measured for $mask."
    }
    $report = Join-Path $Out "$name.json"
    $errors = Join-Path $Out "$name.stderr.txt"
    $started = Get-Date
    $process = Start-Process -FilePath $Service -NoNewWindow -PassThru `
        -ArgumentList @('--verify-workbench-scoring-threads', '--policies', $Policies, '--tokens', $Tokens, '--runs', $Runs) `
        -RedirectStandardOutput $report -RedirectStandardError $errors
    if ($mask -ne 'all') { $process.ProcessorAffinity = [IntPtr][Convert]::ToInt64($mask, 16) }
    $process.WaitForExit()
    [pscustomobject]@{
        affinity = $mask
        logical_processors = $logical
        started_utc = $started.ToUniversalTime().ToString('o')
        elapsed_seconds = [math]::Round(((Get-Date) - $started).TotalSeconds, 1)
        exit_code = $process.ExitCode
        quiet_before = $quiet
        busy_processes_before = $others
        service = $Service
        service_sha256 = (Get-FileHash -LiteralPath $Service -Algorithm SHA256).Hash.ToLowerInvariant()
    } | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $Out "$name.load.json")
    if ($process.ExitCode -ne 0) { throw "The thread diagnostic failed for $mask; see $errors." }
}
