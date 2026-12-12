# SPDX-License-Identifier: Apache-2.0
#requires -Version 7.0
[CmdletBinding(SupportsShouldProcess, ConfirmImpact = 'Medium')]
param(
    [Parameter(Mandatory)][string]$Airk,
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{32}$')][string]$DisposableInstallId,
    [ValidateSet(9, 15)][int[]]$Section = @(9, 15),
    [string[]]$Case,
    [string]$InstallerPath,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$InstallerSha256,
    [string]$PortableZip,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$PortableSha256,
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$CandidateVersion,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$SeedUninstallerDatSha256,
    [string]$EmptySlotVsix,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$EmptySlotVsixSha256,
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

function Release-SeedSlot {
    $null = Resolve-DisposableInstallation $Airk $DisposableInstallId $identity
    Remove-Inno 'seed-keep' $seed @() -ExpectedDat $SeedUninstallerDatSha256
    Require (Test-EmptySlot) 'disposable_slot_not_empty'
}

function Invoke-EmptySlotExtensionCase {
    $suite = Join-Path $PSScriptRoot 'Invoke-ExtensionSuite.ps1'
    & $suite -Airk $Airk -DisposableInstallId $DisposableInstallId -Vsix $EmptySlotVsix -VsixSha256 $EmptySlotVsixSha256 `
        -Case 12.4 -AllowServiceRemoval -ReleaseDisposableSlot { Release-SeedSlot } -ExpectedSid $ExpectedSid
    Require ($LASTEXITCODE -eq 0 -and (Test-EmptySlot)) 'empty_slot_editor_failed'
    $report.Add(@{id='12.4'; verdict='PASS'})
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
if (!$PSCmdlet.ShouldProcess('the verified disposable installation slot', 'Remove the fixture seed with default keep and run installer cases')) {
    if ($EmptySlotVsix) {
        [pscustomobject]@{ Case = '12.4'; AlsoCovers = @('12.4'); Seed = 'fixture-kept'; Transition = 'empty-slot'; Successor = $null; UninstallFlags = $null }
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
. (Join-Path $PSScriptRoot 'SuiteBinding.ps1')
$Airk = Resolve-DisposableInstallation $Airk $DisposableInstallId $identity
. (Join-Path $PSScriptRoot 'KeepDataSuite.Support.ps1')
. (Join-Path $PSScriptRoot 'KeepDataSuite.Cases.ps1')
$local = [Environment]::GetFolderPath('LocalApplicationData')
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

Require ($InstallerPath -and $InstallerSha256 -and $CandidateVersion -and $SeedUninstallerDatSha256 -and $ReserveGiB) 'Supply candidate inputs, the disposable seed uninstall DAT digest and disk reservation.'
$needsPortable = @($plan | Where-Object { 'portable' -in @($_.seed, $_.next) }).Count -gt 0
Require (!$needsPortable -or ($PortableZip -and $PortableSha256)) 'The selected cases require the reviewed portable ZIP and its SHA-256.'
$InstallerPath = Resolve-Artifact $InstallerPath $InstallerSha256 -Signed
if ($needsPortable) { $PortableZip = Resolve-Artifact $PortableZip $PortableSha256 }
$startFree = Get-FreeBytes $local
Require ($startFree -ge ($FreeFloorGiB + $ReserveGiB) * 1GB) 'LocalAppData lacks the requested reserve above its free-space floor.'
New-OwnedDirectory $receipt $checkout
New-OwnedDirectory $scratch $local
$processTemp = Join-Path $scratch 'process-temp'
New-OwnedDirectory $processTemp $local
$python = (Get-Command python -CommandType Application -ErrorAction Stop).Source
Write-Host "Keep-data receipts are in $receipt."

$program = Split-Path (Split-Path $Airk)
$seed = New-Layout (Split-Path $program) $program
$failure = $null
try {
    $seedVersion = Read-Installation 'seed' $seed 'inno'
    Assert-DisposableVersion $seedVersion $DisposableInstallId
    if ($EmptySlotVsix) {
        $EmptySlotVsix = Resolve-Artifact $EmptySlotVsix $EmptySlotVsixSha256
        Invoke-EmptySlotExtensionCase
    } else { Release-SeedSlot }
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
        seed_install_id = $DisposableInstallId; start_free_bytes = $startFree; end_free_bytes = (Get-FreeBytes $local)
        receipt_free_end_bytes = (Get-FreeBytes $receipt); reserve_bytes = $ReserveGiB * 1GB; floor_bytes = $FreeFloorGiB * 1GB
        identity = $identity | Select-Object UserName, UserSid, OwnerSid, SessionId
        private_root = $scratch; started_utc = $started; finished_utc = [DateTime]::UtcNow
        error = if ($failure) { $failure.Exception.Message }; cases = $report.ToArray()
    }
}
if ($failure) { throw $failure }
if ($report | Where-Object verdict -eq 'FAIL') { throw "A selected case failed. See $receipt." }
