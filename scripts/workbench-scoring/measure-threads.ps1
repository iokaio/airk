# SPDX-License-Identifier: Apache-2.0
<#
.SYNOPSIS
Record one native eight-pair scorer measurement per Candle thread count.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $Service,
    [Parameter(Mandatory)] [string] $Out,
    [ValidateRange(1, 64)] [int[]] $Threads = @(4)
)
$ErrorActionPreference = 'Stop'
$image = (Resolve-Path -LiteralPath $Service).Path
$null = New-Item -ItemType Directory -Path $Out
$destination = (Resolve-Path -LiteralPath $Out).Path
foreach ($count in $Threads | Select-Object -Unique) {
    $report = Join-Path $destination "threads-$count.json"
    $errors = Join-Path $destination "threads-$count.stderr"
    $process = Start-Process -FilePath $image -ArgumentList '--verify-workbench-scoring-threads' `
        -Environment @{RAYON_NUM_THREADS = "$count"; CANDLE_NUM_THREADS = "$count"} `
        -WindowStyle Hidden -PassThru -Wait -RedirectStandardOutput $report -RedirectStandardError $errors
    if ($process.ExitCode -ne 0) { throw "Scorer measurement failed for $count threads. See $errors." }
    $receipt = Get-Content -LiteralPath $report -Raw | ConvertFrom-Json
    if ($receipt.timing.pairs -ne 8 -or $receipt.timing.candle_pool_threads -ne $count) {
        throw "Unexpected native measurement in $report."
    }
}
