# SPDX-License-Identifier: Apache-2.0
<#
.SYNOPSIS
Force local builds of the three AIRK packages on Windows (split plan section 10.5.1, U21, U37).

.DESCRIPTION
Pass -Iscc from scripts/inno_setup.py provision. Runs the service wrapper first, then scripts/build-local-vsix.ps1
-ForceBuild, then scripts/package-local.py, which writes the Windows VS Code package around the installer and the
portable ZIP below artifacts/local-packages. It stops at the first failure with that step's exit code. Each step
prints its output path and receipt. Nothing is installed, started, trusted or published; installation is a
separate, explicit action. -Unsigned stops after the first two builds, because the setup of AIRK refuses an unsigned installer.
#>
param(
    [switch] $ForceBuild,
    [switch] $Unsigned,
    [string] $Iscc,
    [ValidateSet('stable', 'preview')] [string] $Channel = 'stable'
)
$ErrorActionPreference = 'Stop'
if (-not $ForceBuild) { throw 'Pass -ForceBuild to build from this checkout.' }
$service = @{ ForceBuild = $true }
if ($Unsigned) { $service.Unsigned = $true }
if ($Iscc) { $service.Iscc = $Iscc }
& "$PSScriptRoot/build-local-service-installer.ps1" @service | Tee-Object -Variable serviceOutput
if ($LASTEXITCODE -ne 0) {
    Write-Error "AIRK Service installer build failed ($LASTEXITCODE); the VSIX was not built." -ErrorAction Continue
    exit $LASTEXITCODE
}
& "$PSScriptRoot/build-local-vsix.ps1" -ForceBuild -Channel $Channel | Tee-Object -Variable vsixOutput
if ($LASTEXITCODE -ne 0) {
    Write-Error "AIRK VS Code Extension VSIX build failed ($LASTEXITCODE)." -ErrorAction Continue
    exit $LASTEXITCODE
}
if ($Unsigned) { exit 0 }
function Get-ReceiptPath($Output, $Name) {
    $lines = @($Output | Where-Object { "$_" -match '^Receipt: .+' })
    if ($lines.Count -ne 1) { throw "$Name did not name exactly one receipt." }
    (Resolve-Path -LiteralPath "$($lines[0])".Substring('Receipt: '.Length)).Path
}
$serviceReceipt = Get-ReceiptPath $serviceOutput 'The service installer build'
$vsixReceipt = Get-ReceiptPath $vsixOutput 'The VSIX build'
$serviceRun = Split-Path -Parent $serviceReceipt
$installer = (Get-Content -Raw -LiteralPath $serviceReceipt | ConvertFrom-Json).installer
$packages = Join-Path (Split-Path -Parent $PSScriptRoot) "artifacts/local-packages/$(Split-Path -Leaf $serviceRun)"
& python -B "$PSScriptRoot/package-local.py" --target x86_64-pc-windows-msvc --runtime-dir (Join-Path $serviceRun 'qualified-runtime') `
    --installer $installer --installer-receipt $serviceReceipt `
    --base-vsix (Join-Path (Split-Path -Parent $vsixReceipt) 'vsix/publish') --channel $Channel --output $packages
if ($LASTEXITCODE -ne 0) {
    Write-Error "Local package assembly failed ($LASTEXITCODE)." -ErrorAction Continue
    exit $LASTEXITCODE
}
Write-Output "Packages: $packages"
exit 0
