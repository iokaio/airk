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
$d = @{source='embedded'; dimensions=384; repeat_equal=$true; execution_providers=@('CPUExecutionProvider')}
function Smoke([int]$ExitCode=0) { Assert-ModelSmoke @{stdout=($d | ConvertTo-Json -Compress); exit_code=$ExitCode} }
Smoke
foreach ($bad in @(@{value='CPUExecutionProvider'},@{value=@()},@{value=@('cpuexecutionprovider')},
        @{value=@('CPUExecutionProvider','CPUExecutionProvider')},@{value=@('OtherExecutionProvider')})) {
    $d.execution_providers = $bad.value
    Refuses { Smoke } 'provider_roster_mismatch'
}
$d.code = 'unexpected_execution_providers'
Refuses { Smoke 1 } 'unexpected_execution_providers*OtherExecutionProvider'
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
