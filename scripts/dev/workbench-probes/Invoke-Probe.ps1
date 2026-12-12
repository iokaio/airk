# SPDX-License-Identifier: Apache-2.0
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('claude', 'codex', 'copilot', 'grok', 'agy')][string]$Client,
    [Parameter(Mandatory)][ValidatePattern('^[a-zA-Z0-9_-]+$')][string]$Name,
    [Parameter(Mandatory)][string]$ExpectedSid,
    [string[]]$ClientArguments = @(),
    [string[]]$ProtocolArguments = @(),
    [hashtable]$ChildEnvironment = @{},
    [ValidateSet('Raw', 'ClaudeAuth', 'GrokModels')][string]$ReceiptKind = 'Raw',
    [ValidateRange(1, 55)][int]$TimeoutSeconds = 30
)

$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../../..'))
. (Join-Path $root 'scripts/dev/assert-human-execution.ps1')
$null = Assert-AirkHumanExecution $ExpectedSid
$cwd = Join-Path $root "temp/wb-host-probe/$Name"
$out = Join-Path $cwd 'receipt.json'
$null = Assert-AirkOutputParent $cwd $root $ExpectedSid
if (Test-Path -LiteralPath $cwd) { throw "Use a fresh probe name: $Name" }
$null = New-Item -Path $cwd -ItemType Directory
$null = Assert-AirkCreatedOutput $cwd $root $ExpectedSid
$null = Assert-AirkOutputParent $out $root $ExpectedSid

$command = switch ($Client) {
    'claude' {
        $npm = Split-Path (Get-Command claude.cmd -CommandType Application).Source
        Join-Path $npm 'node_modules/@anthropic-ai/claude-code/bin/claude.exe'
    }
    'copilot' {
        $npm = Split-Path (Get-Command copilot.cmd -CommandType Application).Source
        (Get-Command node -CommandType Application).Source
        Join-Path $npm 'node_modules/@github/copilot/npm-loader.js'
    }
    default { (Get-Command $Client -CommandType Application | Select-Object -First 1).Source }
}
$environment = @{ TEMP = $cwd; TMP = $cwd; GIT_CEILING_DIRECTORIES = (Split-Path $cwd) }
foreach ($key in $ChildEnvironment.Keys) {
    $environment[$key] = ([string]$ChildEnvironment[$key]).Replace('{probeDir}', $cwd)
}
$saved = @{}
try {
    foreach ($key in $environment.Keys) {
        $saved[$key] = [Environment]::GetEnvironmentVariable($key, 'Process')
        [Environment]::SetEnvironmentVariable($key, $environment[$key], 'Process')
    }
    $null = & git --no-optional-locks -C $cwd rev-parse --show-toplevel 2>$null
    if ($LASTEXITCODE -eq 0) { throw 'Git discovery escaped the throwaway directory' }
    $clientArgv = @($command) + @($ClientArguments | ForEach-Object { $_.Replace('{probeDir}', $cwd) })
    $protocolArgv = @($ProtocolArguments | ForEach-Object { $_.Replace('{probeDir}', ($cwd.Replace('\', '\\'))) })
    $script = Join-Path $PSScriptRoot 'probe.py'
    $receipt = & python -B $script --cwd $cwd --timeout $TimeoutSeconds @protocolArgv -- @clientArgv
    $code = $LASTEXITCODE
    if (-not $receipt) { throw "Probe exited $code without a receipt" }
    $entries = @(Get-ChildItem -LiteralPath $cwd -Recurse -Force | ForEach-Object {
        [pscustomobject]@{ path = $_.FullName; root = $root; created = $true }
    })
    for ($offset = 0; $offset -lt $entries.Count; $offset += 32) {
        $end = [Math]::Min($offset + 31, $entries.Count - 1)
        $audit = Assert-AirkOutputBatch -Entries $entries[$offset..$end] -ExpectedSid $ExpectedSid -BudgetSeconds 10
        $failure = $audit.results | Where-Object { -not $_.passed } | Select-Object -First 1
        if ($failure) { throw "Output audit failed: $($entries[$offset + $failure.index].path): $($failure.error)" }
        if ($audit.expired) { throw 'Output audit expired' }
    }
    if ($ReceiptKind -ne 'Raw') {
        $observed = $receipt | ConvertFrom-Json
        $stdout = @($observed.events | Where-Object stream -eq 'stdout' | ForEach-Object line)
        $projection = switch ($ReceiptKind) {
            'ClaudeAuth' {
                $account = ($stdout -join [Environment]::NewLine) | ConvertFrom-Json
                [pscustomobject]@{
                    loggedIn = $account.loggedIn; authMethod = $account.authMethod
                    apiProvider = $account.apiProvider; subscriptionType = $account.subscriptionType
                }
            }
            'GrokModels' {
                [pscustomobject]@{
                    grokSubscriptionMarker = [bool]($stdout -match 'grok[.]com')
                    model47Listed = [bool]($stdout -match 'grok-4[.]7')
                }
            }
        }
        $observed.events = @([pscustomobject]@{ stream = 'projection'; line = ($projection | ConvertTo-Json -Compress) })
        $receipt = $observed | ConvertTo-Json -Compress -Depth 10
    }
    [IO.File]::WriteAllText($out, [string]$receipt)
    $null = Assert-AirkCreatedOutput $out $root $ExpectedSid
    [pscustomobject]@{ name = $Name; status = $code; receipt = $out }
} finally {
    foreach ($key in $saved.Keys) {
        [Environment]::SetEnvironmentVariable($key, $saved[$key], 'Process')
    }
}