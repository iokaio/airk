# SPDX-License-Identifier: Apache-2.0
param([Parameter(Mandatory)][string]$RuntimeDir)

. (Join-Path $PSScriptRoot 'windows_candidate.ps1')
Invoke-AirkScoringCandidate -Job 'scoring-windows-build' -OutputPath $RuntimeDir -Arguments @(
    'build', '--runtime-dir', $RuntimeDir
)
