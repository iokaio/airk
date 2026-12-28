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
Assert-Check (!($actual | Where-Object Verdict -ne 'PLANNED')) 'Decision 193 cases must be included in the default plan.'
foreach ($id in '15.4-gui','15.4-silent','15.10-inno') {
    $explicit = @(& $runner @binding -WhatIf -Section 15 -Case $id)
    Assert-Check ($explicit.Count -eq 1 -and $explicit[0].Case -ceq $id -and $explicit[0].Verdict -ceq 'PLANNED') "$id must plan a qualifying case."
}
$alias = @(& $runner @binding -WhatIf -Section 15 -Case 15.4)
Assert-Check ($alias.Count -eq 2 -and !($alias | Where-Object Verdict -ne 'PLANNED')) 'A group selector must run both reuse variants.'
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
Assert-Check (($actual | Where-Object Case -eq '9.1').Successor -ceq 'inno') '9.2 must reuse the current kept data.'
Assert-Check (($actual | Where-Object Case -eq '15.10-inno').Successor -ceq 'fresh-inno') '15.10 must replace the unreadable registry with fresh storage.'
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

$CandidateVersion = '1.9.204'
$oldStorage = @{ data = 'C:\fixture\data'; state = 'C:\fixture\state'; cache = 'C:\fixture\cache'; logs = 'C:\fixture\logs' }
# The words of the product, written out here so that they do not follow the harness.
$keptFolders = " in these folders:`r`n" + (($oldStorage.Values | Sort-Object | ForEach-Object { "  - $_`r`n" }) -join '')
$keptSummary = "AIRK $CandidateVersion is installed and uses the kept indexes and saved service settings${keptFolders}Nothing is indexed again.`r`n"
$keptLabel = "AIRK Service is installed.`r`nYour indexes and saved service settings were kept.`r`n"
$finish = @{ graphical = $true; finish = $keptLabel; reply = @{
    schema = 'airk-installer-result/1'; state = 'complete'; package_version = $CandidateVersion
    summary = $keptSummary
} }
Assert-KeptFinish $finish $oldStorage
Assert-Check $true 'The visible and structured reuse confirmations agreed.'
foreach ($other in @(
    "AIRK $CandidateVersion is installed and uses the kept indexes and settings$keptFolders"
    "AIRK $CandidateVersion is installed and uses the saved service settings and any healthy indexes${keptFolders}AIRK queued these indexes for rebuilding."
    "Setup will use the kept indexes and settings$keptFolders"
    "AIRK $CandidateVersion was repaired. Your indexes and saved service settings were kept.$keptFolders"
    "AIRK $CandidateVersion is installed with new, empty storage. An earlier uninstall kept indexes and settings$keptFolders"
    $keptSummary.Replace('saved service', 'Saved service')
)) {
    $finish.reply.summary = $other
    Assert-Rejected { Assert-KeptFinish $finish $oldStorage } 'omitted uses the kept indexes and saved service settings'
}
foreach ($role in $oldStorage.Keys) {
    $finish.reply.summary = $keptSummary.Replace($oldStorage[$role], 'C:\elsewhere')
    Assert-Rejected { Assert-KeptFinish $finish $oldStorage } "$role location"
}
$finish.reply.summary = $keptSummary
# A graphical setup asks for the label that proves full reuse, and only that label passes.
& {
    $page = @{ label = $keptLabel; reply = ConvertTo-Json $finish.reply; asked = [Collections.Generic.List[string]]::new() }
    $receipt = 'C:\fixture\receipt'
    function Test-EmptySlot { $true }
    foreach ($name in 'Approve-Layout', 'Resolve-Artifact', 'Assert-AirkOutputPathObservation', 'Assert-AirkCreatedOutput', 'Write-Host') {
        Set-Item -Path "function:$name" -Value { }
    }
    function Get-Content { $page.reply }
    # Read-SetupFinish returns a visible label only when it contains the text that was asked for, else nothing.
    function Invoke-Logged([string]$Name, [string]$Exe, [string[]]$Words, [switch]$Gui, [switch]$Setup, [int]$Seconds, [string]$FinishText) {
        $page.asked.Add($FinishText)
        @{ exitCode = 0; finish = if ($FinishText -and $page.label.Contains($FinishText)) { $page.label } }
    }
    $place = @{ root = 'C:\fixture\row'; program = 'C:\fixture\row\program' }
    Assert-KeptFinish (Install-Inno 'row' $place 'setup.exe' 'aa' -Gui -Decision193) $oldStorage
    Assert-KeptFinish (Install-Inno 'row' $place 'setup.exe' 'aa' -Decision193) $oldStorage
    Install-Inno 'row' $place 'setup.exe' 'aa' -Gui
    Assert-Check (($page.asked -join '|') -ceq 'Your indexes and saved service settings were kept.||') "Setup waited for another finish label: $($page.asked -join '|')"
    foreach ($label in 'Your indexes and settings were kept.', 'Your saved service settings and any healthy indexes were kept.',
        'Your indexes and saved service settings', 'AIRK Service is installed and running.') {
        $page.label = "AIRK Service is installed.`r`n$label`r`n"
        Assert-Rejected { Assert-KeptFinish (Install-Inno 'row' $place 'setup.exe' 'aa' -Gui -Decision193) $oldStorage } 'visible wizard finish'
        # The later check must refuse such a label also when the wait had returned it.
        $finish.finish = $page.label
        Assert-Rejected { Assert-KeptFinish $finish $oldStorage } 'visible wizard finish'
    }
}
$finish.finish = 'AIRK is installed.'
Assert-Rejected { Assert-KeptFinish $finish $oldStorage } 'visible wizard finish'
$finish.graphical = $false
Assert-Rejected { Assert-KeptFinish $finish $oldStorage -Fresh } 'Add your folders again'
$finish.reply.summary = 'Add your folders again. Previous folders: ' + (($oldStorage.Values | Sort-Object) -join ', ')
Assert-KeptFinish $finish $oldStorage -Fresh
Assert-Check $true 'Fresh setup names the kept folders and asks for them again.'
$finish.reply.summary = $finish.reply.summary.Replace($oldStorage.logs, 'C:\elsewhere')
Assert-Rejected { Assert-KeptFinish $finish $oldStorage -Fresh } 'logs location'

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
# Setup's default is keep running on, so equal defaults must not pass as a kept choice.
$chosen = [ordered]@{ keep_running = $false; login = @{ registered = $false } }
$defaults = [ordered]@{ keep_running = $true; login = @{ registered = $false } }
Assert-KeptSettings $chosen $chosen
Assert-Check $true 'The saved choice survived.'
Assert-Rejected { Assert-KeptSettings $defaults $defaults } 'did not save keep running off'
Assert-Rejected { Assert-KeptSettings $chosen $defaults } 'did not keep the saved keep-running choice'
Assert-Rejected { Assert-KeptSettings $chosen ([ordered]@{ keep_running = $false; login = @{ registered = $true } }) } 'changed saved service settings'

# Setup's receipt: the last start step says what Setup did with the service.
function Get-Receipt([string[]]$Steps) {
    @{ schema = 'airk-setup-receipt/1'; operation_id = 'd' * 32; closed = $true; failure = $null
        steps = @(foreach ($step in $Steps) { $phase, $outcome = $step -split '/'; @{ phase = $phase; outcome = $outcome } }) }
}
$startedBySetup = 'placed/placed', 'started/started', 'healthy/healthy'
$leftStopped = 'placed/placed', 'started/stays_stopped'
Assert-SetupStart (Get-Receipt $startedBySetup)
Assert-SetupStart (Get-Receipt $leftStopped) -StaysStopped
Assert-Check $true 'Both start results must pass.'
Assert-Rejected { Assert-SetupStart (Get-Receipt $startedBySetup) -StaysStopped } "instead of 'started/stays_stopped'"
Assert-Rejected { Assert-SetupStart (Get-Receipt $leftStopped) } "instead of 'healthy/healthy'"
Assert-Rejected { Assert-SetupStart (Get-Receipt 'placed/placed', 'started/started') } "instead of 'healthy/healthy'"
Assert-Rejected { Assert-SetupStart (Get-Receipt 'placed/placed') -StaysStopped } "recorded '/'"
foreach ($unfinished in @{ closed = $false }, @{ failure = @{ code = 'service_not_healthy' } }) {
    $broken = Get-Receipt $startedBySetup
    foreach ($key in $unfinished.Keys) { $broken[$key] = $unfinished[$key] }
    Assert-Rejected { Assert-SetupStart $broken } 'did not finish its receipt'
}
& {
    $stored = Get-Receipt $leftStopped
    $seen = @{}
    function Read-SetupOwner { @{ operation = @{ operation_id = 'd' * 32 } } }
    function Get-LocalPath([string]$Path) { $Path }
    function Test-Path { $true }
    function Get-Content([string]$LiteralPath, [switch]$Raw) { $seen.file = $LiteralPath; ConvertTo-Json $stored -Depth 10 }
    Assert-SetupStart (Read-SetupReceipt 'row' @{ state = 'C:\fixture\row\state' }) -StaysStopped
    Assert-Check ($seen.file -ceq (Join-Path 'C:\fixture\row\state' "setup/$('d' * 32).json")) "Setup's receipt was read from $($seen.file)."
    $stored.operation_id = 'e' * 32
    Assert-Rejected { Read-SetupReceipt 'row' @{ state = 'C:\fixture\row\state' } } 'setup receipt is unreadable'
}

# Whole reuse rows, with the runner's own row values, against a service that has
# ended before each step whenever keep running is off.
& {
    $syntax = [Management.Automation.Language.Parser]::ParseFile($runner, [ref]$null, [ref]$null)
    $assigned = @($syntax.EndBlock.Statements | Where-Object { $_.Left.Extent.Text -ceq '$plan' })[0]
    $planRows = @(& ([scriptblock]::Create($assigned.Right.Extent.Text)))
    $service = @{ running = $false; keep = $true; stopSaved = $false; lose = $false; fault = ''
        asked = [Collections.Generic.List[string]]::new() }
    function Idle { $service.running = $service.running -and $service.keep }
    function Invoke-Public([string]$Name, [string]$Cli, [string[]]$Words) {
        $command = "$($Words[0]) $($Words[1])"
        $service.asked.Add($Words -join ' ')
        if ($command -ceq 'service start') { $service.running = $true; $service.stopSaved = $false; return @{} }
        if ($command -ceq 'service status') {
            return @{ service = @{ health = if ($service.running) { @{ version = '1.9.204'; instance = 'i'; build = 'b' } } } }
        }
        if (!$service.running) { throw "service_unavailable: $command" }
        if ($command -ceq 'service stop') { $service.running = $false; $service.stopSaved = $true; return @{} }
        if ($command -cne 'service settings') { throw "Unexpected command $command." }
        if ($Words -contains '--keep-running') { $service.keep = $false }
        $reply = @{ keep_running = $service.keep; login = @{ registered = $false }; needed_by = @() }
        Idle
        $reply
    }
    # Setup starts the service unless the store it uses holds a saved Stop.
    function Install-Inno([string]$Name) {
        if ($Name.EndsWith('-seed')) { $service.keep = $true; $service.stopSaved = $false }
        else {
            $service.asked.Add('SETUP')
            if ($service.lose) { $service.keep = $true }
        }
        $service.running = !$service.stopSaved -and $service.fault -ne 'no-start'
        @{}
    }
    function Read-SetupReceipt {
        $service.asked.Add('RECEIPT')
        Get-Receipt $(if ($service.stopSaved -and $service.fault -ne 'ignored-stop') { $leftStopped } else { $startedBySetup })
    }
    function Read-Installation([string]$Name, $Layout, [string]$Kind, [string]$Version, [switch]$RetainedStorage, [switch]$Start) {
        if ($Start) { Start-FixtureService $Name 'cli' }
        @{ installation = @{ install_id = $Name } }
    }
    function Get-SourceHashes { @([pscustomobject]@{ Path = 'sundial.md'; Hash = 'aa' }) }
    function Get-Integration { @{ path = $true; login = @() } }
    function Capture-Index { Idle; @{ files = 2 } }
    function Compare-Index { }
    function Read-IndexRequests { if ($service.running) { throw 'The registry is in use.' }; @() }
    function Remove-Inno([string]$Name) {
        # The removal under test, not the cleanup at the end of the row.
        if ($Name.EndsWith('-keep')) { $service.removed = @($service.running, $service.stopSaved) }
        $service.running = $false
    }
    function Assert-KeptData { $service.censusCompared = $true }
    function Test-EmptySlot { $true }
    foreach ($name in 'Add-Fixture', 'Reclaim-ArchivedFixture', 'Capture-Empty', 'Capture-Removed', 'Check-Removed',
        'Get-Census', 'Assert-KeptFinish', 'Read-SetupOwner', 'Assert-InnoSignature') {
        Set-Item -Path "function:$name" -Value { }
    }
    function Start-FixtureIndex { 'namespace' }
    # The CLI refusal of 9.1 has its own checks above.
    function Invoke-Logged { @{ exitCode = 2 } }
    function Read-Captured { }
    function Assert-UninstallConsentRefusal { }
    $scratch = 'C:\fixture\scratch'; $matrix = @(@{ flags = @() }); $CandidateVersion = '1.9.204'
    foreach ($expected in @(
        @{ id = '9.1'; removed = 'True False'; census = $false; after = 'SETUP|service status|RECEIPT|' }
        @{ id = '15.4-gui'; removed = 'False True'; census = $true; after = 'SETUP|RECEIPT|service start|' }
        @{ id = '15.4-silent'; removed = 'False True'; census = $true; after = 'SETUP|RECEIPT|service start|' }
    )) {
        $row = @($planRows | Where-Object { $_.id -eq $expected.id })[0]
        $service.lose = $false; $service.fault = ''; $service.censusCompared = $false; $service.asked.Clear()
        Invoke-Case $row
        Assert-Check ($service.asked -contains 'service settings --keep-running off') "$($row.id) did not turn keep running off."
        Assert-Check ("$($service.removed)" -ceq $expected.removed) "$($row.id) removed a service that was running/stopped by the person: $($service.removed)."
        Assert-Check ($service.censusCompared -eq $expected.census) "$($row.id) compared the stopped bytes: $($service.censusCompared)."
        $asked = $service.asked -join '|'
        Assert-Check ($asked.Substring($asked.IndexOf('SETUP')).StartsWith($expected.after)) "$($row.id) read or started too early after Setup: $asked"
        $service.lose = $true
        Assert-Rejected { Invoke-Case $row } 'did not keep the saved keep-running choice'
        $service.lose = $false
        $service.fault = if ($row.running) { 'no-start' } else { 'ignored-stop' }
        $refusal = if ($row.running) { 'did not leave the reused service running' } else { "instead of 'started/stays_stopped'" }
        $service.asked.Clear()
        Assert-Rejected { Invoke-Case $row } $refusal
        Assert-Check (($service.asked -join '|') -notmatch 'SETUP.*service start') "$($row.id) started the service before it judged Setup."
    }
}

# Only a row that asks for it starts the service of a kept store.
& {
    $service = @{ running = $false }
    $fixtureInstall = 'c' * 32
    $place = New-Layout 'C:\fixture\row' 'C:\fixture\row\program'
    # Any existing file stands for the installed CLI, which is never run here.
    function Get-CliPath { $PSCommandPath }
    function Get-LocalPath([string]$Path) { $Path }
    function Test-Path { $true }
    function Assert-InnoSignature { }
    function Read-SlotInstallation { @{ install_id = $fixtureInstall; version = '1.9.204'; program = $place.program; descriptor = @{ locations = $place } } }
    function Invoke-Public([string]$Name, [string]$Cli, [string[]]$Words) {
        switch ($Words -join ' ') {
            'service start' { $service.running = $true; @{} }
            'version' { @{ version = '1.9.204'; installation = @{ state = 'complete'; pair = 'exact'; install_id = $fixtureInstall } } }
            'doctor' { @{ storage = @{ state = 'available'; inventory = @{ locations = @(
                foreach ($key in 'program', 'data', 'state', 'cache', 'logs') { @{ kind = $key; path = $place[$key] } }) } } } }
            'service status' { @{ service = @{ health = if ($service.running) { @{ version = '1.9.204'; instance = 'i'; build = 'b' } } } } }
        }
    }
    $app = 'app'; $pointer = 'pointer'
    foreach ($kept in $false, $true) {
        Assert-Rejected { Read-Installation 'row' $place 'inno' '1.9.204' -RetainedStorage:$kept } 'service health'
        Assert-Check (!$service.running) 'The check itself must not start a service that it was not asked to start.'
    }
    Read-Installation 'row' $place 'inno' '1.9.204' -RetainedStorage -Start | Out-Null
    Assert-Check $service.running 'The kept store was read without starting its service.'
}
Write-Host "$checks keep-data harness checks passed."
