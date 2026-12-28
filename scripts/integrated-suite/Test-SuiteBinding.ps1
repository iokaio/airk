# SPDX-License-Identifier: Apache-2.0
# Pure admission controls. No installed executable or account pointer is opened.
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'SuiteBinding.ps1')
function Refuses([scriptblock]$Probe, [string]$Code) {
    try { & $Probe | Out-Null } catch { if ($_.Exception.Message -notlike "*$Code*") { throw }; return }
    throw "Expected $Code"
}
$id = 'a' * 32
$local = Join-Path ([IO.Path]::GetTempPath()) 'fictional-local'
$fixture = Join-Path $local 'test-install/program'
$cli = Join-Path $fixture 'bin/airk.exe'
$pointer = @{schema='airk-install-pointer/1'; install_id=$id; record='install-record.json'; program=$fixture}
if ((Get-DisposableProgram $cli $id $pointer $local) -ne $fixture) { throw 'Incorrect fixture program' }
Refuses { Get-DisposableProgram $cli ('b' * 32) $pointer $local } 'disposable_install_pointer_mismatch'
Refuses { Get-DisposableProgram (Join-Path $local 'another/airk.exe') $id $pointer $local } 'disposable_install_pointer_mismatch'
$pointer.program = Join-Path $local 'AIRK Service/program'
Refuses { Get-DisposableProgram (Join-Path $pointer.program 'bin/airk.exe') $id $pointer $local } 'disposable_install_pointer_mismatch'

# The commands and storage folders of each kind of build, written out by hand.
$contracts = @(
    @{ version='1.9.15'; words='version --output json'; below='' }
    @{ version='1.9.201'; words='version --output json'; below="trim/$id/" }
    @{ version='1.9.202'; words='version --json'; below="trim/$id/state-3/" }
    @{ version='1.10.0'; words='version --json'; below="trim/$id/state-3/" }
)
foreach ($case in $contracts) {
    if ((Get-VersionWords $case.version) -join ' ' -cne $case.words) { throw "Wrong version command for $($case.version)" }
    $folders = Get-StorageFolders $case.version $id
    foreach ($pair in @(@('data','data/indexes'),@('state','state/service'),@('cache','cache/service'),@('logs','logs/service'))) {
        if ($folders[$pair[0]] -cne ($case.below + $pair[1])) { throw "Wrong $($pair[0]) folder for $($case.version): $($folders[$pair[0]])" }
    }
    if ($folders.Count -ne 4) { throw "Unexpected folders for $($case.version)" }
}
Refuses { Test-PublicCli '' } 'airk_version_unreadable'
if ((Get-PublicName @('index','status','--in','x')) -cne 'index status' -or (Get-PublicName @('search','index status')) -cne 'search') { throw 'Wrong command name' }
$line = '{"schema":"airk.cli/1","ok":true,"command":"version","data":{"version":"1.10.0"}}' + "`r`n"
if ((Read-PublicReply 'version' $line '' 0).version -cne '1.10.0') { throw 'A public reply lost its data' }
Refuses { Read-PublicReply 'version' $line 'warning' 0 } 'cli_reply_stderr'
Refuses { Read-PublicReply 'version' ($line + $line) '' 0 } 'cli_reply_lines'
Refuses { Read-PublicReply 'version' $line '' 6 } 'cli_reply_exit'
Refuses { Read-PublicReply 'search' $line '' 0 } 'cli_reply_schema'
Refuses { Read-PublicReply '' $line '' 0 } 'cli_reply_schema'
Refuses { Read-PublicReply 'version' '{"status":"service_status"}' '' 0 } 'cli_reply_schema'
foreach ($data in '', ',"data":null', ',"data":{}', ',"data":[]', ',"data":"text"') {
    Refuses { Read-PublicReply 'version' ('{"schema":"airk.cli/1","ok":true,"command":"version"' + $data + '}') '' 0 } 'cli_reply_data'
}
# A success that also reports an error is no success, also when that error is null.
foreach ($contradiction in '{"code":"internal","retryable":false,"message":"no"}', 'null') {
    Refuses { Read-PublicReply 'version' $line.Trim().Replace('}}', '},"error":' + $contradiction + '}') '' 0 } 'cli_reply_contradiction'
}
$refused = '{"schema":"airk.cli/1","ok":false,"command":"search","error":{"code":"scope_required","retryable":false,"message":"Name a folder."}}'
$wanted = @{ code='scope_required'; exit=1; retryable=$false }
if ((Read-PublicReply 'search' $refused '' 1 $wanted).code -cne 'scope_required') { throw 'An expected refusal lost its code' }
Refuses { Read-PublicReply 'search' $refused '' 1 } 'cli_reply_failed: exit 1, scope_required'
Refuses { Read-PublicReply 'search' $refused '' 8 $wanted } 'cli_reply_refusal'
Refuses { Read-PublicReply 'search' $refused.Replace('"retryable":false','"retryable":true') '' 1 $wanted } 'cli_reply_refusal'
Refuses { Read-PublicReply 'search' $refused.Replace('"retryable":false','"retryable":"false"') '' 1 $wanted } 'cli_reply_refusal'
Refuses { Read-PublicReply 'search' $refused.Replace('"retryable":false,','') '' 1 $wanted } 'cli_reply_refusal'
Refuses { Read-PublicReply 'search' $refused.Replace('scope_required','scope_name_unknown') '' 1 $wanted } 'cli_reply_refusal'
Refuses { Read-PublicReply 'search' $refused 'warning' 1 $wanted } 'cli_reply_stderr'
Refuses { Read-PublicReply 'folder list' $refused '' 1 $wanted } 'cli_reply_schema'
Refuses { Read-PublicReply 'search' $refused '' 0 $wanted } 'cli_reply_exit'
Refuses { Read-PublicReply 'version' $line '' 0 $wanted } 'cli_reply_unexpected'
Refuses { Read-PublicReply 'search' $refused '' 1 @{ code='scope_required' } } 'cli_reply_expectation'
Write-Host 'Public reply controls passed.'

# The forced-exit probe stops a process on the word of this one reply.
$healthy = '{"schema":"airk.cli/1","ok":true,"command":"service status","data":{"service":{"state":"running","health":{"instance":"i"}}}}'
if ((Read-ServiceHealth $healthy '' 0).instance -cne 'i') { throw 'A service status lost its health' }
foreach ($case in @(
    @{ out=$healthy.Replace('{"service":{"state":"running","health":{"instance":"i"}}}','{}'); code='cli_reply_data' }
    @{ out=$healthy.Replace('{"instance":"i"}','{}'); code='service_health_missing' }
    @{ out=$healthy.Replace(',"health":{"instance":"i"}',''); code='service_health_missing' }
    @{ out=$healthy.Replace('"ok":true','"ok":true,"error":{"code":"service_unavailable"}'); code='cli_reply_contradiction' }
    @{ out=$healthy.Replace('"ok":true','"ok":false,"error":{"code":"service_unavailable"}'); code='cli_reply_exit' }
    @{ out=$healthy.Replace('"ok":true,',''); code='cli_reply_schema' }
    @{ out=$healthy.Replace('service status','service stop'); code='cli_reply_schema' }
    @{ out=$healthy; err='warning'; code='cli_reply_stderr' }
    @{ out=$healthy; exit=3; code='cli_reply_exit' }
)) { Refuses { Read-ServiceHealth $case.out ([string]$case.err) ([int]$case.exit) } $case.code }
$probeText = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'installed-probe.ps1'))
if ($probeText -notmatch 'Read-ServiceHealth' -or $probeText -match 'status\.data') { throw 'The forced-exit probe must read the health through the shared check.' }
Write-Host 'Service health controls passed (9 cases).'

$version = @{installation=@{pair='exact';install_id=$id}}
Assert-DisposableVersion $version $id
Refuses { Assert-DisposableVersion $version ('c' * 32) } 'disposable_install_id_mismatch'
foreach ($name in 'Integrated','KeepData') {
    $params = (Get-Command (Join-Path $PSScriptRoot "Invoke-${name}Suite.ps1")).Parameters
    foreach ($key in 'Airk','DisposableInstallId') {
        if (!$params[$key].Attributes.Mandatory) { throw "Missing mandatory $key in $name" }
    }
}
$extension = Join-Path $PSScriptRoot 'Invoke-ExtensionSuite.ps1'
$vsix = @{ Vsix='unused.vsix'; VsixSha256=('a' * 64) }
foreach ($case in 'views','investigation','service','removal','map-change','upgrade') {
    Refuses { & $extension @vsix -Case $case -WhatIf } 'extension_suite_input_required'
}
foreach ($case in 'setup','update','review') {
    & $extension @vsix -Case $case -WhatIf
}
Write-Host 'Disposable binding controls passed.'

Assert-CpuProcessBinding 'fixture' 23
Refuses { Assert-CpuProcessBinding 'fixture' $null } 'installed_process_binding_missing'
Refuses { Assert-CpuProcessBinding '' 23 } 'installed_process_binding_missing'
$cpu = @('1.8-modules','1.9-runtime-self-test' | ForEach-Object { @{id=$_; verdict='PASS'} })
Assert-SelectedCpuResults $cpu
foreach ($row in $cpu) {
    $row.verdict = 'SKIPPED'
    Refuses { Assert-SelectedCpuResults $cpu } "selected_cpu_case_missing: $($row.id)"
    $row.verdict = 'PASS'
}
Refuses { Assert-SelectedCpuResults @(@{id='1.5-health';verdict='PASS'}) } 'selected_cpu_case_missing'

$seedRoot = Split-Path $fixture
foreach ($case in $contracts) {
    $layout = @{ version=$case.version; install_id=$id; locations=@{ program=$fixture } }
    foreach ($pair in @(@('data','data/indexes'),@('state','state/service'),@('cache','cache/service'),@('logs','logs/service'))) {
        $layout.locations[$pair[0]] = Join-Path $seedRoot ($case.below + $pair[1])
    }
    Assert-DisposableLocations $layout $fixture $id
    $own = $layout.locations.state
    foreach ($other in 'state/other', "trim/$('b' * 32)/state-3/state/service", '../AIRK Service/state/service') {
        $layout.locations.state = Join-Path $seedRoot $other
        Refuses { Assert-DisposableLocations $layout $fixture $id } 'disposable_layout_mismatch'
    }
    $layout.locations.state = $own
    foreach ($other in $contracts | Where-Object below -cne $case.below) {
        $layout.version = $other.version
        Refuses { Assert-DisposableLocations $layout $fixture $id } 'disposable_layout_mismatch'
    }
}

function Import-SuiteFunctions([string[]]$Names) {
    $runner = Join-Path $PSScriptRoot 'Invoke-IntegratedSuite.ps1'
    $syntax = [Management.Automation.Language.Parser]::ParseFile($runner, [ref]$null, [ref]$null)
    $found = @($syntax.EndBlock.Statements | Where-Object { $_.Name -in $Names })
    if ($found.Count -ne $Names.Count) { throw "The suite no longer defines every tested function: $Names" }
    [scriptblock]::Create(($found | ForEach-Object { $_.Extent.Text }) -join [Environment]::NewLine)
}

function Public-Reply([string]$Command, $Data) {
    @{ schema='airk.cli/1'; ok=$true; command=$Command; data=$Data } | ConvertTo-Json -Depth 20 -Compress
}

function Public-Error([string]$Command, [string]$Code, [bool]$Retryable) {
    @{ schema='airk.cli/1'; ok=$false; command=$Command; error=@{ code=$Code; retryable=$Retryable; message='Recorded.' } } |
        ConvertTo-Json -Depth 20 -Compress
}

# Exercise the fixture's life in the catalog without running the installed-suite script body.
# Each queued reply answers one command, and a check that fails gives a FAIL step as in the suite.
& {
    . (Import-SuiteFunctions @('Remove-SmokeSet','Read-SmokeGroups','Read-ChangeReceipt','Apply-Review','Air','Assert-Exit','Require','New-Step',
        'Record-Conditional','Skip-Step','Remove-SmokeFolder','Find-Folder','Check-DoctorStorage','Check-Inventory','Get-StoragePath','Use-SmokeFolder',
        'Review-NewFolder','Add-ReviewedFolder','Contains-Path'))
    $whatIf = $false
    $cli = 'airk'
    $empty = 'unindexed'
    $repo = 'C:\source'
    $temp = 'C:\private'
    $smoke = 'C:\private\airk-smoke'
    $smokeName = 'run-folder'
    $smokeSetName = 'run-owned'
    $receipts = [Collections.Generic.List[object]]::new()
    $commands = [Collections.Generic.List[string]]::new()
    $replies = [Collections.Generic.Queue[object]]::new()
    $waits = [Collections.Generic.List[string]]::new()
    function Record-Step($step, $verdict, $reason) { $receipts.Add(@{ id=$step.id; verdict=$verdict; reason=$reason }) }
    function Need-Pass($step) { if ($step.verdict -ne 'PASS') { throw "$($step.id) did not pass: $($step.reason)" } }
    function Observe($id, $command, $action) { @{ id=$id; verdict='PASS' } }
    function Assert-AirkOutputPathObservation { }
    function Wait-Index { }
    function Wait-RetiredSmokeIndex($folder, $receipt, $control, $prefix) { $waits.Add("$folder $($receipt.catalog_revision) $control") }
    function Run-Native($id, $exe, $words, $directory, $validate) {
        $commands.Add("$id $($words -join ' ')")
        $reply = $replies.Dequeue()
        try { @{ id=$id; verdict='PASS'; data=(& $validate @{ exit_code=$reply.exit; stdout=$reply.stdout; stderr='' }) } }
        catch { @{ id=$id; verdict='FAIL'; reason=$_.Exception.Message } }
    }
    function Answer([string]$command, $data) { $replies.Enqueue(@{ exit=0; stdout=(Public-Reply $command $data) }) }
    function Fail([string]$command, [string]$code, [int]$exit, [bool]$retryable) {
        $replies.Enqueue(@{ exit=$exit; stdout=(Public-Error $command $code $retryable) })
    }
    function Groups([object[]]$groups) { Answer 'group list' @{ catalog_revision=7; groups=$groups } }
    function Folders([object[]]$folders) { Answer 'folder list' @{ catalog_revision=7; folders=@($folders | ForEach-Object { @{ index=$_ } }) } }
    function Clear-Record {
        if ($replies.Count) { throw "$($replies.Count) recorded replies were not read after $($commands -join '|')" }
        $receipts.Clear(); $commands.Clear(); $waits.Clear()
    }

    $group = 'prj_' + 'a' * 32
    $owned = @{ group=@{ id=$group; name='run-owned' }; members=@(@{ project_id=$group; index_id='idx' }) }
    $sameName = @{ group=@{ id=('prj_' + 'c' * 32); name='run-owned' }; members=@() }
    $review = @{ verdict='PASS'; data=@{ request_id='req_0'; preview=@{ request_digest='made'; next_revision=7
        operation=@{ operation='create_group'; id=$group; name='run-owned' } } } }
    $create = @('group','create','run-owned','--member','idx')
    $made = @{ request_digest='made'; catalog_revision=7 }
    $applied = @{ verdict='PASS'; data=@{ request_id='req_0'; receipt=$made } }
    $uncertain = @{ verdict='FAIL' }
    $removal = @{ request_id='req_1'; confirm='run-owned'; preview=@{
        request_digest='digest'; next_revision=8; operation=@{ operation='delete_project'; id=$group } } }
    $deleted = @{ request_id='req_1'; receipt=@{ request_digest='digest'; catalog_revision=8 } }

    # The receipt owns the ID. A group of the same name without it is never touched.
    Groups @($owned, $sameName); Answer 'group remove' $removal; Answer 'group remove' $deleted; Groups @($sameName)
    Remove-SmokeSet $applied $review $create @('idx') 'cleanup'
    $expected = @('cleanup-find group list --json', "cleanup-preview group remove $group --preview --json",
        "cleanup-delete group remove $group --apply req_1 --confirm run-owned --json", 'cleanup-verify group list --json') -join '|'
    if (($commands -join '|') -cne $expected -or $receipts.Count) { throw "Unexpected cleanup: $($commands -join '|')" }
    Clear-Record

    # A refused create left no receipt. Its preview and an equal name remove nothing.
    foreach ($attempt in 'refused', 'absent') {
        Answer 'doctor' @{ request=@{ receipt=$null } }
        Remove-SmokeSet $(if ($attempt -eq 'refused') { $uncertain }) $review $create @('idx') 'cleanup'
        if (($commands -join '|') -cne 'cleanup-receipt doctor --request req_0 --json' -or $receipts.Count -ne 1 -or
            $receipts[0].verdict -cne 'NOT_APPLICABLE' -or $receipts[0].reason -notlike '*no receipt for request req_0*') { throw 'A refused create must leave one conditional receipt.' }
        Clear-Record
    }

    # An uncertain create reads the receipt of its exact request, then removes that ID. So does an uncertain delete.
    Answer 'doctor' @{ request=@{ receipt=$made } }
    Groups @($owned); Answer 'group remove' $removal; Fail 'group remove' 'change_pending' 6 $true
    Answer 'doctor' @{ request=@{ receipt=$deleted.receipt } }; Groups @()
    Remove-SmokeSet $uncertain $review $create @('idx') 'cleanup'
    if ($commands[0] -cne 'cleanup-receipt doctor --request req_0 --json' -or
        $commands[4] -cne 'cleanup-delete-receipt doctor --request req_1 --json') { throw "Unexpected recovery: $($commands -join '|')" }
    Clear-Record

    # An accepted change that still waits is finished by its own command and request, then removed.
    Answer 'doctor' @{ request=@{ receipt=$null; fence=@{ stage='applying' } } }; Answer 'group create' @{ request_id='req_0'; receipt=$made }
    Groups @($owned); Answer 'group remove' $removal; Answer 'group remove' $deleted; Groups @()
    Remove-SmokeSet $uncertain $review $create @('idx') 'cleanup'
    if ($commands[1] -cne 'cleanup-receipt-finish group create run-owned --member idx --apply req_0 --json') { throw "Unexpected finish: $($commands -join '|')" }
    Clear-Record
    Answer 'doctor' @{ request=@{ receipt=$null; fence=@{ stage='applying' } } }; Fail 'group create' 'change_pending' 6 $true
    Refuses { Remove-SmokeSet $uncertain $review $create @('idx') 'cleanup' } 'cleanup-receipt-finish did not pass'
    if ($commands.Count -ne 2) { throw 'An unfinished change must remove nothing.' }
    Clear-Record

    foreach ($case in @(
        @{ answer=@{ request=@{ receipt=@{ request_digest='other' } } }; text='belongs to another request' }
        @{ answer=@{ request=$null }; text='did not answer for the exact request' }
    )) {
        Answer 'doctor' $case.answer
        Refuses { Remove-SmokeSet $uncertain $review $create @('idx') 'cleanup' } $case.text
        if ($commands.Count -ne 1) { throw 'An unproven result must remove nothing.' }
        Clear-Record
    }
    Groups @($sameName)
    Refuses { Remove-SmokeSet $applied $review $create @('idx') 'cleanup' } 'missing or has another name'
    Groups @(@{ group=$owned.group; members=@(@{ project_id=$group; index_id='someone-else' }) })
    Refuses { Remove-SmokeSet $applied $review $create @('idx') 'cleanup' } 'unexpected members'
    Groups @($owned); Answer 'group remove' @{ request_id='req_1'; confirm='another'; preview=$removal.preview }
    Refuses { Remove-SmokeSet $applied $review $create @('idx') 'cleanup' } 'does not remove the run-owned group'
    Groups @($owned); Answer 'group remove' $removal; Answer 'group remove' @{ request_id='req_1'; receipt=@{ request_digest='other'; catalog_revision=8 } }
    Answer 'doctor' @{ request=@{ receipt=$null } }
    Refuses { Remove-SmokeSet $applied $review $create @('idx') 'cleanup' } 'did not remove the run-owned group'
    Groups @($owned); Answer 'group remove' $removal; Answer 'group remove' $deleted; Groups @($owned)
    Refuses { Remove-SmokeSet $applied $review $create @('idx') 'cleanup' } 'still exists'
    Groups @(@{ group=@{ name='run-owned' }; members=@() })
    Refuses { Remove-SmokeSet $applied $review $create @('idx') 'cleanup' } 'smoke_set_catalog_incomplete'
    Answer 'group list' @{ catalog_revision=7 }
    Refuses { Remove-SmokeSet $applied $review $create @('idx') 'cleanup' } 'smoke_set_catalog_incomplete'
    Clear-Record
    Write-Host 'Smoke-set cleanup controls passed (15 cases).'

    # The fixture folder: its own setup receipt names what is removed.
    $folder = 'idx_' + 'd' * 32
    $row = @{ id=$folder; name=$smokeName; source_import='complete'; backing=@{ root="\\?\$smoke" } }
    $draftReply = @{ request_id='req_5'; request_digest='setup'; draft=@{ request=@{ setup_watch=$true
        registration=@{ root="\\?\$smoke"; data_root='C:\store\x' } } } }
    $setupReceipt = @{ request_digest='setup'; index_id=$folder; stage='ready'; request=@{ name=$smokeName } }
    $doctor = @{ storage=@{ state='available'; inventory=@{ locations=@('program','data','state','cache','logs' | ForEach-Object { @{ kind=$_; path="C:\store\$_" } }) } } }
    $retire = @{ request_id='req_6'; confirm=$smokeName; preview=@{ request_digest='gone'; next_revision=9; operation=@{ operation='retire_index'; id=$folder } } }
    $gone = @{ request_id='req_6'; receipt=@{ request_digest='gone'; catalog_revision=9 } }
    $drop = @{ request_id='req_7'; confirm=$smokeName; preview=@{ request_digest='drop'; next_revision=10
        operation=@{ operation='purge_index'; id=$folder }; retained_index=@(@{ data_root='C:\store\data\x'; collection='x'; files=1; bytes=1; complete=$true }) } }
    $dropped = @{ request_id='req_7'; receipt=@{ request_digest='drop'; catalog_revision=10 } }
    function Retirement-Replies { Folders @($row); Answer 'doctor' $doctor; Answer 'folder remove' $retire; Answer 'folder remove' $gone }
    function Removal-Replies { Retirement-Replies; Answer 'index purge' $drop; Answer 'index purge' $dropped }

    Folders @(); Groups @(); Answer 'folder add' $draftReply; Answer 'folder add' @{ request_id='req_5'; receipt=$setupReceipt }; Removal-Replies
    $used = [Collections.Generic.List[string]]::new()
    Use-SmokeFolder '4.7' { param($smokeId) $used.Add($smokeId) }
    if (($used -join '|') -cne $folder -or ($waits -join '|') -cne "$folder 10 C:\store\state") { throw 'The fixture folder was not used and removed by its receipt.' }
    Clear-Record

    # A failing use still removes the folder. An uncertain setup is settled by its exact request.
    Folders @(); Groups @(); Answer 'folder add' $draftReply; Answer 'folder add' @{ request_id='req_5'; receipt=$setupReceipt }; Removal-Replies
    Refuses { Use-SmokeFolder '4.7' { throw 'the use failed' } } 'the use failed'
    if ($waits.Count -ne 1) { throw 'A failing use left its folder.' }
    Clear-Record
    Folders @(); Groups @(); Answer 'folder add' $draftReply; Fail 'folder add' 'change_pending' 6 $true
    Answer 'doctor' @{ request=@{ receipt=$setupReceipt } }; Removal-Replies
    Refuses { Use-SmokeFolder '4.7' { throw 'the use must not start' } } '4.7-setup-apply did not pass'
    if ($waits.Count -ne 1) { throw 'An uncertain setup left its folder.' }
    Clear-Record
    # A setup that was accepted and still waits is finished before it is removed.
    $reserved = $setupReceipt.Clone(); $reserved.stage = 'reserved'
    Folders @(); Groups @(); Answer 'folder add' $draftReply; Fail 'folder add' 'change_pending' 6 $true
    Answer 'doctor' @{ request=@{ receipt=$reserved } }; Answer 'folder add' @{ request_id='req_5'; receipt=$setupReceipt }; Removal-Replies
    Refuses { Use-SmokeFolder '4.7' { throw 'the use must not start' } } '4.7-setup-apply did not pass'
    if ($waits.Count -ne 1 -or $commands[5] -cne "4.7-setup-receipt-finish folder add $smoke --name $smokeName --apply req_5 --json") { throw "Unexpected setup recovery: $($commands -join '|')" }
    Clear-Record
    Folders @(); Groups @(); Answer 'folder add' $draftReply; Fail 'folder add' 'index_setup_already_registered' 1 $false
    Answer 'doctor' @{ request=@{ receipt=$null } }
    Refuses { Use-SmokeFolder '4.7' { throw 'the use must not start' } } '4.7-setup-apply did not pass'
    if ($waits.Count -or $receipts[0].verdict -cne 'NOT_APPLICABLE') { throw 'A refused setup must remove nothing.' }
    Clear-Record

    # A name or place that exists before the run stops it before anything is created.
    foreach ($taken in @{ id='idx_x'; name='RUN-FOLDER'; backing=@{ root='C:\other' } },
        @{ id='idx_x'; name='other'; backing=@{ root='\\?\c:\private\AIRK-smoke\' } }) {
        Folders @($taken)
        Refuses { Use-SmokeFolder '4.7' { } } 'already uses the fixture name or place'
        if ($commands.Count -ne 1) { throw 'A taken name must stop the run at once.' }
        Clear-Record
    }
    Folders @(); Groups @($sameName)
    Refuses { Use-SmokeFolder '4.7' { } } 'group already uses the fixture name'
    if ($commands.Count -ne 2) { throw 'A taken group name must stop the run at once.' }
    Clear-Record

    # The receipt's ID must still be the folder of this run.
    Folders @(@{ id=('idx_' + 'e' * 32); name=$smokeName; source_import='complete'; backing=@{ root=$smoke } })
    Refuses { Remove-SmokeFolder '4.7' @{ verdict='PASS'; data=@{ receipt=$setupReceipt } } @{ data=$draftReply } @('folder','add') } 'missing or has another name or root'
    Clear-Record
    Write-Host 'Fixture folder controls passed (9 cases).'
}

# Exercise retirement against recorded catalog shapes without starting an install.
& {
    . (Import-SuiteFunctions @('Wait-RetiredSmokeIndex','Read-Json','Assert-Exit','Require'))
    $whatIf = $false
    $cli = 'airk'
    $empty = 'unindexed'
    $scratch = 'private'
    $pollSeconds = 0
    $indexId = 'idx_' + 'a' * 32
    $other = @{kind='index'; value=@{id=('idx_' + 'b' * 32); tombstone=$false}}
    $foreign = @{kind='index'; value=@{id=('idx_' + 'c' * 32); tombstone=$true}}
    $tombstone = @{kind='index'; value=@{id=$indexId; tombstone=$true}}
    $purging = @{kind='index'; value=@{id=$indexId; tombstone=$true; index_data='purging'}}
    $retained = @{kind='index'; value=@{id=$indexId; tombstone=$true; index_data='retained'}}
    $active = @{kind='index'; value=@{id=$indexId; tombstone=$false}}
    $retirement = @{key=@{namespace='n'}; catalog_revision=12}
    $pages = [Collections.Generic.Queue[object]]::new()
    $asked = [Collections.Generic.List[string]]::new()
    $settled = [Collections.Generic.List[object]]::new()

    function Save-Text($path, $text, $root) {
        $method = $text | ConvertFrom-Json -AsHashtable
        $request = $method.catalog_page.request
        if ($method.Count -ne 1 -or $request.kind -cne 'indexes' -or $request.limit -ne 32) { throw "Unexpected request $text" }
        $asked.Add("$($request.expected_catalog_revision)/$($request.after.id)")
    }
    function Catalog-At([object[]]$items, [int]$revision = 12, [string]$namespace = 'n', $next = $null) {
        @{status='catalog_page'; page=@{ namespace=$namespace; revision=$revision; items=$items; continuation=$next }}
    }
    function Run-Native($id, $exe, $words, $directory, $validate, $seconds) {
        $file = Join-Path 'private' ('4.7-retired-index-page-{0}.json' -f $id.Substring($id.Length - 4))
        if ($id -notlike '4.7-retirement-poll-*' -or $seconds -gt 120 -or
            ($words -join ' ') -cne "service rpc --runtime-dir C:\store\state --request-file $file --output json") {
            throw "Unexpected retirement observation $id $words"
        }
        $data = & $validate @{exit_code=0; stdout=($pages.Dequeue() | ConvertTo-Json -Depth 10 -Compress)}
        @{verdict='PASS'; data=$data}
    }
    function Observe($id, $command, $check) {
        if ($id -cne '4.7-retired') { throw "Unexpected retirement verdict $id" }
        $settled.Add((& $check))
        @{verdict='PASS'}
    }
    function Need-Pass($step) { if ($step.verdict -ne 'PASS') { throw 'Retirement observation failed' } }
    function Wait-Fixture { $asked.Clear(); Wait-RetiredSmokeIndex $indexId $retirement 'C:\store\state' }

    # Another folder's tombstone says nothing about this one.
    $pages.Enqueue((Catalog-At @($other, $foreign)))
    Wait-Fixture
    $pages.Enqueue((Catalog-At @($other, $purging)))
    $pages.Enqueue((Catalog-At @($other, $tombstone)))
    Wait-Fixture
    if ($settled.Count -ne 2 -or $settled[0].polls -ne 1 -or $settled[1].polls -ne 2 -or
        $settled[1].index_id -ne $indexId -or $settled[1].catalog_revision -ne 12 -or $pages.Count) {
        throw 'The settled retirement must prove that nothing is stored of the exact index after fully reading the catalog.'
    }

    # A catalog of 40 folders needs two pages of one revision. The fixture can be on the last one.
    $many = @(1..40 | ForEach-Object { @{kind='index'; value=@{id=('idx_{0:x32}' -f $_); tombstone=$false}} })
    $cursor = @{ id=$many[31].value.id }
    function Two-Pages([object[]]$last, [int]$revision = 12) {
        $pages.Enqueue((Catalog-At $many[0..31] 12 'n' $cursor))
        $pages.Enqueue((Catalog-At ($many[32..39] + $last) $revision))
    }
    Two-Pages @()
    Wait-Fixture
    if (($asked -join '|') -cne "/|12/$($cursor.id)" -or $settled[2].definitions -ne 40) { throw "Wrong catalog walk: $($asked -join '|')" }
    Two-Pages @($active)
    Refuses { Wait-Fixture } 'fixture index is still active'
    Two-Pages @($purging); Two-Pages @()
    Wait-Fixture
    if ($settled[3].polls -ne 4) { throw 'A purge that still runs on the last page is not a settled retirement.' }
    Two-Pages @() 13
    Refuses { Wait-Fixture } 'belong to different revisions'
    # A catalog change between two pages starts the walk again.
    $pages.Enqueue((Catalog-At $many[0..31] 12 'n' $cursor))
    $pages.Enqueue(@{ status='failure'; code='catalog_revision_changed' })
    $pages.Enqueue((Catalog-At @($other) 13))
    Wait-Fixture
    if (($asked -join '|') -cne "/|12/$($cursor.id)|/" -or $settled[4].catalog_revision -ne 13) { throw 'A changed catalog must be read again from its first page.' }

    $pages.Enqueue((Catalog-At @($other, $active)))
    Refuses { Wait-Fixture } 'fixture index is still active'
    $pages.Enqueue((Catalog-At @($other, $retained)))
    Refuses { Wait-Fixture } 'purge left the stored index'
    $pages.Enqueue((Catalog-At @($other, $other)))
    Refuses { Wait-Fixture } 'each index definition once'
    $pages.Enqueue((Catalog-At @($other) 11))
    Refuses { Wait-Fixture } 'does not include the applied fixture retirement'
    $pages.Enqueue((Catalog-At @($other) 12 'other'))
    Refuses { Wait-Fixture } 'does not include the applied fixture retirement'
    $pages.Enqueue((Catalog-At @() 12 'n' $cursor))
    Refuses { Wait-Fixture } 'empty catalog page names a next page'
    foreach ($partial in @{ status='catalog_page'; page=@{ namespace='n'; revision=12; continuation=$null } },
        @{ status='catalog_page'; page=@{ namespace='n'; revision=12; items=@() } }, @{ status='failure'; code='catalog_revision_changed' }) {
        $pages.Enqueue($partial)
        Refuses { Wait-Fixture } 'Expected one page of the index roster'
    }
    if ($settled.Count -ne 5 -or $pages.Count) { throw 'Unproven absence cannot settle retirement.' }
    Write-Host 'Smoke-index retirement controls passed (16 cases).'
}

# The synthetic workbook and the read of one of its cells.
& {
    . (Import-SuiteFunctions @('Save-SmokeWorkbook','Assert-SmokeCell','Require'))
    $smokeCell = '240 requests a minute'
    $utf8 = [Text.UTF8Encoding]::new($false)
    $temp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
    function Assert-AirkOutputPathObservation { }
    function Assert-AirkCreatedOutput { }
    $book = Join-Path $temp "airk-suite-control-$([guid]::NewGuid().ToString('N')).xlsx"
    try {
        Save-SmokeWorkbook $book
        $archive = [IO.Compression.ZipFile]::OpenRead($book)
        try {
            foreach ($entry in $archive.Entries) {
                $reader = [IO.StreamReader]::new($entry.Open())
                try { $part = [xml]$reader.ReadToEnd() } finally { $reader.Dispose() }
                if ($entry.FullName -ceq 'xl/worksheets/sheet1.xml') { $sheet = $part }
            }
        } finally { $archive.Dispose() }
        $cells = @{}
        foreach ($cell in $sheet.worksheet.sheetData.row.c) { $cells[$cell.r] = $cell.is.t }
        if ($cells.Count -ne 9 -or $cells.B2 -cne $smokeCell -or $cells.B3 -cne '75 requests a minute' -or $cells.C2 -cne 'Gateway') { throw 'The workbook lacks its known cell or its neighbours.' }
    } finally { if (Test-Path -LiteralPath $book) { Remove-Item -LiteralPath $book } }
    function Cell-Reply {
        @{ kind='document'; path='limits.xlsx'; members=@(@{ index_id='idx' }); locations=@(@{ cell='B2'; text=$smokeCell
            header=@{ text='Value'; cell='B1' }; location=@{ WorksheetRow=@{ sheet='Limits'; row=2 } } }) }
    }
    Assert-SmokeCell (Cell-Reply) 'idx'
    foreach ($case in @(
        @{ change={ $args[0].members[0].index_id = 'other' }; text='not the workbook of the fixture folder' }
        @{ change={ $args[0].locations[0].cell = 'B3' }; text='not cell B2' }
        @{ change={ $args[0].locations[0].location.WorksheetRow.sheet = 'Other' }; text='not cell B2' }
        @{ change={ $args[0].locations[0].text = '75 requests a minute' }; text='not cell B2' }
        @{ change={ $args[0].locations = @() }; text='not cell B2' }
        @{ change={ $args[0].locations += @{ cell='B3'; text='75 requests a minute' } }; text='not cell B2' }
        @{ change={ $args[0].locations[0].row_text = 'Upload limit' }; text='neighbouring cell' }
    )) {
        $broken = Cell-Reply
        & $case.change $broken
        Refuses { Assert-SmokeCell $broken 'idx' } $case.text
    }
    Write-Host 'Workbook controls passed (9 cases).'
}

# A search that a restart interrupts ends with one of two typed errors, or completes.
& {
    . (Import-SuiteFunctions @('Check-RestartSearchResult','Read-Json','Require'))
    function Ended([int]$exit, [string]$stdout, [string]$stderr = '') { @{ exit_code=$exit; elapsed_ms=10; stdout=$stdout; stderr=$stderr } }
    Check-RestartSearchResult (Ended 0 (Public-Reply 'search' @{ results=@() })) 1
    foreach ($code in 'service_unavailable','service_channel_disconnected') { Check-RestartSearchResult (Ended 3 (Public-Error 'search' $code $true)) 1 }
    Refuses { Check-RestartSearchResult (Ended 1 (Public-Error 'search' 'service_unavailable' $true)) 1 } 'cli_reply_refusal'
    Refuses { Check-RestartSearchResult (Ended 3 (Public-Error 'search' 'service_unavailable' $false)) 1 } 'cli_reply_refusal'
    Refuses { Check-RestartSearchResult (Ended 3 (Public-Error 'search' 'usage' $true)) 1 } 'ended with'
    Refuses { Check-RestartSearchResult (Ended 3 (Public-Error 'read' 'service_unavailable' $true)) 1 } 'cli_reply_schema'
    Refuses { Check-RestartSearchResult (Ended 0 (Public-Reply 'search' @{ total=1 })) 1 } 'no result array'
    Write-Host 'Interrupted-search controls passed (8 cases).'
}

# The no-project section uses either an empty library or the one preapproved reference.
& {
    . (Import-SuiteFunctions @('No-Project','Find-Folder','Require','Test-OperatorSkip'))
    $repo = 'D:\references\munarium'
    $empty = 'C:\fixture\unindexed'
    $Interactive = $WhatIf = $false
    $cases = @{ symbols = @(@{name='one'}, @{name='two'}) }
    function Operator { }
    function Air([string]$Id, [string[]]$Words, [string]$Directory, [scriptblock]$Check, [hashtable]$Refusal) {
        if ($Id -ceq '2.2-library') { & $Check $library }
        if ($Id -ceq '2.2-projects') { & $Check @{ groups = @() } }
    }
    $ref = @{ index = @{ id = 'idx_' + ('1' * 32); name = 'munarium'; source_import = 'complete'; backing = @{ root = $repo } } }
    $library = @{ catalog_revision = 1; folders = @() }
    $Section = @(2)
    $Skip = @()
    No-Project
    $library.folders = @($ref)
    Refuses { No-Project } 'Expected an empty folder list'
    $Section = @(2,3)
    No-Project
    $library.folders = @()
    Refuses { No-Project } 'Expected only the preapproved Munarium folder'
    $Skip = @('3')
    No-Project
    $Skip = @()
    $library.folders = @($ref, $ref)
    Refuses { No-Project } 'Expected only the preapproved Munarium folder'
    $library.folders = @($ref)
    $ref.index.backing.root = 'D:\different'
    Refuses { No-Project } 'does not match the expected root'
    Write-Host 'No-project library controls passed (7 cases).'
}

# A search result counts only with its own current citation and a matching source.
& {
    . (Import-SuiteFunctions @('Require-Search','Assert-SearchCoverage','Assert-CitedText','Require'))
    function New-Search {
        $at = @{ index_id='idx'; source_root_id='src'; path='a.py' }
        @{ scope='folder:munarium'; coverage='complete'; total=@{ kind='exact'; count=1 }
            members=@(@{ index_id='idx'; name='munarium'; revision='r3' })
            results=@(@{ at=$at; path='a.py'; revision='r3'; content_hash='h'; category='code'; hit='text'
                citation=@{ at=$at.Clone(); revision='r3'; content_hash='h'; location=@{ Lines=@{ start=4; end=4 } } } })
            verification=@(@{ at=$at.Clone(); check='matched' }) }
    }
    if (@(Require-Search (New-Search) $false).Count -ne 1) { throw 'A cited result was lost' }
    foreach ($case in @(
        @{ code='bound to the published revision'; change={ $args[0].members[0].revision = 'r4' } }
        @{ code='bound to the published revision'; change={ $args[0].results[0].at = @{ index_id='another'; path='a.py' } } }
        @{ code='no citation of its own place'; change={ $args[0].results[0].Remove('citation') } }
        @{ code='no citation of its own place'; change={ $args[0].results[0].citation.at.path = 'b.py' } }
        @{ code='did not match the cited result'; change={ $args[0].verification[0].check = 'mismatch' } }
        @{ code='did not match the cited result'; change={ $args[0].verification = @() } }
        @{ code='did not match the cited result'; change={ $args[0].verification[0].at.path = 'b.py' } }
        @{ code='whole selection'; change={ $args[0].coverage = 'partial' } }
        @{ code='search result with a citation'; change={ $args[0].results = @() } }
        @{ code='search result with a citation'; change={ $args[0].results[0].hit = 'file'; $args[0].results[0].Remove('citation') } }
        @{ code='claims an exact place'; change={ $args[0].results[0].hit = 'file' } }
    )) {
        $broken = New-Search
        & $case.change $broken
        Refuses { Require-Search $broken $false } $case.code
    }
    Refuses { Require-Search (New-Search) $true } 'absent term returned results'
    # Git tracks 247 files in unsupported formats at this revision of the Munarium fixture.
    $cases = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'munarium-queries.json') -Raw | ConvertFrom-Json -AsHashtable
    $counted = $cases.unsupportedFormatFixture
    if ($cases.unsupportedFormatFiles -ne 247 -or $counted.revision -cne 'e84cb7774099812378bc056d132d2782fa1b9e81' -or
        ($counted.filesByExtension.Values | Measure-Object -Sum).Sum -ne 247) { throw 'The expected coverage gap differs from the counted fixture.' }
    function New-Partial {
        $body = New-Search
        $body.coverage = 'partial'
        $body.coverage_gaps = @(@{files=247;index_id='idx';reason='unsupported_format'})
        $body
    }
    if (@(Require-Search (New-Partial) $false).Count -ne 1) { throw 'A cited result of the counted fixture was lost' }
    foreach ($case in @(
        @{ change={ $args[0].coverage_gaps[0].files = 246 } }
        @{ change={ $args[0].coverage_gaps[0].files = 248 } }
        @{ change={ $args[0].coverage_gaps[0].files = 25 } }
        @{ change={ $args[0].coverage_gaps[0].files = '247' } }
        @{ change={ $args[0].coverage_gaps[0].reason = 'file_too_large' } }
        @{ change={ $args[0].coverage_gaps[0].index_id = 'other' } }
        @{ change={ $args[0].coverage_gaps += @{files=1;index_id='idx';reason='file_too_large'} } }
        @{ change={ $args[0].coverage_gaps += @{files=1;index_id='other';reason='unsupported_format'} } }
        @{ change={ $args[0].coverage_gaps = @() } }
        @{ change={ $args[0].coverage = 'complete' } }
        # A second source is partial instead of Munarium, or the only source is not Munarium.
        @{ change={ $args[0].members += @{index_id='other';name='smoke';revision='r1'}; $args[0].coverage_gaps[0].index_id = 'other' } }
        @{ change={ $args[0].members[0].name = 'smoke' }; code='whole selection' }
    )) {
        $broken = New-Partial
        & $case.change $broken
        Refuses { Require-Search $broken $false } ($case.code ?? 'expected unsupported formats')
    }
    # The cited lines are compared with the file itself.
    $repo = Join-Path ([IO.Path]::GetTempPath()) "airk-suite-control-$([guid]::NewGuid().ToString('N'))"
    [IO.Directory]::CreateDirectory($repo) | Out-Null
    try {
        [IO.File]::WriteAllLines((Join-Path $repo 'a.py'), [string[]]@('one','two','three','the needle','five'))
        $found = (New-Search).results
        Assert-CitedText $found 'a.py' 'needle'
        Refuses { Assert-CitedText $found 'b.py' 'needle' } 'Expected cited source'
        Refuses { Assert-CitedText $found 'a.py' 'five' } 'covers a line'
        $found[0].citation.location.Lines = @{ start=4; end=9 }
        Refuses { Assert-CitedText $found 'a.py' 'needle' } 'covers a line'
        $found[0].citation.location = @{ Page=@{ number=1 } }
        Refuses { Assert-CitedText $found 'a.py' 'needle' } 'covers a line'
    } finally { Remove-Item -LiteralPath $repo -Recurse }
    Write-Host 'Search evidence controls passed (32 cases).'
}

# The reference searches must cite the expected file and its text. The places below are written by hand.
& {
    . (Import-SuiteFunctions @('Search-Cases','Air','Assert-Exit','Read-Json','Require-Search','Assert-SearchCoverage','Assert-CitedText','Require'))
    $whatIf = $false
    $cli = 'airk'
    $empty = 'unindexed'
    $searchDeadlineSeconds = 120
    $cases = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'munarium-queries.json') -Raw | ConvertFrom-Json -AsHashtable
    $pin = 'server/tools/matrix_pin.py'
    $document = 'server/docs/design/matrix-switch-receipts.md'
    $steps = [ordered]@{}
    $searches = @{}
    function Comparable-Read($id, $words, $check, $seconds) { Air $id $words $repo $check $seconds }
    function Run-Native($id, $exe, $words, $directory, $validate) {
        $searches[$id] = $words -join '|'
        $step = @{ id=$id; verdict='PASS'; reason='' }
        $stdout = Public-Reply 'search' (Search-Body $places[$id.Substring(4)])
        try { & $validate @{ exit_code=0; stdout=$stdout; stderr='' } | Out-Null } catch { $step.verdict = 'FAIL'; $step.reason = $_.Exception.Message }
        $steps[$id] = $step
        $step
    }
    function Search-Body([object[]]$Cited) {
        $rows = @(foreach ($place in $Cited) {
            $at = @{ index_id='idx'; path=$place.path }
            @{ at=$at; path=$place.path; revision='r3'; content_hash='h'; hit='text'
                citation=@{ at=$at; revision='r3'; content_hash='h'; location=@{ Lines=@{ start=$place.line; end=$place.line } } } }
        })
        @{ coverage='partial'; coverage_gaps=@(@{ files=247; index_id='idx'; reason='unsupported_format' })
            members=@(@{ index_id='idx'; name='munarium'; revision='r3' }); total=@{ kind='exact'; count=$rows.Count }; results=$rows
            verification=@($rows | ForEach-Object { @{ at=$_.at; check='matched' } }) }
    }
    $repo = Join-Path ([IO.Path]::GetTempPath()) "airk-suite-control-$([guid]::NewGuid().ToString('N'))"
    try {
        foreach ($path in $pin, $document) { [IO.Directory]::CreateDirectory((Split-Path (Join-Path $repo $path))) | Out-Null }
        $lines = [string[]]@('') * 70
        $lines[61] = 'def pin_matrix_root(environment):'
        $lines[63] = '    chosen = environment.get("MUNARIUM_MATRIX_PIN_ROOT")'
        $lines[67] = '    # A configured root that is not a Matrix checkout fails; it never falls back.'
        [IO.File]::WriteAllLines((Join-Path $repo $pin), $lines)
        [IO.File]::WriteAllLines((Join-Path $repo $document), [string[]]@('# Receipts','','The vendored v1.4 bundle are byte-identical.'))
        $expected = @{
            identifier=@(@{ path=$pin; line=62 }); 'behaviour-cited'=@(@{ path=$pin; line=68 }); config=@(@{ path=$pin; line=64 })
            markdown=@(@{ path=$document; line=3 }); behaviour=@(); nonsense=@()
        }
        $places = $expected
        Search-Cases '4.1'
        $failed = @($steps.Values | Where-Object verdict -CNE 'PASS')
        if ($failed.Count -or $steps.Count -ne 6) { throw "A reference search was lost: $($steps.Count) steps, $($failed.reason)" }
        if ($searches['4.1-behaviour-cited'] -cne 'search|configured root that is not a Matrix checkout|--limit|8|--json') { throw 'The cited behaviour search changed.' }

        # Only the named search may fail, and for the reason of its case.
        $others = @(1..8 | ForEach-Object { @{ path="server/tools/other_$_.py"; line=1 } })
        foreach ($case in @(
            @{ name='behaviour-cited'; cited=$others; text="Expected cited source $pin" }
            @{ name='behaviour-cited'; cited=@(@{ path=$pin; line=62 }); text='covers a line' }
            @{ name='behaviour-cited'; cited=@(@{ path=$pin; line=68 }); line='    # A configured root that is not a directory fails.'; text='covers a line' }
            @{ name='behaviour-cited'; cited=@(@{ path=$pin; line=68 }); line=$lines[67].Replace('Matrix', 'matrix'); text='covers a line' }
            @{ name='behaviour-cited'; cited=@(); text='search result with a citation' }
            @{ name='behaviour'; cited=@(@{ path=$pin; line=68 }); text='absent term returned results' }
        )) {
            $changed = $lines.Clone()
            if ($case.line) { $changed[67] = $case.line }
            [IO.File]::WriteAllLines((Join-Path $repo $pin), $changed)
            $places = $expected.Clone()
            $places[$case.name] = $case.cited
            $steps.Clear()
            Search-Cases '4.1'
            $failed = @($steps.Values | Where-Object verdict -CNE 'PASS')
            if ($failed.Count -ne 1 -or $failed[0].id -cne "4.1-$($case.name)" -or $failed[0].reason -notlike "*$($case.text)*") {
                throw "Expected '$($case.text)' for $($case.name), got: $($failed.id) $($failed.reason)"
            }
        }
    } finally { Remove-Item -LiteralPath $repo -Recurse }
    Write-Host 'Reference search controls passed (7 cases).'
}

# A second setup of the indexed folder must be refused without a change. The version decides where:
# 1.10.4 refuses the preview by name, and an earlier version refuses the apply.
& {
    . (Import-SuiteFunctions @('Index-Munarium','Find-Folder','Air','Read-Json','Assert-Exit','Require','New-Step','Record-Conditional'))
    $whatIf = $false
    $cli = 'airk'
    $empty = 'unindexed'
    $repo = 'C:\source'
    $commands = [Collections.Generic.List[string]]::new()
    $receipts = [Collections.Generic.List[string]]::new()
    $replies = [Collections.Generic.Queue[object]]::new()
    function Record-Step($step, $verdict, $reason) { $receipts.Add("$($step.id) $verdict") }
    function Need-Pass($step) { if ($step.verdict -cne 'PASS') { throw "$($step.id) did not pass: $($step.reason)" } }
    function Wait-Index($prefix, $root, $clock, $id) { throw "section 3 continues with $id" }
    function Run-Native($id, $exe, $words, $directory, $validate) {
        $commands.Add("$id $($words -join ' ')")
        $reply = $replies.Dequeue()
        try { @{ id=$id; verdict='PASS'; data=(& $validate @{ exit_code=$reply.exit; stdout=$reply.stdout; stderr='' }) } }
        catch { @{ id=$id; verdict='FAIL'; reason=$_.Exception.Message } }
    }
    $own = 'idx_' + 'a' * 32
    $another = 'idx_' + 'b' * 32
    function Catalog-Reply([scriptblock]$Change = {}) {
        $library = @{ catalog_revision=7; folders=@(@{ index=@{ id=$own; name='munarium'; source_import='complete'
            backing=@{ root='\\?\C:\source'; binding='c1' * 32; collection='default' } } }) }
        & $Change $library | Out-Null
        @{ exit=0; stdout=(Public-Reply 'folder list' $library) }
    }
    function Conflict-Reply([scriptblock]$Change = {}, [int]$Exit = 1) {
        $body = @{ schema='airk.cli/1'; ok=$false; command='folder add'
            error=@{ code='index_name_conflict'; retryable=$false; message='Recorded.' }
            data=@{ status='catalog_index_name_conflict'; code='index_name_conflict'; index_id=$own } }
        & $Change $body | Out-Null
        @{ exit=$Exit; stdout=(ConvertTo-Json $body -Depth 20 -Compress) }
    }
    $reviewed = @{ request_id='req_9'; request_digest='made'; draft=@{ storage_action='reuse_owned_storage'
        request=@{ name='munarium'; expected_catalog_revision=7; registration=@{ root='\\?\C:\source' } } } }
    $draftReply = @{ exit=0; stdout=(Public-Reply 'folder add' $reviewed) }
    $registered = @{ exit=1; stdout=(Public-Error 'folder add' 'index_setup_already_registered' $false) }
    function Repeat-Setup([string]$Version, [object[]]$Answers) {
        $commands.Clear(); $receipts.Clear(); $replies.Clear()
        foreach ($answer in $Answers) { $replies.Enqueue($answer) }
        Index-Munarium
    }
    $add = "folder add $repo --name munarium"
    $before = "3.1-catalog folder list --json|3.2-preview $add --preview --json"

    foreach ($current in '1.10.4', '1.11.0') {
        Refuses { Repeat-Setup $current @((Catalog-Reply), (Conflict-Reply), (Catalog-Reply)) } "section 3 continues with $own"
        if (($commands -join '|') -cne "$before|3.2-unchanged folder list --json" -or
            ($receipts -join '|') -cne '3.1-create NOT_APPLICABLE|3.2-apply NOT_APPLICABLE') { throw "Unexpected duplicate check: $($commands -join '|') $($receipts -join '|')" }
    }
    # Another refusal, an incomplete one or a draft stops section 3 at the preview.
    foreach ($case in @(
        @{ answer=(Conflict-Reply { $args[0].data.index_id = $another }); text='does not name exactly' }
        @{ answer=(Conflict-Reply { $args[0].data.index_id = $own.ToUpperInvariant() }); text='does not name exactly' }
        @{ answer=(Conflict-Reply { $args[0].data.Remove('index_id') }); text='does not name exactly' }
        @{ answer=(Conflict-Reply { $args[0].data.code = 'index_setup_already_registered' }); text='does not name exactly' }
        @{ answer=(Conflict-Reply { $args[0].data.status = 'catalog_index_setup_refused' }); text='does not name exactly' }
        @{ answer=(Conflict-Reply { $args[0].data.draft = $reviewed.draft }); text='does not name exactly' }
        @{ answer=(Conflict-Reply { $args[0].error.request_id = 'req_9' }); text='does not name exactly' }
        @{ answer=(Conflict-Reply { $args[0].Remove('data') }); text='does not name exactly' }
        @{ answer=(Conflict-Reply { $args[0].error.code = 'index_setup_already_registered' }); text='cli_reply_refusal' }
        @{ answer=(Conflict-Reply { $args[0].error.retryable = $true }); text='cli_reply_refusal' }
        @{ answer=(Conflict-Reply {} 6); text='cli_reply_refusal' }
        @{ answer=(Conflict-Reply {} 0); text='cli_reply_exit' }
        @{ answer=$registered; text='cli_reply_refusal' }
        @{ answer=$draftReply; text='cli_reply_unexpected' }
    )) {
        Refuses { Repeat-Setup '1.10.4' @((Catalog-Reply), $case.answer, (Catalog-Reply)) } $case.text
        if (($commands -join '|') -cne $before -or $receipts.Count -ne 1) { throw "A wrong refusal did not stop section 3: $($commands -join '|')" }
    }
    # An earlier version reviews the folder and refuses the apply of that request.
    foreach ($earlier in '1.9.202', '1.10.3') {
        Refuses { Repeat-Setup $earlier @((Catalog-Reply), $draftReply, $registered, (Catalog-Reply)) } "section 3 continues with $own"
        if (($commands -join '|') -cne "$before|3.2-apply $add --apply req_9 --json|3.2-unchanged folder list --json" -or
            ($receipts -join '|') -cne '3.1-create NOT_APPLICABLE') { throw "Unexpected earlier duplicate check: $($commands -join '|')" }
    }
    Refuses { Repeat-Setup '1.10.3' @((Catalog-Reply), (Conflict-Reply)) } 'cli_reply_failed: exit 1, index_name_conflict'
    Refuses { Repeat-Setup '1.10.3' @((Catalog-Reply), $draftReply, $draftReply) } 'cli_reply_unexpected'
    # Either refusal must leave the folder, its binding and the catalog as they were.
    foreach ($case in @(
        @{ change={ $args[0].catalog_revision = 8 } }
        @{ change={ $args[0].folders[0].index.id = $another } }
        @{ change={ $args[0].folders[0].index.backing.binding = 'd2' * 32 } }
        @{ change={ $args[0].folders[0].index.backing.Remove('binding') } }
        @{ change={ $args[0].folders = @() } }
        @{ change={ $args[0].folders += $args[0].folders[0] }; text='More than one folder' }
    )) {
        $text = $case.text ?? 'changed the catalog'
        Refuses { Repeat-Setup '1.10.4' @((Catalog-Reply), (Conflict-Reply), (Catalog-Reply $case.change)) } $text
        Refuses { Repeat-Setup '1.10.3' @((Catalog-Reply), $draftReply, $registered, (Catalog-Reply $case.change)) } $text
    }
    $unbound = Catalog-Reply { $args[0].folders[0].index.backing.Remove('binding') }
    Refuses { Repeat-Setup '1.10.4' @($unbound, (Conflict-Reply), $unbound) } 'changed the catalog'
    Refuses { Repeat-Setup '1.10.4' @(,(Catalog-Reply { $args[0].folders = @() })) } 'reference_index_missing'
    Write-Host 'Duplicate folder controls passed (34 cases).'
}

# A cited line is read where the search found it, and the read must return the same citation.
& {
    . (Import-SuiteFunctions @('Read-SmokeLine','Assert-SameCitation','Require-Search','Assert-SearchCoverage','Require','Air','Need-Pass'))
    $whatIf = $false; $empty = 'C:\unindexed'; $cli = 'airk'
    $smokeLine = 'The one line.'
    $smokeText = @('# Title', $smokeLine)
    function Cited([int]$start = 2) {
        @{ at=@{ index_id='idx'; source_root_id='src'; path='smoke.md' }; revision='r3'; content_hash='h'; location=@{ Lines=@{ start=$start; end=2 } } }
    }
    function Run-Native($id, $program, $arguments, $directory, $check, $seconds) {
        $asked.Add($arguments -join ' ')
        $body = if ($id -clike '*-search') { Public-Reply 'search' $found } else { Public-Reply 'read' $read }
        try { @{ id=$id; verdict='PASS'; data=(& $check @{ exit_code=0; stdout=$body; stderr='' }) } } catch { throw $_ }
    }
    function Set-Replies([int]$start = 2) {
        $citation = Cited $start
        $found = @{ coverage='complete'; total=@{ kind='exact'; count=1 }; members=@(@{ index_id='idx'; revision='r3' })
            results=@(@{ at=$citation.at; path='smoke.md'; revision='r3'; content_hash='h'; hit='text'; citation=$citation })
            verification=@(@{ at=$citation.at; check='matched' }) }
        $read = @{ path='smoke.md'; verification='matched'; members=@(@{ index_id='idx'; revision='r3' }); citation=(Cited $start)
            text=(($smokeText[($start - 1)..1] -join "`r`n") + "`r`n") }
        Set-Variable found $found -Scope 1; Set-Variable read $read -Scope 1
    }
    foreach ($start in 2, 1) {
        $asked = [Collections.Generic.List[string]]::new()
        Set-Replies $start
        Read-SmokeLine 'x' 'idx'
        if ($asked[1] -cne "read smoke.md --lines ${start}:2 --in idx --json") { throw "The read did not follow the citation: $($asked[1])" }
    }
    # Only the citation of the search differs here. Both replies are consistent in themselves.
    foreach ($case in @(
        @{ change={ $found.results[0].content_hash = 'other'; $found.results[0].citation.content_hash = 'other' }; text='content_hash' }
        @{ change={ $found.results[0].revision = 'r2'; $found.results[0].citation.revision = 'r2'; $found.members[0].revision = 'r2' }; text='revision' }
        @{ change={ $found.results[0].at.source_root_id = 'other'; $found.results[0].citation.at.source_root_id = 'other' }; text='source_root_id' }
        @{ change={ $read.citation.at.index_id = 'other' }; text='index_id' }
        @{ change={ $read.citation.at.path = 'other.md' }; text='path' }
        @{ change={ $read.citation.location.Lines.start = 1 }; text='line start' }
        @{ change={ $read.citation.Remove('content_hash') }; text='content_hash' }
    )) {
        Set-Replies
        & $case.change
        Refuses { Read-SmokeLine 'x' 'idx' } "cites another place than the search: $($case.text)"
    }
    foreach ($case in @(
        @{ change={ $found.results[0].citation.location.Lines = @{ start=1; end=1 } }; text='did not cite line 2' }
        @{ change={ $found.results[0].at.index_id = 'other'; $found.members[0].index_id = 'other' }; text='did not cite line 2' }
        @{ change={ $read.text = 'Another line.' }; text='differs from the fixture' }
        @{ change={ $read.members[0].revision = 'r4' }; text='differs from the fixture' }
    )) {
        Set-Replies
        & $case.change
        Refuses { Read-SmokeLine 'x' 'idx' } $case.text
    }
    Write-Host 'Cited read controls passed (13 cases).'
}

# Setup may replace only an installation whose creation the suite recorded. These controls use a
# private folder in place of LocalAppData. They start no installer.
& {
    . (Import-SuiteFunctions @('Assert-SuiteSeed','Install-Candidate','Get-InstallationTrees','Need-Pass','Require'))
    $whatIf = $false; $interactive = $false; $acknowledgeInstallReset = $false
    $saved = $env:LOCALAPPDATA
    $base = Join-Path ([IO.Path]::GetTempPath()) "airk-suite-control-$([guid]::NewGuid().ToString('N'))"
    $env:LOCALAPPDATA = Join-Path $base 'local'
    $temp = $base; $checkout = $base; $receipt = $base; $sid = 'fixture'; $empty = $base
    $installRoot = Join-Path $env:LOCALAPPDATA 'seed'
    $disposableInstallId = $id
    function Set-Installation([string]$installId, [string]$version = '1.9.15', [string]$note = '', [string]$root = $installRoot) {
        $places = [ordered]@{ program=(Join-Path $root 'program') }
        $folders = Get-StorageFolders $version $installId
        foreach ($kind in 'data','state','cache','logs') { $places[$kind] = Join-Path $root $folders[$kind] }
        [IO.Directory]::CreateDirectory($places.program) | Out-Null
        [IO.Directory]::CreateDirectory((Join-Path $env:LOCALAPPDATA 'AIRK/install-pointer')) | Out-Null
        $record = Join-Path $places.program 'install-record.json'
        [IO.File]::WriteAllText($record, (@{ install_id=$installId; version=$version; locations=$places; note=$note } | ConvertTo-Json))
        [IO.File]::WriteAllText((Join-Path $env:LOCALAPPDATA 'AIRK/install-pointer/current.json'), (@{ schema='airk-install-pointer/1'; record='install-record.json'
            install_id=$installId; program=$places.program; record_sha256=(Get-FileHash -LiteralPath $record).Hash.ToLowerInvariant() } | ConvertTo-Json))
    }
    function Assert-AirkOutputPathObservation { }
    function Assert-AirkDirectoryPolicy { }
    function Assert-AirkCreatedOutput { }
    function Get-AirkCheckedPath($path) { $path }
    function Observe { }
    function Refresh-UserPath { }
    function Select-Airk { }
    function Check-SetupReceipt { }
    function Run-Native($step, $program) { $launched.Add($program); @{ verdict='PASS'; id=$step } }
    $launched = [Collections.Generic.List[string]]::new()
    try {
        [IO.Directory]::CreateDirectory($env:LOCALAPPDATA) | Out-Null
        $approvedInstaller = Join-Path $base 'installer.exe'
        [IO.File]::WriteAllText($approvedInstaller, 'fictional')
        $installerSha256 = (Get-FileHash -LiteralPath $approvedInstaller).Hash
        $seedReceipt = Join-Path $base 'seed.json'

        # Creation needs an empty slot and an unused folder. The receipt is written once.
        $start = Start-SeedCreation $env:LOCALAPPDATA $installRoot $approvedInstaller
        Refuses { Save-SeedReceipt $start $env:LOCALAPPDATA $seedReceipt } 'seed_not_installed'
        Set-Installation $id '1.9.15' '' (Join-Path $env:LOCALAPPDATA 'another')
        Refuses { Save-SeedReceipt $start $env:LOCALAPPDATA $seedReceipt } 'seed_creation_mismatch'
        if (Test-Path -LiteralPath $seedReceipt) { throw 'A refused creation left a receipt.' }
        Set-Installation $id
        Save-SeedReceipt $start $env:LOCALAPPDATA $seedReceipt
        Refuses { Save-SeedReceipt $start $env:LOCALAPPDATA $seedReceipt } 'already exists'
        Refuses { Start-SeedCreation $env:LOCALAPPDATA (Join-Path $env:LOCALAPPDATA 'fresh') $approvedInstaller } 'seed_slot_occupied'
        Refuses { Start-SeedCreation (Join-Path $base 'other-user') $installRoot $approvedInstaller } 'seed_root_used'

        # The provisioned seed works with its receipt, also after a replacement of the same installation.
        Assert-SuiteSeed
        Install-Candidate 'x' | Out-Null
        if ($launched.Count -ne 1 -or $launched[0] -cne $approvedInstaller) { throw 'Setup did not run over the recorded seed.' }
        $script:seedRecord = $null
        Set-Installation $id '1.10.0'
        Assert-SuiteSeed
        # The installation changes between the binding at the start and Setup.
        foreach ($case in @(@{ id=$id; note='changed'; code='seed_record_changed' }, @{ id=('b' * 32); note=''; code='seed_creation_mismatch' })) {
            $script:seedRecord = $null; $launched.Clear()
            Set-Installation $id
            Assert-SuiteSeed
            Set-Installation $case.id '1.9.15' $case.note
            Refuses { Install-Candidate 'x' } $case.code
            if ($launched.Count) { throw 'Setup ran over an installation that the run did not start with.' }
        }

        # The live ID and layout are right, but nothing proves that the suite created it.
        Set-Installation $id
        $good = [IO.File]::ReadAllText($seedReceipt)
        foreach ($case in @(
            @{ text=$null; code='seed_receipt_required' }
            @{ text='not json'; code='seed_receipt_unreadable' }
            @{ text=$good.Replace('airk-suite-seed/1','airk-suite-seed/2'); code='seed_receipt_unreadable' }
            @{ text=($good -replace '"installer_sha256": "[a-f0-9]+"','"installer_sha256": ""'); code='seed_receipt_unreadable' }
            @{ text=$good.Replace($id, 'c' * 32); code='seed_creation_mismatch' }
            @{ text=$good.Replace('\\seed"','\\other"'); code='seed_creation_mismatch' }
            @{ text=$good.Replace('1.9.15','1.10.0'); code='seed_creation_mismatch' }
        )) {
            $script:seedRecord = $null; $launched.Clear()
            if ($null -eq $case.text) { [IO.File]::Delete($seedReceipt) } else {
                if ($case.text -ceq $good) { throw 'The control changed nothing.' }
                [IO.File]::WriteAllText($seedReceipt, $case.text)
            }
            Refuses { Assert-SuiteSeed } $case.code
            Refuses { Install-Candidate 'x' } $case.code
            if ($launched.Count) { throw 'Setup ran without proof of creation.' }
        }
        [IO.File]::WriteAllText($seedReceipt, $good)
        $seedReceipt = ''
        Refuses { Assert-SuiteSeed } 'seed_receipt_required'
    } finally {
        $env:LOCALAPPDATA = $saved
        if (Test-Path -LiteralPath $base) { Remove-Item -LiteralPath $base -Recurse }
    }
    Write-Host 'Seed creation controls passed (17 cases).'
}

# Case 1.7 on recorded facts. The seed's creation receipt says which sign-in choice must be there.
& {
    . (Import-SuiteFunctions @('Check-Installed','Get-ExpectedLoginTasks','Check-DoctorStorage','Check-Inventory','Get-StoragePath','Contains-Path','Read-Json','Require'))
    $whatIf = $verifyInstalledOnly = $false
    $version = '1.10.4'; $sid = 'S-1-5-21-1-2-3-1002'; $identity = @{ UserName='HOST\tester' }
    $empty = 'C:\unindexed'; $cli = $expectedCli = 'C:\seed\program\bin\airk.exe'
    $installRoot = 'C:\seed'; $disposableInstallId = $id
    $seedFile = Join-Path ([IO.Path]::GetTempPath()) "airk-suite-control-$([guid]::NewGuid().ToString('N')).json"
    $folders = Get-StorageFolders $version $id
    $live = @{ install_id=$id; version=$version; program='C:\seed\program'
        descriptor=@{ install_id=$id; version=$version; locations=@{ program='C:\seed\program' } } }
    foreach ($kind in $folders.Keys) { $live.descriptor.locations[$kind] = Join-Path $installRoot $folders[$kind] }
    $locations = @($live.descriptor.locations.GetEnumerator() | ForEach-Object { @{ kind=$_.Key; path=$_.Value } })
    function Record([string]$Step, [scriptblock]$Body) {
        try { $steps[$Step] = 'PASS'; & $Body | Out-Null } catch { $steps[$Step] = $_.Exception.Message }
    }
    function Read-SlotInstallation { $live }
    function Run-Native { }
    function Check-InstalledCpu { }
    function Air-Health { @{ data=@{ service=@{ health=@{ process_id=23 } } } } }
    function Air([string]$Id, [string[]]$Words, [string]$Directory, [scriptblock]$Check) {
        $data = switch ($Id) {
            '1.4-version' { @{ version=$version; installation=@{ state='complete'; pair='exact' } } }
            '1.5-status' { @{ service=@{ state='running' } } }
            '1.5-inventory' { @{ storage=@{ state='available'; inventory=@{ locations=$locations } } } }
            '1.7-login' { $facts.settings }
        }
        Record $Id { & $Check $data }
        @{ id=$Id; data=$data }
    }
    function Observe([string]$Id, [string]$Command, [scriptblock]$Action) { Record $Id $Action }
    function Get-CimInstance { $facts.processes }
    function Invoke-CimMethod { @{ Sid=$facts.owner } }
    function Get-ScheduledTask { $facts.tasks }
    function New-Task([string]$Name, [string]$User = 'HOST\tester') { [pscustomobject]@{ TaskName=$Name; TaskPath='\'; State='Ready'; Principal=@{ UserId=$User } } }
    function New-Process([int]$ProcessId = 23, [string]$Image = 'C:\seed\program\service\airksvc.exe') {
        [pscustomobject]@{ ProcessId=$ProcessId; ParentProcessId=1; Name='airksvc.exe'; ExecutablePath=$Image; CommandLine='managed-serve' }
    }
    $task = "airk-service-$id"
    $settings = 'Expected login.registered'; $count = 'AIRK sign-in tasks'; $process = 'AIRK process count'
    try {
        foreach ($case in @(
            # No receipt, or a seed created with the default of today: off, and no task.
            @{ }
            @{ seed='1.10.4' }
            @{ seed='1.9.202' }
            @{ on=$true; login=$settings }
            @{ tasks=1; processes=$count }
            @{ tasks=2; processes=$count }
            @{ on=$true; tasks=1; login=$settings; processes=$count }
            @{ seed='1.10.4'; on=$true; tasks=1; login=$settings; processes=$count }
            @{ change={ $args[0].settings.login.Remove('registered') }; login=$settings }
            @{ change={ $args[0].settings.login.registered = 'False' }; login=$settings }
            @{ change={ $args[0].settings.login.registered = 0 }; login=$settings }
            # Setup keeps the choice of a seed that registered its startup.
            @{ seed='1.9.15'; on=$true; tasks=1 }
            @{ seed='1.9.15'; login=$settings; processes=$count }
            @{ seed='1.9.15'; on=$true; processes=$count }
            @{ seed='1.9.15'; on=$true; tasks=2; processes=$count }
            @{ seed='1.9.15'; on=$true; tasks=1; id=('b' * 32); login='seed_creation_mismatch'; processes='seed_creation_mismatch' }
            # The other facts still decide the case.
            @{ change={ $args[0].settings.login.supported = $false }; login='differ from a new installation' }
            @{ change={ $args[0].settings.keep_running = $false }; login='differ from a new installation' }
            @{ change={ $args[0].owner = 'S-1-5-18' }; processes=$process }
            @{ change={ $args[0].processes += New-Process 24 }; processes=$process }
            @{ change={ $args[0].processes = @(New-Process 24) }; processes='not the installed service image' }
            @{ change={ $args[0].processes = @(New-Process 23 'C:\elsewhere\airksvc.exe') }; processes='not the installed service image' }
            @{ change={ $args[0].tasks = @((New-Task 'Backup'), (New-Task $task 'another')) } }
            @{ change={ $args[0].tasks = @(New-Task $task $sid) }; processes=$count }
        )) {
            $facts = @{ settings=@{ keep_running=$true; login=@{ supported=$true; registered=[bool]$case.on } }
                processes=@(New-Process); owner=$sid; tasks=@(for ($n = 0; $n -lt $case.tasks; $n++) { New-Task "$task$('x' * $n)" }) }
            if ($case.change) { & $case.change $facts }
            $seedReceipt = if ($case.seed) { $seedFile }
            if ($case.seed) {
                [IO.File]::WriteAllText($seedFile, (@{ schema='airk-suite-seed/1'; install_id=($case.id ?? $id); version=$case.seed; root=$installRoot
                    record_sha256=('d' * 64); installer_sha256=('e' * 64); created_utc='2026-12-27T00:00:00Z' } | ConvertTo-Json))
            }
            $steps = @{}
            Check-Installed
            foreach ($pair in @(@('1.7-login',$case.login), @('1.7-processes',$case.processes))) {
                $wanted = $pair[1] ? "*$($pair[1])*" : 'PASS'
                if ($steps[$pair[0]] -notlike $wanted) { throw "$($pair[0]) gave '$($steps[$pair[0]])' instead of '$wanted' for seed '$($case.seed)', registered '$($case.on)', tasks '$($case.tasks)' $($case.change)" }
            }
            foreach ($other in '1.4-version','1.5-status','1.5-inventory') { if ($steps[$other] -cne 'PASS') { throw "$other failed: $($steps[$other])" } }
        }
    } finally { if (Test-Path -LiteralPath $seedFile) { Remove-Item -LiteralPath $seedFile } }
    Write-Host 'Sign-in startup controls passed (24 cases).'
}

# Setup leaves a healthy copy of the same version unchanged, so only that case approves a repair.
& {
    $suite = Join-Path $PSScriptRoot 'Invoke-IntegratedSuite.ps1'
    foreach ($case in @(@{ installed='1.10.0'; repair=$true }, @{ installed='1.9.15'; repair=$false })) {
        $shown = (& $suite -Airk (Join-Path $env:LOCALAPPDATA 'AIRK-suite-control/program/bin/airk.exe') -DisposableInstallId ('0' * 32) -Version '1.10.0' `
            -PredecessorVersion $case.installed -Section 1 -WhatIf *>&1 | Out-String)
        if ($shown -notlike '*/VERYSILENT*') { throw 'The preview shows no Setup command.' }
        if (($shown -like '*/AIRKAPPROVE=repair*') -ne $case.repair) { throw "Setup over $($case.installed) must $(if (!$case.repair) { 'not ' })approve a repair." }
    }
    Write-Host 'Setup approval controls passed (2 cases).'
}

$editorChecks = 0
function Check-EditorFixture([bool]$Condition, [string]$Message) {
    if (!$Condition) { throw $Message }
    $script:editorChecks++
}
function Refuse-EditorFixture([scriptblock]$Probe, [string]$Reason) {
    Refuses $Probe $Reason
    $script:editorChecks++
}
function New-EditorAcl([string]$Owner, [string]$Grants) {
    $acl = [Security.AccessControl.DirectorySecurity]::new()
    $acl.SetSecurityDescriptorSddlForm("O:${Owner}G:${editorSid}D:(A;;FA;;;${editorSid})(A;;FA;;;SY)$Grants")
    $acl
}
function Invoke-EditorFixtureAudit([bool]$AdminPolicy) {
    # Only this test call substitutes ACL descriptors. The tree and path checks
    # use the real fixture files, directories and junction.
    function Get-Acl([string]$LiteralPath, $ErrorAction) {
        if ($LiteralPath -eq $editorRoot) {
            $grants = if ($AdminPolicy) { '(A;OICI;FA;;;BA)' } else { '' }
            return New-EditorAcl $editorSid $grants
        }
        New-EditorAcl $editorSid ([string]$grantsByPath[$LiteralPath])
    }
    Assert-EditorOutputTree $editorRun $editorRoot $editorIdentity @('setup')
}

# The negative descriptions are in memory, so no untrusted principal is granted
# anything on disk. Paths and custody checks use ordinary human-owned fixtures.
. (Join-Path $PSScriptRoot '../dev/assert-human-execution.ps1')
$editorSid = 'S-1-5-21-3678370870-3858642417-826968105-1002'
$editorIdentity = Assert-AirkHumanExecution $editorSid
$tokenSids = @(Get-EditorTokenSids $editorIdentity)
$logon = @($tokenSids | Where-Object { $_ -match '^S-1-5-5-' } | Select-Object -Unique)
Check-EditorFixture ($logon.Count -eq 1) 'Expected the verified current logon SID.'
$logon = $logon[0]
$foreign = 'S-1-5-5-0-19'
if ($foreign -eq $logon) { $foreign = 'S-1-5-5-0-20' }
$temp = [IO.Path]::GetFullPath($env:TEMP)
$editorRoot = Join-Path $temp ('airk-audit-test-' + [Guid]::NewGuid().ToString('N'))
$editorRun = Join-Path $editorRoot 'run'
$junction = Join-Path $editorRun 'setup/profile/junction'
$target = Join-Path $editorRoot 'link-target'
if (Test-Path -LiteralPath $editorRoot) { throw 'The editor test fixture already exists' }
try {
    foreach ($relative in '', 'link-target', 'run', 'run/setup', 'run/setup/profile', 'run/setup/profile/Network',
        'run/setup/profile/User', 'run/setup/profile/agent-host', 'run/setup/profile/agent-host/local-endpoint',
        'run/setup/profile/agent-host/local-endpoint/entries') {
        $path = if ($relative) { Join-Path $editorRoot $relative } else { $editorRoot }
        Assert-AirkOutputPathObservation $path $temp $editorIdentity | Out-Null
        [IO.Directory]::CreateDirectory($path) | Out-Null
        Assert-AirkCreatedOutput $path $temp $editorSid | Out-Null
    }
    $networkPath = Join-Path $editorRun 'setup/profile/Network/fixture'
    $otherPath = Join-Path $editorRun 'setup/profile/User/fixture'
    foreach ($path in $networkPath, $otherPath) {
        Assert-AirkOutputPathObservation $path $temp $editorIdentity | Out-Null
        [IO.File]::WriteAllText($path, 'private fixture')
        Assert-AirkCreatedOutput $path $temp $editorSid | Out-Null
    }
    $inside = Test-EditorNetworkOutput $networkPath $editorRun @('setup', 'update')
    $outside = Test-EditorNetworkOutput $otherPath $editorRun @('setup', 'update')
    $exact = "(A;;0x1301bf;;;$script:editorNetworkCapability)"
    $inheritedAdmin = '(A;ID;FA;;;BA)'
    $explicitAdmin = '(A;OICI;FA;;;BA)'
    Check-EditorFixture (Assert-EditorOutputAcl (New-EditorAcl $editorSid $exact) $editorSid $tokenSids $inside $false) 'Approved editor capability was refused.'
    Check-EditorFixture (Assert-EditorOutputAcl (New-EditorAcl $editorSid ($exact + $inheritedAdmin)) $editorSid $tokenSids $inside $true) 'Inherited host-administrator grant was refused.'
    Check-EditorFixture (!(Assert-EditorOutputAcl (New-EditorAcl $editorSid "(A;;0x1200a9;;;$logon)") $editorSid $tokenSids $outside $false)) 'Current logon read/execute was refused.'
    Check-EditorFixture (Assert-EditorOutputAcl (New-EditorAcl $editorSid "(A;OICIIO;SDGXGWGR;;;$script:editorNetworkCapability)") $editorSid $tokenSids $inside $false) 'Chromium inherit-only capability was refused.'
    Refuse-EditorFixture { Assert-EditorOutputAcl (New-EditorAcl $editorSid $exact) $editorSid $tokenSids $outside $false } 'unapproved access grant'
    Refuse-EditorFixture { Assert-EditorOutputAcl (New-EditorAcl $editorSid '(A;;0x1301bf;;;S-1-15-3-1024-1-2-3-4-5-6-7-8)') $editorSid $tokenSids $inside $false } 'unapproved access grant'
    Refuse-EditorFixture { Assert-EditorOutputAcl (New-EditorAcl $editorSid ($exact + '(A;;FW;;;BU)')) $editorSid $tokenSids $inside $false } 'unapproved access grant'
    Refuse-EditorFixture { Assert-EditorOutputAcl (New-EditorAcl 'S-1-5-32-545' $exact) $editorSid $tokenSids $inside $false } 'foreign-owned'
    Refuse-EditorFixture { Assert-EditorOutputAcl (New-EditorAcl $editorSid ($exact + $explicitAdmin)) $editorSid $tokenSids $inside $true } 'unapproved access grant'
    Refuse-EditorFixture { Assert-EditorOutputAcl (New-EditorAcl $editorSid ($exact + $inheritedAdmin)) $editorSid $tokenSids $inside $false } 'unapproved access grant'
    Refuse-EditorFixture { Assert-EditorOutputAcl (New-EditorAcl $editorSid '(A;;FR;;;S-1-15-2-1)') $editorSid $tokenSids $inside $true } 'unapproved access grant'
    Refuse-EditorFixture { Assert-EditorOutputAcl (New-EditorAcl $editorSid '(A;;FR;;;S-1-15-2-100-200-300-400-500-600-700)') $editorSid $tokenSids $inside $true } 'unapproved access grant'
    Refuse-EditorFixture { Assert-EditorOutputAcl (New-EditorAcl $editorSid "(A;;0x1200a9;;;$foreign)") $editorSid $tokenSids $outside $false } 'unapproved access grant'
    Refuse-EditorFixture { Assert-EditorOutputAcl (New-EditorAcl $editorSid "(A;;FW;;;$logon)") $editorSid $tokenSids $outside $false } 'unapproved access grant'
    Refuse-EditorFixture { Assert-EditorOutputAcl (New-EditorAcl $editorSid "(D;;FR;;;$logon)") $editorSid $tokenSids $outside $false } 'denies access'
    Refuse-EditorFixture { Assert-EditorOutputAcl (New-EditorAcl $editorSid '(D;;FR;;;OW)') $editorSid $tokenSids $outside $false } 'denies access'
    Refuse-EditorFixture { Assert-EditorOutputAcl (New-EditorAcl $editorSid "(A;;FA;;;$script:editorNetworkCapability)") $editorSid $tokenSids $inside $false } 'excess network capability rights'
    Refuse-EditorFixture { Assert-EditorOutputAcl (New-EditorAcl $editorSid "(A;OICIIO;WDGXGWGR;;;$script:editorNetworkCapability)") $editorSid $tokenSids $inside $false } 'excess network capability rights'

    $agentHost = Join-Path $editorRun 'setup/profile/agent-host/local-endpoint/entries'
    $agentAllowed = Test-EditorAgentHostDirectory $agentHost $editorRun @('setup')
    Check-EditorFixture ($agentAllowed -and !(Test-EditorAgentHostDirectory $otherPath $editorRun @('setup'))) 'The administrator exception must be limited to its exact endpoint directories.'
    Check-EditorFixture (!(Assert-EditorOutputAcl (New-EditorAcl $editorSid $explicitAdmin) $editorSid $tokenSids $false $true $agentAllowed)) 'The private endpoint grant was refused.'
    Refuse-EditorFixture { Assert-EditorOutputAcl (New-EditorAcl $editorSid ($explicitAdmin + '(A;;FW;;;BU)')) $editorSid $tokenSids $false $true $agentAllowed } 'unapproved access grant'

    $grantsByPath = @{}
    $grantsByPath[$networkPath] = $exact + $inheritedAdmin
    $grantsByPath[$agentHost] = $explicitAdmin
    $audit = Invoke-EditorFixtureAudit $true
    Check-EditorFixture ($audit.Count -eq 10 -and $audit.NetworkCapabilityCount -eq 1) 'The tree audit must count all entries and count the network output once.'
    Refuse-EditorFixture { Invoke-EditorFixtureAudit $false } 'unapproved access grant to S-1-5-32-544'

    Assert-AirkCreatedOutput $agentHost $temp $editorSid | Out-Null
    [IO.Directory]::Delete($agentHost)
    Assert-AirkOutputPathObservation $agentHost $temp $editorIdentity | Out-Null
    [IO.File]::WriteAllText($agentHost, 'file at endpoint directory name')
    Assert-AirkCreatedOutput $agentHost $temp $editorSid | Out-Null
    Refuse-EditorFixture { Invoke-EditorFixtureAudit $true } 'unapproved access grant to S-1-5-32-544'
    $grantsByPath.Remove($agentHost)

    Assert-AirkOutputPathObservation $junction $temp $editorIdentity | Out-Null
    New-Item -Path $junction -ItemType Junction -Target $target | Out-Null
    Refuse-EditorFixture { Invoke-EditorFixtureAudit $true } 'Reparse point refused'
} finally {
    if (Test-Path -LiteralPath $junction) {
        $item = Get-Item -LiteralPath $junction -Force
        if ($item.LinkType -ne 'Junction' -or $item.Target -ne $target) { throw 'Unexpected editor fixture junction' }
        [IO.Directory]::Delete($junction)
    }
    if (Test-Path -LiteralPath $editorRoot) {
        $ownedRoot = Get-AirkCheckedPath $editorRoot $temp
        foreach ($item in Get-ChildItem -LiteralPath $ownedRoot -Recurse -Force) {
            Assert-AirkCreatedOutput $item.FullName $temp $editorSid | Out-Null
        }
        Assert-AirkCreatedOutput $ownedRoot $temp $editorSid | Out-Null
        Remove-Item -LiteralPath $ownedRoot -Recurse
    }
}
Check-EditorFixture (!(Test-Path -LiteralPath $editorRoot)) 'The private editor test fixture was not removed.'
Write-Host "Editor output ACL and tree controls passed ($editorChecks checks)."
