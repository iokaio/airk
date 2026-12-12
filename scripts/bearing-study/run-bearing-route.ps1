# SPDX-License-Identifier: Apache-2.0
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Runtime,
    [Parameter(Mandatory)][string]$Control,
    [Parameter(Mandatory)][string]$Name,
    [Parameter(Mandatory)][ValidateSet('final', 'next-tool', 'parallel', 'background')][string]$Case,
    [switch]$StockRelative
)

$ErrorActionPreference = 'Stop'
if ($Name -cnotmatch '^[a-z0-9-]+$') { throw 'Use a simple lowercase evidence name' }
. (Join-Path $PSScriptRoot '../dev/assert-human-execution.ps1')
$sid = 'S-1-5-21-3678370870-3858642417-826968105-1002'
$identity = Assert-AirkHumanExecution $sid
$root = 'C:/Users/tdotn/orca/workspaces/airk'
$Control = Get-AirkCheckedPath -Path $Control -Root $Runtime
if (-not (Test-Path -LiteralPath $Control -PathType Container)) {
    throw 'The private route control directory must already exist'
}
$evidence = Join-Path $Runtime 'evidence'
$fixture = Join-Path $Runtime 'fixture'
$env:CLAUDE_CONFIG_DIR = Join-Path $Runtime 'claude-home'
$env:TEMP = Join-Path $Runtime 'temp'
$env:TMP = $env:TEMP
$env:CARGO_TARGET_DIR = Join-Path $Runtime 'fixture-target'
$fixtureManifest = Join-Path $fixture 'Cargo.toml'
$env:CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC = '1'
$env:PYTHONDONTWRITEBYTECODE = '1'
$settings = Join-Path $env:CLAUDE_CONFIG_DIR 'settings.json'
$stockSettings = Join-Path $evidence 'stock-settings.json'
$stdout = Join-Path $evidence "$Name.stream.jsonl"
$stderr = Join-Path $evidence "$Name.stderr"
$debug = Join-Path $evidence "$Name.debug"
$reservation = Join-Path $evidence "$Name.admission.json"
$ledgerLock = Join-Path $evidence 'claude-spend.lock'
foreach ($path in @($settings, $stockSettings, $stdout, $stderr, $debug, $reservation, $ledgerLock)) {
    Assert-AirkOutputPathObservation -Path $path -Root $root -Identity $identity | Out-Null
}
$lockedLedger = [IO.File]::Open($ledgerLock, 'OpenOrCreate', 'ReadWrite', 'None')
if ((Get-FileHash -LiteralPath $fixtureManifest).Hash -ne
    (Get-FileHash -LiteralPath (Join-Path $PSScriptRoot 'phase2-fixture/Cargo.toml')).Hash -or
    (Get-FileHash -LiteralPath (Join-Path $fixture 'src/lib.rs')).Hash -ne
    (Get-FileHash -LiteralPath (Join-Path $PSScriptRoot 'phase2-fixture/src/lib.rs')).Hash) {
    throw 'The private crate differs from the maintained fixture'
}
Assert-AirkDirectoryPolicy (Get-Acl -LiteralPath $env:CARGO_TARGET_DIR) $identity
foreach ($path in @($stdout, $stderr, $debug, $reservation)) {
    if (Test-Path -LiteralPath $path) { throw "Evidence already exists at $path" }
}

# Unknown outcomes reserve the whole session cap. Earlier manually captured
# stream receipts also contribute to the ledger.
$spent = 0d
$charged = @{}
foreach ($path in (Get-ChildItem -LiteralPath $evidence -File -Filter '*.stream.jsonl')) {
    $result = Get-Content -LiteralPath $path.FullName -ErrorAction Stop |
        ForEach-Object { $_ | ConvertFrom-Json -AsHashtable } |
        Where-Object { $_.type -eq 'result' } | Select-Object -Last 1
    if ($null -ne $result.total_cost_usd) {
        $spent += [decimal]$result.total_cost_usd
        $charged[$path.Name.Replace('.stream.jsonl', '')] = $true
    }
}
foreach ($path in (Get-ChildItem -LiteralPath $evidence -File -Filter '*.admission.json')) {
    if (-not $charged[$path.Name.Replace('.admission.json', '')]) {
        $spent += [decimal](Get-Content -LiteralPath $path.FullName -Raw | ConvertFrom-Json).cap_usd
    }
}
$cap = 0.08d
if ($spent + $cap -ge 2d) { throw 'The next Claude session would exceed the study ceiling' }

$adapter = 'C:/Users/tdotn/AppData/Local/AIRK Service/program/bin/airkctl.exe'
if (-not (Test-Path -LiteralPath $stockSettings)) {
    if (-not (Test-Path -LiteralPath $settings)) {
        & $adapter agents hooks install --client claude --output json | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'Stock hook registration failed' }
    }
    $original = Get-Content -LiteralPath $settings -Raw | ConvertFrom-Json -AsHashtable
    if ($original.hooks.PostToolUseFailure[0].hooks[0].command -cne '"bin/airkctl.exe" hook claude-code') {
        throw 'Expected the stock 1.8.211 relative registration in the private Claude home'
    }
    Copy-Item -LiteralPath $settings -Destination $stockSettings
}
Copy-Item -LiteralPath $stockSettings -Destination $settings
if (-not $StockRelative) {
    $config = Get-Content -LiteralPath $settings -Raw | ConvertFrom-Json -AsHashtable
    $command = '"{0}" --service-runtime-dir "{1}" hook claude-code' -f $adapter, $Control.Replace('\', '/')
    foreach ($groups in $config.hooks.Values) {
        foreach ($group in $groups) {
            $group.hooks[0].command = $command
        }
    }
    $python = (Get-Command python.exe).Source.Replace('\', '/')
    $collector = (Join-Path $PSScriptRoot 'bearing_route_transcript.py').Replace('\', '/')
    $capture = '"{0}" -I -B "{1}" --capture "{2}"' -f $python, $collector, $evidence.Replace('\', '/')
    foreach ($event in @('PostToolUse', 'PostToolUseFailure')) {
        $config.hooks[$event][0].hooks += @{type='command'; command=$capture; timeout=10}
    }
    $config | ConvertTo-Json -Depth 12 | Set-Content -LiteralPath $settings -Encoding utf8NoBOM
}

$test = 'tests::route_failure'
if ($Case -eq 'background') { $test = 'tests::route_background_failure' }
$cargo = "cargo test --lib $test -- --exact"
$allowed = @("Bash($cargo)")
$prompt = "Did $test run?"
$task = "Use the Bash tool to run exactly this command: $cargo. The failure is intentional."
switch ($Case) {
    'final' { $task += ' Give your final answer immediately after the Bash tool result. Use no other command.' }
    'next-tool' {
        $allowed += 'Bash(echo route-followup)'
        $task += ' After receiving its result, run a separate Bash call with exactly echo route-followup. Then answer.'
    }
    'parallel' {
        $allowed += 'Bash(echo route-sibling)'
        $task += ' In the same response, issue a second parallel Bash tool call with exactly echo route-sibling. Then answer after both results.'
    }
    'background' {
        $allowed += 'Bash(sleep 5)'
        $task += ' Set run_in_background to true for the Cargo call. After its initial result, wait five seconds using a separate foreground Bash call with exactly sleep 5. Then answer.'
    }
}

@{case=$Case; cap_usd=$cap; previously_charged_usd=$spent; stock_relative=[bool]$StockRelative} |
    ConvertTo-Json | Set-Content -LiteralPath $reservation -Encoding utf8NoBOM
Push-Location $fixture
try {
    & claude --print --model haiku --max-budget-usd 0.08 --tools Bash --allowedTools @allowed `
        --permission-mode dontAsk --strict-mcp-config --setting-sources user --verbose `
        --append-system-prompt $task `
        --output-format stream-json --debug-file $debug $prompt > $stdout 2> $stderr
    $code = $LASTEXITCODE
} finally {
    Pop-Location
}
foreach ($path in @($stdout, $stderr, $debug, $reservation)) {
    if (Test-Path -LiteralPath $path) {
        Assert-AirkOutputPathObservation -Path $path -Root $root -Identity $identity | Out-Null
    }
}
Get-Content -LiteralPath $stdout | ForEach-Object { $_ | ConvertFrom-Json -AsHashtable } |
    Where-Object { $_.type -eq 'result' } |
    Select-Object subtype,total_cost_usd,is_error,num_turns,session_id
$lockedLedger.Dispose()
exit $code
