# SPDX-License-Identifier: Apache-2.0
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('claude','codex','copilot','codex-console')][string]$Agent,
    [Parameter(Mandatory)][string]$Runner,
    [Parameter(Mandatory)][string]$Client,
    [Parameter(Mandatory)][string]$Service,
    [Parameter(Mandatory)][string]$Chromium,
    [Parameter(Mandatory)][string]$Code,
    [Parameter(Mandatory)][string]$Scratch,
    [Parameter(Mandatory)][string]$Receipt,
    [Parameter(Mandatory)][string]$HumanSid,
    [string]$CodexModel = 'gpt-5.6-luna',
    [switch]$Send,
    [switch]$TwoEdits,
    [switch]$HarnessRetest
)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
. (Join-Path $repo 'scripts/dev/assert-human-execution.ps1')
$identity = Assert-AirkHumanExecution $HumanSid
$scratch = (Resolve-Path -LiteralPath $Scratch).Path
$sibling = (Resolve-Path -LiteralPath ($repo + '-source-scratch')).Path
if (!$scratch.StartsWith($sibling + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Use a private child under this worktree source-scratch sibling'
}
Assert-AirkOutputPathObservation -Path $scratch -Root $sibling -Identity $identity | Out-Null
Assert-AirkCreatedOutput -Path $scratch -Root $sibling -ExpectedSid $HumanSid | Out-Null
Assert-AirkDirectoryPolicy (Get-Acl -LiteralPath $scratch) $identity
$artifacts = Join-Path $repo 'artifacts'
Assert-AirkOutputPathObservation -Path $Receipt -Root $artifacts -Identity $identity | Out-Null
if ((Test-Path -LiteralPath $Receipt) -or (Test-Path -LiteralPath ($Receipt + '.send'))) {
    throw 'Use a fresh receipt path for each run'
}
if ($TwoEdits -and $Agent -ne 'copilot') { throw '-TwoEdits requires Copilot' }
$budget = if ($TwoEdits) {
    if ($HarnessRetest) { 2 } else { 1 }
} elseif ($HarnessRetest) { 8 } else { 6 }
if ($Send -and @(Get-ChildItem -LiteralPath (Split-Path -Parent $Receipt) -File -Filter '*.send').Count -ge $budget) {
    throw 'This receipt directory has reached the authorized gate budget'
}
$cli = (Resolve-Path -LiteralPath $Client).Path
$runner = (Resolve-Path -LiteralPath $Runner).Path
$svc = (Resolve-Path -LiteralPath $Service).Path
foreach ($file in @($cli,$runner,$svc)) {
    Assert-AirkCreatedOutput -Path $file -Root $repo -ExpectedSid $HumanSid | Out-Null
}
$env:AIRK_GATE_HUMAN_PROFILE = $env:USERPROFILE
$env:AIRK_GATE_CODEX_MODEL = $CodexModel
$env:AIRK_VERIFY_REAL_TURN = $Agent
$env:AIRK_VERIFY_GATE_SEND = if ($Send) { '1' } else { '0' }
$env:AIRK_VERIFY_GATE_RECEIPT = $Receipt
$env:AIRK_VERIFY_GATE_TWO_EDITS = if ($TwoEdits) { '1' } else { '0' }
$env:AIRK_TEST_UI_NODE = (Get-Command node.exe).Source
$env:AIRK_TEST_BROWSER_PYTHON = (Get-Command python.exe).Source
$env:AIRK_TEST_I4_AIRKCTL = $cli
$env:AIRK_VERIFY_CLIENT_SHA256 = (Get-FileHash -LiteralPath $cli).Hash.ToLowerInvariant()
$env:AIRK_VERIFY_SERVICE_SHA256 = (Get-FileHash -LiteralPath $svc).Hash.ToLowerInvariant()
$env:AIRK_VERIFY_CODE = (Resolve-Path -LiteralPath $Code).Path
$env:AIRK_BROWSER = (Resolve-Path -LiteralPath $Chromium).Path
$env:AIRK_PRIVATE_CENSUS_BASE = $env:TMP = $env:TEMP = $scratch
$env:AIRK_UI_REVIEW_DRIVER = Join-Path $PSScriptRoot 'real-turn-gate.mjs'
$env:NODE_OPTIONS = '--import=' + ([Uri](Join-Path $PSScriptRoot 'fixture-hook.mjs')).AbsoluteUri
Remove-Item Env:AIRK_WORKBENCH_SWEEP,Env:AIRK_VERIFY_OWNER_PEER -ErrorAction SilentlyContinue
$clock = [Diagnostics.Stopwatch]::StartNew()
& $runner --exact combined_reads::ui_review::capture_ui_review --ignored --nocapture
$exitCode = $LASTEXITCODE
foreach ($path in @($Receipt,($Receipt+'.send'),($Receipt+'.console'),($Receipt+'.jsonl'),($Receipt+'.editor.json'))) {
    if (Test-Path -LiteralPath $path) {
        Assert-AirkCreatedOutput -Path $path -Root $artifacts -ExpectedSid $HumanSid | Out-Null
    }
}
"gate: $Agent, exit $exitCode, elapsed $($clock.Elapsed)"
exit $exitCode
