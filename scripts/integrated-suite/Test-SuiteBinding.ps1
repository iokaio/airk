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
$version = @{installation=@{pair='exact';install_id=$id}}
Assert-DisposableVersion $version $id
Refuses { Assert-DisposableVersion $version ('c' * 32) } 'disposable_install_id_mismatch'
foreach ($name in 'Integrated','AgentTurn','Extension','Browser','KeepData') {
    $params = (Get-Command (Join-Path $PSScriptRoot "Invoke-${name}Suite.ps1")).Parameters
    foreach ($key in 'Airk','DisposableInstallId') {
        if (!$params[$key].Attributes.Mandatory) { throw "Missing mandatory $key in $name" }
    }
}
$receiptFixture = Join-Path $PSScriptRoot '../../fixtures/split/receipts/build_receipt_3.json'
$d = (Get-Content -LiteralPath $receiptFixture -Raw | ConvertFrom-Json -AsHashtable).base.embedded_model_smoke
function Smoke([int]$ExitCode=0) { Assert-ModelSmoke @{stdout=($d | ConvertTo-Json -Depth 5 -Compress); exit_code=$ExitCode} }
Smoke
Refuses { Smoke 1 } 'model_smoke_failed'
$d.scorer.logit = 'NaN'
Refuses { Smoke } 'model_smoke_failed'
Write-Host 'Disposable binding and installed model smoke controls passed.'

Assert-CpuProcessBinding 'fixture' 23
Refuses { Assert-CpuProcessBinding 'fixture' $null } 'installed_process_binding_missing'
Refuses { Assert-CpuProcessBinding '' 23 } 'installed_process_binding_missing'
$cpu = @('1.8-modules','1.9-gte','1.10-minilm' | ForEach-Object { @{id=$_; verdict='PASS'} })
Assert-SelectedCpuResults $cpu
foreach ($row in $cpu) {
    $row.verdict = 'SKIPPED'
    Refuses { Assert-SelectedCpuResults $cpu } "selected_cpu_case_missing: $($row.id)"
    $row.verdict = 'PASS'
}
Refuses { Assert-SelectedCpuResults @(@{id='1.5-health';verdict='PASS'}) } 'selected_cpu_case_missing'

$layout = @{ install_id=$id; locations=@{ program=$fixture } }
$seedRoot = Split-Path $fixture
foreach ($pair in @(@('data','data/indexes'),@('state','state/service'),@('cache','cache/service'),@('logs','logs/service'))) {
    $layout.locations[$pair[0]] = Join-Path $seedRoot $pair[1]
}
Assert-DisposableLocations $layout $fixture $id
$layout.locations.state = Join-Path $local 'AIRK Service/state/service'
Refuses { Assert-DisposableLocations $layout $fixture $id } 'disposable_layout_mismatch'

# Exercise the cleanup entry point without running the installed-suite script body.
& {
    $runner = Join-Path $PSScriptRoot 'Invoke-IntegratedSuite.ps1'
    $syntax = [Management.Automation.Language.Parser]::ParseFile($runner, [ref]$null, [ref]$null)
    $functions = 'Remove-SmokeSet','Read-CatalogPages','Read-Json','Assert-Exit','Require','New-Step','Record-Conditional','Skip-Step'
    foreach ($fn in $syntax.EndBlock.Statements | Where-Object { $_.Name -in $functions }) {
        . ([scriptblock]::Create($fn.Extent.Text))
    }

    $whatIf = $false
    $receipts = [Collections.Generic.List[object]]::new()
    function Record-Step($step, $verdict, $reason) {
        $receipts.Add(@{ id=$step.id; verdict=$verdict; reason=$reason })
    }
    function Need-Pass($step) { if ($step.verdict -ne 'PASS') { throw 'Lookup did not pass' } }
    function Run-Native($id, $exe, $words, $directory, $validate) {
        if ($id -eq 'cleanup-members') { throw 'present_project_requires_membership_check' }
        if ($id -ne 'cleanup-find' -or ($words -join ' ') -ne 'library list --kind projects --all --output json') {
            throw "Unexpected cleanup command $id"
        }
        $data = & $validate @{ exit_code=$lookupExit; stdout=($catalog | ConvertTo-Json -Depth 10 -Compress) }
        @{ verdict='PASS'; data=$data }
    }

    $lookupExit = 0
    $page = @{ namespace='n'; revision=7; items=@(); continuation=$null }
    $catalog = @{ status='catalog_list'; pages=@(@{ status='catalog_page'; page=$page }) }
    Remove-SmokeSet 'run-owned' @('index') 'cleanup'
    if ($receipts.Count -ne 1 -or $receipts[0].id -cne 'cleanup-delete' -or
        $receipts[0].verdict -cne 'NOT_APPLICABLE' -or $receipts[0].reason -notlike '*revision 7*run-owned*') {
        throw 'Proven absence must produce a conditional delete receipt.'
    }

    $receipts.Clear()
    $project = @{kind='project'; value=@{id=('prj_' + 'a' * 32); name='run-owned'}}
    $page.items = @($project)
    Refuses { Remove-SmokeSet 'run-owned' @('index') 'cleanup' } 'present_project_requires_membership_check'
    $page.items = @()
    $page.continuation = 'more'
    Refuses { Remove-SmokeSet 'run-owned' @('index') 'cleanup' } 'complete index catalog'
    $page.continuation = $null
    $page.Remove('items')
    Refuses { Remove-SmokeSet 'run-owned' @('index') 'cleanup' } 'smoke_set_catalog_incomplete'
    $lookupExit = 1
    Refuses { Remove-SmokeSet 'run-owned' @('index') 'cleanup' } 'Expected exit 0'
    if ($receipts.Count) { throw 'Present sets and unproven absence cannot produce a conditional delete receipt.' }
    Write-Host 'Smoke-set cleanup controls passed.'
}

# Exercise retirement against recorded catalog shapes without starting an install.
& {
    $runner = Join-Path $PSScriptRoot 'Invoke-IntegratedSuite.ps1'
    $syntax = [Management.Automation.Language.Parser]::ParseFile($runner, [ref]$null, [ref]$null)
    $functions = 'Wait-RetiredSmokeIndex','Read-CatalogPages','Read-Json','Assert-Exit','Require'
    foreach ($fn in $syntax.EndBlock.Statements | Where-Object { $_.Name -in $functions }) {
        . ([scriptblock]::Create($fn.Extent.Text))
    }

    $whatIf = $false
    $pollSeconds = 0
    $indexId = 'idx_' + 'a' * 32
    $other = @{kind='index'; value=@{id=('idx_' + 'b' * 32); tombstone=$false}}
    $tombstone = @{kind='index'; value=@{id=$indexId; tombstone=$true}}
    $active = @{kind='index'; value=@{id=$indexId; tombstone=$false}}
    $retirement = @{key=@{namespace='n'}; catalog_revision=12}
    $pages = [Collections.Generic.Queue[object]]::new()
    $settled = [Collections.Generic.List[object]]::new()

    function Catalog-At([object[]]$items, [int]$revision = 12, [string]$namespace = 'n') {
        @{status='catalog_list'; pages=@(@{status='catalog_page'; page=@{
            namespace=$namespace; revision=$revision; items=$items; continuation=$null
        }})}
    }
    function Run-Native($id, $exe, $words, $directory, $validate, $seconds) {
        if ($id -notlike '4.7-retirement-poll-*' -or ($words -join ' ') -ne 'library list --all --output json' -or $seconds -gt 120) {
            throw "Unexpected retirement observation $id"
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

    $pages.Enqueue((Catalog-At @($other)))
    Wait-RetiredSmokeIndex $indexId $retirement
    $pages.Enqueue((Catalog-At @($other, $tombstone)))
    $pages.Enqueue((Catalog-At @($other)))
    Wait-RetiredSmokeIndex $indexId $retirement
    if ($settled.Count -ne 2 -or $settled[0].polls -ne 1 -or $settled[1].polls -ne 2 -or
        $settled[1].index_id -ne $indexId -or $settled[1].catalog_revision -ne 12 -or $pages.Count) {
        throw 'The settled retirement must prove the exact index absent after fully reading the catalog.'
    }

    $pages.Enqueue((Catalog-At @($other, $active)))
    Refuses { Wait-RetiredSmokeIndex $indexId $retirement } 'fixture index is still active or ambiguous'
    $pages.Enqueue((Catalog-At @($other) 11))
    Refuses { Wait-RetiredSmokeIndex $indexId $retirement } 'does not include the applied fixture retirement'
    $pages.Enqueue((Catalog-At @($other) 12 'other'))
    Refuses { Wait-RetiredSmokeIndex $indexId $retirement } 'does not include the applied fixture retirement'
    $malformed = Catalog-At @($other)
    $malformed.pages[0].page.Remove('items')
    $pages.Enqueue($malformed)
    Refuses { Wait-RetiredSmokeIndex $indexId $retirement } 'Expected a complete index roster'
    if ($settled.Count -ne 2 -or $pages.Count) { throw 'Unproven absence cannot settle retirement.' }
    Write-Host 'Smoke-index retirement controls passed (6 cases).'
}
