# SPDX-License-Identifier: Apache-2.0
# Installs a reviewed VSIX in private editor profiles and runs the cases of
# extension-suite.mjs in real VS Code windows. vscode-extension.md explains them.
[CmdletBinding(SupportsShouldProcess)]
param(
    [Parameter(Mandatory)][ValidateNotNullOrEmpty()][string]$Vsix,
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$VsixSha256,
    [string]$Airk,
    [ValidatePattern('^[a-f0-9]{32}$')][string]$DisposableInstallId,
    [string]$Journey,
    [string]$PreviousVsix,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$PreviousVsixSha256,
    [string]$Editor = (Join-Path $env:LOCALAPPDATA 'Programs/Microsoft VS Code/Code.exe'),
    [string]$ExpectedSid = 'S-1-5-21-3678370870-3858642417-826968105-1002',
    [ValidateSet('setup', 'update', 'views', 'investigation', 'service', 'review', 'removal', 'map-change', 'upgrade')][string[]]$Case = @('setup', 'update', 'views', 'investigation', 'service', 'removal', 'map-change')
)
$ErrorActionPreference = 'Stop'
$needsAirk = @($Case | Where-Object { $_ -notin 'setup', 'update', 'review' }).Count -gt 0
if ($needsAirk -and !($Airk -and $DisposableInstallId -and $Journey)) {
    throw 'extension_suite_input_required: views, investigation, service, removal, map-change and upgrade need -Airk, -DisposableInstallId and -Journey.'
}
if ('review' -in $Case -and $needsAirk) {
    throw 'extension_suite_input_required: run review by itself. It needs an account without AIRK, or one with an AIRK of another version.'
}
# review reads an installed AIRK of another version when -Airk names it.
$withAirk = $needsAirk -or ('review' -in $Case -and $Airk)
if ('upgrade' -in $Case -and !($PreviousVsix -and $PreviousVsixSha256)) {
    throw 'extension_suite_input_required: upgrade needs -PreviousVsix and its reviewed -PreviousVsixSha256.'
}
if (!$PSCmdlet.ShouldProcess($Case -join ', ', 'Install the VSIX in private editor profiles and use it')) { return }
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
. (Join-Path $root 'scripts/dev/assert-human-execution.ps1')
$identity = Assert-AirkHumanExecution $ExpectedSid
if ($withAirk) {
    . (Join-Path $PSScriptRoot 'SuiteBinding.ps1')
    $Airk = Resolve-DisposableInstallation $Airk $DisposableInstallId $identity
    if ($Journey) { $Journey = (Resolve-Path -LiteralPath $Journey).Path }
}
$run = Join-Path $root ('temp/integrated-suite/editor-' + [DateTime]::UtcNow.ToString('yyyyMMddTHHmmss.fffffffZ'))
foreach ($directory in (Join-Path $root 'temp'), (Join-Path $root 'temp/integrated-suite'), $run, (Join-Path $run 'tmp')) {
    Assert-AirkOutputPathObservation $directory $root $identity | Out-Null
    [IO.Directory]::CreateDirectory($directory) | Out-Null
    Assert-AirkCreatedOutput $directory $root $ExpectedSid | Out-Null
}
$inputs = Join-Path $run 'inputs.json'
[IO.File]::WriteAllText($inputs, (ConvertTo-Json -Depth 8 @{
    run = $run; cases = $Case; source = (git -C $root rev-parse HEAD); editor = (Resolve-Path -LiteralPath $Editor).Path
    vsix = (Resolve-Path -LiteralPath $Vsix).Path; vsixSha256 = $VsixSha256
    previousVsix = $(if ($PreviousVsix) { (Resolve-Path -LiteralPath $PreviousVsix).Path }); previousVsixSha256 = $PreviousVsixSha256
    airk = $(if ($Airk) { $Airk }); journey = $(if ($Journey) { Get-Content -LiteralPath $Journey -Raw | ConvertFrom-Json })
}), [Text.UTF8Encoding]::new($false))
$env:TEMP = $env:TMP = Join-Path $run 'tmp'
$env:PYTHONDONTWRITEBYTECODE = $env:NODE_DISABLE_COMPILE_CACHE = '1'
& node (Join-Path $PSScriptRoot 'extension-suite.mjs') $inputs
$result = $LASTEXITCODE
foreach ($entry in Get-ChildItem -LiteralPath $run -Recurse -Force) {
    try { Assert-AirkOutputPathObservation $entry.FullName $root $identity | Out-Null }
    catch { throw "Output audit failed at $($entry.FullName). $($_.Exception.Message)" }
}
Write-Host "Extension suite receipts: $run"
exit $result
