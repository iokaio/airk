# SPDX-License-Identifier: Apache-2.0
#requires -Version 7.0
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Airk,
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{32}$')][string]$DisposableInstallId,
    [ValidateSet(1, 2, 3, 4, 8, 9, 10)][int[]]$Section = @(1, 2, 3, 4, 8),
    [ValidateSet('1','1.1','1.2','1.3','1.4','1.4-path','1.4-version-flag','1.4-version','1.5','1.6','1.7',
        '2','2.1','2.2','2.3','2.3-signed-in','2.4','3','3.4','3.5','4','4.1','4.2','4.3','4.4','4.5','4.6','4.7','4.8',
        '8','8.1','8.2','8.3','8.4','8.5','8.6','9','10')]
    [string[]]$Skip = @(),
    [string]$InstallerPath,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$InstallerSha256,
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$UpgradeVersion,
    [string]$UpgradeFixtureRoot,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$UpgradePayloadInventorySha256,
    [switch]$UpgradeInstalled,
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version = '1.9.0',
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$PredecessorVersion = '1.8.213',
    [string]$RepoRoot = 'D:\code\github\munarium',
    [string]$ReceiptDir,
    [ValidateRange(30, 86400)][int]$ReadinessSeconds = 7200,
    [ValidateRange(1, 120)][int]$PollSeconds = 15,
    [ValidateRange(1, 120)][int]$SearchDeadlineSeconds = 60,
    [ValidateRange(10, 900)][int]$StartupDeadlineSeconds = 300,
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
$watchScratch = Join-Path $scratch 'watch-scratch'
$installRoot = [IO.Path]::GetDirectoryName([IO.Path]::GetDirectoryName([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($Airk))))
$defaultBin = Join-Path $installRoot 'program/bin'
$expectedCli = Join-Path $defaultBin 'airk.exe'
$sid = 'S-1-5-21-3678370870-3858642417-826968105-1002'
$cases = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'munarium-queries.json') -Raw | ConvertFrom-Json -AsHashtable
$probeScript = Join-Path $PSScriptRoot 'installed-probe.ps1'
. (Join-Path $PSScriptRoot 'SuiteBinding.ps1')
$gte = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'scoring-acceptance.json') -Raw | ConvertFrom-Json -AsHashtable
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

function Start-Logged([string]$Id, [string]$Exe, [string[]]$Arguments, [string]$Directory) {
    $words = @($Exe) + $Arguments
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
            step = $step; clock = $clock; child = $child
            out = $child.StandardOutput.ReadToEndAsync(); err = $child.StandardError.ReadToEndAsync()
        }
    } catch {
        $step.stderr = $_.Exception.Message
        return @{ step = $step; clock = $clock; child = $null }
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
        Record-Step $step PASS 'Observed the expected result.'
    } catch {
        $step.elapsed_ms = $Run.clock.ElapsedMilliseconds
        Record-Step $step FAIL $_.Exception.Message
    } finally {
        if ($Run.child) { $Run.child.Dispose() }
    }
}

function Run-Native(
    [string]$Id, [string]$Exe, [string[]]$Arguments, [string]$Directory,
    [scriptblock]$ResultCheck = { param($nativeResult) Assert-Exit $nativeResult }, [int]$Seconds = 120
) {
    Complete-Logged (Start-Logged $Id $Exe $Arguments $Directory) $ResultCheck $Seconds
}

function Assert-Exit($Step, [int]$Code = 0) {
    Require ($null -ne $Step.exit_code) 'No native exit code was observed. See stdout and stderr.'
    Require ($Step.exit_code -eq $Code) "Expected exit $Code, got $($Step.exit_code). See stdout and stderr."
}

function Read-Json([string]$Text) {
    ConvertFrom-Json -InputObject $Text -AsHashtable -Depth 100
}

function Read-IndexSetupOutcome($ProcessResult, [string]$IndexName) {
    Assert-Exit $ProcessResult
    $document = Read-Json $ProcessResult.stdout
    $outcome = $document
    if ($document.status -eq 'catalog_index_setup') {
        $outcome = $document.outcome
        Require ($document.draft.status -eq 'catalog_index_setup_draft' -and $document.draft.request_digest -and
            $document.draft.request_digest -eq $outcome.receipt.request_digest) 'Setup outcome does not belong to the draft.'
    }
    Require ($outcome.status -eq 'catalog_index_setup_applied' -and $outcome.receipt.stage -eq 'ready' -and
        $outcome.receipt.index_id -match '^idx_[a-f0-9]{32}$' -and
        $outcome.receipt.request.name -eq $IndexName) 'Setup did not report a ready catalog entry for the expected index.'
    $outcome
}

function Native-Body($Value) {
    if ($Value.structuredContent) { return $Value.structuredContent }
    if ($Value.content) { return Read-Json $Value.content[0].text }
    return $Value
}

function Air(
    [string]$Id, [string[]]$Arguments, [string]$Directory = $empty,
    [scriptblock]$BodyCheck = { param($body) }, [int]$Seconds = 120, [string]$RefusalCode
) {
    Run-Native $Id $cli ($Arguments + @('--output', 'json')) $Directory {
        param($nativeResult)
        $typedRefusal = $RefusalCode -and $nativeResult.exit_code -eq 1
        if ($typedRefusal) { Refusal $nativeResult ('^' + [regex]::Escape($RefusalCode) + '$') }
        else { Assert-Exit $nativeResult }
        $nativeBody = Native-Body (Read-Json $nativeResult.stdout)
        $nativeResult.data = $nativeBody
        if ($typedRefusal) {
            Require ($nativeBody.error.code -eq $RefusalCode) 'The native body and typed refusal disagree.'
        } else { & $BodyCheck $nativeBody }
        $nativeBody
    } $Seconds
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

function Check-Health($Response, [string]$ExpectedVersion = $version) {
    $h = $Response.observation
    Require ($h.version -eq $ExpectedVersion -and $null -ne $h.build -and $null -eq $h.build_error) "Health lacks verified AIRK $ExpectedVersion build metadata."
}

function Check-Inventory($Response) {
    $locations = $Response.inventory.locations
    foreach ($kind in 'program', 'data', 'state', 'cache', 'logs') {
        Require (@($locations | Where-Object { $_.kind -eq $kind -and [IO.Path]::IsPathFullyQualified($_.path) }).Count -eq 1) "Missing or ambiguous storage location: $kind."
    }
}

function Check-ScoringSettings($Body, [bool]$Enabled) {
    Require ($Body.model -eq $gte.model -and $Body.model_revision -eq $gte.revision) 'The configured scoring model or revision differs from the pin.'
    Require ($Body.search_enabled -eq $Enabled -and $Body.screen_context_enabled -eq $true) 'The Search or Screen context setting differs.'
}

function Check-Scoring($Body) {
    Check-ScoringSettings $Body $true
    Require ($Body.verification -eq 'verified') "Expected loaded scorer verification 'verified', got '$($Body.verification)'. The cold status read does not load the scorer."
    Require ($Body.availability -eq 'verified') 'Scoring does not report a ready CPU scorer.'
}

function Refusal($Step, [string]$Expected) {
    Assert-Exit $Step 1
    $errorLine = Read-Json $Step.stderr
    Require ($errorLine.code -match $Expected -and $errorLine.message -and $errorLine.class -eq 'refused') "Expected typed refusal matching $Expected."
}

function Get-InstallationTrees {
    @(Get-ChildItem -LiteralPath $env:LOCALAPPDATA -Directory -Filter 'airk-setup-recovery-*' -Force).FullName
}

function Install-Candidate([string]$Id) {
    $arguments = @("/DIR=$installRoot\program", "/DATA=$installRoot", "/CACHE=$installRoot")
    if (!$Interactive) { $arguments = @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/SP-') + $arguments }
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
    Air $Id @('service','setup-receipt') $empty {
        param($d)
        Require ($d.closed -eq $true -and $d.successful -eq $true -and $d.receipt) 'No closed, successful setup receipt.'
    } | Out-Null
}

function Check-StartState([bool]$PreInstall) {
    $expectedVersion = if ($PreInstall) { $PredecessorVersion } else { $version }
    Run-Native '1.1-path' 'where.exe' @('airk') $empty | Out-Null
    Air '1.1-install' @('version') $empty { param($d) Require ($d.version -eq $expectedVersion) "Expected $expectedVersion." } | Out-Null
    Air '1.1-service' @('service','status') $empty {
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
    $health = Air '1.5-health' @('service','health') $empty { param($d) Check-Health $d }
    if ($WhatIf -or !$VerifyInstalledOnly -or $serviceStatus.data.service.state -eq 'running') {
        $inventory = Air '1.5-inventory' @('service','inventory') $empty { param($d) Check-Inventory $d }
        Air '1.6' @('scoring','status') $empty { param($d) Check-Scoring $d } | Out-Null
    } else {
        Skip-Step '1.5-inventory' 'Read-only verification requires a running service for inventory.'
        Skip-Step '1.6' 'Read-only verification requires a running service for scoring status.'
    }
    Air '1.7-login' @('service','login','status') $empty {
        param($d) Require ($d.startup.registered -eq $true -or $d.login.registered -eq $true -or $d.registered -eq $true) 'No registered login startup.'
    } | Out-Null
    $program = ($inventory.data.inventory.locations | Where-Object kind -eq 'program').path
    if (!$WhatIf -and (!$program -or !$health.data.observation.process_id)) {
        Need-Pass (Observe '1.7-process-binding' 'Bind the installed program to service.health' {
            Assert-CpuProcessBinding $program $health.data.observation.process_id
        })
    }
    Observe '1.7-processes' 'Get-CimInstance Win32_Process; Invoke-CimMethod GetOwnerSid; Get-ScheduledTask' {
        $processes = @(Get-CimInstance Win32_Process -Filter "Name = 'airksvc.exe' OR Name = 'airk.exe'")
        $process = @($processes | Where-Object ProcessId -eq $health.data.observation.process_id)
        Require ($process.Count -eq 1 -and $process[0].ExecutablePath -and (Contains-Path $program $process[0].ExecutablePath)) 'The health process is not the installed service image.'
        $owner = Invoke-CimMethod -InputObject $process[0] -MethodName GetOwnerSid
        $serviceProcesses = @($processes | Where-Object { $_.ProcessId -eq $process[0].ProcessId -or $_.Name -eq 'airksvc.exe' -or $_.CommandLine -match 'service-login|managed-serve' })
        $tasks = @(Get-ScheduledTask | Where-Object { $_.TaskName -match '^airksvc-|^airk-' } | Where-Object {
            $_.Principal.UserId -in $identity.UserName, $sid, $env:USERNAME
        })
        Require ($owner.Sid -eq $sid -and $serviceProcesses.Count -eq 1 -and $tasks.Count -eq 1) 'Service image ownership or AIRK login/process count differs.'
        @{ processes = $serviceProcesses | Select-Object Name, ProcessId, ParentProcessId, ExecutablePath; owner_sid = $owner.Sid; tasks = $tasks | Select-Object TaskName,TaskPath,State }
    } | Out-Null
    Check-InstalledCpu $program $health.data.observation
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
    Need-Pass (Run-Native '1.9-gte' $image @('--verify-workbench-scoring-runtime','--timing') $empty {
        param($s)
        Assert-Exit $s
        $d = Read-Json $s.stdout
        $expected = Get-Content -LiteralPath (Join-Path $checkout 'fixtures/inference-reference/gte-panel-fp32.json') -Raw | ConvertFrom-Json
        Require ($d.backend -ceq 'cpu' -and $null -ne $d.logit -and [double]::IsFinite($d.logit) -and
            [Math]::Abs($d.logit - $expected.scores_in_panel_order[0]) -le 0.02) 'gte_logit_mismatch: installed logit differs from the frozen FP32 reference.'
        Require ($d.panel.pairs -eq 30 -and $d.panel.groups -eq 10 -and $d.panel.groups_matching_fp32_order -eq 10) 'gte_rank_mismatch: expected all ten three-passage groups in frozen reference order.'
    } 65)
    Need-Pass (Run-Native '1.10-minilm' $image @('--verify-model-smoke') $empty {
        param($s)
        Assert-ModelSmoke $s
    })
}

function No-Project {
    foreach ($topic in '', 'cli', 'overview') {
        $cmd = @('help')
        if ($topic) { $cmd += $topic }
        $label = if ($topic) { $topic } else { 'topics' }
        Air "2.1-$label" $cmd $empty {
            param($d) Require ($d.topics -or $d.matches -or $d.text -or $d.topic -or $d.guide) 'Help has no topic catalog or guide.'
        } | Out-Null
    }
    Air '2.2-library' @('library','list') $empty {
        param($d) Require ($d.page -and @($d.page.items).Count -eq 0) 'Expected an empty index catalog.'
    } | Out-Null
    Air '2.2-projects' @('projects') $empty {
        param($d) Require ($d.Contains('projects') -and @($d.projects).Count -eq 0) 'Expected no registered projects.'
    } | Out-Null
    Air '2.2-settings' @('settings','show') | Out-Null
    Air '2.3-url' @('admin','url','--page','overview') $empty {
        param($d) Require ($d.url -match '^http://127\.0\.0\.1:[1-9][0-9]*/admin/spaces/service/manage/overview$') 'Expected the service Admin bookmark.'
    } | Out-Null
    if (($Interactive -or $WhatIf) -and !(Test-OperatorSkip '2.3-signed-in')) {
        Run-Native '2.3-open' $cli @('open','--page','overview') $empty | Out-Null
    }
    Operator '2.3-signed-in' 'Operator only. Verify Overview opened in a signed-in Admin browser session.' | Out-Null
    Run-Native '2.4' $cli @('find',$cases.symbols[1].name,'--output','json') $empty {
        param($s) Refusal $s '(scope|project|index).*(required|unavailable|not_found|unindexed)|catalog_scope|scoped_read_unavailable'
    } | Out-Null
}

function Read-CatalogPages($ProcessResult, [switch]$UpgradeBaseline) {
    Assert-Exit $ProcessResult
    if ($UpgradeBaseline) {
        try {
            $document = Read-Json $ProcessResult.stdout
        } catch {
            # The verified 1.8.217 baseline can emit one document per page.
            $document = @{ status = 'catalog_list'; pages = @(
                $ProcessResult.stdout -split '\r?\n' | Where-Object { $_.Trim() } | ForEach-Object { Read-Json $_ }
            ) }
        }
        if ($document.status -eq 'catalog_page') {
            $document = @{ status = 'catalog_list'; pages = @($document) }
        }
    } else {
        $document = Read-Json $ProcessResult.stdout
    }
    Require ($document.status -eq 'catalog_list') 'Expected a catalog list document.'
    $pages = @($document.pages)
    Require ($pages.Count -gt 0 -and $pages[0].page.namespace -and
        $null -ne $pages[0].page.revision -and !$pages[-1].page.continuation) 'Unable to establish a complete index catalog.'
    foreach ($page in $pages) {
        Require ($page.status -eq 'catalog_page' -and $page.page.namespace -eq $pages[0].page.namespace -and
            $page.page.revision -eq $pages[0].page.revision) 'Index catalog changed during traversal.'
    }
    $pages
}

function Read-IndexCatalog($ProcessResult) {
    $pages = @(Read-CatalogPages $ProcessResult)
    $pages.page.items | Where-Object { $_.kind -eq 'index' -and $_.value.tombstone -eq $false } |
        ForEach-Object { $_.value }
}

function Find-CatalogIndex($Indexes, [string]$IndexName, [string]$IndexRoot) {
    $matchesByName = @($Indexes | Where-Object name -eq $IndexName)
    Require ($matchesByName.Count -le 1) "More than one active index is named $IndexName."
    if ($matchesByName.Count -eq 0) { return }
    $index = $matchesByName[0]
    $catalogRoot = ([string]$index.backing.root) -replace '^\\\\\?\\', ''
    Require ($index.id -match '^idx_[a-f0-9]{32}$' -and $index.source_import -eq 'complete' -and
        (!$IndexRoot -or $catalogRoot.TrimEnd('\','/') -ieq $IndexRoot.TrimEnd('\','/'))) "The existing $IndexName index does not match the expected root or source-import state."
    $index
}

function Read-IndexStatus($Body, [string]$IndexId) {
    if ($Body.schema -ne 'airk.combined-read/1') { return $Body }
    $members = @($Body.members)
    Require ($members.Count -eq 1 -and !$members[0].is_error -and $members[0].result -and
        (!$IndexId -or $members[0].index_id -eq $IndexId)) 'Index status did not return the expected catalog member.'
    Native-Body $members[0].result
}

function Set-Up-Index([string]$Id, [string]$Name, [string]$Root, [switch]$Review) {
    $command = @('library','setup','--name',$Name,'--root',$Root)
    $draft = Air "$Id-draft" $command $empty {
        param($d)
        $request = $d.draft.request
        # The service reports canonical verbatim paths (\\?\D:\...) with on-disk letter case.
        $draftRoot = ([string]$request.registration.root) -replace '^\\\\\?\\', ''
        $data = ([string]$request.registration.data_root) -replace '^\\\\\?\\', ''
        Require ($draftRoot.TrimEnd('\','/') -ieq $Root.TrimEnd('\','/') -and [IO.Path]::IsPathFullyQualified($data) -and $request.setup_watch -eq $true) 'The draft must disclose the exact root, separate data location and enabled watch.'
        Require (!(Contains-Path $Root $data) -and !(Contains-Path $data $Root) -and !(Contains-Path $repo $data) -and !(Contains-Path $data $repo)) 'The draft data directory overlaps a source root.'
        Assert-AirkOutputPathObservation -Path $data -Root $env:LOCALAPPDATA -Identity $identity | Out-Null
    }
    Need-Pass $draft
    if ($Review -and $Interactive -and !$WhatIf) {
        Write-Host $draft.stdout
        Require ((Read-Host 'Type APPLY after reviewing the index setup draft') -ceq 'APPLY') 'The draft was not approved.'
    }
    $answer = Run-Native "$Id-apply" $cli ($command + @('--apply','--output','json')) $empty {
        param($setupResult)
        Read-IndexSetupOutcome $setupResult $Name
    }
    Need-Pass $answer
    $answer
}

function Confirm-IndexReadiness($Status) {
    $discovery = $Status.discovery_readiness
    $semantic = $Status.semantic_readiness
    Require ($Status.index_state -eq 'available' -and $Status.publication -and
        $Status.files -gt 0 -and $discovery.state -eq 'ready') 'The catalog has no ready, nonempty discovery publication.'
    if ($discovery.Contains('committed_artifacts')) {
        Require ($Status.files -eq $discovery.committed_artifacts) 'Published file count disagrees with the completed scan.'
    }
    Require ($semantic.state -eq 'ready' -and $null -ne $semantic.selected_artifacts -and
        $semantic.selected_artifacts -ge 0 -and $semantic.selected_artifacts -le $Status.files -and
        $semantic.completed_artifacts -eq $semantic.selected_artifacts) 'The completed semantic count does not match the selected artifacts.'
}

function Check-CatalogProgressRefusal($ProcessResult) {
    Refusal $ProcessResult '^project_not_registered$'
    $errorLine = Read-Json $ProcessResult.stderr
    Require ($errorLine.message -match '\bairk index status\b') 'Progress did not direct catalog readers to airk index status.'
}

function Wait-Index([string]$Id, [string]$Root, [Diagnostics.Stopwatch]$Clock, [string]$IndexId, [switch]$Existing) {
    $statusArgs = @('index','status')
    if ($IndexId) { $statusArgs += @('--index',$IndexId) }
    $statusArgs += @('--output','json')
    if ($WhatIf) {
        Run-Native "$Id-poll" $cli $statusArgs $Root | Out-Null
        Write-Host "Repeat successful observations only, every $PollSeconds seconds up to $ReadinessSeconds seconds."
        return
    }
    $lexical = $null
    $semantic = $null
    $sample = 0
    $status = $null
    while ($Clock.Elapsed.TotalSeconds -lt $ReadinessSeconds) {
        $sample++
        $remaining = [Math]::Max(1, [Math]::Min(120, [int][Math]::Floor($ReadinessSeconds - $Clock.Elapsed.TotalSeconds)))
        $status = Run-Native ('{0}-poll-{1:D4}' -f $Id,$sample) $cli $statusArgs $Root {
            param($statusResult)
            Assert-Exit $statusResult
            $d = Read-IndexStatus (Native-Body (Read-Json $statusResult.stdout)) $IndexId
            Require ($d.discovery_readiness.state -ne 'failed' -and !$d.discovery_readiness.failure -and
                $d.semantic_readiness.state -notin 'failed','unavailable','disabled' -and !$d.semantic_readiness.failure) 'An indexing readiness state reports failure or unavailable semantic search.'
            $d
        } $remaining
        if ($status.verdict -ne 'PASS') { break }
        if ($null -eq $lexical -and $status.data.publication -and $status.data.files -gt 0) {
            $lexical = $Clock.ElapsedMilliseconds
        }
        if ($status.data.semantic_readiness.state -eq 'ready' -and $status.data.discovery_readiness.state -eq 'ready') {
            $semantic = $Clock.ElapsedMilliseconds
            break
        }
        $remainMs = [int][Math]::Max(0, 1000 * $ReadinessSeconds - $Clock.ElapsedMilliseconds)
        Start-Sleep -Milliseconds ([Math]::Min(1000 * $PollSeconds, $remainMs))
    }
    $measurement = [ordered]@{
        existing_index = [bool]$Existing; index_id = $IndexId; polls = $sample
        lexical_observed_ms = if (!$Existing) { $lexical }
        full_observed_ms = if (!$Existing) { $semantic }
        readiness_observed_from_resume_ms = if ($Existing) { $semantic }
        indexed_files = $status.data.files
        discovery = $status.data.discovery_readiness; semantic = $status.data.semantic_readiness
    }
    Save-Text (Join-Path $receipt "$Id-readiness.json") (ConvertTo-Json $measurement -Depth 30)
    $ready = Observe "$Id-ready" 'Evaluate discovery, semantic readiness and counts from index status' {
        Require ($null -ne $lexical -and $null -ne $semantic -and $semantic -le 1000 * $ReadinessSeconds) "Index did not reach lexical and full semantic readiness within $ReadinessSeconds seconds."
        Confirm-IndexReadiness $status.data
        $measurement
    }
    Need-Pass $ready
}

function Index-Munarium {
    $catalog = Run-Native '3.1-catalog' $cli @('library','list','--all','--output','json') $empty {
        param($catalogResult)
        Find-CatalogIndex (Read-IndexCatalog $catalogResult) 'munarium' $repo
    }
    Need-Pass $catalog
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $existing = $null -ne $catalog.data
    if (!$WhatIf) { Require $existing 'reference_index_missing: section 3 requires the retained munarium index for the specified source.' }
    $indexId = $catalog.data.id
    Record-Conditional '3.1-create' 'Section 3 reads the retained reference index. Case 5.3 creates and retires the disposable setup fixture.'
    Run-Native '3.2' $cli @('library','setup','--name','munarium','--root',$repo,'--apply','--output','json') $empty {
        param($s) Refusal $s '^index_setup_(already_registered|storage_occupied)$'
    } | Out-Null
    Run-Native '3.3-progress' $cli @('progress','--output','json') $repo {
        param($s) Check-CatalogProgressRefusal $s
    } | Out-Null
    Wait-Index '3.3' $repo $clock $indexId -Existing:$existing
    Air '3.3-size' @('service','inventory') $empty {
        param($d)
        Check-Inventory $d
        $data = $d.inventory.locations | Where-Object kind -eq 'data'
        Require ($data.bytes -gt 0 -and $data.complete -eq $true) 'The inventory did not observe a complete nonzero data size.'
    } | Out-Null
    Air '3.4-files' @('files') $repo {
        param($d)
        $members = @(Read-PublishedMembers $d)
        Require ($members.Count -eq 1 -and ($members[0].body.paths.Count -gt 0 -or $members[0].body.items.Count -gt 0)) 'No indexed paths for the selected index.'
    } | Out-Null
    $map = Air '3.4-map' @('map') $repo -RefusalCode 'tool_disabled'
    if ($map.data.error.code -eq 'tool_disabled') {
        Record-Conditional '3.4-map-evidence' $map.data.error.message
    }
    foreach ($kind in 'source', 'markdown') {
        $file = $cases.files[$kind]
        Air "3.4-info-$kind" @('info',$file.path) $repo {
            param($d)
            $members = @(Read-PublishedMembers $d)
            Require ($members.Count -eq 1) 'Expected one published file-info result.'
            $d = $members[0].body
            Require ($d.path -eq $file.path -and $d.parse_status -and $d.extraction_method -and $d.source_bytes -gt 0) "Incomplete file metadata for $($file.path)."
            if ($file.language) { Require ($d.language -ieq $file.language) "Unexpected language for $($file.path)." }
        } | Out-Null
    }
    $imagePath = $cases.files.binary.path
    Air '3.4-info-binary' @('info',$imagePath) $repo {
        param($d)
        $members = @(Read-PublishedMembers $d)
        Require ($members.Count -eq 1) 'Expected one published binary-absence result.'
        $member = $members[0]
        $read = $member.body.read
        Require ($read.requested_path -ceq $imagePath -and $read.status -eq 'unknown' -and
            $read.reason -eq 'path is absent from the current index' -and
            $null -eq $read.resolved_path -and $read.historical -eq $false) "Expected current index absence evidence for $imagePath."
        if ($d.schema -ceq 'airk.combined-read/1') {
            Require ($read.publication.Contains('member') -and $read.current_publication.Contains('member') -and
                $read.publication.member -eq $member.position -and $read.current_publication.member -eq $member.position -and
                $member.publication.token -match '^airk-r1:') 'Binary absence references a different published member.'
        } else {
            Require ($member.publication.token -match '^airk-r1:') 'Binary absence has no publication token.'
        }
    } | Out-Null
    Observe '3.5-scratch' 'Write a copy of the selected source inside the isolated, unindexed watch-scratch directory' {
        Make-Directory $watchScratch $temp
        $original = Join-Path $repo $cases.files.source.path
        $copy = Join-Path $watchScratch 'matrix_pin.py'
        Save-Text $copy ([IO.File]::ReadAllText($original) + [Environment]::NewLine + '# Integrated suite scratch copy') $temp
        @{ source = $original; scratch = $copy }
    } | Out-Null
    Air '3.5-watch' @('index','watch','status') $repo {
        param($d) Require ($d.observation.enabled -eq $true) 'Watching is off.'
    } | Out-Null
    Air '3.5-pause' @('index','pause') $repo {
        param($d) Require ($d.status -eq 'registered' -and $d.project.paused -eq $true) 'Index did not report a paused registration.'
    } | Out-Null
    Air '3.5-resume' @('index','resume') $repo {
        param($d) Require ($d.status -eq 'registered' -and $d.project.paused -eq $false) 'Index did not report a resumed registration.'
    } | Out-Null
}

function Comparable-Read([string]$Id, [string[]]$Arguments, [scriptblock]$Check, [int]$Seconds = 120, [string]$RefusalCode) {
    $human = Run-Native "$Id-text" $cli $Arguments $repo {
        param($s)
        if ($RefusalCode -and $s.exit_code -eq 1) {
            Require ((Native-Body (Read-Json $s.stdout)).error.code -eq $RefusalCode) 'Unexpected refusal in text mode.'
        } else { Assert-Exit $s }
        Require (![string]::IsNullOrWhiteSpace($s.stdout)) 'Text mode returned no result.'
    } $Seconds
    $machine = Air "$Id-json" $Arguments $repo $Check $Seconds -RefusalCode $RefusalCode
    if ($WhatIf) { Write-Host "$Id Compare complete text and JSON result fields."; return }
    if ($human.verdict -ne 'PASS' -or $machine.verdict -ne 'PASS') {
        Skip-Step "$Id-fields" 'One of the two read forms did not pass. See its receipt.'
        return $machine
    }
    Run-Native "$Id-fields" 'python' @('-B',(Join-Path $PSScriptRoot 'compare-reads.py'),
        'text',(Join-Path $receipt "$Id-text.stdout.txt"),(Join-Path $receipt "$Id-json.stdout.txt")) $empty | Out-Null
    $machine
}

function Read-PublishedMembers($Body) {
    if ($Body.schema -ne 'airk.combined-read/1') {
        return @{ body = $Body; publication = $Body.publication }
    }
    $vector = @($Body.publication_vector.members)
    $members = @($Body.members)
    Require ($members.Count -gt 0 -and $members.Count -eq $vector.Count -and $Body.publication_vector.authority) 'Missing combined members or publication vector.'
    for ($position = 0; $position -lt $members.Count; $position++) {
        $member = $members[$position]
        $published = $vector[$position]
        Require ($member.index_id -and $member.index_id -eq $published.index_id -and $member.is_error -eq $false -and $member.result) 'Combined member failed or does not match its publication entry.'
        Require ($published.state -eq 'published' -and $published.publication.revision -and $published.publication.token) 'A combined member has no published revision.'
        $memberBody = Native-Body $member.result
        if ($memberBody.publication -and $memberBody.publication.Contains('member')) {
            Require ($memberBody.publication.member -eq $position) 'A member result points to a different publication.'
        } elseif ($memberBody.publication.revision) {
            Require ($memberBody.publication.revision -eq $published.publication.revision) 'The inline publication differs from its vector entry.'
        }
        @{ body = $memberBody; publication = $published.publication; index_id = $member.index_id; position = $position }
    }
}

function Require-Search($Body, [bool]$Empty, [string]$ServedMode) {
    $allHits = @(foreach ($member in Read-PublishedMembers $Body) {
        $search = $member.body
        Require ($search.hits -is [array] -and $member.publication.revision) 'Missing hit array or publication revision.'
        if ($ServedMode) { Require ($search.execution.served_mode -eq $ServedMode) "Expected served mode $ServedMode." }
        if ($Empty) { Require ($search.hits.Count -eq 0) 'A query containing an absent term returned hits.' }
        $verified = $search.source_verification
        for ($hitIndex = 0; $hitIndex -lt $search.hits.Count; $hitIndex++) {
            $hit = $search.hits[$hitIndex]
            $citation = $hit.citation
            Require ($citation.path -and $citation.start_line -ge 1 -and $citation.end_line -ge $citation.start_line) 'A hit has no file and line citation.'
            $reference = @($verified.references | Where-Object result_pointer -eq "/hits/$hitIndex/citation")
            $source = @($verified.sources | Where-Object {
                $reference.Count -eq 1 -and $_.id -eq $reference[0].source_id -and $_.state -eq 'matched' -and
                    $_.expected_hash -eq $citation.content_hash -and $_.observed_hash -eq $citation.content_hash
            })
            Require ($verified.status -in 'verified','partial' -and $source.Count -eq 1) "Saved-source verification did not match cited hit $($citation.path):$($citation.start_line)."
            $hit
        }
    })
    if (!$Empty) { Require ($allHits.Count -gt 0) 'Expected search hits.' }
    $allHits
}

function Require-AgentEvidence($Body, [string]$Operation) {
    $members = @(Read-PublishedMembers $Body)
    if ($Body.schema -eq 'airk.combined-read/1') {
        $evidence = $Body.agent_evidence
        Require ($evidence.schema -eq 'airk.combined.agent-evidence/1' -and $evidence.operation -eq $Operation -and
            @($evidence.members).Count -eq $members.Count) "Missing combined provenance for $Operation."
        foreach ($member in $members) {
            $agentMember = $evidence.members[$member.position]
            Require ($agentMember.index_id -eq $member.index_id -and $member.body.revision -eq $member.publication.token) "The $Operation member is not bound to the published revision."
            $member.locations = $agentMember.locations
        }
    }
    $members
}

function Read-ScoredOrder($Envelope, [string]$Text, [bool]$ExpectScored) {
    $order = if ($Envelope._meta) { $Envelope._meta['airk.workbench.search-scoring/1'] }
    if (!$ExpectScored) {
        Require (!$order -and $Text -notmatch 'Scored order') 'Expected ordinary order without scoring metadata.'
        return @{ reordered = $false }
    }
    $ranks = @($order.scored | ForEach-Object { $_.ordinary_rank })
    Require ($order.state -eq 'scored' -and $order.availability -eq 'verified' -and $ranks.Count -gt 0 -and
        @($ranks | Sort-Object -Unique).Count -eq $ranks.Count -and
        @($ranks | Where-Object { $_ -lt 1 -or $_ -gt $order.ordinary_count }).Count -eq 0) 'Scoring did not disclose valid original positions.'
    Require ($order.eligible_count -eq [Math]::Min($gte.candidate_limit, $order.ordinary_count) -and
        @($ranks | Where-Object { $_ -gt $ranks.Count }).Count -eq 0) 'Scoring did not retain the expected leading candidate prefix.'
    if ($ranks.Count -lt $order.eligible_count) {
        Require ($Text.Contains("Scored $($ranks.Count) of the first $($order.eligible_count) results before the time limit")) 'Scoring did not disclose its partial result.'
    }
    $positionLine = [regex]::Match($Text, 'Scored order[^\r\n]*Original positions and scores:\s*(.*?)\. Passage numbers')
    $textRanks = @([regex]::Matches($positionLine.Groups[1].Value, '(\d+)\s+\([-+]?\d+(?:\.\d+)?\)') |
        ForEach-Object { [int]$_.Groups[1].Value })
    Require ($positionLine.Success -and ($textRanks -join ',') -eq ($ranks -join ',')) 'Scored order differs between stderr and JSON metadata.'
    @{
        metadata = $order
        ordinary_positions = $ranks
        reordered = ($ranks -join ',') -ne (($ranks | Sort-Object) -join ',')
    }
}

function Search-Cases([string]$Id, [string]$Scoring = '') {
    $scored = 0
    $limit = if ($Scoring) { '12' } else { '8' }
    foreach ($query in $cases.search) {
        $arguments = @('search', $query.query, '--limit', $limit)
        if ($Scoring) { $arguments += @('--verification-max-sources', $limit) }
        if ($query.id -eq 'nonsense' -or $query.id -eq 'markdown') { $arguments += @('--mode','lexical') }
        $label = "$Id-$($query.id)"
        $result = Comparable-Read $label $arguments {
            param($d)
            $hits = @(Require-Search $d ($query.id -eq 'nonsense'))
            if ($query.path -and $query.id -in 'identifier','config','markdown') {
                Require (@($hits | Where-Object { $_.citation.path -eq $query.path }).Count -gt 0) "Expected cited source $($query.path)."
            }
        } $SearchDeadlineSeconds
        if (!$WhatIf -and $Scoring -and $result.exit_code -eq 0 -and $result.data) {
            $observation = Observe "$label-order" 'Compare the scoring metadata with the text Scored order and the ordinary rank sequence' {
                $envelope = Read-Json $result.stdout
                $text = [IO.File]::ReadAllText((Join-Path $receipt "$label-text.stderr.txt"))
                Read-ScoredOrder $envelope $text ($Scoring -eq 'on' -and $query.id -ne 'nonsense')
            }
            if ($observation.verdict -eq 'PASS' -and $observation.data.reordered) { $scored++ }
        }
    }
    if ($Scoring -eq 'on') {
        Observe "$Id-reordered" 'Check that at least one comparable hit list changed order' {
            Require ($scored -gt 0) 'No scored result changed its ordinary order.'
            @{ reordered_queries = $scored }
        } | Out-Null
    }
}

function Assert-SmokeSetApply($Document, [string]$Name, [string[]]$Indexes) {
    $steps = @($Document.steps)
    Require ($Document.status -eq 'catalog_change' -and $steps.Count -eq 6) 'Expected three preview and Apply pairs.'
    for ($i = 0; $i -lt $steps.Count; $i += 2) {
        $review = $steps[$i]
        $applied = $steps[$i + 1]
        Require ($review.status -eq 'catalog_preview' -and $review.preview.request_digest -and
            $applied.status -eq 'catalog_applied' -and $applied.receipt.request_digest -eq $review.preview.request_digest -and
            $applied.receipt.catalog_revision -eq $review.preview.next_revision) 'An Apply receipt did not bind its preview.'
    }
    $created = $steps[0].preview.operation
    $members = @($steps[2].preview.operation, $steps[4].preview.operation)
    Require ($created.operation -eq 'create_project' -and $created.name -ceq $Name -and
        $created.id -match '^prj_[a-f0-9]{32}$' -and
        @($members | Where-Object { $_.operation -eq 'set_membership' -and $_.membership.project_id -eq $created.id }).Count -eq 2 -and
        @($members | ForEach-Object { $_.membership.index_id } | Where-Object { $_ -in $Indexes } |
            Sort-Object -Unique).Count -eq 2) 'Expected the named set and its two applied memberships.'
}

function Remove-SmokeSet([string]$Name, [string[]]$Indexes, [string]$Prefix = '4.7-set-cleanup') {
    $arguments = @('library','list','--kind','projects','--all','--output','json')
    $found = Run-Native "$Prefix-find" $cli $arguments $empty {
        param($s)
        $pages = @(Read-CatalogPages $s)
        $projects = @(foreach ($entry in $pages) {
            $page = $entry.page
            Require ($page.items -is [array] -and $page.Contains('continuation')) 'smoke_set_catalog_incomplete: expected a project list and its continuation.'
            foreach ($item in $page.items) {
                Require ($item.kind -ceq 'project' -and $item.value.name -is [string] -and $item.value.name -and
                    $item.value.id -cmatch '^prj_[a-f0-9]{32}$') 'smoke_set_catalog_incomplete: expected a named project with an ID.'
                if ($item.value.name -ceq $Name) { $item.value }
            }
        })
        Require ($projects.Count -le 1) 'Fixture set identity is ambiguous.'
        @{ absent = $projects.Count -eq 0; project = if ($projects.Count) { $projects[0] }; revision = $pages[0].page.revision }
    }
    Need-Pass $found
    if (!$WhatIf -and $found.data.absent -eq $true) {
        Record-Conditional "$Prefix-delete" "The complete project catalog at revision $($found.data.revision) contains no set named $Name."
        return
    }
    $project = $found.data.project
    $ownedSetId = if ($WhatIf) { '<run-owned set ID>' } else { $project.id }
    $revision = if ($WhatIf) { '<catalog revision>' } else { [string]$found.data.revision }
    Need-Pass (Run-Native "$Prefix-members" $cli @('library','list','--kind','memberships',
        '--set',$ownedSetId,'--revision',$revision,'--all','--output','json') $empty {
        param($s)
        $pages = @(Read-CatalogPages $s)
        Require (@($pages.page.items | Where-Object { $_.kind -ne 'membership' -or
            $_.value.project_id -ne $ownedSetId -or $_.value.index_id -notin $Indexes }).Count -eq 0) 'Fixture set has unexpected members.'
    })
    $operation = @{ operation = 'delete_project'; id = $ownedSetId; expected_definition_revision = $project.definition_revision
        expected_scope_revision = $project.scope_revision; expected_defaults_revision = $project.defaults_revision }
    Run-Native "$Prefix-delete" $cli @('library','change','--operation',
        (ConvertTo-Json -InputObject $operation -Compress),'--yes','--confirm',$Name,'--output','json') $empty | Out-Null
    Need-Pass (Run-Native "$Prefix-verify" $cli $arguments $empty {
        param($s)
        $pages = @(Read-CatalogPages $s)
        Require (@($pages.page.items | Where-Object { $_.kind -eq 'project' -and
            ($_.value.id -eq $ownedSetId -or $_.value.name -ceq $Name) }).Count -eq 0) 'The run-owned set still exists.'
    })
}

function Wait-RetiredSmokeIndex([string]$IndexId, $Retirement) {
    $arguments = @('library','list','--all','--output','json')
    if ($WhatIf) {
        Run-Native '4.7-retired' $cli $arguments $empty | Out-Null
        return
    }
    # The registry contract deletes the definition after cleanup is acknowledged.
    # A tombstone can be visible before that point.
    $deadlineMs = 120000
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $sample = 0
    $status = $null
    while ($clock.ElapsedMilliseconds -lt $deadlineMs) {
        $sample++
        $seconds = [int][Math]::Max(1, [Math]::Ceiling(($deadlineMs - $clock.ElapsedMilliseconds) / 1000))
        $status = Run-Native ('4.7-retirement-poll-{0:D4}' -f $sample) $cli $arguments $empty {
            param($response)
            $pages = @(Read-CatalogPages $response)
            $first = $pages[0].page
            Require ($first.namespace -ceq $Retirement.key.namespace -and
                $first.revision -ge $Retirement.catalog_revision) 'Catalog does not include the applied fixture retirement.'
            $matches = @(foreach ($entry in $pages) {
                Require ($entry.page.items -is [array]) 'Expected a complete index roster.'
                foreach ($item in $entry.page.items) {
                    Require ($item.kind -ceq 'index' -and $item.value.id -cmatch '^idx_[a-f0-9]{32}$' -and
                        $item.value.tombstone -is [bool]) 'Expected an index definition in the index roster.'
                    if ($item.value.id -ceq $IndexId) { $item.value }
                }
            })
            Require ($matches.Count -eq 0 -or ($matches.Count -eq 1 -and $matches[0].tombstone)) 'The retired fixture index is still active or ambiguous.'
            @{ absent = $matches.Count -eq 0; revision = $first.revision }
        } $seconds
        Need-Pass $status
        if ($status.data.absent) { break }
        $remainingMs = [Math]::Max(0, $deadlineMs - $clock.ElapsedMilliseconds)
        Start-Sleep -Milliseconds ([Math]::Min(1000 * $PollSeconds, $remainingMs))
    }
    Need-Pass (Observe '4.7-retired' 'Verify the settled retirement removed the fixture index definition' {
        Require ($status.data.absent -eq $true) 'Fixture retirement did not settle within 120 seconds.'
        @{ index_id = $IndexId; catalog_revision = $status.data.revision; polls = $sample }
    })
}

function Review-IndexSet {
    $catalog = Run-Native '4.7-catalog' $cli @('library','list','--all','--output','json') $empty {
        param($s) Read-IndexCatalog $s
    }
    Need-Pass $catalog
    $munarium = Find-CatalogIndex $catalog.data 'munarium' $repo
    if (!$WhatIf) { Require (!!$munarium.id) 'The combined search requires the existing munarium index.' }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    Need-Pass (Observe '4.7-fixture' 'Create an isolated synthetic source directory' {
        Make-Directory $smoke $temp
        Save-Text (Join-Path $smoke 'smoke.md') "# pin_matrix_root integration fixture$([Environment]::NewLine)Synthetic test evidence for pin_matrix_root." $temp
        @{ root = $smoke; name = $smokeName }
    })
    try {
        $setup = Set-Up-Index '4.7-setup' $smokeName $smoke
        $smokeId = $setup.data.receipt.index_id
    if ($WhatIf) {
        $ids = @('<munarium index ID>', '<selected smoke index ID>')
    } else {
        Require ($smokeId -match '^idx_[a-f0-9]{32}$' -and $munarium.id -ne $smokeId) 'The combined search requires two distinct catalog indexes.'
        $ids = @($munarium.id, $smokeId)
    }
    Wait-Index '4.7-smoke' $smoke $clock $smokeId
    $setArgs = @('library','set-create','--name',$smokeSetName,'--index',$ids[0],'--index',$ids[1])
    Need-Pass (Air '4.7-set-review' $setArgs)
    try {
        Need-Pass (Run-Native '4.7-set-apply' $cli ($setArgs + @('--yes','--output','json')) $empty {
            param($s)
            Assert-Exit $s
            Assert-SmokeSetApply (Read-Json $s.stdout) $smokeSetName $ids
        })
        Comparable-Read '4.7-search' @('search',$cases.search[0].query,'--set',$smokeSetName,'--mode','lexical') {
            param($d)
            Require ($d.schema -eq 'airk.combined-read/1' -and @($d.members).Count -eq 2 -and
                @($d.members | Where-Object { $_.index_id -notin $ids -or $_.outcome -ne 'complete' }).Count -eq 0 -and
                @($d.members.index_id | Sort-Object -Unique).Count -eq 2) 'Combined response lacks complete results for the selected indexes.'
            Require-Search $d $false 'lexical' | Out-Null
        } | Out-Null
    } finally {
        Remove-SmokeSet $smokeSetName $ids
    }
    } finally {
        $owned = Run-Native '4.7-owned-index' $cli @('library','list','--all','--output','json') $empty {
            param($response) Find-CatalogIndex (Read-IndexCatalog $response) $smokeName $smoke
        }
        Need-Pass $owned
        if ($WhatIf -or $owned.data.id) {
            $retireId = if ($WhatIf) { '<run-owned index>' } else { $owned.data.id }
            Remove-SmokeSet $smokeName @($retireId) '4.7-auto-set-cleanup'
            $retirement = Air '4.7-retire' @('library','retire','--index',$retireId,'--yes','--confirm',$smokeName) $empty {
                param($d)
                $steps = @($d.steps)
                $preview = $steps[0].preview
                $applied = $steps[1].receipt
                Require ($d.status -ceq 'catalog_change' -and $steps.Count -eq 2 -and
                    $steps[0].status -ceq 'catalog_preview' -and $steps[1].status -ceq 'catalog_applied' -and
                    $preview.operation.operation -ceq 'retire_index' -and $preview.operation.id -ceq $retireId -and
                    $preview.request_digest -and $applied.request_digest -ceq $preview.request_digest -and
                    $applied.key.namespace -and $applied.catalog_revision -eq $preview.next_revision) 'The retirement receipt does not match the fixture index.'
            }
            Need-Pass $retirement
            $appliedRetirement = if (!$WhatIf) { $retirement.data.steps[1].receipt }
            Wait-RetiredSmokeIndex $retireId $appliedRetirement
        }
    }
}

function Read-Parity {
    if (!$AdminDebugPort -and !$WhatIf) {
        Need-Pass (Observe '4.8-input' 'Bind the Admin read to its private CDP port' {
            throw 'admin_debug_port_required: 4.8 requires a signed-in private browser CDP port.'
        })
    }
    $base = Air '4.8-bookmark' @('admin','url','--page','overview')
    Need-Pass $base
    $inventory = Air '4.8-inventory' @('service','inventory') $empty { param($d) Check-Inventory $d }
    Need-Pass $inventory
    $origin = if ($WhatIf) { 'http://127.0.0.1:<AIRK port>' } else { ([uri]$base.data.url).GetLeftPart('Authority') }
    $control = if ($WhatIf) { '<installed state directory>' } else { ($inventory.data.inventory.locations | Where-Object kind -eq 'state').path }
    $port = if ($AdminDebugPort) { [string]$AdminDebugPort } else { '<Edge debugging port>' }
    $admin = Run-Native '4.8-i3' 'node' @((Join-Path $PSScriptRoot 'edge-admin.mjs'),'parity',$origin,$port) $empty
    Need-Pass $admin
    $endpointHealth = Air '4.8-health' @('service','health') $empty { param($d) Check-Health $d }
    Need-Pass $endpointHealth
    $params = [ordered]@{ query = $cases.symbols[1].name; response_mode = 'full' }
    $arguments = ConvertTo-Json $params -Compress
    $projectId = if ($WhatIf) { '<munarium project ID>' } else { (Read-Json $admin.stdout).project_id }
    if (!$WhatIf) { Require ($projectId -cmatch '^prj_[a-f0-9]{32}$') 'The I3 parity request omitted the project identity.' }
    Need-Pass (Run-Native '4.8-cli' $cli @('tools','call','airk_find_code','--set',$projectId,'--args',$arguments,'--output','json') $repo)
    Run-Native '4.8-mcp-and-compare' 'python' @('-B',(Join-Path $PSScriptRoot 'compare-reads.py'),'parity',
        $control,(Join-Path $receipt '4.8-health.stdout.txt'),(Join-Path $receipt '4.8-cli.stdout.txt'),
        (Join-Path $receipt '4.8-i3.stdout.txt')) $empty | Out-Null
}


function Related-Setting($Body) {
    $setting = @($Body.entries | Where-Object key -eq 'tools.related.enabled')
    Require ($Body.revision -and $setting.Count -eq 1 -and $setting[0].value -is [bool]) 'Related setting or current settings revision is absent.'
    $setting[0].value
}

function Read-Related([string]$Name) {
    $initial = Air '4.2-related-settings' @('settings','show') $empty {
        param($d) Related-Setting $d | Out-Null
    }
    Need-Pass $initial
    $isEnabled = !$WhatIf -and (Related-Setting $initial.data)
    $read = @('related',$Name,'--detail')
    $validate = {
        param($d)
        $related = @(Require-AgentEvidence $d 'related_code')
        Require (@($related | Where-Object { $_.body.target -or $_.body.locations }).Count -gt 0) 'No related target or locations.'
    }
    if ($isEnabled) {
        Record-Conditional '4.2-related-disabled' 'Related was already enabled in the original settings.'
        Comparable-Read '4.2-related' $read $validate | Out-Null
        return
    }
    Need-Pass (Comparable-Read '4.2-related-disabled' $read {
        throw 'Expected the documented tool_disabled refusal before changing the Related setting.'
    } -RefusalCode 'tool_disabled')
    Need-Pass ($results | Where-Object id -eq '4.2-related-disabled-fields')
    if ($ReadOnly) {
        Skip-Step '4.2-related' 'Related is disabled, and -ReadOnly preserves the current settings.'
        return
    }
    $revision = if ($WhatIf) { '<settings revision>' } else { $initial.data.revision }
    $enabled = $null
    try {
        $enabled = Air '4.2-related-enable' @('settings','tool','related','on','--expected-revision',$revision) $empty {
            param($d) Require (Related-Setting $d) 'Related did not become enabled.'
        }
        Need-Pass $enabled
        Comparable-Read '4.2-related' $read $validate | Out-Null
    } finally {
        if ($WhatIf -or ($enabled.data.revision -and (Related-Setting $enabled.data))) {
            $restoreRevision = if ($WhatIf) { '<enabled settings revision>' } else { $enabled.data.revision }
            Air '4.2-related-restore' @('settings','tool','related','off','--expected-revision',$restoreRevision) $empty {
                param($d) Require (!(Related-Setting $d)) 'Related did not return to its original disabled state.'
            } | Out-Null
        }
    }
}

function Read-Munarium {
    Search-Cases '4.1'
    foreach ($symbol in $cases.symbols) {
        $definitionPath = if ($symbol.path) { $symbol.path } else { $cases.files.source.path }
        Comparable-Read "4.2-find-$($symbol.id)" @('find',$symbol.name,'--detail') {
            param($d)
            $definitions = @(foreach ($member in Require-AgentEvidence $d 'find_code') {
                Require ($member.body.schema -eq 'airk.agent.find/1') 'Unexpected find member schema.'
                if (!$member.body.results) { continue }
                $first = $member.body.results[0]
                if ($first.kind -ne 'definition' -or $first.path -ne $definitionPath) { continue }
                Require ($first.role -and $first.range.start -gt 0 -and $first.range.end -ge $first.range.start) "Definition lacks a file role or range for $($symbol.name)."
                if ($d.schema -eq 'airk.combined-read/1') {
                    $pointer = "/members/$($member.position)/result/structuredContent/results/0"
                    $origin = @($member.locations | Where-Object result_pointer -eq $pointer)
                    Require ($origin.Count -eq 1 -and $origin[0].origin.index_id -eq $member.index_id -and
                        $origin[0].origin.source_relative_path -eq $first.path -and
                        $origin[0].origin.publication_ref.member -eq $member.position -and
                        $origin[0].indexed_range.start -eq $first.range.start -and
                        $origin[0].indexed_range.end -eq $first.range.end) 'Definition lacks matching indexed provenance.'
                }
                $first
            })
            Require ($definitions.Count -gt 0) "Expected a definition first for $($symbol.name)."
        } | Out-Null
    }
    $name = $cases.symbols[1].name
    Invoke-SuiteGroup '4.2-related' { Read-Related $name }
    Comparable-Read '4.2-refs' @('refs',$name) {
        param($d)
        $references = @(Read-PublishedMembers $d)
        Require (@($references | Where-Object { $_.body.evidence.hits }).Count -gt 0) 'Expected at least one observed use.'
    } | Out-Null
    Comparable-Read '4.2-symbol' @('symbol',$name) {
        param($d)
        $symbols = @(Read-PublishedMembers $d)
        Require (@($symbols.body.items | Where-Object { $_.name -eq $name -and $_.kind -eq 'definition' }).Count -gt 0) 'Expected the requested symbol definition.'
    } | Out-Null
    $source = $cases.files.source
    $markdown = $cases.files.markdown
    Comparable-Read '4.3-read' @('read','--start-line',"$($source.start)",'--end-line',"$($source.end)",$source.path) {
        param($d)
        $lines = [IO.File]::ReadAllLines((Join-Path $repo $source.path))
        $expected = $lines[($source.start - 1)..($source.end - 1)] -join [char]10
        $members = @(Read-PublishedMembers $d)
        Require ($members.Count -eq 1) 'Expected one published source read.'
        $first = @($members[0].body.hits)[0]
        Require ($first.citation.path -eq $source.path -and $first.citation.start_line -eq $source.start -and
            $first.citation.end_line -eq $source.end -and
            ($members[0].publication.revision -or $members[0].publication.token -match '^airk-r1:')) 'Read returned the wrong citation.'
        Require (($first.text -replace '\r\n', [char]10).TrimEnd([char]10) -ceq $expected) 'Indexed lines differ from disk.'
    } | Out-Null
    Comparable-Read '4.3-markdown' @('read-document',$markdown.path,'--phrase',$markdown.phrase) {
        param($d)
        Require ((ConvertTo-Json $d -Depth 100 -Compress).Contains($markdown.phrase) -and
            (ConvertTo-Json $d -Depth 100 -Compress).Contains($markdown.path)) 'The document reply lacks the expected phrase and path.'
    } | Out-Null
    $office = if (!$WhatIf) {
        Get-ChildItem -LiteralPath $repo -File -Recurse -Include '*.pdf','*.docx','*.xlsx','*.pptx' |
            Where-Object { $_.FullName -notmatch '[\\/](\.git|target|node_modules)[\\/]' } | Select-Object -First 1
    }
    if ($office) {
        $relative = [IO.Path]::GetRelativePath($repo,$office.FullName).Replace('\','/')
        Comparable-Read '4.3-office' @('read-document',$relative) {
            param($d) Require ((ConvertTo-Json $d -Depth 100 -Compress).Contains($relative)) 'The Office/PDF reply lacks its original file location.'
        } | Out-Null
    } else { Record-Conditional '4.3-office' 'The selected corpus contains no Office or PDF source.' }
    Comparable-Read '4.3-outline' @('outline',$source.path) {
        param($d)
        $members = @(Read-PublishedMembers $d)
        Require ($members.Count -eq 1) 'Expected one published source outline.'
        $outline = $members[0].body
        Require ($outline.symbols -or $outline.items -or $outline.outline) 'No source outline.'
    } | Out-Null
    $checks = @(
        @('imports',$source.path),
        @('facts',$markdown.path),
        @('code-facts','--path',$source.path),
        @('relationships',$name)
    )
    foreach ($arguments in $checks) {
        Comparable-Read "4.4-$($arguments[0])" $arguments {
            param($d) Require ($d.Count -gt 0 -and !$d.error) 'No native evidence body.'
        } | Out-Null
    }
    foreach ($mode in 'lexical','vector','hybrid') {
        Comparable-Read "4.5-$mode" @('search',$cases.search[0].query,'--mode',$mode,'--limit','8') {
            param($d)
            Require-Search $d $false $mode | Out-Null
        } $SearchDeadlineSeconds | Out-Null
    }
    Comparable-Read '4.5-lexical-and' @('search',("$name " + $cases.search[-1].query),'--mode','lexical') {
        param($d) Require-Search $d $true 'lexical' | Out-Null
    } $SearchDeadlineSeconds | Out-Null
    if ($ReadOnly) {
        Skip-Step '4.6' 'The scoring settings transition requires a writable run.'
        Skip-Step '4.7' 'The second index and index set require a writable run.'
    } else {
        Invoke-SuiteGroup '4.6' { Compare-ScoringOrders }
        Invoke-SuiteGroup '4.7' { Review-IndexSet }
    }
    Invoke-SuiteGroup '4.8' { Read-Parity }
}

function Compare-ScoringOrders {
    $initial = Air '4.6-initial' @('scoring','status')
    Need-Pass $initial
    $changed = $false
    try {
        Need-Pass (Air '4.6-enable' @('scoring','on') $empty { param($d) Check-ScoringSettings $d $true })
        $changed = $true
        Search-Cases '4.6-on' 'on'
        $health = Air '4.6-inference-instance' @('service','health') $empty { param($d) Check-Health $d }
        Need-Pass $health
        $image = if ($WhatIf) { '<verified service>' } else { Join-Path (Split-Path (Split-Path $cli)) 'service/airksvc.exe' }
        Need-Pass (Run-Native '4.6-loaded-modules' (Get-Process -Id $PID).Path @('-NoProfile','-File',$probeScript,'-Probe','modules',
            '-Location',$image,'-ExpectedSid',$sid,'-ServiceProcessId',[string]$health.data.observation.process_id,
            '-ImageSha256',[string]$health.data.observation.executable_sha256) $empty)
        Air '4.6-loaded-status' @('scoring','status') $empty { param($d) Check-Scoring $d } | Out-Null
        Need-Pass (Air '4.6-disable' @('scoring','off') $empty { param($d) Check-ScoringSettings $d $false })
        Search-Cases '4.6-off' 'off'
    } finally {
        if ($WhatIf -or ($changed -and $initial.data.search_enabled -eq $true -and ($results | Where-Object { $_.id -eq '4.6-disable' -and $_.verdict -eq 'PASS' }))) {
            Air '4.6-restore' @('scoring','on') $empty { param($d) Check-ScoringSettings $d $true } | Out-Null
        }
    }
}

function Assert-DisposableInstallation([string]$Step) {
    if (!$WhatIf) { Require ([bool]$DisposableInstallId) 'disposable_install_id_required: supply the ID from the isolated fixture setup receipt.' }
    Need-Pass (Air $Step @('version') $empty {
        param($d)
        Require ($d.installation.pair -ceq 'exact' -and $d.installation.install_id -ceq $DisposableInstallId) 'disposable_install_id_mismatch'
    })
}

function Service-Lifecycle {
    Assert-DisposableInstallation '8-install-binding'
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
    $old = Air "$id-before" @('service','health') $empty { param($d) Check-Health $d }
    Need-Pass $old
    $prior = $old.data.observation
    if ($Forced) {
        $inventory = Air "$id-inventory" @('service','inventory') $empty { param($d) Check-Inventory $d }
        Need-Pass $inventory
        $program = ($inventory.data.inventory.locations | Where-Object kind -eq 'program').path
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
    $next = Air "$id-replacement" @('service','health') $empty {
        param($d)
        Check-Health $d
        Require ($d.observation.instance -ne $prior.instance) 'service_instance_unchanged'
        if ($Forced) {
            Require ($d.observation.previous_exit.instance -ceq $prior.instance -and $d.observation.previous_exit.process_id -eq $prior.process_id) 'previous_exit_identity_mismatch'
        } else { Require ($null -eq $d.observation.previous_exit) 'clean_stop_reported_as_unclean' }
    }
    Need-Pass $next
    Need-Pass (Air "$id-cli-status" @('service','status') $empty {
        param($d)
        Require ($d.service.health.instance -ceq $next.data.observation.instance -and
            $d.service.health.previous_exit.instance -ceq $next.data.observation.previous_exit.instance) 'status_previous_exit_mismatch'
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
    Air '8.1-health' @('service','health') $empty { param($d) Check-Health $d } | Out-Null
}

function Check-RestartSearchResult($ProcessResult, [int]$DeadlineSeconds) {
    Require ($null -ne $ProcessResult.exit_code -and $ProcessResult.elapsed_ms -le ($DeadlineSeconds * 1000)) 'The search did not finish inside the restart deadline.'
    if ($ProcessResult.exit_code -eq 0) {
        $result = Native-Body (Read-Json $ProcessResult.stdout)
        foreach ($member in Read-PublishedMembers $result) {
            Require ($member.body.hits -is [array]) 'The completed search returned no hit array.'
        }
    } else {
        $interruption = Read-Json $ProcessResult.stderr
        Require ($interruption.airkctl_error -eq 1 -and $interruption.class -and $interruption.code -and
            $interruption.message -and $interruption.retryable -eq $true) 'The interrupted search did not report a typed retryable error.'
    }
}

function Check-SearchDuringRestart {
    $lookup = Start-Logged '8.2-search' $cli @('search',$cases.search[1].query,'--mode','hybrid','--output','json') $repo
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
        Check-Health @{ observation = $d.service.health }
    }
    Need-Pass $before
    $installId = $before.data.installation.install_id
    $servicePath = [IO.Path]::GetFullPath((Join-Path $defaultBin '../service/airksvc.exe'))
    $status = Air '8.3-registration' @('service','login','status') $empty {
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
        Skip-Step '8.3' 'Operator only. Use the runbook to observe a real sign-in or a verified scheduled task start.'
    } else {
        $taskLabel = if ($WhatIf) { '<verified AIRK login task>' } else { $registration.data.path + $registration.data.name }
        Operator '8.3' "Operator only. Capture health and task details for $taskLabel. Sign out and in, or use Task Scheduler Run after separately confirming the service has exited without a saved Stop. Capture the new service identity and login task history. Prior instance: $($before.data.service.health.instance)." | Out-Null
    }
}

function In-Place-Upgrade {
    $before = Air '10-before-version' @('version') $empty {
        param($d)
        Require ($d.version -eq $version -and $d.installation.state -eq 'complete' -and
            $d.installation.pair -eq 'exact') "Upgrade requires the verified AIRK $version fixture."
    }
    Need-Pass $before
    if (!$WhatIf) {
        Require ($DisposableInstallId -and $before.data.installation.install_id -ceq $DisposableInstallId) 'upgrade_disposable_install_id_mismatch'
    }
    Need-Pass (Air '10-before-health' @('service','health') $empty { param($d) Check-Health $d })
    $beforeLocations = Air '10-before-inventory' @('service','inventory') $empty {
        param($d)
        Check-Inventory $d
        $expected = @{
            program = 'program'; data = 'data/indexes'; state = 'state/service'
            cache = 'cache/service'; logs = 'logs/service'
        }
        foreach ($location in $d.inventory.locations | Where-Object kind -in $expected.Keys) {
            $wanted = Join-Path $installRoot $expected[$location.kind]
            Require ([IO.Path]::GetFullPath($location.path) -ieq [IO.Path]::GetFullPath($wanted)) "Fixture $($location.kind) is outside the expected layout."
        }
    }
    Need-Pass $beforeLocations
    $registryRoot = Join-Path $installRoot 'state/service'
    $pwsh = (Get-Process -Id $PID).Path
    $registryArgs = @('-NoProfile','-File',$probeScript,'-ExpectedSid',$sid,'-Location',$registryRoot,'-Probe')
    Need-Pass (Run-Native '10.4-before' $pwsh ($registryArgs + 'rollback') $empty)
    $libraryArguments = @('library','list','--all','--output','json')
    function Capture-UpgradeCatalog([string]$Id, [switch]$UpgradeBaseline) {
        Need-Pass (Run-Native $Id $cli $libraryArguments $empty {
            param($result)
            $pages = @(Read-CatalogPages $result -UpgradeBaseline:$UpgradeBaseline)
            Require (@($pages.page.items | Where-Object { $_.kind -eq 'index' -and
                $_.value.name -eq 'munarium' -and $_.value.tombstone -eq $false }).Count -eq 1) 'The fixture catalog does not list munarium exactly once.'
            # Retain every page and keep the original stdout in the step receipt.
            Save-Text (Join-Path $receipt "$Id.pages.json") (ConvertTo-Json @{ pages = $pages } -Depth 100)
        })
    }
    $readyCheck = {
        param($d)
        Require ($d.files -gt 0 -and $d.discovery_readiness.state -eq 'ready' -and
            $d.semantic_readiness.state -eq 'ready' -and $d.publication) 'The existing munarium publication is not ready.'
    }
    Capture-UpgradeCatalog '10-before-library' -UpgradeBaseline
    $beforeIndex = Air '10-before-index' @('index','status') $repo $readyCheck
    Need-Pass $beforeIndex
    $arguments = @('search',$cases.search[0].query,'--mode','lexical','--limit','8')
    $searchCheck = { param($d) Require-Search $d $false }
    Need-Pass (Air '10-before-search' $arguments $repo $searchCheck $SearchDeadlineSeconds)
    Need-Pass (Check-Installer '10-candidate')
    Install-Candidate '10-upgrade'

    Need-Pass (Air '10-after-version' @('version') $empty {
        param($d)
        Require ($d.version -eq $UpgradeVersion -and $d.installation.pair -eq 'exact' -and
            $d.installation.install_id -eq $before.data.installation.install_id) 'Upgrade did not publish the verified newer pair under the original installation identity.'
    })
    Need-Pass (Air '10-after-health' @('service','health') $empty { param($d) Check-Health $d $UpgradeVersion })
    Need-Pass (Air '10-after-inventory' @('service','inventory') $empty {
        param($d)
        Check-Inventory $d
        foreach ($location in $beforeLocations.data.inventory.locations) {
            $saved = $d.inventory.locations | Where-Object kind -eq $location.kind
            Require ($saved.path -ieq $location.path) "Upgrade changed the $($location.kind) location."
        }
    })
    Need-Pass (Run-Native '10.4-converted' $pwsh ($registryArgs + 'wal') $empty)
    Need-Pass (Run-Native '10.5-census' $pwsh @('-NoProfile','-File',$probeScript,'-ExpectedSid',$sid,'-Probe','program',
        '-Location',(Join-Path $installRoot 'program'),'-InstallId',[string]$before.data.installation.install_id,
        '-Version',$UpgradeVersion,'-InventorySha256',$UpgradePayloadInventorySha256) $empty {param($s) Assert-Exit $s} 300)
    Capture-UpgradeCatalog '10-after-library'
    # A just-started service answers status with the typed service_starting
    # status (decision of 6 December 2026). Wait for it to end before one
    # absolute deadline: every probe's wall limit is the time left, a probe
    # that finishes after the deadline fails whatever it returns, and no probe
    # starts without time left. A refusal fails its probe and is never
    # retried, and a starting status may never carry an index observation.
    $startup = [Diagnostics.Stopwatch]::StartNew()
    $startupLeft = { $StartupDeadlineSeconds - $startup.Elapsed.TotalSeconds }
    for ($attempt = 1; ; $attempt++) {
        if (!$WhatIf -and (& $startupLeft) -lt 1) {
            Need-Pass (Observe "10-after-index-startup-$attempt" 'Wait for service_starting to end' {
                throw "The service was still starting after $StartupDeadlineSeconds seconds."
            })
        }
        $probe = Air "10-after-index-startup-$attempt" @('index','status') $repo {
            param($d)
            Require ((& $startupLeft) -gt 0) "Status was observed after the $StartupDeadlineSeconds second startup deadline."
            if ($d.index_error.code -eq 'service_starting') {
                Require ($d.index_state -eq 'unknown' -and $null -eq $d.publication -and $null -eq $d.files -and
                    $null -eq $d.scope_observation) 'A starting status claimed an index observation.'
            }
        } ([int][Math]::Max(1, [Math]::Ceiling([Math]::Min(120, (& $startupLeft)))))
        Need-Pass $probe
        if ($WhatIf -or $probe.data.index_error.code -ne 'service_starting') { break }
        Start-Sleep -Milliseconds ([int][Math]::Max(0, [Math]::Min(5000, 1000 * (& $startupLeft))))
    }
    Need-Pass (Air '10-after-index' @('index','status') $repo {
        param($d)
        & $readyCheck $d
        Require ($d.files -eq $beforeIndex.data.files) 'Upgrade changed the published file count.'
    })
    Need-Pass (Air '10-after-search' $arguments $repo $searchCheck $SearchDeadlineSeconds)
    $compare = Join-Path $PSScriptRoot 'compare-reads.py'
    Need-Pass (Run-Native '10-same-library' 'python' @('-B',$compare,'upgrade-library',
        (Join-Path $receipt '10-before-library.pages.json'),(Join-Path $receipt '10-after-library.pages.json'),$version,$UpgradeVersion) $empty)
    Need-Pass (Run-Native '10-same-search' 'python' @('-B',$compare,'same',
        (Join-Path $receipt '10-before-search.stdout.txt'),(Join-Path $receipt '10-after-search.stdout.txt')) $empty)
    Need-Pass (Air '10.4-restart' @('service','restart'))
    Need-Pass (Air '10.4-healthy' @('service','health') $empty { param($d) Check-Health $d $UpgradeVersion })
    Need-Pass (Run-Native '10.4-reopened' $pwsh ($registryArgs + 'wal') $empty)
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
        if ($UpgradeFixtureRoot -and [IO.Path]::GetFullPath($UpgradeFixtureRoot) -ine $installRoot) {
            throw 'upgrade_fixture_root_mismatch'
        }
    }
} else {
    Require (!$UpgradeFixtureRoot -and !$UpgradeVersion -and !$UpgradeInstalled) 'Upgrade options require section 10.'
}
if ($WhatIf) {
    Write-Host "Dry run for AIRK $version. No process launch or file creation."
    Write-Host 'Startup reloads the process PATH from the User and Machine registry values.'
} else {
    . (Join-Path $checkout 'scripts/dev/assert-human-execution.ps1')
    $identity = Assert-AirkHumanExecution $sid
    $expectedCli = Resolve-DisposableInstallation $Airk $DisposableInstallId $identity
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
                    Assert-DisposableInstallation '1.3-predecessor-binding'
                }
                Need-Pass (Check-Installer)
                Install-Candidate '1.3'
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
            $versionEvidence = Air 'installed-version' @('version') $empty {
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
    if (10 -in $laterSections) { Invoke-SuiteGroup '10' { In-Place-Upgrade } }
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
