# SPDX-License-Identifier: Apache-2.0
[CmdletBinding(SupportsShouldProcess)]
param(
    [Parameter(Mandatory)][string]$Airk,
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{32}$')][string]$DisposableInstallId,
    [object[]]$Case,
    [string]$RecoverFixtureRun,
    [string]$ExitReceipt,
    [ValidateSet('clean','forced')][string]$ExitMode,
    [string]$SignInAirk,
    [string]$Munarium = 'D:/code/Github/munarium',
    [string]$Edge,
    [string]$Python = 'python',
    [string]$ExpectedServiceVersion = '1.9.0',
    [string]$ExpectedSid = 'S-1-5-21-3678370870-3858642417-826968105-1002'
)
$ErrorActionPreference = 'Stop'
if ([string]::IsNullOrWhiteSpace($Edge) -or [IO.Path]::GetFileName($Edge) -ne 'msedge.exe') {
    throw 'Name the browser explicitly with -Edge <path to msedge.exe>.'
}
$cases = @('4.9'; (1..13 | ForEach-Object { "5.$_" }); (1..14 | ForEach-Object { "6.$_" }))
$cases = @($cases | Where-Object { $_ -notin '5.5','6.5','6.7' })
if ($PSBoundParameters.ContainsKey('Case')) {
    if (!$Case.Count) { throw 'empty_case_selection: select at least one browser case.' }
    foreach ($id in $Case) {
        if ($id -isnot [string]) { throw 'Quote each case ID, including 5.10, when calling from PowerShell.' }
        if ($id -notin $cases) { throw "Unknown case $id." }
    }
    $cases = @($cases | Where-Object { $_ -in $Case })
}
if (!$PSBoundParameters.ContainsKey('Case')) { $cases = @($cases | Where-Object { $_ -ne '5.13' }) }
if ($RecoverFixtureRun -and ($cases.Count -ne 1 -or $cases[0] -ne '5.3')) {
    throw 'Select case 5.3 alone to recover a suite fixture.'
}
if (!$PSCmdlet.ShouldProcess(($cases -join ', '), 'Run the installed Admin and Workbench journeys with a private Edge profile')) { return }

$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
. (Join-Path $root 'scripts/dev/assert-human-execution.ps1')
$identity = Assert-AirkHumanExecution $ExpectedSid
. (Join-Path $PSScriptRoot 'SuiteBinding.ps1')
$Airk = Resolve-DisposableInstallation $Airk $DisposableInstallId $identity
function Add-Directory([string]$Path) {
    Assert-AirkOutputPathObservation $Path $root $identity | Out-Null
    [IO.Directory]::CreateDirectory($Path) | Out-Null
    Assert-AirkOutputPathObservation $Path $root $identity | Out-Null
}
$Airk = (Resolve-Path -LiteralPath $Airk).Path
$Edge = (Resolve-Path -LiteralPath $Edge).Path
$Munarium = (Resolve-Path -LiteralPath $Munarium).Path
$Python = (Get-Command $Python -CommandType Application -ErrorAction Stop).Source
if ($SignInAirk) {
    $SignInAirk = (Resolve-Path -LiteralPath $SignInAirk).Path
    if ($SignInAirk -eq $Airk) { throw 'Use the separate debug test-support client for -SignInAirk.' }
}
$base = Join-Path $root 'temp/integrated-suite'
if ($RecoverFixtureRun) {
    $RecoverFixtureRun = Get-AirkCheckedPath (Resolve-Path -LiteralPath $RecoverFixtureRun).Path $base
    if ([IO.Path]::GetDirectoryName($RecoverFixtureRun) -ne $base -or
        [IO.Path]::GetFileName($RecoverFixtureRun) -notlike 'browser-*') {
        throw 'Recovery requires a retained browser-suite run under temp/integrated-suite.'
    }
    $producer = @('5.3','6.4' | Where-Object {
        Test-Path -LiteralPath (Join-Path $RecoverFixtureRun "$_/create-result.json") -PathType Leaf
    })
    if ($producer.Count -ne 1) { throw 'Recovery requires one case receipt for the fixture creation.' }
    $recoverFixtureCase = $producer[0]
    foreach ($name in @('inputs.json',"$recoverFixtureCase/create-result.json",'tmp/fixture-root','tmp/fixture-data')) {
        $path = Join-Path $RecoverFixtureRun $name
        Assert-AirkOutputPathObservation $path $root $identity | Out-Null
        if (!(Test-Path -LiteralPath $path)) { throw "Recovery input missing: $name" }
    }
    $creation = Get-Content -LiteralPath (Join-Path $RecoverFixtureRun "$recoverFixtureCase/create-result.json") -Raw | ConvertFrom-Json
    $fixture = $creation.result.receipt
    if (!$creation.ok -or $fixture.index_id -notmatch '^idx_[a-f0-9]{32}$' -or $fixture.request.name -notmatch '^browser-suite-[a-f0-9-]+$') {
        throw 'Recovery requires a successful creation receipt for the suite-owned index.'
    }
    $recoverFixtureData = $fixture.request.registration.data_root -replace '^\\\\\?\\', ''
    if ($recoverFixtureData -ne (Join-Path $RecoverFixtureRun 'tmp/fixture-data')) {
        $inventory = & $Airk service inventory --output json | ConvertFrom-Json
        $dataLocations = @($inventory.inventory.locations | Where-Object kind -eq 'data')
        if ($LASTEXITCODE -ne 0 -or $dataLocations.Count -ne 1 -or
            $recoverFixtureData -ne (Join-Path $dataLocations[0].path $fixture.request.name)) {
            throw 'The saved fixture backing is outside the run and differs from the installed default for that fixture.'
        }
        Assert-AirkOutputPathObservation $recoverFixtureData $dataLocations[0].path $identity | Out-Null
    }
}
$run = Join-Path $base ('browser-' + [DateTime]::UtcNow.ToString('yyyyMMddTHHmmss.fffffffZ'))
$profile = Join-Path $run 'edge'
$tmp = Join-Path $run 'tmp'
$startFree = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($run)).AvailableFreeSpace
foreach ($directory in @((Join-Path $root 'temp'), $base, $run, $profile, $tmp)) { Add-Directory $directory }
foreach ($id in $cases) { Add-Directory (Join-Path $run $id) }
$recordFixtures = @{}
foreach ($id in $cases | Where-Object { $_ -in '4.9','6.6','6.10','6.11','6.12','6.13' }) {
    $slots = @('records-a','records-b')
    if ($id -eq '4.9') { $slots += 'load-writer' }
    $recordFixtures[$id] = @(foreach ($slot in $slots) {
        @{ slot = $slot; fixtureName = 'editor-fixture-' + [Guid]::NewGuid().ToString('N') }
    })
    $caseScratch = Join-Path $tmp $id
    Add-Directory $caseScratch
    foreach ($fixture in $recordFixtures[$id]) {
        $parent = Join-Path $caseScratch $fixture.slot
        foreach ($relative in '', 'fixture', 'fixture/data', ('fixture/' + $fixture.fixtureName)) {
            Add-Directory (Join-Path $parent $relative)
        }
    }
}
if ('5.2' -in $cases) { Add-Directory (Join-Path $tmp 'cancel-root') }
if ('5.3' -in $cases -or '6.4' -in $cases) {
    foreach ($name in @('fixture-root','fixture-data')) { Add-Directory (Join-Path $tmp $name) }
}
if ('5.3' -in $cases) {
    foreach ($name in @('duplicate-root', 'duplicate-data', 'occupied-root', 'occupied-data')) {
        Add-Directory (Join-Path $tmp $name)
    }
}
if ('6.12' -in $cases) {
    foreach ($phase in 'before','after') {
        $folder = Join-Path $run "6.12/console-$phase"
        Add-Directory $folder
        Add-Directory (Join-Path $folder 'raw')
    }
}
if ('6.1' -in $cases) {
    foreach ($name in @('light-120', 'dark-120', 'light-80', 'dark-80')) {
        $directory = Join-Path $run ('6.1/' + $name)
        Add-Directory $directory
        Add-Directory (Join-Path $directory 'raw')
    }
}
$config = Join-Path $run 'inputs.json'
Assert-AirkOutputPathObservation $config $root $identity | Out-Null
[IO.File]::WriteAllText($config, (ConvertTo-Json -Depth 5 -InputObject @{
    installId = $DisposableInstallId; exitReceipt = $ExitReceipt; exitMode = $ExitMode
    root = $root; run = $run; profile = $profile; tmp = $tmp; cases = $cases; recordFixtures = $recordFixtures
    airk = $Airk; edge = $Edge; signInAirk = $SignInAirk; python = $Python; munarium = $Munarium
    pwsh = (Get-Process -Id $PID).Path; recoverFixtureRun = $RecoverFixtureRun; recoverFixtureCase = $recoverFixtureCase
    recoverFixtureData = $recoverFixtureData
    version = $ExpectedServiceVersion; source = (git -C $root rev-parse HEAD)
    installedSha256 = (Get-FileHash -LiteralPath $Airk).Hash
    signInSha256 = $(if ($SignInAirk) { (Get-FileHash -LiteralPath $SignInAirk).Hash })
    identity = ($identity | Select-Object UserName, UserSid, OwnerSid, SessionId); startFreeBytes = $startFree
}), [Text.UTF8Encoding]::new($false))
Assert-AirkOutputPathObservation $config $root $identity | Out-Null

$overrides = @{ TEMP=$tmp; TMP=$tmp; PYTHONDONTWRITEBYTECODE='1'; NODE_DISABLE_COMPILE_CACHE='1'; DEBUG=$null; PWDEBUG=$null; NODE_DEBUG=$null }
$previous = @{}
foreach ($name in $overrides.Keys) {
    $previous[$name] = [Environment]::GetEnvironmentVariable($name)
    [Environment]::SetEnvironmentVariable($name, $overrides[$name])
}
try {
    & node (Join-Path $PSScriptRoot 'browser-suite.mjs') $config
    $result = $LASTEXITCODE
} finally {
    foreach ($name in $previous.Keys) { [Environment]::SetEnvironmentVariable($name, $previous[$name]) }
    # A Playwright or Node disconnect cannot establish that a writer has stopped.
    $writers = @(Get-CimInstance Win32_Process -Filter "Name = 'msedge.exe'" |
        Where-Object { $_.CommandLine -and $_.CommandLine.Contains($profile, [StringComparison]::OrdinalIgnoreCase) })
    if ($writers.Count) { throw 'Private Edge still owns the suite profile. Scratch was retained.' }
    $entryCount = 0
    foreach ($entry in Get-ChildItem -LiteralPath $run -Recurse -Force) {
        if (Test-Path -LiteralPath $entry.FullName) {
            Assert-AirkOutputPathObservation $entry.FullName $root $identity | Out-Null
            $entryCount++
        }
    }
    if (Test-Path -LiteralPath (Join-Path $run 'cleanup-complete')) {
        foreach ($path in @($profile,$tmp)) {
            $checked = Get-AirkCheckedPath $path $run
            Remove-Item -LiteralPath $checked -Force -Recurse
        }
    }
    $audit = Join-Path $run 'output-audit.json'
    Assert-AirkOutputPathObservation $audit $root $identity | Out-Null
    [IO.File]::WriteAllText($audit, (ConvertTo-Json -InputObject @{
        sid = $ExpectedSid; entries = $entryCount
        scratchRemoved = !(Test-Path -LiteralPath $tmp)
        endFreeBytes = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($run)).AvailableFreeSpace
    }))
    Assert-AirkOutputPathObservation $audit $root $identity | Out-Null
    Write-Host "Browser suite receipts: $run"
}
exit $result
