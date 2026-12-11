# SPDX-License-Identifier: Apache-2.0
# Run from the checked worktree root in PowerShell 7.
$ErrorActionPreference = 'Stop'
. ./scripts/dev/assert-human-execution.ps1
$human = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$identity = Assert-AirkHumanExecution $human
$root = (Resolve-Path .).Path
$output = Join-Path $root 'temp/ui-proposal'
foreach ($directory in @((Join-Path $root 'temp'), $output, (Join-Path $output 'profile-scratch'))) {
    $null = Assert-AirkOutputPathObservation $directory $root $identity
    if (!(Test-Path -LiteralPath $directory)) { [void][IO.Directory]::CreateDirectory($directory) }
    $null = Assert-AirkCreatedOutput $directory $root $human
}
$markup = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'mock.html') -Raw
$names = @('index.html','png-list.txt','indexes-before-airk-panel.png') + @(foreach ($match in [regex]::Matches($markup, '<template id="([a-z-]+)"')) {
    foreach ($mode in 'airk','native') {
        foreach ($size in 'panel','browser') { "$($match.Groups[1].Value)-$mode-$size.png" }
    }
})
foreach ($name in $names) {
    $null = Assert-AirkOutputPathObservation (Join-Path $output $name) $root $identity
}
$env:TEMP = $env:TMP = Join-Path $output 'profile-scratch'
node (Join-Path $PSScriptRoot 'capture.mjs')
if ($LASTEXITCODE) { throw "Proposal capture exited $LASTEXITCODE" }
foreach ($name in $names) {
    $null = Assert-AirkOutputPathObservation (Join-Path $output $name) $root $identity
    if (!(Test-Path -LiteralPath (Join-Path $output $name) -PathType Leaf)) { throw "Missing $name" }
}
