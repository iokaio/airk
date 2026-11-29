# SPDX-License-Identifier: Apache-2.0
# Run one matched Heron task and record physical-volume growth on Windows.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Roster,
    [Parameter(Mandatory)][string]$Task,
    [Parameter(Mandatory)][ValidateSet(1,2)][int]$Part,
    [Parameter(Mandatory)][ValidateRange(1,100)][int]$Repeat,
    [Parameter(Mandatory)][string]$Series,
    [string[]]$FrozenPredecessor = @(),
    [ValidatePattern('^[a-f0-9]{64}$')][string]$InterruptedMarkerSha256,
    [string]$G1TimingReplay,
    [string]$Study4BProof,
    [Parameter(Mandatory)][string]$Fixture,
    [Parameter(Mandatory)][string]$Airkctl,
    [Parameter(Mandatory)][string]$Repositories,
    [Parameter(Mandatory)][long]$SourceVolumeReservation,
    [ValidateRange(0, [long]::MaxValue)][long]$OtherSourceReservation = 0,
    [ValidateRange(0, [long]::MaxValue)][long]$OtherCacheReservation = 0,
    [string]$OtherReservationOwner,
    [Parameter(Mandatory)][long]$CacheVolumeReservation,
    # Phase ceiling in USD; defaults to the plan's $25 (Part 1) and $20 (Part 2).
    [ValidateRange(1, 200)][decimal]$CeilingUsd
)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
. (Join-Path $repo 'scripts/dev/assert-human-execution.ps1')
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$identity = Assert-AirkHumanExecution $sid
$private = Join-Path $repo 'artifacts'
$seriesPath = Get-AirkCheckedPath ([IO.Path]::GetFullPath($Series)) $private
if (Test-Path -LiteralPath (Join-Path $seriesPath 'stop-after-pair')) { throw 'Series closed to new pairs by the integration owner' }
$rosterPath = Get-AirkCheckedPath (Resolve-Path $Roster).Path $private
$fixturePath = Get-AirkCheckedPath (Resolve-Path $Fixture).Path $private
$runtime = Get-AirkCheckedPath (Resolve-Path $Airkctl).Path $private
$sealPath = Join-Path (Split-Path $fixturePath -Parent) 'native-receipt.json'
$seal = Get-Content -Raw -LiteralPath $sealPath | ConvertFrom-Json
$runtimeHash = (Get-FileHash -LiteralPath $runtime).Hash
if ($runtimeHash -ne $seal.bins.'airkctl.exe') { throw 'airkctl differs from the sealed native pair' }
$spec = Get-Content -LiteralPath $rosterPath -Raw | ConvertFrom-Json
$rows = @($spec.tasks | Where-Object id -CEQ $Task)
if ($spec.schema -ne 'airk.private.heron-matched-inputs/1' -or $rows.Count -ne 1 -or
    $Task -in $spec.excluded -or $Task -notmatch '^[a-zA-Z0-9-]+$') {
    throw "Task is outside the frozen roster: $Task"
}
$row = $rows[0]
$prepared = Join-Path $spec.snapshots "$Task/prepared.json"
if ((Get-FileHash -LiteralPath $row.task).Hash -ne $row.sha256 -or
    (Get-FileHash -LiteralPath $prepared).Hash -ne $row.prepared_sha256) {
    throw "Frozen task or prepared receipt changed: $Task"
}
$ready = Get-Content -LiteralPath (Join-Path $fixturePath 'ready.json') -Raw | ConvertFrom-Json
if (-not $ready.revision -or $ready.pid -ne $seal.pid -or -not (Get-Process -Id $ready.pid -ErrorAction SilentlyContinue)) {
    throw 'The private native fixture has no live readiness receipt'
}

$sourceDrive = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($seriesPath))
$cacheDrive = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($env:LOCALAPPDATA))
if ($sourceDrive.Name -eq $cacheDrive.Name) { throw 'Heron reservations require separate source and cache volumes' }
$startD = $sourceDrive.AvailableFreeSpace
$startC = $cacheDrive.AvailableFreeSpace
if (($OtherSourceReservation -gt 0 -or $OtherCacheReservation -gt 0) -and [string]::IsNullOrWhiteSpace($OtherReservationOwner)) {
    throw 'Name the active owner of concurrent physical-volume reservations'
}
$aggregateD = [decimal]$SourceVolumeReservation + $OtherSourceReservation
$aggregateC = [decimal]$CacheVolumeReservation + $OtherCacheReservation
if ($SourceVolumeReservation -le 0 -or $CacheVolumeReservation -le 0 -or
    $startD - $aggregateD -lt 200GB -or $startC - $aggregateC -lt 100GB) {
    throw 'Insufficient space for the requested Heron reservation and free-space floors'
}
$null = Assert-AirkOutputPathObservation $seriesPath $private $identity
if (-not (Test-Path -LiteralPath $seriesPath)) {
    $null = New-Item -ItemType Directory -Path $seriesPath
}
$null = Assert-AirkCreatedOutput $seriesPath $private $sid
$stamp = [DateTime]::UtcNow.ToString('yyyyMMddTHHmmssfffffffZ')
$receipt = Join-Path $seriesPath "disk-$Task-r$Repeat-$stamp.json"
$null = Assert-AirkOutputPathObservation $receipt $private $identity
$arms = if ($Part -eq 1) { 'plain','cover-only' } else { 'small-map','default-map' }
if ($Study4BProof) {
    if ($Part -ne 1 -or $G1TimingReplay) { throw 'The 4B pair shares the Part 1 budget and requires its own task proof' }
    $arms = @('study-no4b','study-4b')
    $proofPath = Get-AirkCheckedPath (Resolve-Path -LiteralPath $Study4BProof).Path $private
}
if ($G1TimingReplay) {
    if ($Part -ne 1 -or $Task -cne 'servicewire-G1') { throw 'G1 edit-only timing contrast must use Part 1 and servicewire-G1' }
    $arms = @('edit-only')
    $replayPath = Get-AirkCheckedPath (Resolve-Path -LiteralPath $G1TimingReplay).Path $private
}
$ceiling = if ($PSBoundParameters.ContainsKey('CeilingUsd')) { "$CeilingUsd" } elseif ($Part -eq 1) { '25' } else { '20' }
$info = [Diagnostics.ProcessStartInfo]::new((Get-Command python -CommandType Application | Select-Object -First 1).Source)
$info.UseShellExecute = $false
$info.CreateNoWindow = $true
$info.RedirectStandardOutput = $true
$info.RedirectStandardError = $true
$info.WorkingDirectory = $repo
foreach ($argValue in @('-u','-B',(Join-Path $PSScriptRoot 'study_series.py'),
    '--series',$seriesPath,'--snapshots',$spec.snapshots,'--repos',(Resolve-Path $Repositories).Path,
    '--tasks',$row.task,'--repeats','1','--first-repeat',"$Repeat",'--model','claude-sonnet-5-5',
    '--actor-profiles',$spec.actor_profiles,'--heron-fixture',$fixturePath,'--airkctl',$runtime,
    '--heron-part',"$Part",'--ceiling',$ceiling,'--reserve-per-session','1','--arms') + $arms) {
    $info.ArgumentList.Add($argValue)
}
if ($PSBoundParameters.ContainsKey('CeilingUsd')) {
    $info.ArgumentList.Add('--user-raised-ceiling')
}
if ($Study4BProof) {
    $info.ArgumentList.Add('--study-4b-proof')
    $info.ArgumentList.Add($proofPath)
}
if ($G1TimingReplay) {
    $info.ArgumentList.Add('--g1-timing-replay')
    $info.ArgumentList.Add($replayPath)
}
if ($InterruptedMarkerSha256) {
    if ($Part -ne 2 -or -not $FrozenPredecessor) { throw 'A disk-stop marker requires its closed Part 2 predecessor' }
    $info.ArgumentList.Add('--interrupted-marker-sha256')
    $info.ArgumentList.Add($InterruptedMarkerSha256)
}
foreach ($prior in $FrozenPredecessor) {
    $priorPath = Get-AirkCheckedPath (Resolve-Path -LiteralPath $prior).Path $private
    $info.ArgumentList.Add('--frozen-predecessor')
    $info.ArgumentList.Add($priorPath)
}
$minD = $startD
$minC = $startC
$limitHit = $false
$child = [Diagnostics.Process]::Start($info)
$stdout = $child.StandardOutput.ReadToEndAsync()
$stderr = $child.StandardError.ReadToEndAsync()
try {
    do {
        $finished = $child.WaitForExit(1000)
        $minD = [Math]::Min($minD, $sourceDrive.AvailableFreeSpace)
        $minC = [Math]::Min($minC, $cacheDrive.AvailableFreeSpace)
        $limitHit = ($minD -lt 200GB -or $minC -lt 100GB -or $startD - $minD -gt $aggregateD -or $startC - $minC -gt $aggregateC)
        if ($limitHit -and -not $finished) {
            $child.Kill($true)
            $child.WaitForExit()
        }
    } until ($finished -or $limitHit)
    $exitCode = $child.ExitCode
} finally {
    if (-not $child.HasExited) { $child.Kill($true); $child.WaitForExit() }
    $outputText = $stdout.GetAwaiter().GetResult()
    $errorText = $stderr.GetAwaiter().GetResult()
    if ($outputText) { [Console]::Out.WriteLine($outputText.TrimEnd()) }
    if ($errorText) { [Console]::Error.WriteLine($errorText.TrimEnd()) }
    $child.Dispose()
    $observation = [ordered]@{
        task=$Task; part=$Part; repeat=$Repeat; airkctl_sha256=$runtimeHash; roster_sha256=(Get-FileHash $rosterPath).Hash
        other_owner=$OtherReservationOwner; other_source=$OtherSourceReservation; other_cache=$OtherCacheReservation
        start_utc=$stamp; end_utc=[DateTime]::UtcNow.ToString('o'); exit_code=$exitCode; limit_hit=$limitHit
        source_start=$startD; source_min=$minD; source_reservation=$SourceVolumeReservation
        cache_start=$startC; cache_min=$minC; cache_reservation=$CacheVolumeReservation
    }
    $null = Assert-AirkOutputPathObservation $receipt $private $identity
    [IO.File]::WriteAllText($receipt, ($observation | ConvertTo-Json))
    $null = Assert-AirkCreatedOutput $receipt $private $sid
}
if ($limitHit) { throw "Heron exceeded its disk reservation. See $receipt" }
exit $exitCode
