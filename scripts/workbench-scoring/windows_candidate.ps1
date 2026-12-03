# SPDX-License-Identifier: Apache-2.0
# Shared execution checks for the local Windows candidate entries.

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
. (Join-Path $repo 'scripts/dev/assert-human-execution.ps1')

function Invoke-AirkScoringCandidate([string]$Job, [string[]]$Arguments, [string]$OutputPath, [string]$SignedDir, [string]$Script = 'windows_candidate.py') {
    $identity = Assert-AirkHumanExecution -ExpectedSid $env:AIRK_SCORING_NATIVE_OWNER_SID
    if ($identity.UserName -ine 'TYAI\tdotn' -or $env:GITHUB_JOB -cne $Job) {
        throw 'Scoring entry requires the approved interactive Windows owner and staging job'
    }
    $session = Get-AirkCheckedPath -Path $env:AIRK_SCORING_RUNNER_SESSION -Root 'D:\code\Github\airk\artifacts\workbench-v2\a6000-qualification-runner\sessions'
    $control = Join-Path $session 'control'
    $admission = Join-Path $control 'job-admission.json'
    $null = Assert-AirkOutputPathObservation -Path $admission -Root $session -Identity $identity
    $checked = Get-Content -Raw -LiteralPath $admission | ConvertFrom-Json
    if ($checked.job -cne $Job -or $checked.commit -cne $env:GITHUB_SHA -or
        $checked.run -cne $env:GITHUB_RUN_ID -or $checked.attempt -cne $env:GITHUB_RUN_ATTEMPT -or
        $checked.budget.required_floor_bytes -ne 214748364800 -or $checked.budget.volume -cne 'D:') {
        throw 'Scoring entry has no matching pre-job disk admission'
    }
    $null = Assert-AirkOutputPathObservation -Path (Join-Path $control 'inputs') -Root $session -Identity $identity
    Invoke-AirkScoringPython $identity $session $Script $Arguments $OutputPath $SignedDir
}

function Invoke-AirkScoringPython($identity, [string]$session, [string]$Script, [string[]]$Arguments,
                                [string]$OutputPath, [string]$SignedDir) {
    $null = Assert-AirkOutputPathObservation -Path $OutputPath -Root $session -Identity $identity
    $held = [Collections.Generic.List[IO.FileStream]]::new()
    try {
        if ($SignedDir) {
            $signed = Get-AirkCheckedPath -Path $SignedDir -Root $session
            Get-ChildItem -LiteralPath $signed -Recurse -Force | ForEach-Object {
                $null = Assert-AirkOutputPathObservation -Path $_.FullName -Root $session -Identity $identity
                if (-not $_.PSIsContainer) {
                    if ($held.Count -ge 2050) { throw 'Signed scoring transfer exceeds its file bound' }
                    $held.Add([IO.File]::Open($_.FullName, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read))
                }
            }
        }
        & python -B (Join-Path $PSScriptRoot $Script) @Arguments
        if ($LASTEXITCODE -ne 0) { throw "Windows scoring candidate failed ($LASTEXITCODE)" }
    } finally {
        foreach ($stream in $held) { $stream.Dispose() }
    }
    $null = Assert-AirkCreatedOutput -Path $OutputPath -Root $session -ExpectedSid $identity.UserSid
    Get-ChildItem -LiteralPath $OutputPath -Recurse -Force | ForEach-Object {
        $null = Assert-AirkOutputPathObservation -Path $_.FullName -Root $session -Identity $identity
        if ((Get-Acl -LiteralPath $_.FullName).GetOwner([Security.Principal.SecurityIdentifier]).Value -ne $identity.UserSid) {
            throw "Foreign-owned scoring output: $($_.FullName)"
        }
    }
}
