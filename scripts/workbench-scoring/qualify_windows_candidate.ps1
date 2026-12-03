# SPDX-License-Identifier: Apache-2.0
param(
    [Parameter(Mandatory)][string]$SignedDir,
    [Parameter(Mandatory)][string]$EvidenceDir,
    [Parameter(Mandatory)][string]$SigningSha256,
    [Parameter(Mandatory)][string]$BuildSha256
)

. (Join-Path $PSScriptRoot 'windows_candidate.ps1')
Invoke-AirkScoringCandidate -Job 'scoring-windows-qualify' -OutputPath $EvidenceDir -SignedDir $SignedDir -Arguments @(
    'qualify', '--signed-dir', $SignedDir, '--evidence-dir', $EvidenceDir,
    '--signing-sha256', $SigningSha256, '--build-sha256', $BuildSha256
)
