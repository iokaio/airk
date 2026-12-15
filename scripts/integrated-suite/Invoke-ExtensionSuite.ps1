# SPDX-License-Identifier: Apache-2.0
[CmdletBinding(SupportsShouldProcess)]
param(
    [Parameter(Mandatory)][string]$Airk,
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{32}$')][string]$DisposableInstallId,
    [Parameter(Mandatory)][ValidateNotNullOrEmpty()][string]$Vsix,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$VsixSha256,
    [string]$PreviousVsix,
    [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$PreviousVsixSha256,
    [string]$Editor = (Join-Path $env:LOCALAPPDATA 'Programs/Microsoft VS Code/Code.exe'),
    [string]$Munarium = 'D:/code/Github/munarium',
    [string]$ExpectedServiceVersion,
    [string]$ExitReceipt,
    [ValidateSet('clean','forced')][string]$ExitMode,
    [switch]$AllowVersionSkew,
    [string]$ExpectedSid = 'S-1-5-21-3678370870-3858642417-826968105-1002',
    [string[]]$Case,
    [scriptblock]$ReleaseDisposableSlot,
    [switch]$AllowServiceRemoval
)
$ErrorActionPreference = 'Stop'
if ('13.12' -in $Case) {
    throw 'Case 13.12 is the manual N15 browser handoff. See vscode-extension.md in scripts/integrated-suite.'
}
$cases = @((1..8 | ForEach-Object {"12.$_"}); (1..20 | Where-Object { $_ -ne 12 } | ForEach-Object {"13.$_"}))
if ($PSBoundParameters.ContainsKey('Case')) {
    if (!$Case.Count) { throw 'empty_case_selection: select at least one editor case.' }
    foreach ($id in $Case) {
        if ($id -notin $cases) { throw "Unknown case $id." }
    }
    $cases = @($cases | Where-Object { $_ -in $Case })
}
if ($AllowServiceRemoval -and ($cases.Count -ne 1 -or $cases[0] -ne '12.4')) {
    throw 'Select case 12.4 alone for the disposable, service-absent journey.'
}
if (!$PSBoundParameters.ContainsKey('Case')) { $cases = @($cases | Where-Object { $_ -notin '12.4','13.17' }) }
$plan = $cases -join ', '
if (!$PSCmdlet.ShouldProcess($plan, 'Install the input VSIX in private editor profiles and observe the selected journeys')) {
    if ('12.4' -in $cases -and !$AllowServiceRemoval) { Write-Host '12.4 will be skipped without -AllowServiceRemoval.' }
    return
}
if (!$VsixSha256) { throw 'Supply -VsixSha256 from the candidate receipt.' }
if ([bool]$PreviousVsix -ne [bool]$PreviousVsixSha256) {
    throw 'Supply the previous VSIX and its reviewed SHA-256 together.'
}
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
. (Join-Path $root 'scripts/dev/assert-human-execution.ps1')
$identity = Assert-AirkHumanExecution $ExpectedSid
. (Join-Path $PSScriptRoot 'SuiteBinding.ps1')
$Airk = Resolve-DisposableInstallation $Airk $DisposableInstallId $identity
$testElectron = Join-Path $PSScriptRoot 'node_modules/@vscode/test-electron/package.json'
if (!(Test-Path -LiteralPath $testElectron -PathType Leaf)) {
    throw 'Missing scripts/integrated-suite/node_modules/@vscode/test-electron. Run npm ci --ignore-scripts in scripts/integrated-suite before running this suite.'
}
function Resolve-Input([string]$File) { (Resolve-Path -LiteralPath $File).Path }
function Add-OwnedDirectory([string]$Directory) {
    Assert-AirkOutputPathObservation $Directory $root $identity | Out-Null
    [IO.Directory]::CreateDirectory($Directory) | Out-Null
    if ((Get-Acl -LiteralPath $Directory).GetOwner([Security.Principal.SecurityIdentifier]).Value -ne $ExpectedSid) {
        throw "Created directory has a foreign owner: $Directory"
    }
}
function Write-OwnedJson([string]$File, $Value) {
    Assert-AirkOutputPathObservation $File $root $identity | Out-Null
    [IO.File]::WriteAllText($File, (ConvertTo-Json -InputObject $Value -Depth 8), [Text.UTF8Encoding]::new($false))
    Assert-AirkCreatedOutput $File $root $ExpectedSid | Out-Null
}
$Vsix = Resolve-Input $Vsix
$Editor = Resolve-Input $Editor
if ($PreviousVsix) { $PreviousVsix = Resolve-Input $PreviousVsix }
if (!$AllowServiceRemoval) {
    $Airk = Resolve-Input $Airk
    $Munarium = Resolve-Input $Munarium
}

if ($AllowServiceRemoval) {
    if (!$ReleaseDisposableSlot) { throw 'empty_slot_transition_required: run 12.4 through the bound keep-data runner.' }
    & $ReleaseDisposableSlot
}
$run = Join-Path $root ('temp/integrated-suite/editor-' + [DateTime]::UtcNow.ToString('yyyyMMddTHHmmss.fffffffZ'))
$fixtureNames = @{}
$recordFixtures = @{}
Add-OwnedDirectory (Join-Path $root 'temp')
Add-OwnedDirectory (Join-Path $root 'temp/integrated-suite')
Add-OwnedDirectory $run
Add-OwnedDirectory (Join-Path $run 'tmp')
foreach ($id in $cases) {
    if ($id -eq '12.4' -and !$AllowServiceRemoval) { continue }
    $folder = Join-Path $run $id
    Add-OwnedDirectory $folder
    foreach ($relative in @('profile', 'profile/User', 'extensions', 'shared', 'home', 'home/AppData',
            'home/AppData/Local', 'home/AppData/Roaming')) {
        Add-OwnedDirectory (Join-Path $folder $relative)
    }
    if ($id -in @('13.1', '13.5', '13.7', '13.10', '13.20')) {
        $fixtureNames[$id] = 'editor-fixture-' + [Guid]::NewGuid().ToString('N')
        foreach ($relative in @('fixture', "fixture/$($fixtureNames[$id])", 'fixture/data')) {
            Add-OwnedDirectory (Join-Path $folder $relative)
        }
    }
    if ($id -in '13.11','13.16','13.19') {
        $slots = @('records-a','records-b')
        if ($id -eq '13.16') {
            $slots = @('records-a')
            Add-OwnedDirectory (Join-Path $folder 'peer')
            foreach ($relative in 'reader','reader/profile','reader/profile/User','reader/extensions','reader/shared','reader/home','reader/home/AppData','reader/home/AppData/Local','reader/home/AppData/Roaming') {
                Add-OwnedDirectory (Join-Path $folder $relative)
            }
        }
        $recordFixtures[$id] = @(foreach ($slot in $slots) {
            @{ slot = $slot; fixtureName = 'editor-fixture-' + [Guid]::NewGuid().ToString('N') }
        })
        foreach ($fixture in $recordFixtures[$id]) {
            $parent = Join-Path $folder $fixture.slot
            foreach ($relative in '', 'fixture', 'fixture/data', ('fixture/' + $fixture.fixtureName)) {
                Add-OwnedDirectory (Join-Path $parent $relative)
            }
        }
    }
    if ($id -eq '13.20') { Add-OwnedDirectory (Join-Path $folder 'home/.codex') }
    if ($id -eq '13.18') { Add-OwnedDirectory (Join-Path $folder 'untrusted-folder') }
    if ($id -eq '12.5') {
        foreach ($relative in @('home/AppData/Local/AIRK', 'home/AppData/Local/AIRK/install-pointer')) {
            Add-OwnedDirectory (Join-Path $folder $relative)
        }
    }
    if ($id -eq '12.8') {
        foreach ($relative in @('profile/User/globalStorage', 'profile/User/globalStorage/iokaio.airk',
                'profile/User/globalStorage/iokaio.airk/service-cli', 'profile/User/globalStorage/iokaio.airk/service-cli/bin')) {
            Add-OwnedDirectory (Join-Path $folder $relative)
        }
    }
}
$config = Join-Path $run 'inputs.json'
$volume = [IO.Path]::GetPathRoot($run)
$startFree = [IO.DriveInfo]::new($volume).AvailableFreeSpace
$pointer = Join-Path ([Environment]::GetFolderPath('UserProfile')) 'AppData/Local/AIRK/install-pointer/current.json'
Write-OwnedJson $config @{
    disposableInstallId = $DisposableInstallId; exitReceipt = $ExitReceipt; exitMode = $ExitMode
    root = $root; run = $run; cases = $cases; vsix = $Vsix; vsixSha256 = $VsixSha256
    previousVsix = $PreviousVsix; previousVsixSha256 = $PreviousVsixSha256
    editor = $Editor; airk = $Airk; munarium = $Munarium
    fixtureNames = $fixtureNames; recordFixtures = $recordFixtures
    expectedServiceVersion = $ExpectedServiceVersion; allowVersionSkew = [bool]$AllowVersionSkew
    allowServiceRemoval = [bool]$AllowServiceRemoval
    pointer = $pointer; identity = ($identity | Select-Object UserName, UserSid, OwnerSid, SessionId)
    source = (git -C $root rev-parse HEAD); startFreeBytes = $startFree
}
$env:TEMP = Join-Path $run 'tmp'
$env:TMP = $env:TEMP
$env:PYTHONDONTWRITEBYTECODE = '1'
$env:NODE_DISABLE_COMPILE_CACHE = '1'
& node (Join-Path $PSScriptRoot 'extension-suite.cjs') $config
$result = $LASTEXITCODE
$entries = @(Get-ChildItem -LiteralPath $run -Recurse -Force -ErrorAction Stop)
foreach ($entry in $entries) {
    try {
        Assert-AirkOutputPathObservation $entry.FullName $root $identity | Out-Null
    } catch {
        throw "Output audit failed at $($entry.FullName). $($_.Exception.Message)"
    }
}
$fixtureRemoved = $null
if ('13.1' -in $cases) {
    $fixture = Get-AirkCheckedPath (Join-Path $run '13.1/fixture') $run
    $cleanupReceipt = Join-Path $run '13.1/fixture-cleanup.json'
    $disposable = @(Get-ChildItem -LiteralPath $fixture -Recurse -Force -File).Count -eq 0
    if (Test-Path -LiteralPath $cleanupReceipt -PathType Leaf) {
        $cleanup = Get-Content -LiteralPath $cleanupReceipt -Raw | ConvertFrom-Json
        $disposable = $cleanup.removable -eq $true
    }
    if ($disposable) {
        Assert-AirkOutputPathObservation $fixture $root $identity | Out-Null
        Remove-Item -LiteralPath $fixture -Recurse -Force
        $fixtureRemoved = !(Test-Path -LiteralPath $fixture)
        if (!$fixtureRemoved) { throw "Disposable index fixture still exists: $fixture" }
    } else {
        $fixtureRemoved = $false
        Write-Warning "Index fixture retained at $fixture. Review the native setup and retirement receipts."
        $result = 1
    }
}
$recordFixtureCleanup = @{}
foreach ($id in $cases | Where-Object { $_ -in '13.11','13.16','13.19' }) {
    $cleanupReceipt = Join-Path $run "$id/records-fixture-cleanup.json"
    $paths = @($recordFixtures[$id] | ForEach-Object { Get-AirkCheckedPath (Join-Path $run "$id/$($_.slot)") $run })
    $removable = if (Test-Path -LiteralPath $cleanupReceipt -PathType Leaf) {
        (Get-Content -LiteralPath $cleanupReceipt -Raw | ConvertFrom-Json).removable -eq $true
    } else {
        @(Get-ChildItem -LiteralPath $paths -Recurse -Force -File).Count -eq 0
    }
    if ($removable) {
        foreach ($path in $paths) {
            Assert-AirkOutputPathObservation $path $root $identity | Out-Null
            Remove-Item -LiteralPath $path -Recurse -Force
        }
    } else {
        Write-Warning "Records fixtures retained under $run/$id. See the native cleanup receipts."
        $result = 1
    }
    $recordFixtureCleanup[$id] = @($paths | Where-Object { Test-Path -LiteralPath $_ }).Count -eq 0
}
Write-OwnedJson (Join-Path $run 'output-audit.json') @{
    owner = $ExpectedSid; entries = $entries.Count; fixtureRemoved = $fixtureRemoved; recordFixturesRemoved = $recordFixtureCleanup
    endFreeBytes = [IO.DriveInfo]::new($volume).AvailableFreeSpace
}
Write-Host "Extension suite receipts: $run"
exit $result
