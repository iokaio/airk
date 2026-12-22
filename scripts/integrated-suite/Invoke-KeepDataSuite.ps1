# SPDX-License-Identifier: Apache-2.0
#requires -Version 7.0
[CmdletBinding(SupportsShouldProcess, ConfirmImpact = 'Medium')]
param(
    [Parameter(Mandatory)][string]$Airk,
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{32}$')][string]$DisposableInstallId,
    [string]$SeedReceipt,
    [ValidateSet(9, 15)][int[]]$Section = @(9, 15),
    [string[]]$Case,
    [string]$InstallerPath,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$InstallerSha256,
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$CandidateVersion,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$SeedUninstallerDatSha256,
    [ValidateRange(1, 2048)][int]$ReserveGiB,
    [ValidateRange(1, 2048)][int]$FreeFloorGiB = 175,
    [ValidateRange(30, 7200)][int]$ReadySeconds = 300,
    [string]$ExpectedSid = 'S-1-5-21-3678370870-3858642417-826968105-1002'
)

$ErrorActionPreference = 'Stop'
# Both the operator preview and the live runner use these exact rows and flags.
$adoptionPending = 'The installer owner has not decided whether 1.10 reuses kept Inno data.'
$silent = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART')
$matrix = @(
    @{ id = 'purge-only'; flags = @('/PURGE=1'); removes = $false; refusal = '/ACKNOWLEDGE-RESET=1' }
    @{ id = 'ack-only'; flags = @('/ACKNOWLEDGE-RESET=1'); removes = $false; refusal = '/PURGE=1' }
    @{ id = 'both'; flags = @('/PURGE=1', '/ACKNOWLEDGE-RESET=1'); removes = $true }
)
$plan = @(
    @{ id = '9.1'; covers = @('9.1', '9.2'); seed = 'inno'; removal = 'keep'; next = 'fresh-inno'; cliRefusal = $true }
    @{ id = '9.3'; covers = @('9.3', '9.4'); seed = 'inno'; removal = 'purge'; next = 'fresh-inno' }
    @{ id = '15.1'; seed = 'inno'; removal = 'gui' }
    @{ id = '15.2'; seed = 'inno'; removal = 'keep' }
    @{ id = '15.3'; seed = 'inno'; removal = 'matrix' }
    @{ id = '15.4-gui'; pending = $adoptionPending; seed = 'inno'; removal = 'gui'; next = 'gui' }
    @{ id = '15.4-silent'; pending = $adoptionPending; seed = 'inno'; removal = 'keep'; next = 'inno' }
    @{ id = '15.10-inno'; pending = $adoptionPending; seed = 'inno'; removal = 'format'; next = 'inno' }
)
function Release-SeedSlot {
    $null = Resolve-DisposableInstallation $Airk $DisposableInstallId $identity
    Assert-SeedCreation $SeedReceipt (Read-SlotInstallation $local) $DisposableInstallId (Split-Path (Split-Path (Split-Path $Airk)))
    Remove-Inno 'seed-keep' $seed @() -ExpectedDat $SeedUninstallerDatSha256
    Require (Test-EmptySlot) 'disposable_slot_not_empty'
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
$deferred = @($plan | Where-Object { $_.pending -and $_.id -notin $Case })
$selected = @($plan | Where-Object { $_.id -notin $deferred.id })
foreach ($row in $deferred) { Write-Host "NOT RUN $($row.id): $($row.pending) Select the exact case ID to investigate." }
if (!$selected.Count -or !$PSCmdlet.ShouldProcess('the verified disposable installation slot', 'Remove the fixture seed with default keep and run installer cases')) {
    foreach ($row in $plan) {
        [pscustomobject]@{
            Case = $row.id; AlsoCovers = $row.covers; Seed = $row.seed; Transition = $row.removal; Successor = $row.next
            Verdict = if ($row.id -in $deferred.id) { 'NOT RUN' } elseif ($row.pending) { 'EXPLORATORY' } else { 'PLANNED' }
            Reason = $row.pending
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
Assert-SeedCreation $SeedReceipt (Read-SlotInstallation $local) $DisposableInstallId (Split-Path (Split-Path (Split-Path $Airk)))
$app = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{1A421FBD-1C33-47AD-9770-AE490F2737CF}_is1'
$runId = [Guid]::NewGuid().ToString('N')
$receipt = Join-Path $checkout "temp/integrated-suite/keep-data-$runId"
$scratch = Join-Path $local "AIRK KeepData Suite $runId"
$cwd = $receipt
$report = [Collections.Generic.List[object]]::new()
foreach ($row in $deferred) {
    $report.Add(@{ id = $row.id; covers = $row.covers; verdict = 'NOT RUN'; reason = $row.pending })
}
$serial = 0
$actionUnsettled = $false
$activeFixture = $null
$pendingCleanup = $null
$started = [DateTime]::UtcNow

Require ($InstallerPath -and $InstallerSha256 -and $CandidateVersion -and $SeedUninstallerDatSha256 -and $ReserveGiB) 'Supply candidate inputs, the disposable seed uninstall DAT digest and disk reservation.'
Require (Test-PublicCli $CandidateVersion) 'suite_version_unsupported: these cases install AIRK 1.9.202 or later. Use the suite of that release for an earlier candidate.'
$InstallerPath = Resolve-Artifact $InstallerPath $InstallerSha256 -Signed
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
    Release-SeedSlot
    foreach ($row in $selected) {
        Check-FreeSpace
        $clock = [Diagnostics.Stopwatch]::StartNew()
        try {
            Invoke-Case $row
            $verdict = if ($row.pending) { 'OBSERVED' } else { 'PASS' }
            $report.Add(@{ id = $row.id; covers = $row.covers; verdict = $verdict; reason = $row.pending; elapsed_ms = $clock.ElapsedMilliseconds })
            Write-Host "$verdict $($row.id)"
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
        candidate = $CandidateVersion; candidate_sha256 = $InstallerSha256; portable_sha256 = $null
        seed_install_id = $DisposableInstallId; start_free_bytes = $startFree; end_free_bytes = (Get-FreeBytes $local)
        receipt_free_end_bytes = (Get-FreeBytes $receipt); reserve_bytes = $ReserveGiB * 1GB; floor_bytes = $FreeFloorGiB * 1GB
        identity = $identity | Select-Object UserName, UserSid, OwnerSid, SessionId
        private_root = $scratch; started_utc = $started; finished_utc = [DateTime]::UtcNow
        error = if ($failure) { $failure.Exception.Message }; cases = $report.ToArray()
    }
}
if ($failure) { throw $failure }
if ($report | Where-Object verdict -eq 'FAIL') { throw "A selected case failed. See $receipt." }
