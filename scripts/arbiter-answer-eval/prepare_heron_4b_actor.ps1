# SPDX-License-Identifier: Apache-2.0
# Bind a private actor task to the preregistered 4B comparison, without opening the gold.
param([Parameter(Mandatory)][string]$Campaign)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
. (Join-Path $repo 'scripts/dev/assert-human-execution.ps1')
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$null = Assert-AirkHumanExecution $sid
$private = Join-Path $repo 'artifacts'
$campaignRoot = Get-AirkCheckedPath (Resolve-Path $Campaign).Path $private
$study = Join-Path $campaignRoot 'study/heron/inputs-4b-r1'
$name = 'servicewire-rank-a17'
$snapshots = Join-Path $study 'snapshots'
$homePath = Join-Path $snapshots $name
$cases = Join-Path $campaignRoot 'study/heron/ranking-4b-freeze-r1/actor/prompts.json'
$source = Join-Path $campaignRoot 'study/gecko/snapshots/servicewire-G1/tree'
$tree = Join-Path $homePath 'tree'
function HashFile($path) { (Get-FileHash -LiteralPath $path).Hash.ToLowerInvariant() }
function CheckedJson($path, $value) {
    $null = Assert-AirkOutputParent $path $private $sid
    if (Test-Path $path) { throw "Expected new receipt: $path" }
    [IO.File]::WriteAllText($path, ($value | ConvertTo-Json -Depth 9) + [char]10)
    $null = Assert-AirkCreatedOutput $path $private $sid
}
if ((HashFile $cases) -ne 'd030fe9e2fb50980f162b823bfe57b647215bb70c545a398b2f7a16aedcbde6b') {
    throw 'The preregistered actor prompt set changed'
}
$rows = @((Get-Content -LiteralPath $cases -Raw | ConvertFrom-Json).cases | Where-Object id -CEQ 'a17')
if ($rows.Count -ne 1) { throw 'Missing primary actor case' }
$c = $rows[0]
$task = [ordered]@{
    id=$name; repository='servicewire'; slot='a17'; kind='research'
    instruction=($c.prompt + [char]10 + [char]10 + "Begin by using Read on $($c.source_path) with offset $($c.initial_read.offset) and limit $($c.initial_read.limit). Then investigate the question using whichever files you need.")
}
if (Test-Path $study) { throw 'Use the immutable existing input receipts' }
foreach ($dir in $study,$snapshots,$homePath) {
    $null = Assert-AirkOutputParent $dir $private $sid
    $null = New-Item -Path $dir -ItemType Directory
    $null = Assert-AirkCreatedOutput $dir $private $sid
}
$copy = Join-Path $PSScriptRoot 'checked_cost_fixture.ps1'
& pwsh -NoProfile -File $copy -Mode CopySnapshot -Snapshot $source -Session $tree
if ($LASTEXITCODE -ne 0) { throw 'Guarded snapshot copy failed' }
$treeHash = & python -B -c 'import pathlib,sys;sys.path.insert(0,sys.argv[1]);from heron_g1_hook_replay import tree_hash;print(tree_hash(pathlib.Path(sys.argv[2])))' $PSScriptRoot $tree
if ($LASTEXITCODE -ne 0 -or $treeHash -ne '07ff7154559474f78e234a0116290d88e2d0b24e2493c448b4812efbe8925b71') { throw 'Unexpected source identity' }
$solver = Join-Path $homePath 'solver.json'
CheckedJson $solver $task
$task.series = 'Heron-4B'
$task.width = 'focused'
$task.rubric = @{facts=@(); external_grading='Judged blind against preregistered a17 assertions after both actors finish.'}
$taskPath = Join-Path $study 'a17-task.json'
CheckedJson $taskPath $task
$prepared = Join-Path $homePath 'prepared.json'
CheckedJson $prepared @{
    task=$name;task_sha256=(HashFile $taskPath);tree_sha256=$treeHash
    files=@(Get-ChildItem $tree -Recurse -File).Count
    runner_arguments=@('--task',$solver,'--snapshot',$tree,'--repo','servicewire','--arm','plain','--keep-work')
}
$old = Get-Content (Join-Path $campaignRoot 'study/heron/matched-inputs-r1/roster.json') -Raw | ConvertFrom-Json
CheckedJson (Join-Path $study 'roster.json') @{
    schema='airk.private.heron-matched-inputs/1'; snapshots=$snapshots;actor_profiles=$old.actor_profiles;excluded=$old.excluded
    tasks=@(@{id=$name;task=$taskPath;sha256=(HashFile $taskPath);prepared_sha256=(HashFile $prepared)})
}
Write-Output $study
