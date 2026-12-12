# SPDX-License-Identifier: Apache-2.0
# Run from the evaluator's PowerShell 7 session with the verified embedded model cache set.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ExpectedSid,
    [string]$TargetDirectory = $env:CARGO_TARGET_DIR,
    [string]$Repositories = $env:AIRK_BEARING_REPOSITORIES,
    [string[]]$HeldOutCases,
    [string[]]$Expectations,
    [string]$Select = $env:AIRK_BEARING_SELECT
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
. (Join-Path $PSScriptRoot 'assert-human-execution.ps1')
$identity = Assert-AirkHumanExecution -ExpectedSid $ExpectedSid

$checkout = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
if (-not $TargetDirectory -or -not (Test-Path -LiteralPath $TargetDirectory -PathType Container)) {
    throw 'Choose an existing Cargo target outside the checkout.'
}
$target = (Get-Item -LiteralPath $TargetDirectory).FullName
if ($target -eq $checkout -or $target.StartsWith($checkout + '\', [StringComparison]::OrdinalIgnoreCase)) {
    throw 'The Cargo target must be outside the checkout.'
}
if (-not $Repositories -or -not (Test-Path -LiteralPath $Repositories -PathType Container)) {
    throw 'Choose the parent directory containing the evaluation repositories.'
}
$repositoryRoot = (Get-Item -LiteralPath $Repositories).FullName
if (-not $env:CARGO_HOME -or -not (Test-Path -LiteralPath $env:CARGO_HOME -PathType Container)) {
    throw 'Set CARGO_HOME to an existing, populated cache inside the Cargo target.'
}
$cargoHome = (Get-Item -LiteralPath $env:CARGO_HOME).FullName
function Assert-TargetOutput([string]$Path) {
    Assert-AirkOutputPathObservation -Path $Path -Root $target -Identity $identity | Out-Null
}
Assert-TargetOutput $cargoHome
Assert-TargetOutput (Join-Path $cargoHome '.global-cache')
foreach ($directory in 'debug', 'nextest', 'cargo-timings') {
    Assert-TargetOutput (Join-Path $target $directory)
}
$temp = Join-Path $target 'bearing-grade-tmp'
Assert-TargetOutput $temp
if (-not (Test-Path -LiteralPath $temp)) { New-Item -ItemType Directory -Path $temp | Out-Null }
Assert-TargetOutput $temp

function Join-Inputs([string[]]$Files) {
    $paths = foreach ($file in $Files) {
        $path = [IO.Path]::GetFullPath($file, (Get-Location).ProviderPath)
        if ($path.Contains([IO.Path]::PathSeparator)) { throw 'A file path contains the path-list separator.' }
        $path
    }
    return ($paths -join [IO.Path]::PathSeparator)
}

$heldOut = if ($HeldOutCases.Count -gt 0) { Join-Inputs $HeldOutCases } else { $env:AIRK_BEARING_HELDOUT_CASES }
$labels = if ($Expectations.Count -gt 0) { Join-Inputs $Expectations } else { $env:AIRK_BEARING_EXPECTATIONS }
if (-not $labels) { throw 'Pass external expectation files or set AIRK_BEARING_EXPECTATIONS.' }

$environment = @{
    CARGO_TARGET_DIR = $target
    CARGO_HOME = $cargoHome
    CARGO_NET_OFFLINE = 'true'
    TEMP = $temp
    TMP = $temp
    TMPDIR = $temp
    AIRK_BEARING_GRADE = '1'
    AIRK_BEARING_REPOSITORIES = $repositoryRoot
    AIRK_BEARING_HELDOUT_CASES = $heldOut
    AIRK_BEARING_EXPECTATIONS = $labels
    AIRK_BEARING_SELECT = $Select
    AIRK_BEARING_INTERNAL_PRIVATE_REPLAY = $null
}
$previous = @{}
foreach ($key in $environment.Keys) {
    $previous[$key] = [Environment]::GetEnvironmentVariable($key)
    $value = $environment[$key]
    [Environment]::SetEnvironmentVariable($key, $(if ($value) { $value } else { $null }))
}
Push-Location -LiteralPath $checkout
try {
    # Keep only the runner's machine report. Build output and test stderr
    # are never relayed or written to a transcript by the evaluator.
    $prefix = 'BEARING_GRADE_REPORT '
    $reports = @(& cargo nextest run --profile ci -p airk-cli --no-default-features --features local-inference --locked --timings --test bearing_replay -E 'test(=bearing_replay)' --no-capture 2>&1 | ForEach-Object {
        if ($_ -is [string] -and $_.StartsWith($prefix, [StringComparison]::Ordinal)) {
            $_.Substring($prefix.Length)
        }
    })
    $code = $LASTEXITCODE
} finally {
    Pop-Location
    foreach ($key in $previous.Keys) {
        [Environment]::SetEnvironmentVariable($key, $previous[$key])
    }
}
if ($reports.Count -ne 1) {
    throw "Native replay did not return a complete grade report (exit $code). Check the native preflight and input schemas."
}
try {
    $report = ConvertFrom-Json -InputObject $reports[0] -AsHashtable
} catch {
    throw 'Native replay returned an invalid grade report.'
}
if ($report.schema -ne 'airk.bearing.grade/1' -or $report.cases.Count -eq 0) {
    throw 'Native replay returned an invalid grade report.'
}
$failed = @($report.cases | Where-Object status -eq 'fail').Count -gt 0
if (($code -ne 0) -ne $failed -or $code -notin @(0, 100)) {
    throw "Native replay did not finish grading (exit $code)."
}
$name = 'bearing-grade-' + [Guid]::NewGuid().ToString('N') + '.json'
$destination = Join-Path $target $name
Assert-TargetOutput $destination
[IO.File]::WriteAllText($destination, ($report | ConvertTo-Json -Depth 8) + [Environment]::NewLine)
Assert-TargetOutput $destination
Write-Output $destination
if ($failed) { exit 1 }
