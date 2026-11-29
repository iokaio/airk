# SPDX-License-Identifier: Apache-2.0
# Write a complete, newly named private Heron transcript export as the interactive human.
param([Parameter(Mandatory)][string]$Destination, [switch]$RefreshDashboard)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
. (Join-Path $root 'scripts/dev/assert-human-execution.ps1')
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$identity = Assert-AirkHumanExecution $sid
$private = Join-Path $root 'artifacts'
$dest = Get-AirkCheckedPath $Destination $private
function Parent([string]$Path) { $null = Assert-AirkOutputPathObservation $Path $private $identity }
function Owned([string]$Path) {
    Parent $Path
    if ((Get-Acl -LiteralPath $Path).GetOwner([Security.Principal.SecurityIdentifier]).Value -ne $sid) { throw "Foreign output: $Path" }
}
function New-Folder([string]$Path) {
    Parent $Path
    $null = New-Item -Path $Path -ItemType Directory -ErrorAction Stop
    Owned $Path
}
$plan = [Console]::In.ReadToEnd() | ConvertFrom-Json -AsHashtable
if ($RefreshDashboard) {
    if ($plan.Count -ne 1 -or !$plan.Contains('index.html') -or (Split-Path $dest -Leaf) -notin 'part2-map-review','part1-hook-review') { throw 'Unexpected dashboard destination or content' }
    if (!(Test-Path -LiteralPath $dest)) { New-Folder $dest }
    Owned $dest
    $path = Get-AirkCheckedPath (Join-Path $dest 'index.html') $dest
    Parent $path
    if (Test-Path -LiteralPath $path) { Owned $path }
    $stage = "$path.$([guid]::NewGuid().ToString('N')).tmp"
    Parent $stage
    $bytes = [Convert]::FromBase64String($plan['index.html'])
    [IO.File]::WriteAllBytes($stage, $bytes)
    Owned $stage
    if ((Get-FileHash -LiteralPath $stage).Hash -ne [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))) { throw 'Dashboard verification failed' }
    [IO.File]::Move($stage, $path, $true)
    Owned $path
    return
}
if (!$plan.Contains('index.html') -or !$plan.Contains('manifest.json')) { throw 'Incomplete report' }
if (Test-Path -LiteralPath $dest) { throw 'Report output already exists' }
New-Folder $dest
foreach ($entry in $plan.GetEnumerator()) {
    $parts = $entry.Key.Split('/')
    if ($entry.Key -notin 'index.html','manifest.json' -and $entry.Key -notmatch '^[A-Za-z0-9][A-Za-z0-9_.-]*\.r[1-9][0-9]*/(plain|cover-only|edit-only|small-map|default-map|study-no4b|study-4b)/[0-9]+-[a-zA-Z]+\.txt$') { throw 'Unexpected report entry' }
    $path = $dest
    for ($i = 0; $i -lt $parts.Count - 1; $i++) {
        $path = Get-AirkCheckedPath (Join-Path $path $parts[$i]) $dest
        if (!(Test-Path -LiteralPath $path)) { New-Folder $path }
        Owned $path
    }
    $path = Get-AirkCheckedPath (Join-Path $path $parts[-1]) $dest
    Parent $path
    $bytes = [Convert]::FromBase64String($entry.Value)
    $stream = [IO.File]::Open($path, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
    try { $stream.Write($bytes); $stream.Flush($true) } finally { $stream.Dispose() }
    Owned $path
    $digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
    if ((Get-FileHash -LiteralPath $path).Hash -ne $digest) { throw "Report byte verification failed: $path" }
}
