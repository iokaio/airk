# SPDX-License-Identifier: Apache-2.0
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Airk,
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{32}$')][string]$DisposableInstallId,
    [ValidateSet('claude','codex','copilot','grok','agy')]
    [string[]]$Agent = @('claude','codex','copilot','grok','agy'),
    [ValidateSet('6A.1','6A.2','6A.3','6A.3-edit','6A.4','6A.5','6A.6','6A.7','6A.9')]
    [string[]]$Case = @('6A.1','6A.2','6A.3','6A.3-edit','6A.4','6A.5','6A.6','6A.9'),
    [switch]$IncludeWeb,
    [switch]$WhatIf,
    [string]$Version = '1.9.0',
    [string]$SignInAirk,
    [string]$Edge,
    [string]$Python = 'python',
    [Parameter(DontShow)][string]$RestoreFixtureFile
)
$ErrorActionPreference = 'Stop'
if ($IncludeWeb -and ([string]::IsNullOrWhiteSpace($Edge) -or [IO.Path]::GetFileName($Edge) -ne 'msedge.exe')) {
    throw 'Name the browser explicitly with -Edge <path to msedge.exe> when using -IncludeWeb.'
}
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
. (Join-Path $repo 'scripts/dev/assert-human-execution.ps1')
$sid = 'S-1-5-21-3678370870-3858642417-826968105-1002'
$identity = Assert-AirkHumanExecution $sid

if (!$WhatIf) {
    . (Join-Path $PSScriptRoot 'SuiteBinding.ps1')
    $Airk = Resolve-DisposableInstallation $Airk $DisposableInstallId $identity
}
if ($RestoreFixtureFile) {
    if ($WhatIf) { throw 'fixture_restore_requires_binding' }
    $target = Get-AirkCheckedPath -Path $RestoreFixtureFile -Root $repo
    $relative = [IO.Path]::GetRelativePath($repo, $target).Replace('\', '/')
    if ($relative -cnotmatch '^temp/integrated-suite/agents/[0-9]{8}T[0-9]{6}\.[0-9]{7}Z-[a-f0-9]{6}/payout/payout_export\.py$') {
        throw 'Restore requires the exact payout module in an owned section 6A fixture.'
    }
    $null = Assert-AirkOutputPathObservation $target $repo $identity
    $original = [Convert]::FromBase64String([Console]::In.ReadLine())
    $expected = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($original))
    if (-not (Test-Path -LiteralPath $target -PathType Leaf) -or (Get-FileHash -LiteralPath $target).Hash -ne $expected) {
        [IO.File]::WriteAllBytes($target, $original)
    }
    $null = Assert-AirkCreatedOutput -Path $target -Root $repo -ExpectedSid $sid
    return
}

$runner = Join-Path $PSScriptRoot 'agent_turn_suite.py'
if ('6A.7' -in $Case -and -not $IncludeWeb) { throw '6A.7 requires -IncludeWeb.' }
if ($IncludeWeb -and -not $PSBoundParameters.ContainsKey('Case')) { $Case += '6A.7' }
$arguments = @('-B', $runner, '--agent') + $Agent + @('--case') + $Case
if ($IncludeWeb) { $arguments += '--web' }
if ($WhatIf) {
    & $Python @arguments --what-if
    exit $LASTEXITCODE
}

$install = Split-Path (Split-Path (Split-Path $airk))
$serviceDirectory = Join-Path $install 'state/service'
$owners = Get-CimInstance Win32_Process -Filter "Name = 'airksvc.exe'" |
    Where-Object { $_.ExecutablePath -eq (Join-Path $install 'program\service\airksvc.exe') } |
    ForEach-Object { (Invoke-CimMethod -InputObject $_ -MethodName GetOwnerSid).Sid }
if (@($owners).Count -ne 1 -or $owners -ne $sid) { throw 'The installed service is not running under the checked SID.' }
foreach ($relative in @('state/service/agent-settings.json', 'state/service/integrated-suite-policy.witness',
                        'logs/integrated-suite-policy.witness', 'cache/integrated-suite-policy.witness')) {
    $null = Assert-AirkOutputPathObservation (Join-Path $install $relative) $install $identity
}
foreach ($entry in (Get-ChildItem -LiteralPath $serviceDirectory -File -Force)) {
    $null = Assert-AirkOutputPathObservation $entry.FullName $install $identity
}

function New-CheckedDirectory([string]$parent, [string]$name) {
    $path = Join-Path $parent $name
    $null = Assert-AirkOutputPathObservation $path $repo $identity
    if (-not (Test-Path -LiteralPath $path)) {
        $null = New-Item -ItemType Directory -Path $path
    }
    $null = Assert-AirkCreatedOutput $path $repo $sid
    return $path
}

$tempRoot = New-CheckedDirectory $repo 'temp'
$suiteRoot = New-CheckedDirectory $tempRoot 'integrated-suite'
$agentRoot = New-CheckedDirectory $suiteRoot 'agents'
$run = New-CheckedDirectory $agentRoot (([DateTime]::UtcNow.ToString('yyyyMMddTHHmmss.fffffffZ')) + '-' +
    [Guid]::NewGuid().ToString('N').Substring(0, 6))
$privateTmp = New-CheckedDirectory $run 'tmp'
$freeBefore = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($run)).AvailableFreeSpace
$originalTemp = $env:TEMP
$originalTmp = $env:TMP
$env:TEMP = $privateTmp
$env:TMP = $privateTmp
$env:PYTHONDONTWRITEBYTECODE = '1'
$env:PYTHONIOENCODING = 'utf-8'
$exitCode = 1
try {
    Write-Output "Section 6A receipts $run"
    $liveArguments = @('--directory', $run, '--airk', $airk, '--version', $Version, '--sid', $sid,
                       '--pwsh', (Get-Process -Id $PID).Path, '--wrapper', $PSCommandPath, '--disposable-install-id', $DisposableInstallId)
    if ($IncludeWeb) {
        if (!$SignInAirk) { throw 'browser_input_missing: supply -SignInAirk before admitting paid turns.' }
        $liveArguments += @('--edge',(Resolve-Path -LiteralPath $Edge).Path,'--sign-in-airk',(Resolve-Path -LiteralPath $SignInAirk).Path)
    }
    & $Python @arguments @liveArguments
    $exitCode = $LASTEXITCODE
} finally {
    $env:TEMP = $originalTemp
    $env:TMP = $originalTmp
    $retired = $null
    $summaryPath = Join-Path $run 'summary.json'
    if (Test-Path -LiteralPath $summaryPath) {
        $null = Assert-AirkOutputPathObservation $summaryPath $repo $identity
        $retired = (Get-Content -LiteralPath $summaryPath -Raw | ConvertFrom-Json).retired_fixture
    }
    $indexData = (Join-Path $run 'index-data') + '\'
    $retirementRemoved = [Collections.Generic.List[string]]::new()
    $violations = @(
        foreach ($entry in Get-ChildItem -LiteralPath $run -Recurse -Force) {
            try {
                $null = Get-AirkCheckedPath $entry.FullName $run
                $acl = Get-Acl -LiteralPath $entry.FullName
                if ($acl.GetOwner([Security.Principal.SecurityIdentifier]).Value -ne $sid) { throw 'Unexpected owner' }
                if ($entry.PSIsContainer) { Assert-AirkDirectoryPolicy $acl $identity }
            } catch [System.Management.Automation.ItemNotFoundException] {
                if ($retired -and $entry.FullName.StartsWith($indexData, [StringComparison]::OrdinalIgnoreCase) -and
                    -not (Test-Path -LiteralPath $entry.FullName -ErrorAction Stop)) {
                    $retirementRemoved.Add($entry.FullName)
                } else {
                    "$($entry.FullName) $($_.Exception.Message)"
                }
            } catch {
                "$($entry.FullName) $($_.Exception.Message)"
            }
        }
    )
    $audit = Join-Path $run 'output-audit.json'
    $null = Assert-AirkOutputPathObservation $audit $repo $identity
    @{
        owner = $identity.UserName
        sid = $sid
        passed = $violations.Count -eq 0
        violations = $violations
        retired_index = $retired
        retirement_removed_during_audit = @($retirementRemoved)
        free_bytes_before = $freeBefore
        free_bytes_after = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($run)).AvailableFreeSpace
    } | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $audit -Encoding utf8
    $null = Assert-AirkCreatedOutput $audit $repo $sid
    if ($violations.Count) {
        Write-Warning 'Output ownership or policy verification failed. See output-audit.json.'
        $exitCode = 1
    }
}
exit $exitCode
