# SPDX-License-Identifier: Apache-2.0
param(
    [Parameter(Mandatory)][string]$SignedDir,
    [Parameter(Mandatory)][string]$OutputDir,
    [Parameter(Mandatory)][string]$SigningSha256,
    [Parameter(Mandatory)][string]$BuildSha256,
    [string]$LocalRuntime,
    [string]$RuntimeSha256,
    [string]$CatalogSha256
)

. (Join-Path $PSScriptRoot 'windows_candidate.ps1')
$runnerRoot = 'D:\code\Github\airk\artifacts\workbench-v2\a6000-qualification-runner'
$sessions = Join-Path $runnerRoot 'sessions'
$expected = 'S-1-5-21-3678370870-3858642417-826968105-1002'
$identity = Assert-AirkHumanExecution -ExpectedSid $expected
if ($identity.UserName -ine 'TYAI\tdotn') { throw 'Unexpected A6000 interactive owner' }

$offline = $LocalRuntime -or $RuntimeSha256 -or $CatalogSha256
if ($offline) {
    if (-not ($LocalRuntime -and $RuntimeSha256 -and $CatalogSha256)) {
        throw 'Offline installer assembly requires the retained local runtime and both reviewed pins'
    }
} else {
    if ($env:GITHUB_RUN_ID -cnotmatch '^[1-9][0-9]*$' -or $env:GITHUB_RUN_ATTEMPT -cnotmatch '^[1-9][0-9]*$') {
        throw 'Invalid qualification run identity'
    }
    $buildSession = Join-Path $sessions "$env:GITHUB_RUN_ID-$env:GITHUB_RUN_ATTEMPT-build"
    $LocalRuntime = Join-Path $buildSession 'work/local-scoring-runtime'
}
$retained = Get-AirkCheckedPath -Path $LocalRuntime -Root $sessions
$null = Assert-AirkOutputPathObservation -Path $retained -Root $sessions -Identity $identity
$argsForAssembly = @(
    'assemble', '--local-runtime', $retained, '--signed', $SignedDir, '--output', $OutputDir,
    '--signing-sha256', $SigningSha256, '--build-sha256', $BuildSha256, '--signtool', $env:AIRK_SCORING_SIGNTOOL
)
if ($offline) {
    $argsForAssembly += @('--runtime-sha256', $RuntimeSha256, '--catalog-sha256', $CatalogSha256)
    Invoke-AirkScoringPython $identity $runnerRoot 'signing_transfer.py' $argsForAssembly $OutputDir $SignedDir
} else {
    Invoke-AirkScoringCandidate -Job 'scoring-windows-qualify' -Arguments $argsForAssembly -OutputPath $OutputDir -SignedDir $SignedDir -Script 'signing_transfer.py'
}
