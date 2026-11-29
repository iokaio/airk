# SPDX-License-Identifier: Apache-2.0
# Emit new blinded packet paths for settled tracing rows. Keep mapping outside the judge directory.
param(
    [Parameter(Mandatory)][string[]]$Series,
    [Parameter(Mandatory)][string]$Roster,
    [Parameter(Mandatory)][string]$Judging
)
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
. (Join-Path $root 'scripts/dev/assert-human-execution.ps1')
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$identity = Assert-AirkHumanExecution $sid
$private = Join-Path $root 'artifacts'
$queue = Get-AirkCheckedPath ([IO.Path]::GetFullPath($Judging)) $private
$encoding = [Text.UTF8Encoding]::new($false)

function Ensure-Folder($path) {
    $null = Assert-AirkOutputPathObservation $path $private $identity
    if (-not (Test-Path -LiteralPath $path)) { $null = [IO.Directory]::CreateDirectory($path) }
    $null = Assert-AirkCreatedOutput -Path $path -Root $private -ExpectedSid $sid
}

function Write-NewReceipt($path, $bytes) {
    $null = Assert-AirkOutputPathObservation $path $private $identity
    $stage = "$path.$([guid]::NewGuid().ToString('N')).tmp"
    $null = Assert-AirkOutputPathObservation $stage $private $identity
    [IO.File]::WriteAllBytes($stage, $bytes)
    $null = Assert-AirkCreatedOutput -Path $stage -Root $private -ExpectedSid $sid
    [IO.File]::Move($stage, $path, $false)
    $null = Assert-AirkCreatedOutput -Path $path -Root $private -ExpectedSid $sid
}

function JsonBytes($record) {
    return ,$encoding.GetBytes(($record | ConvertTo-Json -Depth 12) + [char]10)
}

function Stage-Session($seriesPath, $row) {
    if ($row.session -cnotmatch '^[a-zA-Z0-9_-]+\.[a-zA-Z0-9_-]+\.r[1-9][0-9]*$') { throw 'Invalid session name' }
    $session = Join-Path $seriesPath $row.session
    $task = $rosterData.tasks | Where-Object id -CEQ $row.task
    if (-not $task -or (Get-FileHash -LiteralPath $task.task).Hash -ne $task.sha256) { throw 'Frozen task mismatch' }
    $rubric = (Get-Content -Raw -LiteralPath $task.task | ConvertFrom-Json).rubric
    $answerPath = Join-Path $session 'answer.md'
    $answer = [IO.File]::ReadAllText($answerPath)
    $answerHash = (Get-FileHash -LiteralPath $answerPath).Hash
    $grade = Get-Content -Raw -LiteralPath (Join-Path $session 'grade/grade.json') | ConvertFrom-Json
    if ($grade.kind -ne 'research' -or $grade.task_sha256 -ne $task.sha256 -or
        $grade.answer.Replace([string][char]13,'') -cne $answer.Replace([string][char]13,'')) { throw 'Unmatched grade' }
    if ($answer -match '(?i)Heron-part|agent-cost[\\/]|[.](plain|cover-only|small-map|default-map)[.]r\d') {
        throw 'Answer contains a session identifier and needs blinded review'
    }
    $prior = $bySession[$session]
    $id = if ($prior) { $prior.packet } else { [guid]::NewGuid().ToString('N') }
    $path = Join-Path $packets "$id.json"
    if ($prior) {
        if ($prior.answer_sha256 -ne $answerHash) { throw 'Previously mapped answer changed' }
        if (Test-Path -LiteralPath $path) {
            if ((Get-FileHash -LiteralPath $path).Hash -ne $prior.packet_sha256) { throw 'Previously staged packet changed' }
            return
        }
    }
    $source = Join-Path $rosterData.snapshots "$($task.id)/tree"
    $bytes = JsonBytes ([ordered]@{packet=$id; source_root=$source; rubric=$rubric; answer=$answer})
    $digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
    if ($prior -and $prior.packet_sha256 -ne $digest) { throw 'Packet cannot be reconstructed from mapped inputs' }
    if (-not $prior) {
        $record = [ordered]@{packet=$id; session=$session; answer_sha256=$answerHash; packet_sha256=$digest}
        Write-NewReceipt (Join-Path $mapping "$id.json") (JsonBytes $record)
        $bySession[$session] = $record
    }
    Write-NewReceipt $path $bytes
    Write-Output $path
}

$mutexName = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($encoding.GetBytes($queue.ToLowerInvariant())))
$mutex = [Threading.Mutex]::new($false, "Local\AIRK-Heron-$mutexName")
try {
    try { $locked = $mutex.WaitOne(30000) } catch [Threading.AbandonedMutexException] { $locked = $true }
    if (-not $locked) { throw 'A grading queue writer is still active' }
    Ensure-Folder $queue
    $packets = Join-Path $queue 'packets'
    $mapping = Join-Path $queue 'mapping'
    Ensure-Folder $packets
    Ensure-Folder $mapping
    $rosterData = Get-Content -Raw -LiteralPath $Roster | ConvertFrom-Json
    $bySession = @{}
    foreach ($file in Get-ChildItem -LiteralPath $mapping -Filter '*.json' -File) {
        $entry = Get-Content -Raw -LiteralPath $file.FullName | ConvertFrom-Json
        if ($entry.packet -cnotmatch '^[0-9a-f]{32}$' -or $bySession.ContainsKey($entry.session)) { throw 'Invalid or duplicate mapping' }
        $bySession[$entry.session] = $entry
    }
    foreach ($directory in $Series) {
        $seriesPath = (Resolve-Path -LiteralPath $directory).Path
        foreach ($row in Get-Content -LiteralPath (Join-Path $seriesPath 'series.jsonl') | ConvertFrom-Json) {
            if ($row.kind -eq 'research' -and $row.completed) { Stage-Session $seriesPath $row }
        }
    }
} finally {
    if ($locked) { $mutex.ReleaseMutex() }
    $mutex.Dispose()
}
