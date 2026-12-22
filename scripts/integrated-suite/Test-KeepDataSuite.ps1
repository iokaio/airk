# SPDX-License-Identifier: Apache-2.0
#requires -Version 7.0
# Dry-run and static harness checks. No executable from a fixture or install is used.
$ErrorActionPreference = 'Stop'
$runner = Join-Path $PSScriptRoot 'Invoke-KeepDataSuite.ps1'
$priorRunner = Join-Path $PSScriptRoot 'Invoke-IntegratedSuite.ps1'
$checks = 0

function Assert-Check([bool]$Condition, [string]$Message) {
    if (!$Condition) { throw $Message }
    $script:checks++
}

function Assert-Rejected([scriptblock]$Call, [string]$Text) {
    try { & $Call | Out-Null } catch {
        Assert-Check ($_.Exception.Message -like "*$Text*") "Expected refusal containing '$Text' but got '$($_.Exception.Message)'."
        return
    }
    throw "Expected refusal containing '$Text'."
}

# A dry run should return before reaching process, registry or mutation commands.
function Start-Process { throw 'Dry run tried to start a process.' }
function Get-ItemPropertyValue { throw 'Dry run tried to read the registry.' }
function New-Item { throw 'Dry run tried to write.' }
function Set-Content { throw 'Dry run tried to write.' }

$binding = @{ Airk = Join-Path $PSScriptRoot 'fixture/program/bin/airk.exe'; DisposableInstallId = 'b' * 32 }
Assert-Check (!(Get-Command $runner).Parameters.ContainsKey('DisplaceWorkingInstall')) 'No working-install displacement switch may exist.'
Assert-Rejected { & $runner @binding -WhatIf -Section 15 -Case 9.2 } 'Unknown case'
Assert-Rejected { & $priorRunner @binding -Section 9 -WhatIf } 'Invoke-KeepDataSuite.ps1'

$actual = @(& $runner @binding -WhatIf)
$expected = @('9.1','9.3','15.1','15.2','15.3','15.4-gui','15.4-silent','15.10-inno')
Assert-Check (($actual.Case -join ',') -ceq ($expected -join ',')) 'The full dry run changed its documented case inventory.'
$pending = @($actual | Where-Object Verdict -eq 'NOT RUN')
Assert-Check (($pending.Case -join ',') -ceq '15.4-gui,15.4-silent,15.10-inno' -and
    !($pending | Where-Object Reason -notlike '*owner has not decided*')) 'Only the disputed Inno cases must be deferred by default.'
foreach ($id in $pending.Case) {
    $explicit = @(& $runner @binding -WhatIf -Section 15 -Case $id)
    Assert-Check ($explicit.Count -eq 1 -and $explicit[0].Case -ceq $id -and $explicit[0].Verdict -ceq 'EXPLORATORY') "Only exact selection should opt in to $id."
}
$alias = @(& $runner @binding -Section 15 -Case 15.4)
Assert-Check ($alias.Count -eq 2 -and !($alias | Where-Object Verdict -ne 'NOT RUN')) 'A group selection must not release the slot for disputed cases.'
Assert-Check ((@(& $runner @binding -WhatIf -Section 9 -Case 9.2).AlsoCovers -join ',') -ceq '9.1,9.2') '9.2 must run after 9.1 on the same fixture.'
Assert-Check ((@(& $runner @binding -WhatIf -Section 9 -Case 9.4).AlsoCovers -join ',') -ceq '9.3,9.4') '9.4 must run after 9.3 on the same fixture.'
Assert-Check ((@(& $runner @binding -WhatIf -Section 15 -Case 15.10).Case -join ',') -ceq '15.10-inno') 'Only current-format managed setup considers a kept store.'

$keepSource = Get-Content -LiteralPath $runner -Raw
Assert-Check ($keepSource.Contains("Require (Test-EmptySlot) 'disposable_slot_not_empty'")) 'Removing the seed must leave a verified empty slot.'
# The seed is removed only after its creation receipt was checked again.
& {
    $syntax = [Management.Automation.Language.Parser]::ParseFile($runner, [ref]$null, [ref]$null)
    . ([scriptblock]::Create(($syntax.EndBlock.Statements | Where-Object Name -eq 'Release-SeedSlot').Extent.Text))
    $steps = [Collections.Generic.List[string]]::new()
    function Resolve-DisposableInstallation { $steps.Add('resolve') }
    function Read-SlotInstallation { 'live' }
    function Assert-SeedCreation($File, $Installed, $InstallId, $Root) {
        $steps.Add("$File $Installed $InstallId $Root")
        if (!$File) { throw 'seed_receipt_required' }
    }
    function Remove-Inno { $steps.Add('remove') }
    function Test-EmptySlot { $true }
    function Require { }
    $airk = 'C:\seed\program\bin\airk.exe'; $disposableInstallId = 'id'
    $seedReceipt = 'receipt'
    Release-SeedSlot
    Assert-Check (($steps -join '|') -ceq 'resolve|receipt live id C:\seed|remove') "The seed removal changed its order: $($steps -join '|')"
    $steps.Clear(); $seedReceipt = ''
    Assert-Rejected { Release-SeedSlot } 'seed_receipt_required'
    Assert-Check ('remove' -notin $steps) 'A seed without a creation receipt was removed.'
}

$matrix = ($actual | Where-Object Case -eq '15.3').UninstallFlags
$expectedFlags = @(
    '/VERYSILENT,/SUPPRESSMSGBOXES,/NORESTART,/PURGE=1'
    '/VERYSILENT,/SUPPRESSMSGBOXES,/NORESTART,/ACKNOWLEDGE-RESET=1'
    '/VERYSILENT,/SUPPRESSMSGBOXES,/NORESTART,/PURGE=1,/ACKNOWLEDGE-RESET=1'
)
Assert-Check ($matrix.Count -eq 3) 'The purge flag matrix is incomplete.'
for ($n = 0; $n -lt 3; $n++) {
    Assert-Check (($matrix[$n].flags -join ',') -ceq $expectedFlags[$n] -and
        $matrix[$n].removes -eq ($n -eq 2)) "Wrong purge flags or expectation at matrix row $n."
}
$default = ($actual | Where-Object Case -eq '15.2').UninstallFlags
Assert-Check (($default -join ',') -ceq '/VERYSILENT,/SUPPRESSMSGBOXES,/NORESTART') 'Silent keep must use only transport flags.'
Assert-Check (($actual | Where-Object Case -eq '15.4-gui').Successor -ceq 'gui') '15.4 must exercise GUI setup.'
Assert-Check (($actual | Where-Object Case -eq '15.4-silent').Successor -ceq 'inno') '15.4 must exercise silent setup.'
Assert-Check (($actual | Where-Object Case -eq '9.1').Successor -ceq 'fresh-inno') 'The fresh reinstall must select new storage.'
foreach ($retired in '15.5','15.6','15.7','15.8','15.9','15.10-portable') {
    Assert-Rejected { & $runner @binding -WhatIf -Section 15 -Case $retired } 'Unknown case'
}

$tokens = $null
foreach ($file in Get-ChildItem -LiteralPath $PSScriptRoot -Filter '*.ps1') {
    $parseErrors = $null
    [System.Management.Automation.Language.Parser]::ParseFile($file.FullName, [ref]$tokens, [ref]$parseErrors) | Out-Null
    Assert-Check ($parseErrors.Count -eq 0) "$($file.Name) failed to parse: $parseErrors"
}
$support = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'KeepDataSuite.Support.ps1') -Raw
Assert-Check ($support.Contains('PassThru = $true') -and $support.Contains('.WaitForExit(') -and
    $support -notmatch '(^|\s)-Wait(\s|$)') 'Installer waits must be bounded to the launched process.'
$runnerSource = Get-Content -LiteralPath $runner -Raw
Assert-Check ($support.Contains('$Flags.Count -eq 0 -and !$Gui') -and
    $runnerSource.Contains("Remove-Inno 'seed-keep' " + '$seed @() -ExpectedDat $SeedUninstallerDatSha256')) 'Disposable seed removal must be bounded to default keep.'
$caseSource = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'KeepDataSuite.Cases.ps1') -Raw
Assert-Check ($caseSource.Contains('setup-history/') -and
    $caseSource.IndexOf('Assert-AirkCreatedOutput $history') -lt $caseSource.IndexOf('Remove-OwnedTree $pending.root')) 'A fixture must keep its pinned roots until the native owner is archived.'
# The fixture steps against recorded reply shapes. No command runs and no file is written.
. (Join-Path $PSScriptRoot 'SuiteBinding.ps1')
. (Join-Path $PSScriptRoot 'KeepDataSuite.Support.ps1')
. (Join-Path $PSScriptRoot 'KeepDataSuite.Cases.ps1')
$consent = '{"airkctl_error":1,"class":"usage","code":"usage","retryable":false,"message":"service uninstall requires --yes to confirm removal"}'
Assert-UninstallConsentRefusal 2 $consent
Assert-Check $true 'The private consent refusal must pass.'
Assert-Rejected { Assert-UninstallConsentRefusal 1 $consent } 'Private CLI removal must exit 2'
Assert-Rejected { Assert-UninstallConsentRefusal 2 'service uninstall requires --yes to confirm removal' } 'airkctl_error:1'
Assert-Rejected { Assert-UninstallConsentRefusal 2 ($consent.Replace(' to confirm removal', '')) } 'confirm removal'
Assert-Rejected { Assert-UninstallConsentRefusal 2 ($consent.Replace('"airkctl_error":1', '"airkctl_error":2')) } 'airkctl_error:1'
$fixtureId = 'idx_' + '1' * 32
$source = 'C:\fixture\sources\row'
$storage = @{ root = 'C:\fixture\row'; program = 'C:\fixture\row\program' }
Set-ManagedStorage $storage '1.10.0' ('c' * 32)
Assert-Check ($storage.data -ieq "C:\fixture\row\trim\$('c' * 32)\state-3\data\indexes" -and
    $storage.logs -ieq "C:\fixture\row\trim\$('c' * 32)\state-3\logs\service") 'A 1.10 installation keeps its storage below its own ID.'
foreach ($row in @(
    @{ version = '1.9.202'; below = "trim\$('c' * 32)\state-3\" }
    @{ version = '1.9.201'; below = "trim\$('c' * 32)\" }
    @{ version = '1.9.15'; below = '' }
)) {
    Set-ManagedStorage $storage $row.version ('c' * 32)
    Assert-Check ($storage.data -ieq "C:\fixture\row\$($row.below)data\indexes" -and
        $storage.state -ieq "C:\fixture\row\$($row.below)state\service" -and
        $storage.cache -ieq "C:\fixture\row\$($row.below)cache\service" -and
        $storage.logs -ieq "C:\fixture\row\$($row.below)logs\service") "Version $($row.version) has the wrong storage folders."
}

function Write-Json { }
function Get-AirkCheckedPath([string]$Path, [string]$Root) {
    if (!$Path.StartsWith("$Root\", [StringComparison]::OrdinalIgnoreCase)) { throw "outside $Root" }
    $Path
}
function Assert-AirkOutputPathObservation { }
$local = 'C:\fixture'; $identity = $null; $ReadySeconds = 1
function New-FixtureReplies {
    $place = @{ index_id = $fixtureId; path = 'sundial.md' }
    @{
        'folder list' = @{ catalog_revision = 2; folders = @(@{ index = @{ id = $fixtureId; name = 'fixture'; backing = @{ root = "\\?\$source" } } }) }
        'index status' = @{ folders = @(@{ index_id = $fixtureId; watch = @{ enabled = $false }; index_status = @{
            index_state = 'available'; discovery_readiness = @{ state = 'ready' }; files = 2; generation = 1; publication = @{ revision = 1 } } }) }
        'search' = @{ results = @(@{ at = $place; content_hash = 'aa'; citation = @{ at = $place; content_hash = 'aa'; location = @{ Lines = @{ start = 2 } } } }) }
        'preview' = @{ request_id = 'request'; request_digest = 'dd'; draft = @{ request = @{ setup_watch = $false
            registration = @{ root = "\\?\$source"; data_root = '\\?\C:\fixture\row\state\service\x' } } } }
        'apply' = @{ request_id = 'request'; receipt = @{ request_digest = 'dd'; index_id = $fixtureId; stage = 'ready'
            request = @{ name = 'fixture'; key = @{ namespace = 'ee' } } } }
    }
}
$script:asked = [Collections.Generic.List[string]]::new()
function Invoke-Public([string]$Name, [string]$Cli, [string[]]$Words, [string]$Directory, [hashtable]$Refusal) {
    $script:asked.Add($Words -join ' ')
    if ($Refusal) {
        Assert-Check ($Refusal.exit -eq 1 -and $Refusal.retryable -eq $false) 'A refusal control must name its exit code and retry answer.'
        return @{ code = $Refusal.code; message = 'Name a folder.'; retryable = $Refusal.retryable }
    }
    $key = if ($Words -contains '--preview') { 'preview' } elseif ($Words -contains '--apply') { 'apply' }
        elseif ($Words[0] -ceq 'search') { 'search' } else { "$($Words[0]) $($Words[1])" }
    $script:replies[$key]
}
$script:replies = New-FixtureReplies
$ready = Capture-Index 'row' 'airk' $source 'fixture' @('heliotropestone')
Assert-Check ($ready.index_id -ceq $fixtureId -and $ready.files -eq 2 -and $ready.catalog_revision -eq 2) 'The ready fixture was not captured.'
Assert-Check (($asked -join '|') -ceq "folder list|index status --in $fixtureId|search heliotropestone --in $fixtureId --limit 8") 'The capture did not use the three public reads.'
$asked.Clear()
$layoutRow = @{ data = 'C:\fixture\row\state\service' }
Assert-Check ((Start-FixtureIndex 'row' 'airk' $source 'fixture' $layoutRow) -ceq 'ee') 'Setup did not return the namespace of its catalog.'
Assert-Check ($asked[0] -ceq "folder add $source --name fixture --watch off --preview" -and
    $asked[1] -ceq "folder add $source --name fixture --watch off --apply request") 'Setup did not apply the previewed request.'
foreach ($broken in @(
    @{ change = { $replies['index status'].folders[0].watch.enabled = $true }; text = 'unwatched' }
    @{ change = { $replies['index status'].folders[0].index_id = 'idx_' + '2' * 32 }; text = 'requested folder' }
    @{ change = { $replies['folder list'].folders[0].index.backing.root = 'C:\elsewhere' }; text = 'expected fixture source' }
    @{ change = { $replies['search'].results = @() }; text = 'No published results' }
    @{ change = { $replies['search'].results[0].citation.at = @{ index_id = $fixtureId; path = 'gate.md' } }; text = 'its own place' }
)) {
    $script:replies = New-FixtureReplies
    & $broken.change
    Assert-Rejected { Capture-Index 'row' 'airk' $source 'fixture' @('heliotropestone') } $broken.text
}
$script:replies = New-FixtureReplies
$replies.apply.receipt.request_digest = 'ff'
Assert-Rejected { Start-FixtureIndex 'row' 'airk' $source 'fixture' $layoutRow } 'reviewed fixture index'
$script:replies = New-FixtureReplies
Assert-Rejected { Capture-Empty 'row' 'airk' $source 'heliotropestone' } 'empty catalog'
$replies['folder list'].folders = @()
Assert-Check ((Capture-Empty 'row' 'airk' $source 'heliotropestone').search[0].refusal.code -ceq 'scope_required') 'An unindexed search must keep its refusal.'

# A kept index is compared only when both sides are ready and every search has a result.
function Invoke-Logged { $script:compared++; @{} }
function Read-JsonResult { @{ equal = $true } }
$receipt = 'C:\fixture\receipt'; $python = 'python'; $script:compared = 0
function Get-Kept {
    $script:replies = New-FixtureReplies
    Capture-Index 'row' 'airk' $source 'fixture' @('heliotropestone')
}
Compare-Index 'kept' (Get-Kept) (Get-Kept)
Assert-Check ($compared -eq 1) 'Two equal ready snapshots were not compared.'
foreach ($broken in @(
    @{ change = { $args[0].index_status.index_state = 'unavailable'; $args[1].index_status.index_state = 'unavailable' }; text = 'no ready discovery' }
    @{ change = { $args[0].index_status.publication = $null; $args[1].index_status.publication = $null }; text = 'no ready discovery' }
    @{ change = { $args[0].search[0].data.results = @(); $args[1].search[0].data.results = @() }; text = 'without a result' }
    @{ change = { $args[0].search = @(); $args[1].search = @() }; text = 'without a result' }
    @{ change = { $args[1].watch = $true }; text = 'changed watch' }
    @{ change = { $args[1].files = 3 }; text = 'changed files' }
    @{ change = { $args[1].index_status.discovery_readiness.reason = 'rebuild' }; text = 'changed the index status' }
    @{ change = { $args[1].catalog.folders[0].index.name = 'renamed' }; text = 'changed the folder list' }
    @{ change = { $args[1].search[0].query = 'other' }; text = 'changed a search query' }
)) {
    $before = Get-Kept; $after = Get-Kept
    & $broken.change $before $after
    Assert-Rejected { Compare-Index 'kept' $before $after } $broken.text
}
Assert-Check ($compared -eq 1) 'A refused comparison must not reach the search evidence.'
Write-Host "$checks keep-data harness checks passed."
