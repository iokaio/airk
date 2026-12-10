# SPDX-License-Identifier: Apache-2.0
#requires -Version 7.0
[CmdletBinding(SupportsShouldProcess, ConfirmImpact = 'Medium')]
param(
    [ValidateSet(9, 15)][int[]]$Section = @(9, 15),
    [string[]]$Case,
    [switch]$DisplaceWorkingInstall,
    [ValidatePattern('^[a-f0-9]{32}$')][string]$DisposableInstallId,
    [string]$InstallerPath,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$InstallerSha256,
    [string]$PortableZip,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$PortableSha256,
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$CandidateVersion,
    [string]$WorkingInstallerPath,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$WorkingInstallerSha256,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$WorkingUninstallerDatSha256,
    [string]$EmptySlotVsix,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$EmptySlotVsixSha256,
    [string]$Munarium = 'D:\code\github\munarium',
    [ValidateRange(1, 2048)][int]$ReserveGiB,
    [ValidateRange(1, 2048)][int]$FreeFloorGiB = 175,
    [ValidateRange(30, 7200)][int]$ReadySeconds = 300,
    [string]$ExpectedSid = 'S-1-5-21-3678370870-3858642417-826968105-1002'
)

$ErrorActionPreference = 'Stop'
# Both the operator preview and the live runner use these exact rows and flags.
$silent = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART')
$matrix = @(
    @{ id = 'purge-only'; flags = @('/PURGE=1'); removes = $false; refusal = '/ACKNOWLEDGE-RESET=1' }
    @{ id = 'ack-only'; flags = @('/ACKNOWLEDGE-RESET=1'); removes = $false; refusal = '/PURGE=1' }
    @{ id = 'both'; flags = @('/PURGE=1', '/ACKNOWLEDGE-RESET=1'); removes = $true }
)
$plan = @(
    @{ id = '9.1'; covers = @('9.1', '9.2'); seed = 'inno'; removal = 'keep'; next = 'inno'; cliRefusal = $true }
    @{ id = '9.3'; covers = @('9.3', '9.4'); seed = 'inno'; removal = 'purge'; next = 'fresh-inno' }
    @{ id = '15.1'; seed = 'inno'; removal = 'gui' }
    @{ id = '15.2'; seed = 'inno'; removal = 'keep' }
    @{ id = '15.3'; seed = 'inno'; removal = 'matrix' }
    @{ id = '15.4-gui'; seed = 'inno'; removal = 'gui'; next = 'gui' }
    @{ id = '15.4-silent'; seed = 'inno'; removal = 'keep'; next = 'inno' }
    @{ id = '15.5'; seed = 'portable'; removal = 'fresh' }
    @{ id = '15.6'; seed = 'inno'; removal = 'keep'; next = 'portable' }
    @{ id = '15.7'; seed = 'portable'; removal = 'keep'; next = 'portable' }
    @{ id = '15.8'; seed = 'portable'; removal = 'keep'; next = 'inno' }
    @{ id = '15.9'; seed = 'inno'; removal = 'live'; next = 'portable' }
    @{ id = '15.10-inno'; seed = 'inno'; removal = 'format'; next = 'inno' }
    @{ id = '15.10-portable'; seed = 'inno'; removal = 'format'; next = 'portable' }
)
function Require-EmptySlotInputs {
    if (!$EmptySlotVsix -and !$EmptySlotVsixSha256) { return }
    if (!($EmptySlotVsix -and $EmptySlotVsixSha256)) { throw 'Supply -EmptySlotVsix and -EmptySlotVsixSha256 together.' }
}

# Extension case 12.4 needs an installation slot with no account pointer. The
# working keep-data removal provides one without a purge, so run it here, then
# confirm the slot is still empty and the kept working data is unchanged.
function Invoke-EmptySlotExtensionCase {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $suite = Join-Path $PSScriptRoot 'Invoke-ExtensionSuite.ps1'
    & (Get-Process -Id $PID).Path -NoProfile -File $suite -Vsix $EmptySlotVsix -VsixSha256 $EmptySlotVsixSha256 `
        -Case 12.4 -AllowServiceRemoval -ExpectedSid $ExpectedSid
    $code = $LASTEXITCODE
    Require (Test-EmptySlot) 'Extension case 12.4 left the per-user installation slot claimed.'
    Assert-KeptData $working $protected
    $verdict = if ($code -eq 0) { 'PASS' } else { 'FAIL' }
    $report.Add(@{ id = '12.4'; covers = @('12.4'); verdict = $verdict; exit_code = $code; elapsed_ms = $clock.ElapsedMilliseconds
        receipts = 'temp/integrated-suite/editor-<time> (printed by the extension suite)' })
    Write-Host "$verdict 12.4 (empty slot)"
}
$plan = @($plan | Where-Object { [int]($_.id.Split('.')[0]) -in $Section })
if (!$plan.Count) { throw 'empty_case_selection: select at least one install section.' }
if ($PSBoundParameters.ContainsKey('Case')) {
    if (!$Case.Count) { throw 'empty_case_selection: select at least one install case.' }
    foreach ($selection in $Case) {
        if (!($plan | Where-Object { $selection -in $_.covers -or $_.id -eq $selection -or $_.id.StartsWith("$selection-") })) {
            throw "Unknown case '$selection' for the selected sections."
        }
    }
    $plan = @($plan | Where-Object {
        $row = $_
        $Case | Where-Object { $_ -in $row.covers -or $row.id -eq $_ -or $row.id.StartsWith("$_-") }
    })
}
Require-EmptySlotInputs
if (!$DisplaceWorkingInstall) {
    throw 'Pass -DisplaceWorkingInstall to reserve the exclusive per-user AIRK slot and authorize the keep-only working-installation round trip. This also applies to the dry run.'
}
if (!$PSCmdlet.ShouldProcess('the exclusive per-user AIRK installation slot', 'Keep the working data, run disposable cases, then restore and verify the working build')) {
    Write-Host 'Plan only. Capture and copy the working index, use silent default keep, run the selected rows, then adopt and compare the working build.'
    if ($EmptySlotVsix) {
        [pscustomobject]@{ Case = '12.4'; AlsoCovers = @('12.4'); Seed = 'working-kept'; Transition = 'empty-slot'; Successor = $null; UninstallFlags = $null }
    }
    foreach ($row in $plan) {
        [pscustomobject]@{
            Case = $row.id; AlsoCovers = $row.covers; Seed = $row.seed; Transition = $row.removal; Successor = $row.next
            UninstallFlags = if ($row.removal -eq 'matrix') {
                @($matrix | ForEach-Object { [pscustomobject]@{ row = $_.id; flags = $silent + $_.flags; removes = $_.removes } })
            } elseif ($row.removal -in 'keep','format' -and $row.seed -eq 'inno') { $silent }
            elseif ($row.removal -eq 'purge') { $silent + $matrix[-1].flags }
        }
    }
    return
}

$checkout = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
. (Join-Path $checkout 'scripts/dev/assert-human-execution.ps1')
$identity = Assert-AirkHumanExecution $ExpectedSid
. (Join-Path $PSScriptRoot 'KeepDataSuite.Support.ps1')
. (Join-Path $PSScriptRoot 'KeepDataSuite.Cases.ps1')
$local = [Environment]::GetFolderPath('LocalApplicationData')
$default = Join-Path $local 'AIRK Service'
$authority = Join-Path $local 'AIRK/install-pointer'
$pointer = Join-Path $authority 'current.json'
$app = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{1A421FBD-1C33-47AD-9770-AE490F2737CF}_is1'
$runId = [Guid]::NewGuid().ToString('N')
$receipt = Join-Path $checkout "temp/integrated-suite/keep-data-$runId"
$scratch = Join-Path $local "AIRK KeepData Suite $runId"
$cwd = $receipt
$report = [Collections.Generic.List[object]]::new()
$serial = 0
$actionUnsettled = $false
$activeFixture = $null
$pendingCleanup = $null
$started = [DateTime]::UtcNow

Require ($InstallerPath -and $InstallerSha256 -and $CandidateVersion -and $WorkingInstallerPath -and
    $WorkingInstallerSha256 -and $WorkingUninstallerDatSha256 -and $ReserveGiB) 'Supply reviewed candidate and working inputs, the qualified working uninstall DAT digest, and -ReserveGiB.'
$needsPortable = @($plan | Where-Object { 'portable' -in @($_.seed, $_.next) }).Count -gt 0
Require (!$needsPortable -or ($PortableZip -and $PortableSha256)) 'The selected cases require the reviewed portable ZIP and its SHA-256.'
$InstallerPath = Resolve-Artifact $InstallerPath $InstallerSha256 -Signed
$WorkingInstallerPath = Resolve-Artifact $WorkingInstallerPath $WorkingInstallerSha256 -Signed
if ($needsPortable) { $PortableZip = Resolve-Artifact $PortableZip $PortableSha256 }
$Munarium = (Resolve-Path -LiteralPath $Munarium).Path
Get-AirkCheckedPath $Munarium $Munarium | Out-Null
$fixtureBoundary = Join-Path $checkout 'temp/integrated-suite'
Require (!$fixtureBoundary.StartsWith($Munarium.TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase)) 'The source contains the receipt or fixture area.'

$startFree = Get-FreeBytes $local
Require ($startFree -ge ($FreeFloorGiB + $ReserveGiB) * 1GB) 'LocalAppData lacks the requested reserve above its free-space floor.'
New-OwnedDirectory $receipt $checkout
New-OwnedDirectory $scratch $local
$processTemp = Join-Path $scratch 'process-temp'
New-OwnedDirectory $processTemp $local
$python = (Get-Command python -CommandType Application -ErrorAction Stop).Source
Write-Host "Keep-data receipts are in $receipt."

$working = New-Layout $default (Join-Path $default 'program')
$workingCli = Get-CliPath $working 'inno'
$workingQueries = @('pin_matrix_root', 'MUNARIUM_MATRIX_PIN_ROOT')
if ($EmptySlotVsix) { $EmptySlotVsix = Resolve-Artifact $EmptySlotVsix $EmptySlotVsixSha256 }
foreach ($inputPath in @($InstallerPath, $WorkingInstallerPath, $PortableZip, $EmptySlotVsix, $Munarium) | Where-Object { $_ }) {
    Require (!$inputPath.StartsWith($default + '\', [StringComparison]::OrdinalIgnoreCase) -and $inputPath -ine $default) "The run input is inside the working installation: $inputPath."
}
$workingStopped = $false
$workingRemovalStarted = $false
$workingBaseline = $null
$backup = Join-Path $scratch 'working-copy'
$failure = $null
try {
    # Take a full logical baseline, then copy data and state after Stop. The copy
    # is recovery evidence only. Native adoption must read the original roots.
    $workingVersion = Read-Installation 'working' $working 'inno'
    Require ($DisposableInstallId -and $workingVersion.installation.install_id -ceq $DisposableInstallId) 'disposable_install_id_mismatch: supply the predecessor ID from the isolated fixture setup receipt.'
    $workingUninstaller = Get-Uninstaller $working
    Require ((Get-FileHash -LiteralPath ([IO.Path]::ChangeExtension($workingUninstaller, '.dat'))).Hash -eq $WorkingUninstallerDatSha256) 'Working uninstall DAT differs from the reviewed build already qualified for default keep.'
    $workingBaseline = Capture-Index 'working-before' $workingCli $Munarium 'munarium' $workingQueries
    $workingIntegration = Get-Integration $working
    $workingService = Join-Path $working.program 'service/airksvc.exe'
    $workingServiceSha256 = (Get-FileHash -LiteralPath $workingService -Algorithm SHA256).Hash
    Require ($workingIntegration.path -and $workingIntegration.login.Count -eq 1) 'The working Inno install does not have the expected current-user PATH entry and login registration.'
    Write-Json 'working-installation' @{
        version = $workingVersion; locations = $working; integration = $workingIntegration
        uninstaller = $workingUninstaller; working_setup = $WorkingInstallerPath; service_sha256 = $workingServiceSha256
        setup_sha256 = $WorkingInstallerSha256; uninstall_dat_sha256 = $WorkingUninstallerDatSha256
    }
    $workingStopped = $true
    Invoke-Json 'working-stop' $workingCli @('service', 'stop') | Out-Null
    $protected = @(Get-Census @($working.data, $working.state))
    $bytes = ($protected | Measure-Object -Property bytes -Sum).Sum
    Require ($bytes -gt 0 -and $bytes -lt $ReserveGiB * 1GB) 'The stopped data/state copy exhausts the supplied reservation.'
    Copy-WorkingData $working $backup $protected
    Write-Json 'working-copy' @{ root = $backup; files = $protected; bytes = $bytes }
    $workingRemovalStarted = $true
    Remove-Inno 'working-keep' $working @() -ExpectedDat $WorkingUninstallerDatSha256
    Capture-Removed 'working-kept' $working 'inno' 'working-before.json' -Keep
    Assert-KeptData $working $protected
    if ($EmptySlotVsix) { Invoke-EmptySlotExtensionCase }

    foreach ($row in $plan) {
        Check-FreeSpace
        $clock = [Diagnostics.Stopwatch]::StartNew()
        try {
            Invoke-Case $row
            $report.Add(@{ id = $row.id; covers = $row.covers; verdict = 'PASS'; elapsed_ms = $clock.ElapsedMilliseconds })
            Write-Host "PASS $($row.id)"
        } catch {
            $report.Add(@{ id = $row.id; covers = $row.covers; verdict = 'FAIL'; error = $_.Exception.Message; elapsed_ms = $clock.ElapsedMilliseconds })
            throw
        }
    }
} catch {
    $failure = $_
} finally {
    $restoreClock = [Diagnostics.Stopwatch]::StartNew()
    try {
        if ($workingRemovalStarted) {
            Require (!$actionUnsettled) 'A setup or removal operation has not settled. Use its original recovery receipt before restoring the working installation.'
            if (!(Test-EmptySlot) -and $activeFixture) {
                # Preserve the failed fixture's data after verifying its exact
                # ownership. This releases the slot to restore the working build.
                $fixture = $activeFixture.layout
                $kind = $activeFixture.kind
                Read-Installation 'failed-fixture' $fixture $kind $CandidateVersion | Out-Null
                if ($kind -eq 'inno') { Remove-Inno 'failed-fixture-keep' $fixture @() }
                else { Remove-Portable 'failed-fixture-keep' $fixture }
                Check-Removed $fixture $kind -Keep
            }
            Require (Test-EmptySlot) 'The per-user slot has an unresolved claim. Recover that exact operation before restoring the working installation.'
            Assert-KeptData $working $protected
            Install-Inno 'working-restore' $working $WorkingInstallerPath $WorkingInstallerSha256
            $restored = Read-Installation 'working-restored' $working 'inno' $workingVersion.version
            Require ($restored.executable_sha256 -ceq $workingVersion.executable_sha256) 'Restoration selected a different working CLI image.'
            Require ((Get-FileHash -LiteralPath $workingService -Algorithm SHA256).Hash -eq $workingServiceSha256) 'Restoration selected a different working service image.'
            $restoredIntegration = Get-Integration $working
            Require ($restoredIntegration.path -and $restoredIntegration.login.Count -eq 1) 'Restoration left working PATH or login integration missing.'
            $workingAfter = Capture-Index 'working-after' $workingCli $Munarium 'munarium' $workingQueries
            Compare-Index 'working-same' $workingBaseline $workingAfter
            Reclaim-ArchivedFixture
            Remove-OwnedTree $backup
            $report.Add(@{ id = 'working-restoration'; verdict = 'PASS'; elapsed_ms = $restoreClock.ElapsedMilliseconds })
        } elseif ($workingStopped) {
            Invoke-Json 'working-resume' $workingCli @('service', 'start') | Out-Null
        }
    } catch {
        $report.Add(@{ id = 'working-restoration'; verdict = 'FAIL'; error = $_.Exception.Message; elapsed_ms = $restoreClock.ElapsedMilliseconds })
        if (!$failure) { $failure = $_ }
        Write-Warning "Working installation requires recovery. See $receipt and retain $backup. $($_.Exception.Message)"
    }
    if (!$failure) {
        try { Remove-OwnedTree $scratch } catch { $failure = $_ }
    }
    $done = @($report | ForEach-Object id)
    foreach ($row in $plan | Where-Object { $_.id -notin $done }) {
        $report.Add(@{ id = $row.id; covers = $row.covers; verdict = 'SKIPPED'; error = 'An earlier operation failed.' })
    }
    Write-Json 'summary' @{
        source = ((& git --no-optional-locks -C $checkout rev-parse HEAD) -join '')
        candidate = $CandidateVersion; candidate_sha256 = $InstallerSha256; portable_sha256 = $PortableSha256
        working_sha256 = $WorkingInstallerSha256; start_free_bytes = $startFree; end_free_bytes = (Get-FreeBytes $local)
        receipt_free_end_bytes = (Get-FreeBytes $receipt); reserve_bytes = $ReserveGiB * 1GB; floor_bytes = $FreeFloorGiB * 1GB
        identity = $identity | Select-Object UserName, UserSid, OwnerSid, SessionId
        private_root = $scratch; started_utc = $started; finished_utc = [DateTime]::UtcNow
        error = if ($failure) { $failure.Exception.Message }; cases = $report.ToArray()
    }
}
if ($failure) { throw $failure }
if ($report | Where-Object verdict -eq 'FAIL') { throw "A selected case failed. See $receipt." }
