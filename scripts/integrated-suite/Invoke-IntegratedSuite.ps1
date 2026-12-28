# SPDX-License-Identifier: Apache-2.0
#requires -Version 7.0
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Airk,
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{32}$')][string]$DisposableInstallId,
    [string]$SeedReceipt,
    [ValidateSet(1, 2, 3, 4, 8, 9, 10)][int[]]$Section = @(1, 2, 3, 4, 8),
    [ValidateSet('1','1.1','1.2','1.3','1.4','1.4-path','1.4-version-flag','1.4-version','1.5','1.7',
        '2','2.1','2.2','2.3','2.3-signed-in','2.4','3','3.4','3.5','4','4.1','4.2','4.3','4.4','4.5','4.7','4.8',
        '8','8.1','8.2','8.3','8.4','8.5','8.6','9','10')]
    [string[]]$Skip = @(),
    [string]$InstallerPath,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$InstallerSha256,
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$UpgradeVersion,
    [string]$UpgradeFixtureRoot,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$UpgradePayloadInventorySha256,
    [switch]$UpgradeInstalled,
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version = '1.10.2',
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$PredecessorVersion = '1.9.15',
    [string]$RepoRoot = 'D:\code\github\munarium',
    [string]$ReceiptDir,
    [ValidateRange(30, 86400)][int]$ReadinessSeconds = 7200,
    [ValidateRange(1, 120)][int]$PollSeconds = 15,
    [ValidateRange(1, 120)][int]$SearchDeadlineSeconds = 60,
    [int]$AdminDebugPort,
    [switch]$BeforeInstall,
    [switch]$VerifyInstalledOnly,
    [switch]$ReadOnly,
    [switch]$AcknowledgeInstallReset,
    [switch]$Interactive,
    [switch]$WhatIf
)

if (9 -in $Section) { throw 'Decision 77 moved section 9 to Invoke-KeepDataSuite.ps1. Use that runner with -Section 9 with the bound disposable seed.' }

class SuiteDependencyException : Exception {
    SuiteDependencyException([string]$Message) : base($Message) {}
}

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$checkout = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$repo = [IO.Path]::GetFullPath($RepoRoot)
$temp = [IO.Path]::GetFullPath($env:TEMP)
$runId = [guid]::NewGuid().ToString('N')
$sessionName = "airk-integrated-$runId"
$scratch = Join-Path $temp $sessionName
$empty = Join-Path $scratch 'unindexed'
$smoke = Join-Path $scratch 'airk-smoke'
$smokeName = "airk-smoke-$runId"
$smokeSetName = "integrated-suite-$runId"
$smokeLine = 'Synthetic test evidence for pin_matrix_root.'
$smokeText = @('# pin_matrix_root integration fixture', $smokeLine)
$smokeCell = '240 requests a minute'
$installRoot = [IO.Path]::GetDirectoryName([IO.Path]::GetDirectoryName([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($Airk))))
$defaultBin = Join-Path $installRoot 'program/bin'
$expectedCli = Join-Path $defaultBin 'airk.exe'
$sid = 'S-1-5-21-3678370870-3858642417-826968105-1002'
$cases = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'munarium-queries.json') -Raw | ConvertFrom-Json -AsHashtable
$probeScript = Join-Path $PSScriptRoot 'installed-probe.ps1'
. (Join-Path $PSScriptRoot 'SuiteBinding.ps1')
if (!$ReceiptDir) { $ReceiptDir = 'temp/integrated-suite/' + [DateTime]::UtcNow.ToString('yyyyMMddTHHmmss.fffffffZ') }
$receipt = [IO.Path]::GetFullPath($ReceiptDir, $checkout)
$results = [Collections.Generic.List[object]]::new()
$started = [DateTime]::UtcNow
$utf8 = [Text.UTF8Encoding]::new($false)
$cli = 'airk'
$startSpace = $null
$identity = $null
$originalPath = $env:Path

function Require([bool]$Condition, [string]$Reason) {
    if (!$Condition) { throw $Reason }
}

function Contains-Path([string]$Parent, [string]$Path) {
    $base = $Parent.TrimEnd('\', '/')
    return $Path -ieq $base -or $Path.StartsWith($base + '\', [StringComparison]::OrdinalIgnoreCase)
}

function Save-Text([string]$Path, [AllowEmptyString()][string]$Text, [string]$Root = $checkout) {
    Assert-AirkOutputPathObservation -Path $Path -Root $Root -Identity $identity | Out-Null
    $stream = [IO.File]::Open($Path, [IO.FileMode]::CreateNew)
    try {
        $writer = [IO.StreamWriter]::new($stream, $utf8)
        try { $writer.Write($Text) } finally { $writer.Dispose() }
    } finally { $stream.Dispose() }
    Assert-AirkCreatedOutput -Path $Path -Root $Root -ExpectedSid $sid | Out-Null
}

function Make-Directory([string]$Path, [string]$Root) {
    if (Test-Path -LiteralPath $Path -PathType Container) { return }
    Make-Directory ([IO.Path]::GetDirectoryName($Path)) $Root
    Assert-AirkOutputPathObservation -Path $Path -Root $Root -Identity $identity | Out-Null
    [IO.Directory]::CreateDirectory($Path) | Out-Null
    Assert-AirkCreatedOutput -Path $Path -Root $Root -ExpectedSid $sid | Out-Null
}

function Format-Command([string[]]$Words) {
    '& ' + (($Words | ForEach-Object { "'" + $_.Replace("'", "''") + "'" }) -join ' ')
}

function Record-Step($Step, [string]$Verdict, [string]$Reason) {
    $Step.verdict = $Verdict
    $Step.reason = $Reason
    $outFile = $Step.id + '.stdout.txt'
    $errFile = $Step.id + '.stderr.txt'
    Save-Text (Join-Path $receipt $outFile) $Step.stdout
    Save-Text (Join-Path $receipt $errFile) $Step.stderr
    $log = [ordered]@{
        id = $Step.id; verdict = $Verdict; reason = $Reason; command = $Step.command
        argv = $Step.argv; cwd = $Step.cwd; exit_code = $Step.exit_code
        elapsed_ms = $Step.elapsed_ms; stdout = $outFile; stderr = $errFile
    }
    Save-Text (Join-Path $receipt ($Step.id + '.json')) (ConvertTo-Json -InputObject $log -Depth 12)
    $results.Add($log)
    Write-Host "$Verdict $($Step.id) $Reason"
    $Step
}

function New-Step([string]$Id, [string]$Command, [string]$Directory, [string[]]$Argv) {
    [ordered]@{
        id = $Id; command = $Command; argv = $Argv; cwd = $Directory
        exit_code = $null; elapsed_ms = 0; stdout = ''; stderr = ''; verdict = $null; data = $null
    }
}

function Test-OperatorSkip([string]$Id) {
    foreach ($selection in $Skip) {
        if ($Id -eq $selection -or ($selection -notmatch '-' -and
                ($Id.StartsWith("$selection.") -or $Id.StartsWith("$selection-")))) {
            return $true
        }
    }
    return $false
}

function Skip-Step([string]$Id, [string]$Reason, [string]$Command = '') {
    if ($WhatIf) { Write-Host "$Id [conditional] $Command ($Reason)"; return }
    Record-Step (New-Step $Id $Command $empty @()) SKIPPED $Reason | Out-Null
}

function Record-Conditional([string]$Id, [string]$Reason) {
    if (!$WhatIf) { Record-Step (New-Step $Id '' $empty @()) NOT_APPLICABLE $Reason | Out-Null }
}

function Start-Logged([string]$Id, [string]$Exe, [string[]]$Arguments, [string]$Directory, [switch]$PrivateRead) {
    $words = if ($PrivateRead) { @($Exe, $Arguments[0]) } else { @($Exe) + $Arguments }
    $step = New-Step $Id (Format-Command $words) $Directory $words
    if (Test-OperatorSkip $Id) {
        if ($WhatIf) { Skip-Step $Id 'Omitted by -Skip.' $step.command }
        return @{ step = $step; skipped = $true }
    }
    if ($WhatIf) {
        Write-Host "$Id [$Directory] $($step.command)"
        return $null
    }
    Assert-AirkCurrentToken $identity
    $settings = [Diagnostics.ProcessStartInfo]::new()
    $settings.FileName = $Exe
    $settings.WorkingDirectory = $Directory
    $settings.UseShellExecute = $false
    $settings.RedirectStandardOutput = $true
    $settings.RedirectStandardError = $true
    $settings.RedirectStandardInput = $true
    $settings.StandardOutputEncoding = $utf8
    $settings.StandardErrorEncoding = $utf8
    foreach ($argument in $Arguments) { $settings.ArgumentList.Add($argument) }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    try {
        $child = [Diagnostics.Process]::Start($settings)
        $child.StandardInput.Close()
        return @{
            step = $step; clock = $clock; child = $child; privateRead = $PrivateRead
            out = $child.StandardOutput.ReadToEndAsync(); err = $child.StandardError.ReadToEndAsync()
        }
    } catch {
        $step.stderr = $_.Exception.Message
        return @{ step = $step; clock = $clock; child = $null; privateRead = $PrivateRead }
    }
}

function Complete-Logged($Run, [scriptblock]$ResultCheck, [int]$Seconds) {
    if ($WhatIf) { return $null }
    $step = $Run.step
    if ($Run.skipped) { return (Record-Step $step SKIPPED 'Omitted by -Skip.') }
    try {
        Require ($null -ne $Run.child) "Process could not start. See stderr."
        $left = [Math]::Max(0, 1000 * $Seconds - [int]$Run.clock.ElapsedMilliseconds)
        $finished = $Run.child.WaitForExit($left)
        if (!$finished) {
            if (!$Run.child.HasExited) { $Run.child.Kill() }
            $Run.child.WaitForExit(2000) | Out-Null
        }
        $step.elapsed_ms = $Run.clock.ElapsedMilliseconds
        if ($Run.child.HasExited) { $step.exit_code = $Run.child.ExitCode }
        if ($Run.out.Wait(2000)) { $step.stdout = $Run.out.Result }
        if ($Run.err.Wait(2000)) { $step.stderr = $Run.err.Result }
        Require $finished "Command exceeded its $Seconds second wall deadline."
        $step.data = & $ResultCheck $step
        if ($Run.privateRead) { $step.stdout = ''; $step.stderr = '' }
        Record-Step $step PASS 'Observed the expected result.'
    } catch {
        $step.elapsed_ms = $Run.clock.ElapsedMilliseconds
        if ($Run.privateRead) {
            $step.stdout = ''; $step.stderr = ''
            Record-Step $step FAIL 'Private search returned an unexpected result.'
        } else {
            Record-Step $step FAIL $_.Exception.Message
        }
    } finally {
        if ($Run.child) { $Run.child.Dispose() }
    }
}

function Run-Native(
    [string]$Id, [string]$Exe, [string[]]$Arguments, [string]$Directory,
    [scriptblock]$ResultCheck = { param($nativeResult) Assert-Exit $nativeResult }, [int]$Seconds = 120,
    [switch]$PrivateRead
) {
    Complete-Logged (Start-Logged $Id $Exe $Arguments $Directory -PrivateRead:$PrivateRead) $ResultCheck $Seconds
}

function Assert-Exit($Step, [int]$Code = 0) {
    Require ($null -ne $Step.exit_code) 'No native exit code was observed. See stdout and stderr.'
    Require ($Step.exit_code -eq $Code) "Expected exit $Code, got $($Step.exit_code). See stdout and stderr."
}

function Read-Json([string]$Text) {
    ConvertFrom-Json -InputObject $Text -AsHashtable -Depth 100
}

# One public command: its airk.cli/1 data, or the error of an expected refusal.
# The check of a refusal also gets the document that the reply keeps beside its error.
function Air(
    [string]$Id, [string[]]$Arguments, [string]$Directory = $empty,
    [scriptblock]$BodyCheck = { param($body) }, [int]$Seconds = 120, [hashtable]$Refusal, [switch]$PrivateRead
) {
    Run-Native $Id $cli ($Arguments + @('--json')) $Directory {
        param($nativeResult)
        Require ($null -ne $nativeResult.exit_code) 'No native exit code was observed. See stdout and stderr.'
        $reply = Read-PublicReply (Get-PublicName $Arguments) $nativeResult.stdout $nativeResult.stderr $nativeResult.exit_code $Refusal
        $kept = if ($Refusal) { (Read-Json $nativeResult.stdout).data }
        & $BodyCheck $reply $kept | Out-Null
        $reply
    } $Seconds -PrivateRead:$PrivateRead
}

# Setup's own commands, and every command of a 1.9 predecessor, print a bare document.
function Air-Bare(
    [string]$Id, [string[]]$Arguments, [string]$Directory = $empty, [scriptblock]$BodyCheck = { param($body) }
) {
    Run-Native $Id $cli ($Arguments + @('--output', 'json')) $Directory {
        param($nativeResult)
        Assert-Exit $nativeResult
        $document = Read-Json $nativeResult.stdout
        & $BodyCheck $document | Out-Null
        $document
    }
}

function Air-Installed([string]$InstalledVersion, [string]$Id, [string[]]$Arguments,
    [scriptblock]$BodyCheck = { param($body) }) {
    if (Test-PublicCli $InstalledVersion) { Air $Id $Arguments $empty $BodyCheck }
    else { Air-Bare $Id $Arguments $empty $BodyCheck }
}

function Need-Pass($Step) {
    if (!$WhatIf -and $Step.verdict -ne 'PASS') {
        throw [SuiteDependencyException]::new("Dependency $($Step.id) is $($Step.verdict). See its receipt.")
    }
}

function Invoke-SuiteGroup([string]$GroupId, [scriptblock]$GroupAction) {
    if (Test-OperatorSkip $GroupId) {
        Skip-Step $GroupId 'Omitted by -Skip.'
        return
    }
    try {
        & $GroupAction
    } catch [SuiteDependencyException] {
        Skip-Step "$GroupId-blocked" $_.Exception.Message
    }
}

function Observe([string]$Id, [string]$Command, [scriptblock]$Action) {
    if ($WhatIf) {
        if (Test-OperatorSkip $Id) { Skip-Step $Id 'Omitted by -Skip.' $Command }
        else { Write-Host "$Id [$empty] $Command" }
        return
    }
    $s = New-Step $Id $Command $empty @()
    if (Test-OperatorSkip $Id) { return (Record-Step $s SKIPPED 'Omitted by -Skip.') }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    try {
        $s.data = & $Action
        $s.stdout = ConvertTo-Json -InputObject $s.data -Depth 100
        $s.exit_code = 0
        $verdict = 'PASS'
        $reason = 'Observed the expected result.'
    } catch {
        $s.stderr = $_.Exception.Message
        $s.exit_code = 1
        $verdict = 'FAIL'
        $reason = $s.stderr
    }
    $s.elapsed_ms = $clock.ElapsedMilliseconds
    Record-Step $s $verdict $reason
}

function Operator([string]$Id, [string]$Instruction) {
    if (Test-OperatorSkip $Id) { Skip-Step $Id 'Omitted by -Skip.' $Instruction; return }
    if (!$Interactive -and !$WhatIf) { Skip-Step $Id 'Operator evidence requires -Interactive.' $Instruction; return }
    if ($WhatIf) { Write-Host "$Id [operator] $Instruction"; return }
    Write-Host $Instruction
    $s = New-Step $Id $Instruction $empty @()
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $verdict = (Read-Host 'Result (PASS, FAIL or SKIPPED)').ToUpperInvariant()
    $evidence = Read-Host 'Observation and relative receipt or screenshot path'
    if ($verdict -notin 'PASS','FAIL','SKIPPED' -or !$evidence) {
        $verdict = 'FAIL'
        $evidence = 'An operator verdict and evidence are required.'
    }
    $s.stdout = $evidence
    $s.elapsed_ms = $clock.ElapsedMilliseconds
    Record-Step $s $verdict $evidence
}

function Disk-Space {
    foreach ($drive in 'C', 'D') {
        $volume = [IO.DriveInfo]::new($drive)
        @{ drive = $drive; free_bytes = $volume.AvailableFreeSpace }
    }
}

function Refresh-UserPath {
    $env:Path = [Environment]::GetEnvironmentVariable('Path', 'User') + ';' +
                [Environment]::GetEnvironmentVariable('Path', 'Machine')
}

function Select-Airk([string]$ResolutionId) {
    $resolution = Observe $ResolutionId 'Resolve airk from the refreshed User and Machine PATH' {
        $fallback = $false
        $resolved = Get-Command airk -ErrorAction SilentlyContinue
        if (!$resolved -and (Test-Path -LiteralPath $expectedCli -PathType Leaf)) {
            $env:Path = "$defaultBin;$env:Path"
            $resolved = Get-Command airk -ErrorAction SilentlyContinue
            $fallback = $true
        }
        Require ($null -ne $resolved) "No airk was found on the refreshed PATH or at $expectedCli."
        Write-Host "Resolved airk: $($resolved.Source) [$($resolved.CommandType)]"
        Require ($resolved.CommandType -eq 'Application' -and $resolved.Source -ieq $expectedCli) "Resolved airk to '$($resolved.Source)' [$($resolved.CommandType)]. Expected $expectedCli."
        @{ path = $resolved.Source; used_default_bin_fallback = $fallback }
    }
    Need-Pass $resolution
    if (!$WhatIf) { $script:cli = $resolution.data.path }
}

function Check-Installer([string]$Id = '1.2') {
    if (!$WhatIf -and (!$InstallerPath -or !$InstallerSha256)) {
        Skip-Step $Id 'Provide -InstallerPath and -InstallerSha256 from the reviewed build receipt.'
        return
    }
    $installer = if ($InstallerPath) { $InstallerPath } else { '<installer.exe>' }
    Observe $Id ("Get-AuthenticodeSignature, Get-FileHash -Algorithm SHA256 and Get-Item for " + (Format-Command @($installer))) {
        $script:approvedInstaller = (Resolve-Path -LiteralPath $installer).Path
        $signature = Get-AuthenticodeSignature -LiteralPath $approvedInstaller
        $digest = Get-FileHash -LiteralPath $approvedInstaller -Algorithm SHA256
        $details = @{
            path = $approvedInstaller; bytes = (Get-Item -LiteralPath $approvedInstaller).Length
            signature = $signature.Status.ToString(); signer = $signature.SignerCertificate.Subject
            sha256 = $digest.Hash; expected_sha256 = $InstallerSha256
        }
        if ($details.signature -ne 'Valid' -or $details.signer -notmatch '(?:^|,\s*)(?:CN|O)=Ioka LLC(?:,|$)' -or $digest.Hash -ne $InstallerSha256) {
            throw "Installer authentication failed. Observation: $(ConvertTo-Json $details -Compress)"
        }
        $details
    }
}

function Check-Health($Health, [string]$ExpectedVersion = $version) {
    Require ($Health.version -eq $ExpectedVersion -and $Health.instance -and $null -ne $Health.build -and $null -eq $Health.build_error) "Health lacks verified AIRK $ExpectedVersion build metadata."
}

# The health of the running service, as the public status shows it.
function Air-Health([string]$Id, [string]$ExpectedVersion = $version, [scriptblock]$HealthCheck = { param($health) }) {
    Air $Id @('service','status') $empty {
        param($d)
        Require ($d.service.state -eq 'running') 'The service is not running.'
        Check-Health $d.service.health $ExpectedVersion
        & $HealthCheck $d.service.health | Out-Null
    }
}

function Check-Inventory($Inventory) {
    foreach ($kind in 'program', 'data', 'state', 'cache', 'logs') {
        Require (@($Inventory.locations | Where-Object { $_.kind -eq $kind -and [IO.Path]::IsPathFullyQualified($_.path) }).Count -eq 1) "Missing or ambiguous storage location: $kind."
    }
}

function Check-DoctorStorage($Doctor) {
    Require ($Doctor.storage.state -eq 'available') 'The storage inventory is unavailable.'
    Check-Inventory $Doctor.storage.inventory
}

function Get-StoragePath($Doctor, [string]$Kind) {
    ($Doctor.storage.inventory.locations | Where-Object kind -eq $Kind).path
}

function Get-InstallationTrees {
    @(Get-ChildItem -LiteralPath $env:LOCALAPPDATA -Directory -Filter 'airk-setup-recovery-*' -Force).FullName
}

# Setup may replace only the seed that the suite created. The first call binds its record, and
# the call directly before Setup must find the same one.
function Assert-SuiteSeed {
    $live = Read-SlotInstallation $env:LOCALAPPDATA
    Assert-SeedCreation $SeedReceipt $live $DisposableInstallId $installRoot
    if ($script:seedRecord -and $live.record_sha256 -cne $script:seedRecord) { throw 'seed_record_changed: the installation is no longer the one that this run started with.' }
    $script:seedRecord = $live.record_sha256
}

# Setup changes nothing over a healthy copy of the same version unless the caller approves `repair`.
function Install-Candidate([string]$Id, [switch]$Repair, [switch]$Replace) {
    $arguments = @("/DIR=$installRoot\program", "/DATA=$installRoot", "/CACHE=$installRoot")
    if (!$Interactive) { $arguments = @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/SP-') + $arguments }
    if ($Repair) {
        if ($Interactive) { Write-Host 'In Setup, choose Repair. Reuse would change nothing.' } else { $arguments += '/AIRKAPPROVE=repair' }
    }
    if ($Replace) { $arguments += '/AIRKAPPROVE=replace' }
    if ($AcknowledgeInstallReset) { $arguments += '/ACKNOWLEDGE-RESET=1' }
    $innoLog = Join-Path $receipt "$Id-setup.log"
    $arguments += "/LOG=$innoLog"
    $installer = if ($WhatIf) { '<verified installer.exe>' } else { $approvedInstaller }
    if (!$WhatIf) {
        Require ((Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash -eq $InstallerSha256) 'Installer changed after authentication.'
        $treesBefore = Get-InstallationTrees
        Assert-AirkOutputPathObservation -Path $innoLog -Root $checkout -Identity $identity | Out-Null
        Assert-AirkDirectoryPolicy (Get-Acl -LiteralPath $env:LOCALAPPDATA) $identity
        Assert-AirkDirectoryPolicy (Get-Acl -LiteralPath $temp) $identity
        foreach ($root in @($installRoot, (Join-Path $env:LOCALAPPDATA 'AIRK'))) {
            Get-AirkCheckedPath $root $env:LOCALAPPDATA | Out-Null
            if (Test-Path -LiteralPath $root -PathType Container) {
                Assert-AirkDirectoryPolicy (Get-Acl -LiteralPath $root) $identity
                foreach ($directory in Get-ChildItem -LiteralPath $root -Force -Directory) {
                    Assert-AirkOutputPathObservation -Path $directory.FullName -Root $env:LOCALAPPDATA -Identity $identity | Out-Null
                    Assert-AirkDirectoryPolicy (Get-Acl -LiteralPath $directory.FullName) $identity
                }
            }
        }
    }
    if (!$WhatIf) { Assert-SuiteSeed }
    $setup = Run-Native $Id $installer $arguments $empty {
        param($s)
        Assert-AirkCreatedOutput -Path $innoLog -Root $checkout -ExpectedSid $sid | Out-Null
        Assert-Exit $s
    } 1800
    Observe "$Id-retained" 'Inventory new %LOCALAPPDATA%\airk-setup-recovery-* folders and capture leftovers.txt and leftovers-summary.txt' {
        $folders = @(Get-InstallationTrees | Where-Object { $_ -notin $treesBefore })
        $observed = @(foreach ($folder in $folders) {
            Assert-AirkCreatedOutput -Path $folder -Root $env:LOCALAPPDATA -ExpectedSid $sid | Out-Null
            foreach ($item in Get-ChildItem -LiteralPath $folder -Force -Recurse) {
                Assert-AirkOutputPathObservation -Path $item.FullName -Root $env:LOCALAPPDATA -Identity $identity | Out-Null
                if (!$item.PSIsContainer -and $item.Name -in 'leftovers.txt','leftovers-summary.txt','wrapper-outcome.txt') {
                    Require ($item.Length -le 2MB) "Installer evidence exceeds 2 MiB: $($item.Name)."
                    $name = "$Id-$($item.Directory.Name)-$($item.Name)"
                    Save-Text (Join-Path $receipt $name) ([IO.File]::ReadAllText($item.FullName))
                    @{ original = $item.FullName; captured = $name }
                }
            }
        })
        @{ recovery_folders = $folders; evidence = $observed }
    } | Out-Null
    if ($Interactive -and ($WhatIf -or $setup.verdict -eq 'PASS')) {
        Operator "$Id-display" 'Capture the completion dialog at current scaling. If leftovers are reported, check the notice at 150% and 175%, including the OK button and full report path.' | Out-Null
    }
    Need-Pass $setup
    if (!$WhatIf) { Refresh-UserPath }
    Select-Airk "$Id-cli-resolution"
    Check-SetupReceipt "$Id-receipt"
}

function Check-SetupReceipt([string]$Id) {
    Air-Bare $Id @('service','setup-receipt') $empty {
        param($d)
        Require ($d.closed -eq $true -and $d.successful -eq $true -and $d.receipt) 'No closed, successful setup receipt.'
    } | Out-Null
}

function Check-StartState([bool]$PreInstall) {
    $expectedVersion = if ($PreInstall) { $PredecessorVersion } else { $version }
    Run-Native '1.1-path' 'where.exe' @('airk') $empty | Out-Null
    Air-Installed $expectedVersion '1.1-install' @('version') { param($d) Require ($d.version -eq $expectedVersion) "Expected $expectedVersion." } | Out-Null
    Air-Installed $expectedVersion '1.1-service' @('service','status') {
        param($d)
        Require ($d.service.state -in 'running','not_running','incompatible') 'No initial service observation.'
    } | Out-Null
    Observe '1.1-disk' '[IO.DriveInfo]::AvailableFreeSpace for C: and D:' { Disk-Space } | Out-Null
    Observe '1.1-mcp-routing' 'Inspect AIRK MCP connector URLs without starting a client' {
        $paths = @((Join-Path $checkout '.mcp.json'), (Join-Path $checkout '.codex/config.toml')) |
            Where-Object { Test-Path -LiteralPath $_ -PathType Leaf }
        $urls = @($paths | ForEach-Object {
            [regex]::Matches((Get-Content -LiteralPath $_ -Raw), 'https?://(?:127\.0\.0\.1|localhost):\d+/mcp\b').Value
        })
        Require (@($urls | Where-Object { $_ -ne 'https://127.0.0.1:61021/mcp' }).Count -eq 0) 'A checked-in MCP URL differs from the plan.'
        @{ config_files = @($paths); urls = $urls; note = 'Verify active agent binding separately before setup.' }
    } | Out-Null
}

# The number of sign-in tasks that the installation must have. A new installation does not register
# startup at sign-in, and Setup keeps the choice of the installation it works on (installers/CONTRACT.md).
# AIRK before 1.9.202 registered it, so a seed of such a version still has its task after a replacement.
# The receipt written at the creation of the seed names that version. Without one the seed must be new.
function Get-ExpectedLoginTasks {
    if (!$SeedReceipt) { return 0 }
    Assert-SeedCreation $SeedReceipt (Read-SlotInstallation $env:LOCALAPPDATA) $DisposableInstallId $installRoot
    $created = (Read-Json ([IO.File]::ReadAllText($SeedReceipt))).version
    if ([version]$created -lt [version]'1.9.202') { 1 } else { 0 }
}

function Check-Installed {
    Run-Native '1.4-path' 'where.exe' @('airk') $empty {
        param($s)
        Assert-Exit $s
        $paths = @($s.stdout.Trim() -split '\r?\n')
        Require ($paths.Count -eq 1 -and $paths[0] -ieq $expectedCli) 'PATH must contain only the installed airk.exe.'
    } | Out-Null
    Run-Native '1.4-version-flag' $cli @('--version') $empty {
        param($s)
        Assert-Exit $s
        Require ($s.stdout.Trim() -eq "airk $version") "Expected airk $version."
    } | Out-Null
    Air '1.4-version' @('version') $empty {
        param($d)
        Require ($d.version -eq $version -and $d.installation.state -eq 'complete' -and $d.installation.pair -eq 'exact') 'The installed pair differs from the candidate.'
    } | Out-Null
    $serviceStatus = Air '1.5-status' @('service','status') $empty {
        param($d) Require ($d.service.state -eq 'running') 'The service is not running.'
    }
    $health = Air-Health '1.5-health'
    if ($WhatIf -or !$VerifyInstalledOnly -or $serviceStatus.data.service.state -eq 'running') {
        $inventory = Air '1.5-inventory' @('doctor') $empty { param($d) Check-DoctorStorage $d }
    } else {
        Skip-Step '1.5-inventory' 'Read-only verification requires a running service for inventory.'
    }
    Air '1.7-login' @('service','settings') $empty {
        param($d)
        $registered = (Get-ExpectedLoginTasks) -eq 1
        Require ($d.login.supported -eq $true -and $d.keep_running -eq $true) 'The service settings differ from a new installation.'
        Require ($d.login.registered -is [bool] -and $d.login.registered -eq $registered) "Expected login.registered to be $registered for this seed. A seed from before 1.9.202 needs its -SeedReceipt."
    } | Out-Null
    $program = if ($inventory) { Get-StoragePath $inventory.data 'program' }
    if (!$WhatIf -and (!$program -or !$health.data.service.health.process_id)) {
        Need-Pass (Observe '1.7-process-binding' 'Bind the installed program to service.health' {
            Assert-CpuProcessBinding $program $health.data.service.health.process_id
        })
    }
    Observe '1.7-processes' 'Get-CimInstance Win32_Process; Invoke-CimMethod GetOwnerSid; Get-ScheduledTask' {
        $processes = @(Get-CimInstance Win32_Process -Filter "Name = 'airksvc.exe' OR Name = 'airk.exe'")
        $process = @($processes | Where-Object ProcessId -eq $health.data.service.health.process_id)
        Require ($process.Count -eq 1 -and $process[0].ExecutablePath -and (Contains-Path $program $process[0].ExecutablePath)) 'The health process is not the installed service image.'
        $owner = Invoke-CimMethod -InputObject $process[0] -MethodName GetOwnerSid
        $serviceProcesses = @($processes | Where-Object { $_.ProcessId -eq $process[0].ProcessId -or $_.Name -eq 'airksvc.exe' -or $_.CommandLine -match 'service-login|managed-serve' })
        $tasks = @(Get-ScheduledTask | Where-Object { $_.TaskName -match '^airksvc-|^airk-' } | Where-Object {
            $_.Principal.UserId -in $identity.UserName, $sid, $env:USERNAME
        })
        $expectedTasks = Get-ExpectedLoginTasks
        Require ($owner.Sid -eq $sid -and $serviceProcesses.Count -eq 1) 'Service image ownership or AIRK process count differs.'
        Require ($tasks.Count -eq $expectedTasks) "Expected $expectedTasks AIRK sign-in tasks, found $($tasks.Count)."
        @{ processes = $serviceProcesses | Select-Object Name, ProcessId, ParentProcessId, ExecutablePath; owner_sid = $owner.Sid; tasks = $tasks | Select-Object TaskName,TaskPath,State }
    } | Out-Null
    Check-InstalledCpu $program $health.data.service.health
}

function Check-InstalledCpu($Program, $Health) {
    $image = if ($WhatIf) { '<installed airksvc.exe>' } else { Join-Path $Program 'service/airksvc.exe' }
    if (!$WhatIf) {
        Require ($Health.user -eq $sid -and $Health.process_id -gt 0 -and
            $Health.executable_sha256 -match '^[a-f0-9]{64}$' -and
            (Get-FileHash -LiteralPath $image).Hash -ieq $Health.executable_sha256) 'service_image_mismatch: health must identify the installed service before probing it.'
    }
    Need-Pass (Run-Native '1.8-modules' (Get-Process -Id $PID).Path @('-NoProfile','-File',$probeScript,'-Probe','modules',
        '-Location',$image,'-ExpectedSid',$sid,'-ServiceProcessId',[string]$Health.process_id,'-ImageSha256',[string]$Health.executable_sha256) $empty)
    Need-Pass (Run-Native '1.9-runtime-self-test' $image @('__airk_role','setup-interim','runtime','self-test') $empty {
        param($s)
        Assert-Exit $s
        $d = Read-Json $s.stdout
        Require ($d.self_test -ceq 'passed' -and $d.version) 'The installed service did not pass its runtime self-test.'
    })
}

function No-Project {
    Air '2.1-topics' @('help','--all') $empty {
        param($d)
        Require ($d.topic -ceq 'topics' -and $d.content -match '(?m)^  airk search$') 'Help --all does not list the commands.'
        foreach ($guide in 'cli','overview') { Require ($guide -cin @($d.topics.id)) "Help --all does not list the $guide guide." }
    } | Out-Null
    Air '2.1-cli' @('help','cli') $empty {
        param($d) Require ($d.topic -ceq 'cli' -and $d.title -ceq 'CLI scope and invocation' -and $d.content) 'Help has no CLI guide.'
    } | Out-Null
    Air '2.1-overview' @('help','overview') $empty {
        param($d) Require ($d.topic -ceq 'cli' -and $d.title -ceq 'airk overview' -and
            $d.content.StartsWith('Summarize a project:', [StringComparison]::Ordinal)) 'Help did not describe the overview command.'
    } | Out-Null
    $referenceExpected = (3 -in $Section -and !(Test-OperatorSkip '3')) -or (4 -in $Section -and !(Test-OperatorSkip '4'))
    Air '2.2-library' @('folder','list') $empty {
        param($d)
        if ($referenceExpected) {
            Require ($d.folders -is [array] -and $d.folders.Count -eq 1) 'Expected only the preapproved Munarium folder.'
            Require (!!(Find-Folder $d 'munarium' $repo)) 'The preapproved folder is not Munarium.'
        } else {
            Require ($d.folders -is [array] -and $d.folders.Count -eq 0) 'Expected an empty folder list.'
        }
    } | Out-Null
    Air '2.2-projects' @('group','list') $empty {
        param($d) Require ($d.groups -is [array] -and $d.groups.Count -eq 0) 'Expected no groups.'
    } | Out-Null
    Air '2.2-settings' @('service','settings') $empty {
        param($d) Require ($d.login.Contains('registered')) 'The service settings have no login startup state.'
    } | Out-Null
    Air '2.3-url' @('open','admin','--url') $empty {
        param($d) Require ($d.url -match '^http://127\.0\.0\.1:[1-9][0-9]*/admin/manage/folders$') 'Expected the service Admin address.'
    } | Out-Null
    if (($Interactive -or $WhatIf) -and !(Test-OperatorSkip '2.3-signed-in')) {
        Run-Native '2.3-open' $cli @('open','admin') $empty | Out-Null
    }
    Operator '2.3-signed-in' 'Operator only. Verify that Folders opened in a signed-in Admin browser session.' | Out-Null
    Air '2.4' @('search',$cases.symbols[1].name) $empty -Refusal @{ code = 'scope_required'; exit = 1; retryable = $false } | Out-Null
}

function Find-Folder($List, [string]$FolderName, [string]$FolderRoot) {
    Require ($null -ne $List.catalog_revision -and $List.folders -is [array]) 'The folder list is incomplete.'
    $named = @($List.folders | ForEach-Object { $_.index } | Where-Object name -eq $FolderName)
    Require ($named.Count -le 1) "More than one folder is named $FolderName."
    if ($named.Count -eq 0) { return }
    $index = $named[0]
    $catalogRoot = ([string]$index.backing.root) -replace '^\\\\\?\\', ''
    Require ($index.id -cmatch '^idx_[a-f0-9]{32}$' -and $index.source_import -eq 'complete' -and
        (!$FolderRoot -or $catalogRoot.TrimEnd('\','/') -ieq $FolderRoot.TrimEnd('\','/'))) "The existing $FolderName folder does not match the expected root or source-import state."
    $index
}

# The one folder row of an index command that names one folder.
function Read-FolderRow($Body, [string]$FolderId) {
    $rows = @($Body.folders)
    Require ($rows.Count -eq 1 -and (!$FolderId -or $rows[0].index_id -ceq $FolderId)) 'The reply does not name the expected folder.'
    $rows[0]
}

# Preview one folder. The preview is what a later apply, and the cleanup after it, belong to.
function Review-NewFolder([string]$Id, [string[]]$Command, [string]$Root) {
    $draft = Air "$Id-draft" ($Command + '--preview') $empty {
        param($d)
        $request = $d.draft.request
        # The service reports canonical verbatim paths (\\?\D:\...) with on-disk letter case.
        $draftRoot = ([string]$request.registration.root) -replace '^\\\\\?\\', ''
        $data = ([string]$request.registration.data_root) -replace '^\\\\\?\\', ''
        Require ($d.request_id -and $d.request_digest) 'The preview has no request to apply.'
        Require ($draftRoot.TrimEnd('\','/') -ieq $Root.TrimEnd('\','/') -and [IO.Path]::IsPathFullyQualified($data) -and $request.setup_watch -eq $true) 'The draft must disclose the exact root, separate data location and enabled watch.'
        Require (!(Contains-Path $Root $data) -and !(Contains-Path $data $Root) -and !(Contains-Path $repo $data) -and !(Contains-Path $data $repo)) 'The draft data directory overlaps a source root.'
        Assert-AirkOutputPathObservation -Path $data -Root $env:LOCALAPPDATA -Identity $identity | Out-Null
    }
    Need-Pass $draft
    $draft
}

function Add-ReviewedFolder([string]$Id, [string[]]$Command, $Draft, [string]$Name) {
    $request = if ($WhatIf) { '<request ID of the preview>' } else { $Draft.data.request_id }
    Air "$Id-apply" ($Command + @('--apply',$request)) $empty {
        param($d)
        Require ($d.request_id -ceq $request -and $d.receipt.request_digest -ceq $Draft.data.request_digest) 'The setup receipt does not belong to the reviewed draft.'
        Require ($d.receipt.stage -eq 'ready' -and $d.receipt.index_id -cmatch '^idx_[a-f0-9]{32}$' -and
            $d.receipt.request.name -ceq $Name) 'Setup did not report a ready catalog entry for the expected folder.'
    }
}

function Confirm-IndexReadiness($Status) {
    $discovery = $Status.discovery_readiness

    Require ($Status.index_state -eq 'available' -and $Status.publication -and
        $Status.files -gt 0 -and $discovery.state -eq 'ready') 'The catalog has no ready, nonempty discovery publication.'
    if ($discovery.Contains('committed_artifacts')) {
        Require ($Status.files -eq $discovery.committed_artifacts) 'Published file count disagrees with the completed scan.'
    }
}

function Wait-Index([string]$Id, [string]$Root, [Diagnostics.Stopwatch]$Clock, [string]$IndexId, [switch]$Existing) {
    $statusArgs = @('index','status')
    if ($IndexId) { $statusArgs += @('--in',$IndexId) }
    if ($WhatIf) {
        Air "$Id-poll" $statusArgs $Root | Out-Null
        Write-Host "Repeat successful observations only, every $PollSeconds seconds up to $ReadinessSeconds seconds."
        return
    }
    $lexical = $null
    $discoveryReady = $null
    $sample = 0
    $status = $null
    while ($Clock.Elapsed.TotalSeconds -lt $ReadinessSeconds) {
        $sample++
        $remaining = [Math]::Max(1, [Math]::Min(120, [int][Math]::Floor($ReadinessSeconds - $Clock.Elapsed.TotalSeconds)))
        $status = Air ('{0}-poll-{1:D4}' -f $Id,$sample) $statusArgs $Root {
            param($d)
            $observed = (Read-FolderRow $d $IndexId).index_status
            Require ($observed.discovery_readiness.state -ne 'failed' -and !$observed.discovery_readiness.failure) 'Discovery readiness reports a failure.'
        } $remaining
        if ($status.verdict -ne 'PASS') { break }
        $observed = (Read-FolderRow $status.data $IndexId).index_status
        if ($null -eq $lexical -and $observed.publication -and $observed.files -gt 0) {
            $lexical = $Clock.ElapsedMilliseconds
        }
        if ($observed.discovery_readiness.state -eq 'ready') {
            $discoveryReady = $Clock.ElapsedMilliseconds
            break
        }
        $remainMs = [int][Math]::Max(0, 1000 * $ReadinessSeconds - $Clock.ElapsedMilliseconds)
        Start-Sleep -Milliseconds ([Math]::Min(1000 * $PollSeconds, $remainMs))
    }
    $measurement = [ordered]@{
        existing_index = [bool]$Existing; index_id = $IndexId; polls = $sample
        lexical_observed_ms = if (!$Existing) { $lexical }
        full_observed_ms = if (!$Existing) { $discoveryReady }
        readiness_observed_from_resume_ms = if ($Existing) { $discoveryReady }
        indexed_files = $observed.files
        discovery = $observed.discovery_readiness
    }
    Save-Text (Join-Path $receipt "$Id-readiness.json") (ConvertTo-Json $measurement -Depth 30)
    $ready = Observe "$Id-ready" 'Evaluate discovery readiness and counts from index status' {
        Require ($null -ne $lexical -and $null -ne $discoveryReady -and $discoveryReady -le 1000 * $ReadinessSeconds) "Index did not reach lexical publication and discovery readiness within $ReadinessSeconds seconds."
        Confirm-IndexReadiness $observed
        $measurement
    }
    Need-Pass $ready
}

function Index-Munarium {
    $catalog = Air '3.1-catalog' @('folder','list') $empty { param($d) Find-Folder $d 'munarium' $repo }
    Need-Pass $catalog
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $folder = if (!$WhatIf) { Find-Folder $catalog.data 'munarium' $repo }
    $existing = $null -ne $folder
    if (!$WhatIf) { Require $existing 'reference_index_missing: section 3 requires the retained munarium index for the specified source.' }
    $indexId = $folder.id
    Record-Conditional '3.1-create' 'Section 3 reads the retained reference index. Case 5.3 creates and retires the disposable setup fixture.'
    $duplicate = @('folder','add',$repo,'--name','munarium')
    if ([version]$version -ge [version]'1.10.4') {
        # The preview refuses the registered binding. Its next automatic collection is free, but the name is taken.
        Need-Pass (Air '3.2-preview' ($duplicate + '--preview') $empty {
            param($failure, $conflict)
            Require (!$failure.Contains('request_id') -and $conflict -is [Collections.IDictionary] -and $conflict.Count -eq 3 -and
                $conflict.status -ceq 'catalog_index_name_conflict' -and $conflict.code -ceq 'index_name_conflict' -and
                $conflict.index_id -ceq $indexId) 'The refused duplicate does not name exactly the existing Munarium registration.'
        } -Refusal @{ code = 'index_name_conflict'; exit = 1; retryable = $false })
        Record-Conditional '3.2-apply' 'AIRK 1.10.4 and later refuse the preview, so there is no request to apply. Cases 3.5 and 4.7 apply a reviewed folder.'
    } else {
        $review = Air '3.2-preview' ($duplicate + '--preview') $empty {
            param($d)
            $request = $d.draft.request
            $root = ([string]$request.registration.root) -replace '^\\\\\?\\', ''
            Require ($d.request_id -and $d.request_digest -and $d.draft.storage_action -ceq 'reuse_owned_storage' -and
                $request.name -ceq 'munarium' -and $root.TrimEnd('\','/') -ieq $repo.TrimEnd('\','/') -and
                $request.expected_catalog_revision -eq $catalog.data.catalog_revision) 'Repeated setup did not review the existing Munarium registration.'
        }
        Need-Pass $review
        $requestId = if ($WhatIf) { '<request ID of the preview>' } else { $review.data.request_id }
        Need-Pass (Air '3.2-apply' ($duplicate + @('--apply',$requestId)) $empty -Refusal @{
            code = 'index_setup_already_registered'; exit = 1; retryable = $false
        })
    }
    Need-Pass (Air '3.2-unchanged' @('folder','list') $empty {
        param($d)
        $kept = Find-Folder $d 'munarium' $repo
        Require ($kept.id -ceq $indexId -and $kept.backing.binding -and $kept.backing.binding -ceq $folder.backing.binding -and
            $d.catalog_revision -eq $catalog.data.catalog_revision) 'The refused duplicate changed the catalog.'
    })
    Wait-Index '3.3' $repo $clock $indexId -Existing:$existing
    Air '3.3-size' @('doctor') $empty {
        param($d)
        Check-DoctorStorage $d
        $data = $d.storage.inventory.locations | Where-Object kind -eq 'data'
        Require ($data.bytes -gt 0 -and $data.complete -eq $true) 'The inventory did not observe a complete nonzero data size.'
    } | Out-Null
    Air '3.4-files' @('folder','tree') $repo {
        param($d)
        Require ($d.scope -ceq 'folder:munarium' -and @($d.members).Count -eq 1 -and @($d.rows).Count -gt 0) 'No indexed paths for the selected folder.'
    } | Out-Null
    foreach ($kind in 'source', 'markdown') {
        $file = $cases.files[$kind]
        $folderPath = [IO.Path]::GetDirectoryName($file.path).Replace('\','/')
        $category = if ($file.language -eq 'markdown') { 'documents' } else { 'code' }
        Air "3.4-info-$kind" @('search',[IO.Path]::GetFileName($file.path),'--kind','file','--path',$folderPath) $repo {
            param($d)
            $found = @($d.results | Where-Object path -ceq $file.path)
            Require ($found.Count -eq 1 -and $found[0].hit -ceq 'file' -and $found[0].category -ceq $category -and
                $found[0].content_hash -and $found[0].revision -ceq $d.members[0].revision) "The index has no single current file entry for $($file.path)."
            Require (@($d.results | Where-Object { !$_.path.StartsWith("$folderPath/", [StringComparison]::Ordinal) }).Count -eq 0) "A result lies outside $folderPath."
        } | Out-Null
    }
    $imagePath = $cases.files.binary.path
    Air '3.4-info-binary' @('search',[IO.Path]::GetFileName($imagePath),'--kind','file') $repo {
        param($d)
        Assert-SearchCoverage $d $cases.unsupportedFormatFiles
        Require ($d.members.Count -eq 1 -and $d.members[0].revision -and
            @($d.results | Where-Object path -ceq $imagePath).Count -eq 0) "Expected $imagePath to be absent from the current index."
    } | Out-Null
    Invoke-SuiteGroup '3.5' {
        $smoke = Join-Path $scratch 'watched-folder'
        $smokeName = "airk-watch-$runId"
        $smokeSetName = "integrated-watch-$runId"
        Use-SmokeFolder '3.5' {
            param($watchedId)
            Need-Pass (Air '3.5-watch' @('index','status','--in',$watchedId) $empty {
                param($d) Require ((Read-FolderRow $d $watchedId).watch.enabled -eq $true) 'Watching is off.'
            })
        }
    }
}

# One public read as text and as JSON. The text form must show every JSON result.
function Comparable-Read([string]$Id, [string[]]$Arguments, [scriptblock]$Check, [int]$Seconds = 120) {
    $human = Run-Native "$Id-text" $cli $Arguments $repo {
        param($s)
        Assert-Exit $s
        Require (![string]::IsNullOrWhiteSpace($s.stdout)) 'Text mode returned no result.'
    } $Seconds
    $machine = Air "$Id-json" $Arguments $repo $Check $Seconds
    if ($WhatIf) { Write-Host "$Id Compare every text result with the JSON results."; return }
    if ($human.verdict -ne 'PASS' -or $machine.verdict -ne 'PASS') {
        Skip-Step "$Id-fields" 'One of the two read forms did not pass. See its receipt.'
        return $machine
    }
    Run-Native "$Id-fields" 'python' @('-B',(Join-Path $PSScriptRoot 'compare-reads.py'),
        'evidence-text',(Join-Path $receipt "$Id-text.stdout.txt"),(Join-Path $receipt "$Id-json.stdout.txt")) $empty | Out-Null
    $machine
}

function Assert-SearchCoverage($Body, [int]$UnsupportedFormatFiles) {
    $gaps = @($Body.coverage_gaps | Where-Object { $null -ne $_ })
    if ($UnsupportedFormatFiles -eq 0) {
        Require ($Body.coverage -ceq 'complete' -and !$gaps.Count) 'The search did not cover its whole selection.'
        return
    }
    $reference = @($Body.members | Where-Object name -CEQ 'munarium')
    Require ($reference.Count -eq 1 -and $reference[0].index_id -and
        $Body.coverage -ceq 'partial' -and $gaps.Count -eq 1 -and
        $gaps[0].index_id -ceq $reference[0].index_id -and $gaps[0].reason -ceq 'unsupported_format' -and
        ($gaps[0].files -is [int] -or $gaps[0].files -is [long]) -and
        $gaps[0].files -eq $UnsupportedFormatFiles) "The search coverage differs from $UnsupportedFormatFiles expected unsupported formats in Munarium."
}

function Require-Search($Body, [bool]$Empty) {
    Require ($Body.results -is [array] -and $Body.total.kind) 'Missing result array or total.'
    $members = @($Body.members)
    Require ($members.Count -gt 0) 'The search has no published selection.'
    $unsupported = if ('munarium' -cin @($members.name)) { $cases.unsupportedFormatFiles } else { 0 }
    Assert-SearchCoverage $Body $unsupported
    if ($Empty) { Require ($Body.results.Count -eq 0) 'A query containing an absent term returned results.' }
    $exact = @(foreach ($result in $Body.results) {
        $member = @($members | Where-Object index_id -ceq $result.at.index_id)
        Require ($member.Count -eq 1 -and $member[0].revision -and $result.revision -ceq $member[0].revision -and
            $result.path -and $result.content_hash) "A result is not bound to the published revision: $($result.path)."
        # A whole-file hit names no exact place, so it has no citation and proves nothing here.
        if ($result.hit -ceq 'file') {
            Require (!$result.Contains('citation')) "A whole-file result claims an exact place: $($result.path)."
            continue
        }
        $cited = $result.citation
        Require ($cited.at.index_id -ceq $result.at.index_id -and $cited.at.path -ceq $result.at.path -and
            $cited.revision -ceq $result.revision -and $cited.content_hash -ceq $result.content_hash -and
            $cited.location.Count -eq 1) "A result has no citation of its own place: $($result.path)."
        $checked = @($Body.verification | Where-Object { $_.at.index_id -ceq $result.at.index_id -and $_.at.path -ceq $result.at.path })
        Require ($checked.Count -eq 1 -and $checked[0].check -ceq 'matched') "Saved-source verification did not match the cited result $($result.path)."
        $result
    })
    if (!$Empty) { Require ($exact.Count -gt 0) 'Expected a search result with a citation.' }
    $exact
}

# The cited lines of the source on disk hold the text that the search was for.
function Assert-CitedText($Results, [string]$Path, [string]$Text) {
    $cited = @($Results | Where-Object path -ceq $Path)
    Require ($cited.Count -gt 0) "Expected cited source $Path."
    $lines = [IO.File]::ReadAllLines((Join-Path $repo $Path))
    Require (@($cited | Where-Object {
        $place = $_.citation.location.Lines
        $place.start -ge 1 -and $place.end -ge $place.start -and $place.end -le $lines.Count -and
            ($lines[($place.start - 1)..($place.end - 1)] -join "`n").Contains($Text)
    }).Count -gt 0) "No citation of $Path covers a line with '$Text'."
}

function Search-Cases([string]$Id) {
    foreach ($query in $cases.search) {
        Comparable-Read "$Id-$($query.id)" @('search', $query.query, '--limit', '8') {
            param($d)
            $found = @(Require-Search $d ($query.id -in 'behaviour','nonsense'))
            if ($query.id -eq 'behaviour') {
                Require ($d.total.kind -ceq 'exact' -and $d.total.count -eq 0 -and !$d.continuation) 'Expected the full question to have exactly zero matches.'
            }
            if ($query.path -and $query.id -in 'identifier','behaviour-cited','config','markdown') {
                Assert-CitedText $found $query.path $query.query
            }
        } $SearchDeadlineSeconds | Out-Null
    }
}

# Apply one previewed catalog change and bind its receipt to that preview.
function Apply-Review([string]$Id, [string[]]$Command, $Preview, [string]$Confirm) {
    $request = if ($WhatIf) { '<request ID of the preview>' } else { $Preview.data.request_id }
    $words = $Command + @('--apply',$request)
    if ($Confirm) { $words += @('--confirm',$Confirm) }
    Air $Id $words $empty {
        param($d)
        $reviewed = $Preview.data.preview
        Require ($d.request_id -ceq $request -and $reviewed.request_digest -and
            $d.receipt.request_digest -ceq $reviewed.request_digest -and
            $d.receipt.catalog_revision -eq $reviewed.next_revision) 'The receipt does not belong to the reviewed change.'
    }
}

function Assert-SmokeSetPreview($Preview, [string]$Name, [string[]]$Indexes) {
    $created = $Preview.preview.operation
    $rules = @($created.rules)
    Require ($Preview.request_id -and $created.operation -ceq 'create_group' -and $created.name -ceq $Name -and
        $created.id -cmatch '^prj_[a-f0-9]{32}$' -and $rules.Count -eq 2 -and
        @($rules | Where-Object { $_.mode -ceq 'subtree' -and $_.at.path -ceq '' }).Count -eq 2 -and
        @($rules | ForEach-Object { $_.at.index_id } | Where-Object { $_ -in $Indexes } |
            Sort-Object -Unique).Count -eq 2) 'Expected the named group with one whole-folder rule for each folder.'
}

function Read-SmokeGroups($List) {
    Require ($List.groups -is [array] -and $null -ne $List.catalog_revision) 'smoke_set_catalog_incomplete: expected the group list and its revision.'
    foreach ($entry in $List.groups) {
        Require ($entry.group.name -is [string] -and $entry.group.name -and $entry.members -is [array] -and
            $entry.group.id -cmatch '^prj_[a-f0-9]{32}$') 'smoke_set_catalog_incomplete: expected a named group with an ID and its members.'
        $entry
    }
}

# The receipt of one reviewed change of this run. After an uncertain reply the service
# still knows what the exact request did. $null means that it changed nothing. An
# accepted change that still waits is finished by the same command with the same request.
function Read-ChangeReceipt([string]$Id, $Applied, $Preview, [string[]]$Command, [string]$Confirm) {
    if ($WhatIf) { Write-Host "$Id If the apply reply is uncertain, read airk doctor --request for that request."; return }
    if ($Applied -and $Applied.verdict -eq 'PASS') { return $Applied.data.receipt }
    $request = $Preview.data.request_id
    $digest = if ($Preview.data.preview) { $Preview.data.preview.request_digest } else { $Preview.data.request_digest }
    $asked = Air $Id @('doctor','--request',$request) $empty {
        param($d)
        Require ($d.request -is [Collections.IDictionary] -and $d.request.Contains('receipt')) 'The service did not answer for the exact request.'
        $saved = $d.request.receipt
        Require ($null -eq $saved -or ($digest -and $saved.request_digest -ceq $digest)) 'The saved receipt belongs to another request.'
    }
    Need-Pass $asked
    $answer = $asked.data.request
    if (!$answer.fence -and (!$answer.receipt -or !$answer.receipt.Contains('stage') -or $answer.receipt.stage -ceq 'ready')) { return $answer.receipt }
    $words = $Command + @('--apply',$request)
    if ($Confirm) { $words += @('--confirm',$Confirm) }
    $finished = Air "$Id-finish" $words $empty {
        param($d)
        Require ($d.request_id -ceq $request -and $digest -and $d.receipt.request_digest -ceq $digest) 'The finished change belongs to another request.'
    }
    Need-Pass $finished
    $finished.data.receipt
}

# Remove the group that this run created. Its receipt owns the ID. A name alone owns nothing.
function Remove-SmokeSet($Applied, $Review, [string[]]$Create, [string[]]$Indexes, [string]$Prefix = '4.7-set-cleanup') {
    $receiptOfRun = Read-ChangeReceipt "$Prefix-receipt" $Applied $Review $Create
    if (!$WhatIf -and !$receiptOfRun) {
        Record-Conditional "$Prefix-delete" "The service has no receipt for request $($Review.data.request_id), so this run created no group."
        return
    }
    # The receipt matches the request digest of this preview, and the preview fixed the new ID.
    $created = $Review.data.preview.operation
    $ownedSetId = if ($WhatIf) { '<group ID of the receipt>' } else { $created.id }
    Need-Pass (Air "$Prefix-find" @('group','list') $empty {
        param($d)
        $groups = @(Read-SmokeGroups $d | Where-Object { $_.group.id -ceq $ownedSetId })
        Require ($groups.Count -eq 1 -and $groups[0].group.name -ceq $created.name) 'The created group is missing or has another name.'
        Require (@($groups[0].members | Where-Object { $_.index_id -notin $Indexes }).Count -eq 0) 'The created group has unexpected members.'
    })
    $command = @('group','remove',$ownedSetId)
    $preview = Air "$Prefix-preview" ($command + '--preview') $empty {
        param($d)
        Require ($d.preview.operation.operation -ceq 'delete_project' -and $d.preview.operation.id -ceq $ownedSetId -and
            $d.confirm -ceq $created.name) 'The preview does not remove the run-owned group.'
    }
    Need-Pass $preview
    $removed = Apply-Review "$Prefix-delete" $command $preview $created.name
    Require ($WhatIf -or (Read-ChangeReceipt "$Prefix-delete-receipt" $removed $preview $command $created.name)) 'The service did not remove the run-owned group.'
    Need-Pass (Air "$Prefix-verify" @('group','list') $empty {
        param($d)
        Require (@(Read-SmokeGroups $d | Where-Object { $_.group.id -ceq $ownedSetId }).Count -eq 0) 'The run-owned group still exists.'
    })
}

# A removed folder keeps its definition, and index_data says what is still stored of
# its index: "purging" while the service deletes it, and nothing afterwards. Later the
# service can drop the definition too. airk folder list hides all of it. The service's
# own catalog pages show it. Read them all at one catalog revision.
function Wait-RetiredSmokeIndex([string]$IndexId, $Retirement, [string]$Control, [string]$Prefix = '4.7') {
    $deadlineMs = 120000
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $sample = 0
    $walk = $null
    $stored = 'unknown'
    if ($WhatIf) { $Control = '<state folder>' }
    while ($clock.ElapsedMilliseconds -lt $deadlineMs) {
        $walk = @{ revision = $null; after = $null; definitions = [Collections.Generic.List[object]]::new() }
        do {
            $sample++
            $method = Join-Path $scratch ('{0}-retired-index-page-{1:D4}.json' -f $Prefix,$sample)
            $arguments = @('service','rpc','--runtime-dir',$Control,'--request-file',$method,'--output','json')
            if (!$WhatIf) {
                Save-Text $method (ConvertTo-Json -Compress -Depth 10 @{ catalog_page = @{ request = @{
                    kind = 'indexes'; index_id = $null; project_id = $null; after = $walk.after
                    expected_catalog_revision = $walk.revision; limit = 32; max_bytes = 49152 } } }) $temp
            }
            $seconds = [int][Math]::Max(1, [Math]::Ceiling(($deadlineMs - $clock.ElapsedMilliseconds) / 1000))
            $read = Run-Native ('{0}-retirement-poll-{1:D4}' -f $Prefix,$sample) $cli $arguments $empty {
                param($response)
                Assert-Exit $response
                $document = Read-Json $response.stdout
                if ($null -ne $walk.revision -and $document.status -ceq 'failure' -and $document.code -ceq 'catalog_revision_changed') {
                    # Another catalog change ends this walk. The next one starts at the new revision.
                    return @{ changed = $true }
                }
                $page = $document.page
                Require ($document.status -ceq 'catalog_page' -and $page.items -is [array] -and
                    $page.Contains('continuation')) 'Expected one page of the index roster.'
                Require ($page.namespace -ceq $Retirement.key.namespace -and
                    $page.revision -ge $Retirement.catalog_revision) 'Catalog does not include the applied fixture retirement.'
                Require ($null -eq $walk.revision -or $page.revision -eq $walk.revision) 'The catalog pages belong to different revisions.'
                foreach ($item in $page.items) {
                    Require ($item.kind -ceq 'index' -and $item.value.id -cmatch '^idx_[a-f0-9]{32}$' -and
                        $item.value.tombstone -is [bool] -and $item.value.id -cnotin @($walk.definitions.id)) 'Expected each index definition once in the index roster.'
                    $walk.definitions.Add($item.value)
                }
                @{ revision = $page.revision; next = $page.continuation; items = $page.items.Count }
            } $seconds
            if ($WhatIf) { return }
            Need-Pass $read
            if ($read.data.changed) { break }
            Require (!$read.data.next -or $read.data.items -gt 0) 'An empty catalog page names a next page.'
            $walk.revision = $read.data.revision
            $walk.after = $read.data.next
        } while ($walk.after)
        if (!$read.data.changed) {
            $found = @($walk.definitions | Where-Object id -ceq $IndexId)
            Require (!$found.Count -or $found[0].tombstone) 'The retired fixture index is still active.'
            $stored = if ($found.Count) { $found[0].index_data }
            Require ($null -eq $stored -or $stored -ceq 'purging') 'The purge left the stored index of the fixture.'
            if ($null -eq $stored) { break }
        }
        $remainingMs = [Math]::Max(0, $deadlineMs - $clock.ElapsedMilliseconds)
        Start-Sleep -Milliseconds ([Math]::Min(1000 * $PollSeconds, $remainingMs))
    }
    Need-Pass (Observe "$Prefix-retired" 'Verify that nothing is stored of the fixture index' {
        Require (!$read.data.changed -and $null -eq $stored) 'Fixture retirement did not settle within 120 seconds.'
        @{ index_id = $IndexId; catalog_revision = $walk.revision; polls = $sample; definitions = $walk.definitions.Count }
    })
}

# Remove the folder that this run added, by the ID in its own setup receipt.
function Remove-SmokeFolder([string]$Prefix, $Applied, $Draft, [string[]]$Add) {
    $receiptOfRun = Read-ChangeReceipt "$Prefix-setup-receipt" $Applied $Draft $Add
    if (!$WhatIf -and !$receiptOfRun) {
        Record-Conditional "$Prefix-retire" "The service has no receipt for request $($Draft.data.request_id), so this run added no folder."
        return
    }
    $folderId = if ($WhatIf) { '<folder ID of the receipt>' } else { $receiptOfRun.index_id }
    Need-Pass (Air "$Prefix-owned-index" @('folder','list') $empty {
        param($d)
        $owned = Find-Folder $d $smokeName $smoke
        Require ($owned.id -ceq $folderId) 'The folder of the setup receipt is missing or has another name or root.'
    })
    $inventory = Air "$Prefix-control" @('doctor') $empty { param($d) Check-DoctorStorage $d }
    Need-Pass $inventory
    $command = @('folder','remove',$folderId)
    $preview = Air "$Prefix-retire-preview" ($command + '--preview') $empty {
        param($d)
        Require ($d.preview.operation.operation -ceq 'retire_index' -and $d.preview.operation.id -ceq $folderId -and
            $d.confirm -ceq $smokeName) 'The preview does not remove the fixture folder.'
    }
    Need-Pass $preview
    $retirement = Apply-Review "$Prefix-retire" $command $preview $smokeName
    $retired = Read-ChangeReceipt "$Prefix-retire-receipt" $retirement $preview $command $smokeName
    Require ($WhatIf -or $retired) 'The service did not remove the fixture folder.'
    # The removal keeps the index files. A second reviewed change deletes them.
    $command = @('index','purge','--in',$folderId)
    $preview = Air "$Prefix-purge-preview" ($command + '--preview') $empty {
        param($d)
        $kept = @($d.preview.retained_index)
        Require ($d.preview.operation.operation -ceq 'purge_index' -and $d.preview.operation.id -ceq $folderId -and
            $d.confirm -ceq $smokeName -and $kept.Count -eq 1 -and $kept[0].data_root) 'The preview does not delete the stored index of the fixture folder alone.'
    }
    Need-Pass $preview
    $purge = Apply-Review "$Prefix-purge" $command $preview $smokeName
    $purged = Read-ChangeReceipt "$Prefix-purge-receipt" $purge $preview $command $smokeName
    Require ($WhatIf -or $purged) 'The service did not accept the purge of the fixture index.'
    Wait-RetiredSmokeIndex $folderId $purged $(if (!$WhatIf) { Get-StoragePath $inventory.data 'state' }) $Prefix
}

# A workbook whose cell B2 differs from every cell beside it.
function Save-SmokeWorkbook([string]$Path) {
    $cells = foreach ($row in @(@(1,'Limit','Value','Owner'), @(2,'Upload limit',$smokeCell,'Gateway'), @(3,'Download limit','75 requests a minute','Storage'))) {
        $columns = foreach ($n in 1..3) { "<c r=`"$('ABC'[$n - 1])$($row[0])`" t=`"inlineStr`"><is><t>$($row[$n])</t></is></c>" }
        "<row r=`"$($row[0])`">$(-join $columns)</row>"
    }
    $header = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
    $office = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships'
    $package = 'http://schemas.openxmlformats.org/package/2006'
    $main = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main'
    $types = 'application/vnd.openxmlformats-officedocument.spreadsheetml'
    $parts = [ordered]@{
        '[Content_Types].xml' = "<Types xmlns=`"$package/content-types`"><Default Extension=`"rels`" ContentType=`"application/vnd.openxmlformats-package.relationships+xml`"/><Override PartName=`"/xl/workbook.xml`" ContentType=`"$types.sheet.main+xml`"/><Override PartName=`"/xl/worksheets/sheet1.xml`" ContentType=`"$types.worksheet+xml`"/></Types>"
        '_rels/.rels' = "<Relationships xmlns=`"$package/relationships`"><Relationship Id=`"rId1`" Type=`"$office/officeDocument`" Target=`"xl/workbook.xml`"/></Relationships>"
        'xl/workbook.xml' = "<workbook xmlns=`"$main`" xmlns:r=`"$office`"><sheets><sheet name=`"Limits`" sheetId=`"1`" r:id=`"rId1`"/></sheets></workbook>"
        'xl/_rels/workbook.xml.rels' = "<Relationships xmlns=`"$package/relationships`"><Relationship Id=`"rId1`" Type=`"$office/worksheet`" Target=`"worksheets/sheet1.xml`"/></Relationships>"
        'xl/worksheets/sheet1.xml' = "<worksheet xmlns=`"$main`"><sheetData>$(-join $cells)</sheetData></worksheet>"
    }
    Assert-AirkOutputPathObservation -Path $Path -Root $temp -Identity $identity | Out-Null
    $stream = [IO.File]::Open($Path, [IO.FileMode]::CreateNew)
    try {
        $archive = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach ($part in $parts.GetEnumerator()) {
                $writer = [IO.StreamWriter]::new($archive.CreateEntry($part.Key).Open(), $utf8)
                try { $writer.Write("$header`n$($part.Value)") } finally { $writer.Dispose() }
            }
        } finally { $archive.Dispose() }
    } finally { $stream.Dispose() }
    Assert-AirkCreatedOutput -Path $Path -Root $temp -ExpectedSid $sid | Out-Null
}

# Add the synthetic folder of this run, use it, and remove exactly that folder.
# A folder or group that already has the name or place stops the run and stays.
function Use-SmokeFolder([string]$Prefix, [scriptblock]$Use) {
    Need-Pass (Air "$Prefix-names" @('folder','list') $empty {
        param($d)
        Require ($d.folders -is [array] -and $null -ne $d.catalog_revision) 'The folder list is incomplete.'
        Require (@($d.folders.index | Where-Object { $_.name -ieq $smokeName -or
            (([string]$_.backing.root) -replace '^\\\\\?\\', '').TrimEnd('\','/') -ieq $smoke }).Count -eq 0) "A folder already uses the fixture name or place: $smokeName."
    })
    Need-Pass (Air "$Prefix-group-names" @('group','list') $empty {
        param($d)
        Require (@(Read-SmokeGroups $d | Where-Object { $_.group.name -ieq $smokeSetName }).Count -eq 0) "A group already uses the fixture name: $smokeSetName."
    })
    $clock = [Diagnostics.Stopwatch]::StartNew()
    Need-Pass (Observe "$Prefix-fixture" 'Create an isolated synthetic source directory' {
        Make-Directory $smoke $temp
        Save-Text (Join-Path $smoke 'smoke.md') (($smokeText -join "`n") + "`n") $temp
        Save-SmokeWorkbook (Join-Path $smoke 'limits.xlsx')
        @{ root = $smoke; name = $smokeName }
    })
    $command = @('folder','add',$smoke,'--name',$smokeName)
    $draft = Review-NewFolder "$Prefix-setup" $command $smoke
    $added = $null
    try {
        $added = Add-ReviewedFolder "$Prefix-setup" $command $draft $smokeName
        Need-Pass $added
        $smokeId = if ($WhatIf) { '<folder ID of the receipt>' } else { $added.data.receipt.index_id }
        Wait-Index "$Prefix-smoke" $smoke $clock $smokeId
        & $Use $smokeId
    } finally {
        Remove-SmokeFolder $Prefix $added $draft $command
    }
}

function Review-IndexSet {
    $catalog = Air '4.7-catalog' @('folder','list') $empty { param($d) Find-Folder $d 'munarium' $repo }
    Need-Pass $catalog
    $munarium = if (!$WhatIf) { Find-Folder $catalog.data 'munarium' $repo }
    if (!$WhatIf) { Require (!!$munarium.id) 'The combined search requires the existing munarium index.' }
    Use-SmokeFolder '4.7' {
        param($smokeId)
        $ids = if ($WhatIf) { @('<munarium index ID>', $smokeId) } else { @($munarium.id, $smokeId) }
        Require ($ids[0] -cne $ids[1]) 'The combined search requires two distinct folders.'
        Pause-SmokeFolder $smokeId
        Read-SmokeWorkbook $smokeId
        $create = @('group','create',$smokeSetName,'--member',$ids[0],'--member',$ids[1])
        $review = Air '4.7-set-review' ($create + '--preview') $empty { param($d) Assert-SmokeSetPreview $d $smokeSetName $ids }
        Need-Pass $review
        $created = $null
        try {
            $created = Apply-Review '4.7-set-apply' $create $review
            Need-Pass $created
            Comparable-Read '4.7-search' @('search',$cases.search[0].query,'--in',$smokeSetName) {
                param($d)
                Require ($d.scope -ceq "group:$smokeSetName" -and @($d.members).Count -eq 2 -and
                    @($d.members.index_id | Where-Object { $_ -in $ids } | Sort-Object -Unique).Count -eq 2) 'The combined reply does not name the two selected folders.'
                $found = @(Require-Search $d $false)
                Require (@($found.at.index_id | Sort-Object -Unique).Count -eq 2) 'The combined search returned results of only one folder.'
            } | Out-Null
        } finally {
            Remove-SmokeSet $created $review $create $ids
        }
    }
}

function Pause-SmokeFolder([string]$FolderId) {
    foreach ($action in 'pause', 'resume') {
        Need-Pass (Air "4.7-$action" @('index',$action,'--in',$FolderId) $empty {
            param($d)
            $reply = (Read-FolderRow $d $FolderId).reply
            Require ($reply.status -eq 'registered' -and $reply.project.paused -eq ($action -eq 'pause')) "Index $action did not report the expected registration."
        })
        Need-Pass (Air "4.7-$action-status" @('index','status','--in',$FolderId) $empty {
            param($d) Require ((Read-FolderRow $d $FolderId).progress.project_paused -eq ($action -eq 'pause')) "Index status does not show the $action."
        })
    }
}

function Assert-SmokeCell($Reply, [string]$FolderId) {
    $cell = @($Reply.locations)
    Require ($Reply.kind -ceq 'document' -and $Reply.path -ceq 'limits.xlsx' -and @($Reply.members).Count -eq 1 -and
        $Reply.members[0].index_id -ceq $FolderId) 'The reply is not the workbook of the fixture folder.'
    Require ($cell.Count -eq 1 -and $cell[0].cell -ceq 'B2' -and $cell[0].text -ceq $smokeCell -and
        $cell[0].location.WorksheetRow.sheet -ceq 'Limits' -and $cell[0].location.WorksheetRow.row -eq 2) 'The reply is not cell B2 of the sheet Limits.'
    $raw = ConvertTo-Json $Reply -Depth 100 -Compress
    foreach ($beside in 'Upload limit','Gateway','Download limit','75 requests a minute','Storage') {
        Require (!$raw.Contains($beside)) "The reply also shows a neighbouring cell: $beside."
    }
}

function Read-SmokeWorkbook([string]$FolderId) {
    Comparable-Read '4.7-office' @('read','limits.xlsx','--sheet','Limits','--range','B2','--in',$FolderId) {
        param($d) Assert-SmokeCell $d $FolderId
    } | Out-Null
}

# A read of a cited place must return the citation that the search gave: the same file of the
# same folder, from the same publication, with the same content.
function Assert-SameCitation($Read, $Cited) {
    foreach ($part in @(@('index_id','source_root_id','path') | ForEach-Object { ,@($Read.at.$_, $Cited.at.$_, $_) }) +
        @('revision','content_hash' | ForEach-Object { ,@($Read.$_, $Cited.$_, $_) }) +
        @('start','end' | ForEach-Object { ,@($Read.location.Lines.$_, $Cited.location.Lines.$_, "line $_") })) {
        Require ($part[1] -and $part[0] -ceq $part[1]) "The read cites another place than the search: $($part[2])."
    }
}

# The one line of smoke.md, found by search and read back by its citation.
function Read-SmokeLine([string]$Prefix, [string]$FolderId) {
    $search = Air "$Prefix-search" @('search',$smokeLine,'--match','phrase','--in',$FolderId) $empty {
        param($d)
        $found = @(Require-Search $d $false)
        $lines = $found[0].citation.location.Lines
        Require ($found.Count -eq 1 -and $found[0].path -ceq 'smoke.md' -and $found[0].at.index_id -ceq $FolderId -and
            $lines.start -in 1,2 -and $lines.end -eq 2) 'The search did not cite line 2 of smoke.md.'
    }
    Need-Pass $search
    $cited = if ($WhatIf) { @{ at=@{ index_id=$FolderId; path='smoke.md' }; location=@{ Lines=@{ start=2; end=2 } } } } else { @($search.data.results)[0].citation }
    $lines = $cited.location.Lines
    Need-Pass (Air "$Prefix-read" @('read',$cited.at.path,'--lines',"$($lines.start):$($lines.end)",'--in',$cited.at.index_id) $empty {
        param($d)
        $expected = $smokeText[($lines.start - 1)..($lines.end - 1)] -join "`n"
        Require ($d.path -ceq 'smoke.md' -and $d.verification -ceq 'matched' -and
            $d.citation.revision -and $d.citation.revision -ceq $d.members[0].revision -and
            $d.text.Replace("`r`n","`n").TrimEnd("`n") -ceq $expected) 'The cited line differs from the fixture.'
        Assert-SameCitation $d.citation $cited
    })
}

# The CLI and the signed-in browser both read as the owner of the service, so one
# request must give both the same reply. chromium-admin.mjs sends the same three requests.
function Read-Parity {
    if (!$AdminDebugPort -and !$WhatIf) {
        Need-Pass (Observe '4.8-input' 'Bind the Admin read to its private CDP port' {
            throw 'admin_debug_port_required: 4.8 requires a signed-in private Playwright Chromium CDP port.'
        })
    }
    if (!$WhatIf) {
        Need-Pass (Observe '4.8-browser' 'Verify the explicit Playwright Chromium path' {
            Require ($env:AIRK_BROWSER -and [IO.Path]::IsPathFullyQualified($env:AIRK_BROWSER) -and
                (Test-Path -LiteralPath $env:AIRK_BROWSER -PathType Leaf) -and
                (Split-Path -Leaf $env:AIRK_BROWSER) -ieq 'chrome.exe') 'Set AIRK_BROWSER to the absolute Playwright Chromium executable.'
            @{ executable = $env:AIRK_BROWSER; cdp_port = $AdminDebugPort }
        })
    }
    $base = Air '4.8-bookmark' @('open','admin','--url')
    Need-Pass $base
    $origin = if ($WhatIf) { 'http://127.0.0.1:<AIRK port>' } else { ([uri]$base.data.url).GetLeftPart('Authority') }
    $port = if ($AdminDebugPort) { [string]$AdminDebugPort } else { '<private Chromium debugging port>' }
    $browser = Run-Native '4.8-i3' 'node' @((Join-Path $PSScriptRoot 'chromium-admin.mjs'),'evidence',$origin,$port) $empty
    Need-Pass $browser
    $source = $cases.files.source
    $markdown = $cases.files.markdown
    $reads = [ordered]@{
        search = @('search',$cases.symbols[1].name,'--limit','1')
        lines = @('read',$source.path,'--lines',"$($source.start):$($source.end)")
        document = @('read',$markdown.path,'--phrase',$markdown.phrase)
    }
    foreach ($name in $reads.Keys) {
        $read = Air "4.8-$name" ($reads[$name] + @('--in','folder:munarium'))
        if (!$WhatIf -and $read.verdict -ne 'PASS') { Skip-Step "4.8-$name-compare" 'The CLI read did not pass. See its receipt.'; continue }
        Run-Native "4.8-$name-compare" 'python' @('-B',(Join-Path $PSScriptRoot 'compare-reads.py'),'evidence',$name,
            (Join-Path $receipt "4.8-$name.stdout.txt"),(Join-Path $receipt '4.8-i3.stdout.txt')) $empty | Out-Null
    }
}

# The expression, the refusal and both replies stay in memory. The receipts
# record the status of each check and no search input or correction text.
function Read-SearchExpression {
    $scope = @('--in','folder:munarium','--limit','1')
    $plain = @('search','root','--kind','text','--language','python','--exclude-ext','.md') + $scope
    $bad = 'root kind:text language:python not ext:.md'
    $expr = @('search','--expr',$bad.Replace(' not ', ' NOT ')) + $scope
    Need-Pass (Air '4.9-correction' (@('search','--expr',$bad) + $scope) -PrivateRead -Refusal @{
        code = 'invalid_argument'; exit = 2; retryable = $false
    } -BodyCheck {
        param($refused)
        Require ($refused.message -cmatch 'Bytes \[31, 34\)' -and $refused.message.Contains('Use uppercase NOT') -and
            !$refused.message.Contains($bad)) 'Expected a byte range and a neutral correction.'
    })
    $control = Air '4.9-fields' $plain
    Need-Pass $control
    $first = Air '4.9-expression' $expr -PrivateRead -BodyCheck {
        param($body)
        Require (@($body.results).Count -eq 1 -and $body.continuation) 'The expression needs a cited hit and a continuation.'
        if (!$WhatIf) {
            $citation = $body.results[0].citation
            Require ($citation.location.Lines.start -gt 0 -and $citation.revision -and $citation.content_hash) 'Missing cited line.'
            Assert-SameCitation $citation $control.data.results[0].citation
            Require ($body.continuation -ceq $control.data.continuation) 'The expression gave a different continuation.'
        }
    }
    Need-Pass $first
    $token = if ($WhatIf) { '<page token>' } else { $first.data.continuation }
    $second = Air '4.9-resume-fields' ($plain + @('--continue',$token))
    Need-Pass $second
    Need-Pass (Air '4.9-resume-expression' ($expr + @('--continue',$token)) -PrivateRead -BodyCheck {
        param($body)
        Require (@($body.results).Count -eq 1 -and @($second.data.results).Count -eq 1) 'Expected one hit on the second page.'
        Assert-SameCitation $body.results[0].citation $second.data.results[0].citation
        $a = $body.results[0].citation
        $b = $first.data.results[0].citation
        Require ($a.at.path -cne $b.at.path -or $a.location.Lines.start -ne $b.location.Lines.start) 'Page two repeated the first hit.'
    })
    $bookmark = Air '4.9-bookmark' @('open','admin','--url')
    Need-Pass $bookmark
    if (!$AdminDebugPort -and !$WhatIf) {
        Need-Pass (Observe '4.9-browser-input' 'Bind expression search to the private Chromium debugging port' {
            throw 'admin_debug_port_required: 4.9 requires the signed-in private Chromium profile.'
        })
    }
    $origin = if ($WhatIf) { 'http://127.0.0.1:<AIRK port>' } else { ([uri]$bookmark.data.url).GetLeftPart('Authority') }
    $port = if ($AdminDebugPort) { [string]$AdminDebugPort } else { '<private Chromium debugging port>' }
    Need-Pass (Run-Native '4.9-browser' 'node' @((Join-Path $PSScriptRoot 'chromium-admin.mjs'),'expression',$origin,$port) $empty {
        param($step)
        Assert-Exit $step
        $proof = Read-Json $step.stdout
        Require ($proof.correction -eq $true -and $proof.cited_line -eq $true -and $proof.second_page -eq $true) 'Incomplete browser expression search.'
        $proof
    })
}

function Read-Munarium {
    Search-Cases '4.1'
    foreach ($symbol in $cases.symbols) {
        $definitionPath = if ($symbol.path) { $symbol.path } else { $cases.files.source.path }
        Comparable-Read "4.2-find-$($symbol.id)" @('search',$symbol.name,'--detail') {
            param($d)
            $first = @(Require-Search $d $false)[0]
            $range = $first.definition
            Require ($first.hit -ceq 'definition' -and $first.path -ceq $definitionPath) "Expected a definition first for $($symbol.name)."
            Require ($first.category -and $range.start_line -gt 0 -and $range.end_line -ge $range.start_line -and
                $first.citation.location.Lines.start -gt 0) "Definition lacks a file category, range or cited line for $($symbol.name)."
        } | Out-Null
    }
    $name = $cases.symbols[1].name
    foreach ($kind in 'reference', 'definition') {
        Comparable-Read $(if ($kind -eq 'reference') { '4.2-refs' } else { '4.2-symbol' }) @('search',$name,'--kind',$kind) {
            param($d)
            $found = @(Require-Search $d $false)
            Require (@($found | Where-Object hit -cne $kind).Count -eq 0) "A result is not a $kind."
        } | Out-Null
    }
    $source = $cases.files.source
    $markdown = $cases.files.markdown
    Comparable-Read '4.3-read' @('read',$source.path,'--lines',"$($source.start):$($source.end)") {
        param($d)
        $lines = [IO.File]::ReadAllLines((Join-Path $repo $source.path))
        $expected = $lines[($source.start - 1)..($source.end - 1)] -join [char]10
        Require ($d.kind -ceq 'code' -and $d.path -ceq $source.path -and $d.lines.start -eq $source.start -and
            $d.lines.end -eq $source.end -and $d.verification -ceq 'matched' -and !$d.truncated -and
            $d.citation.revision -and $d.citation.revision -ceq $d.members[0].revision) 'Read returned the wrong citation.'
        Require (($d.text -replace '\r\n', [char]10).TrimEnd([char]10) -ceq $expected) 'Indexed lines differ from disk.'
    } | Out-Null
    Comparable-Read '4.3-markdown' @('read',$markdown.path,'--phrase',$markdown.phrase) {
        param($d)
        Require ($d.kind -ceq 'document' -and $d.path -ceq $markdown.path -and
            (@($d.locations.text) -join [char]10).Contains($markdown.phrase)) 'The document reply lacks the expected phrase and path.'
    } | Out-Null
    $literal = $cases.search | Where-Object id -eq 'markdown'
    Comparable-Read '4.5-phrase' @('search',$literal.query,'--match','phrase') {
        param($d)
        $found = @(Require-Search $d $false)
        Require (@($found | Where-Object path -cne $literal.path).Count -eq 0) "The phrase occurs only in $($literal.path)."
        Assert-CitedText $found $literal.path $literal.query
    } $SearchDeadlineSeconds | Out-Null
    Comparable-Read '4.5-exact' @('search',$name,'--match','exact') {
        param($d) Assert-CitedText (Require-Search $d $false) $source.path $name
    } $SearchDeadlineSeconds | Out-Null
    Comparable-Read '4.5-lexical-and' @('search',("$name " + $cases.search[-1].query)) {
        param($d) Require-Search $d $true
    } $SearchDeadlineSeconds | Out-Null
    if ($ReadOnly) {
        Skip-Step '4.7' 'The fixture folder, its workbook and the group require a writable run.'
    } else {
        Invoke-SuiteGroup '4.7' { Review-IndexSet }
    }
    Invoke-SuiteGroup '4.8' { Read-Parity }
    Invoke-SuiteGroup '4.9' { Read-SearchExpression }
}

function Assert-DisposableInstallation([string]$Step, [string]$InstalledVersion) {
    if (!$WhatIf) { Require ([bool]$DisposableInstallId) 'disposable_install_id_required: supply the ID from the isolated fixture setup receipt.' }
    Need-Pass (Air-Installed $InstalledVersion $Step @('version') {
        param($d)
        Require ($d.installation.pair -ceq 'exact' -and $d.installation.install_id -ceq $DisposableInstallId) 'disposable_install_id_mismatch'
    })
}

function Service-Lifecycle {
    Assert-DisposableInstallation '8-install-binding' $version
    Invoke-SuiteGroup '8.1' { Check-ServiceStopStart }
    Invoke-SuiteGroup '8.2' {
        if ($results | Where-Object { $_.id -in '8.1-stop','8.1-start','8.1-health' -and $_.verdict -eq 'FAIL' }) {
            Skip-Step '8.2-blocked' 'The prior lifecycle check did not restore a verified running service.'
        } else { Check-SearchDuringRestart }
    }
    Invoke-SuiteGroup '8.3' { Check-LoginStartup }
    Invoke-SuiteGroup '8.5' { Check-ExitRecord $false }
    Invoke-SuiteGroup '8.6' { Check-ExitRecord $true }
    Air '8.4-logs' @('service','logs','--limit','32') $empty {
        param($d)
        $raw = ConvertTo-Json $d -Depth 100 -Compress
        Require ($raw.Length -lt 1MB -and $raw -notmatch '(?i)Bearer\s+[a-f0-9]{32,}|AKIA[A-Z0-9]{16}|-----BEGIN .*PRIVATE KEY-----|def pin_matrix_root\(') 'Log output was unbounded or contained a secret/source canary.'
        Require ($raw -match 'start|stop|restart|lifecycle') 'No lifecycle evidence was found in recent logs.'
    } | Out-Null
}

function Check-ExitRecord([bool]$Forced) {
    $id = if ($Forced) { '8.6' } else { '8.5' }
    $old = Air-Health "$id-before"
    Need-Pass $old
    $prior = $old.data.service.health
    if ($Forced) {
        $inventory = Air "$id-inventory" @('doctor') $empty { param($d) Check-DoctorStorage $d }
        Need-Pass $inventory
        $program = if (!$WhatIf) { Get-StoragePath $inventory.data 'program' }
        $image = if ($WhatIf) { '<verified service>' } else { Join-Path $program 'service/airksvc.exe' }
        $stop = Run-Native "$id-forced-exit" (Get-Process -Id $PID).Path @('-NoProfile','-File',$probeScript,
            '-Probe','forced-exit','-Location',$image,'-ExpectedSid',$sid,'-ServiceProcessId',[string]$prior.process_id,
            '-ImageSha256',[string]$prior.executable_sha256,'-Instance',[string]$prior.instance) $empty
    } else { $stop = Air "$id-clean-exit" @('service','stop') }
    try { Need-Pass $stop }
    finally {
        $stopped = Air "$id-state" @('service','status')
        if ($WhatIf -or $stopped.data.service.state -eq 'not_running') {
            Need-Pass (Air "$id-start" @('service','start'))
        }
    }
    Need-Pass (Air-Health "$id-replacement" $version {
        param($h)
        Require ($h.instance -ne $prior.instance) 'service_instance_unchanged'
        if ($Forced) {
            Require ($h.previous_exit.instance -ceq $prior.instance -and $h.previous_exit.process_id -eq $prior.process_id) 'previous_exit_identity_mismatch'
        } else { Require ($null -eq $h.previous_exit) 'clean_stop_reported_as_unclean' }
    })
    Need-Pass (Air "$id-log" @('service','logs','--limit','32') $empty {
        param($d)
        $matches = @($d.records | Where-Object { $_.kind -eq 'previous_instance_ended_without_record' -and $_.previous_exit.instance -ceq $prior.instance })
        if ($Forced) { Require ($matches.Count -eq 1 -and $matches[0].previous_exit.process_id -eq $prior.process_id) 'forced_stop_log_missing' }
        else { Require (!$matches.Count) 'clean_stop_has_exit_entry' }
    })
}

function Check-ServiceStopStart {
    Need-Pass (Air '8.1-stop' @('service','stop'))
    Air '8.1-status' @('service','status') $empty {
        param($d) Require ($d.service.state -eq 'not_running' -and !$d.service.pending_lifecycle) 'The service did not stop cleanly.'
    } | Out-Null
    $startedService = Air '8.1-start' @('service','start')
    Need-Pass $startedService
    Air-Health '8.1-health' | Out-Null
}

function Check-RestartSearchResult($ProcessResult, [int]$DeadlineSeconds) {
    Require ($null -ne $ProcessResult.exit_code -and $ProcessResult.elapsed_ms -le ($DeadlineSeconds * 1000)) 'The search did not finish inside the restart deadline.'
    if ($ProcessResult.exit_code -eq 0) {
        $result = Read-PublicReply 'search' $ProcessResult.stdout $ProcessResult.stderr 0
        Require ($result.results -is [array]) 'The completed search returned no result array.'
    } else {
        # The service was gone before the search, or it closed the connection. Both exit 3 and may be repeated.
        $code = (Read-Json $ProcessResult.stdout).error.code
        Require ($code -cin 'service_unavailable','service_channel_disconnected') "The interrupted search ended with '$code'."
        Read-PublicReply 'search' $ProcessResult.stdout $ProcessResult.stderr $ProcessResult.exit_code @{ code = $code; exit = 3; retryable = $true } | Out-Null
    }
}

function Check-SearchDuringRestart {
    $lookup = Start-Logged '8.2-search' $cli @('search',$cases.search[1].query,'--json') $repo
    $searchClock = [Diagnostics.Stopwatch]::StartNew()
    try {
        if ($WhatIf -or ($lookup.child -and !$lookup.child.HasExited)) {
            $restarted = Air '8.2-restart' @('service','restart')
        } else { Skip-Step '8.2-restart' 'The search exited before the restart could overlap.' }
    } finally {
        Complete-Logged $lookup {
            param($s)
            Check-RestartSearchResult $s $SearchDeadlineSeconds
        } $SearchDeadlineSeconds | Out-Null
    }
    if (!$WhatIf -and (!$restarted -or $restarted.verdict -ne 'PASS')) {
        Observe '8.2-overlap' 'Check observed process overlap with the restart invocation' {
            throw "No successful overlapping restart at $($searchClock.ElapsedMilliseconds) ms."
        } | Out-Null
    }
}

function Login-ActionPattern([string]$InstallId) {
    Require ($InstallId -cmatch '^[a-f0-9]{32}$') 'The verified installation did not report an install ID.'
    (@('__airk_role', 'service-login', '--install-id', $InstallId) | ForEach-Object {
        '(?:"' + [regex]::Escape($_) + '"|' + [regex]::Escape($_) + ')'
    }) -join '\s+'
}

function Find-ServiceLoginTask($Tasks, [string]$ServicePath, [string]$InstallId, [string]$ExpectedSid) {
    $arguments = '^' + (Login-ActionPattern $InstallId) + '$'
    foreach ($candidate in $Tasks) {
        $actions = @($candidate.Actions)
        if ($actions.Count -ne 1 -or [string]$actions[0].Execute -ine $ServicePath -or
            [string]$actions[0].Arguments -cnotmatch $arguments) { continue }
        $principal = [string]$candidate.Principal.UserId
        if (!$principal) { continue }
        try {
            $principalSid = if ($principal -match '^S-\d-') { $principal } else {
                [Security.Principal.NTAccount]::new($principal).Translate([Security.Principal.SecurityIdentifier]).Value
            }
        } catch [Security.Principal.IdentityNotMappedException] { continue }
        if ($principalSid -eq $ExpectedSid) { $candidate }
    }
}

function Check-LoginStartup {
    $before = Air '8.3-before' @('service','status') $empty {
        param($d)
        Require ($d.installation.state -eq 'complete' -and $d.installation.pair -eq 'exact' -and
            $d.service.state -eq 'running') 'The verified installed service must be running before login observation.'
        Check-Health $d.service.health
    }
    Need-Pass $before
    $installId = $before.data.installation.install_id
    $servicePath = [IO.Path]::GetFullPath((Join-Path $defaultBin '../service/airksvc.exe'))
    # A new installation starts by hand.
    $saved = Air '8.3-saved' @('service','settings') $empty
    Need-Pass $saved
    if (!$WhatIf -and !$saved.data.login.registered) {
        Need-Pass (Air '8.3-on' @('service','settings','--login','on') $empty)
    }
    $status = Air '8.3-registration' @('service','settings') $empty {
        param($d)
        $command = '^"' + [regex]::Escape($servicePath) + '"\s+' + (Login-ActionPattern $installId) + '$'
        Require ($d.login.registered -eq $true -and $d.login.command -match $command) 'The registered login command does not identify the verified service and installation.'
    }
    Need-Pass $status
    $registration = Observe '8.3-task' 'Get-ScheduledTask and match principal SID, service executable and current install ID' {
        $tasks = @(Find-ServiceLoginTask (Get-ScheduledTask) $servicePath $installId $sid)
        Require ($tasks.Count -eq 1) 'Expected exactly one current-user task with the verified service action.'
        $task = $tasks[0]
        @{ name = $task.TaskName; path = $task.TaskPath; executable = $servicePath; install_id = $installId }
    }
    Need-Pass $registration
    if (!$Interactive -and !$WhatIf) {
        if (!$WhatIf -and !$saved.data.login.registered) {
            Need-Pass (Air '8.3-off' @('service','settings','--login','off') $empty {
                param($d) Require ($d.login.registered -eq $false) 'Start at sign-in was not turned off again.'
            })
        }
        Skip-Step '8.3' 'Operator only. Use the runbook to observe a real sign-in or a verified scheduled task start.'
    } else {
        $taskLabel = if ($WhatIf) { '<verified AIRK login task>' } else { $registration.data.path + $registration.data.name }
        Operator '8.3' "Operator only. Capture health and task details for $taskLabel. Sign out and in, or use Task Scheduler Run after separately confirming the service has exited without a saved Stop. Capture the new service identity and login task history. Prior instance: $($before.data.service.health.instance)." | Out-Null
    }
}

# The files of an earlier store. SQLite removes its sidecars when the service stops.
# Setup replaces a 1.9 installation in its program folder and keeps its ID. It gives
# the new installation empty storage and never reads the earlier store (Decision 179).
function Replace-Predecessor {
    $before = Air-Bare '10-before-version' @('version') $empty {
        param($d)
        Require ($d.version -eq $version -and $d.installation.state -eq 'complete' -and
            $d.installation.pair -eq 'exact') "Replacement requires the verified AIRK $version fixture."
    }
    Need-Pass $before
    if (!$WhatIf) {
        Require ($DisposableInstallId -and $before.data.installation.install_id -ceq $DisposableInstallId) 'upgrade_disposable_install_id_mismatch'
    }
    Need-Pass (Air-Bare '10-before-health' @('service','health') $empty { param($d) Check-Health $d.observation })
    Need-Pass (Air-Bare '10-before-inventory' @('service','inventory') $empty {
        param($d)
        Check-Inventory $d.inventory
        $wanted = Get-StorageFolders $version $DisposableInstallId
        $wanted.program = 'program'
        foreach ($location in $d.inventory.locations | Where-Object kind -in $wanted.Keys) {
            Require ([IO.Path]::GetFullPath($location.path) -ieq [IO.Path]::GetFullPath((Join-Path $installRoot $wanted[$location.kind]))) "Fixture $($location.kind) is outside the expected layout."
        }
    })
    $earlier = Get-StorageFolders $version $DisposableInstallId
    $earlierRoots = @('data','state','cache','logs' | ForEach-Object { Join-Path $installRoot $earlier[$_] })
    $kept = $earlierRoots
    # The census is taken at rest. Setup starts the new service, whose own store has no saved Stop.
    Need-Pass (Air-Bare '10-before-stop' @('service','stop') $empty)
    $census = @('-B',(Join-Path $PSScriptRoot 'store_census.py'))
    Need-Pass (Run-Native '10-before-store' 'python' ($census + @('record') + $kept) $empty { param($s) Assert-Exit $s } 600)
    Need-Pass (Check-Installer '10-candidate')
    Install-Candidate '10-upgrade' -Replace

    Need-Pass (Air '10-after-version' @('version') $empty {
        param($d)
        Require ($d.version -eq $UpgradeVersion -and $d.installation.state -eq 'complete' -and $d.installation.pair -eq 'exact' -and
            $d.installation.install_id -eq $before.data.installation.install_id) 'Replacement did not publish the verified newer pair under the original installation identity.'
    })
    Need-Pass (Air-Health '10-after-health' $UpgradeVersion)
    $after = Air '10-after-inventory' @('doctor') $empty {
        param($d)
        Check-DoctorStorage $d
        $fresh = Get-StorageFolders $UpgradeVersion $DisposableInstallId
        Require ((Get-StoragePath $d 'program') -ieq (Join-Path $installRoot 'program')) 'Replacement moved the program folder.'
        foreach ($kind in $fresh.Keys) {
            $place = [IO.Path]::GetFullPath((Get-StoragePath $d $kind))
            Require ($place -ieq [IO.Path]::GetFullPath((Join-Path $installRoot $fresh[$kind]))) "The new $kind folder is outside its own installation folders."
            Require (@($earlierRoots | Where-Object { (Contains-Path $_ $place) -or (Contains-Path $place $_) }).Count -eq 0) "The new $kind folder overlaps the earlier store."
        }
    }
    Need-Pass $after
    Need-Pass (Air '10-after-library' @('folder','list') $empty {
        param($d) Require ($d.folders -is [array] -and $d.folders.Count -eq 0) 'The new installation must start without folders.'
    })
    Need-Pass (Air '10-after-groups' @('group','list') $empty {
        param($d) Require ($d.groups -is [array] -and $d.groups.Count -eq 0) 'The new installation must start without groups.'
    })
    # The new store works by itself: index a folder there and read a line back by its citation.
    Use-SmokeFolder '10.3' { param($smokeId) Read-SmokeLine '10.3' $smokeId }
    Need-Pass (Run-Native '10-after-store' 'python' ($census + @('compare',(Join-Path $receipt '10-before-store.stdout.txt')) + $kept) $empty { param($s) Assert-Exit $s } 600)
    $pwsh = (Get-Process -Id $PID).Path
    $registryRoot = if ($WhatIf) { '<new state folder>' } else { Get-StoragePath $after.data 'state' }
    $registryArgs = @('-NoProfile','-File',$probeScript,'-ExpectedSid',$sid,'-Location',$registryRoot,'-Probe','wal')
    Need-Pass (Run-Native '10.4-opened' $pwsh $registryArgs $empty)
    Need-Pass (Run-Native '10.5-census' $pwsh @('-NoProfile','-File',$probeScript,'-ExpectedSid',$sid,'-Probe','program',
        '-Location',(Join-Path $installRoot 'program'),'-InstallId',[string]$before.data.installation.install_id,
        '-Version',$UpgradeVersion,'-InventorySha256',$UpgradePayloadInventorySha256) $empty {param($s) Assert-Exit $s} 300)
    Need-Pass (Air '10.4-restart' @('service','restart'))
    Need-Pass (Air-Health '10.4-healthy' $UpgradeVersion)
    Need-Pass (Run-Native '10.4-reopened' $pwsh $registryArgs $empty)
}


function Write-Summary {
    $finished = [DateTime]::UtcNow
    $summary = [ordered]@{
        started_utc = $started.ToString('o'); finished_utc = $finished.ToString('o')
        selected_sections = $Section; skipped_groups = $Skip; candidate = $version; installer_sha256 = $InstallerSha256
        upgrade_version = $UpgradeVersion; upgrade_fixture = $UpgradeFixtureRoot; upgrade_installed = [bool]$UpgradeInstalled
        identity = $identity | Select-Object UserName, UserSid, OwnerSid, SessionId, InteractiveOwnerSids
        source_root = $repo; unindexed_cwd = $empty; smoke_root = $smoke
        smoke_name = $smokeName; smoke_set_name = $smokeSetName
        elapsed_ms = [int64]($finished - $started).TotalMilliseconds
        free_space_start = $startSpace; free_space_end = @(Disk-Space); results = @($results.ToArray())
    }
    Save-Text (Join-Path $receipt 'summary.json') (ConvertTo-Json $summary -Depth 50)
    $lines = @(
        "# AIRK $version integrated suite", '',
        "Source: $repo", "Started: $($summary.started_utc)", "Finished: $($summary.finished_utc)", '',
        '| Test | Result | Exit | ms | Reason |', '| --- | --- | ---: | ---: | --- |'
    )
    foreach ($result in $results) {
        $reason = $result.reason -replace '\|', '\|' -replace '[\r\n]+', ' '
        $lines += "| [$($result.id)]($($result.id).json) | $($result.verdict) | $($result.exit_code) | $($result.elapsed_ms) | $reason |"
    }
    Save-Text (Join-Path $receipt 'summary.md') ($lines -join [Environment]::NewLine)
    Write-Host "Receipts: $receipt"
}

Require (!($BeforeInstall -or $VerifyInstalledOnly) -or ($Section.Count -eq 1 -and $Section[0] -eq 1)) '-BeforeInstall and -VerifyInstalledOnly require -Section 1.'
Require (!($BeforeInstall -and $VerifyInstalledOnly)) 'Select one of -BeforeInstall and -VerifyInstalledOnly.'
Require (!$ReadOnly -or ($Section.Count -eq 1 -and $Section[0] -eq 4)) '-ReadOnly requires -Section 4.'
if (10 -in $Section) {
    Require ($Section.Count -eq 1 -and !$Interactive -and !$AcknowledgeInstallReset) 'Run section 10 by itself in silent keep-data mode.'
    if (!$WhatIf) {
        Require ($UpgradePayloadInventorySha256 -match '^[a-fA-F0-9]{64}$') 'upgrade_inventory_missing: supply the new Inno payload-inventory.json SHA-256 from the build receipt.'
        Require (($UpgradeFixtureRoot -or $UpgradeInstalled) -and !($UpgradeFixtureRoot -and $UpgradeInstalled) -and $UpgradeVersion -and [version]$UpgradeVersion -gt [version]$version -and
            $InstallerPath -and $InstallerSha256) "Provide either a disposable -UpgradeFixtureRoot or -UpgradeInstalled, -UpgradeVersion newer than $version, and the reviewed installer and digest."
        Require (!(Test-PublicCli $version) -and (Test-PublicCli $UpgradeVersion)) 'upgrade_versions_unsupported: section 10 replaces a build before 1.9.202 with 1.9.202 or later.'
        if ($UpgradeFixtureRoot -and [IO.Path]::GetFullPath($UpgradeFixtureRoot) -ine $installRoot) {
            throw 'upgrade_fixture_root_mismatch'
        }
    }
} else {
    Require (!$UpgradeFixtureRoot -and !$UpgradeVersion -and !$UpgradeInstalled) 'Upgrade options require section 10.'
    Require (Test-PublicCli $version) 'suite_version_unsupported: sections 1 to 8 test AIRK 1.9.202 or later. Use the suite of that release for an earlier one.'
}
if ($WhatIf) {
    Write-Host "Dry run for AIRK $version. No process launch or file creation."
    Write-Host 'Startup reloads the process PATH from the User and Machine registry values.'
} else {
    . (Join-Path $checkout 'scripts/dev/assert-human-execution.ps1')
    $identity = Assert-AirkHumanExecution $sid
    $expectedCli = Resolve-DisposableInstallation $Airk $DisposableInstallId $identity
    if ((10 -in $Section -and !(Test-OperatorSkip '10')) -or (1 -in $Section -and !(Test-OperatorSkip '1') -and !(Test-OperatorSkip '1.3') -and
        !$BeforeInstall -and !$VerifyInstalledOnly -and $InstallerPath -and $InstallerSha256)) { Assert-SuiteSeed }
    if ($Section | Where-Object { $_ -in 3, 4, 8 -and [string]$_ -notin $Skip }) {
        Require ([IO.Directory]::Exists($repo)) "Source repository does not exist: $repo"
        Get-AirkCheckedPath $repo $repo | Out-Null
    }
    $privateRoot = Join-Path $checkout 'temp/integrated-suite'
    Require ((Contains-Path $privateRoot $receipt) -and $receipt -ine $privateRoot -and
        !(Contains-Path $repo $receipt) -and !(Contains-Path $repo $scratch)) 'Use a new receipt directory under checkout temp/integrated-suite, outside the source tree.'
    Require (!(Test-Path -LiteralPath $receipt) -and !(Test-Path -LiteralPath $scratch)) 'Receipt and scratch roots must be fresh.'
    Make-Directory $receipt $checkout
    Make-Directory $empty $temp
    $startSpace = @(Disk-Space)
}
try {
    if (!$WhatIf) { Refresh-UserPath }
    if (1 -in $Section) {
        if (Test-OperatorSkip '1') { Skip-Step '1' 'Omitted by -Skip.' }
        elseif ($BeforeInstall) {
            if (!(Test-OperatorSkip '1.1')) {
                Select-Airk 'cli-resolution'
                Check-StartState $true
            } else { Skip-Step '1.1' 'Omitted by -Skip.' }
            Check-Installer | Out-Null
        } else {
            $canInstall = !$VerifyInstalledOnly -and ($WhatIf -or ($InstallerPath -and $InstallerSha256))
            if ($canInstall -and !(Test-OperatorSkip '1.3')) {
                if (!(Test-OperatorSkip '1.1')) {
                    if ($WhatIf -or (Test-Path -LiteralPath $expectedCli)) {
                        Select-Airk 'preinstall-cli-resolution'
                        Check-StartState $true
                    } else { Skip-Step '1.1-install' 'No existing default CLI was available.' }
                } else { Skip-Step '1.1' 'Omitted by -Skip.' }
                if (!$WhatIf -and (Test-Path -LiteralPath $expectedCli)) {
                    if ($cli -eq 'airk') { Select-Airk '1.3-predecessor-cli' }
                    Assert-DisposableInstallation '1.3-predecessor-binding' $PredecessorVersion
                }
                Need-Pass (Check-Installer)
                Install-Candidate '1.3' -Repair:($PredecessorVersion -eq $version -and ($WhatIf -or (Test-Path -LiteralPath $expectedCli)))
            } else {
                Record-Conditional '1.1-preinstall' 'Use the separate -BeforeInstall run before replacement.'
                Check-Installer | Out-Null
                $setupSkipReason = if (Test-OperatorSkip '1.3') { 'Omitted by -Skip.' } else { 'Setup runs separately in installed-only verification.' }
                if ($VerifyInstalledOnly) { Record-Conditional '1.3' $setupSkipReason }
                else { Skip-Step '1.3' $setupSkipReason }
                Select-Airk 'cli-resolution'
                Check-SetupReceipt '1.3-receipt'
            }
            Check-Installed
        }
    }
    $laterSections = @($Section | Where-Object { $_ -ne 1 })
    if ($laterSections | Where-Object { [string]$_ -notin $Skip }) {
        if ($cli -eq 'airk') { Select-Airk 'cli-resolution' }
        $versionEvidence = $results | Where-Object id -eq '1.4-version'
        if (!$versionEvidence -or $versionEvidence.verdict -eq 'SKIPPED') {
            $versionEvidence = Air-Installed $version 'installed-version' @('version') {
                param($d)
                Require ($d.version -eq $version -and $d.installation.state -eq 'complete' -and
                    $d.installation.pair -eq 'exact') "The selected sections require the verified AIRK $version pair."
            }
        }
        Need-Pass $versionEvidence
    }
    if (2 -in $laterSections) { Invoke-SuiteGroup '2' { No-Project } }
    if (3 -in $laterSections) { Invoke-SuiteGroup '3' { Index-Munarium } }
    if (4 -in $laterSections) { Invoke-SuiteGroup '4' { Read-Munarium } }
    if (8 -in $laterSections) { Invoke-SuiteGroup '8' { Service-Lifecycle } }
    if (10 -in $laterSections) { Invoke-SuiteGroup '10' { Replace-Predecessor } }
} catch {
    if ($WhatIf) { throw }
    $failureReason = $_.Exception.Message
    Observe 'suite-blocked' 'Check the required dependency for the remaining selected actions' {
        throw $failureReason
    } | Out-Null
} finally {
    if (!$WhatIf) {
        $env:Path = $originalPath
        Write-Summary
    }
}
if (!$WhatIf -and !($results | Where-Object { $_.verdict -eq 'PASS' -and $_.id -notin 'cli-resolution','installed-version','8-install-binding' })) { throw 'empty_case_selection: no selected case passed its assertions.' }
if (!$WhatIf -and !$BeforeInstall -and 1 -in $Section -and !(Test-OperatorSkip '1')) {
    Assert-SelectedCpuResults $results
}
if ($results | Where-Object { $_.verdict -eq 'FAIL' -or ($_.verdict -eq 'SKIPPED' -and !(Test-OperatorSkip $_.id)) }) { exit 1 }
