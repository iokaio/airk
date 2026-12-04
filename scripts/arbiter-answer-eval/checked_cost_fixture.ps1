# SPDX-License-Identifier: Apache-2.0
# Same-human fixture admission and Edit/Write ownership checks for a Windows cost session.
param([ValidateSet('Prepare','Audit','BeforeRead','BeforeTool','AfterTool','StageSkill','CopySnapshot','PrepareGatherReceipts','PrepareVerification','BeforeVerification','AfterVerification','BeforeReceipt','AfterReceipt')][string]$Mode,
      [Parameter(Mandatory)][string]$Session, [string]$Snapshot, [int]$Call, [string[]]$ExcludeExact = @(),
      [string]$OutputRoot = $env:AIRK_COST_OUTPUT_ROOT)
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
. (Join-Path $root 'scripts/dev/assert-human-execution.ps1')
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$identity = Assert-AirkHumanExecution $sid
$sessionPath = [IO.Path]::GetFullPath($Session)
$work = Join-Path $sessionPath 'work'
$approved = if ($OutputRoot) { Get-AirkCheckedPath $OutputRoot $OutputRoot } else { $root }
function Parent($p) { $null = Assert-AirkOutputPathObservation $p $approved $identity }
function Owned($p) {
    $item = Get-Item -Force -LiteralPath $p
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Unexpected link $p" }
    if ((Get-Acl -LiteralPath $p).GetOwner([Security.Principal.SecurityIdentifier]).Value -ne $sid) { throw "Foreign output $p" }
}
function NewDirectory($p) { Parent $p; $null = New-Item -ItemType Directory -Path $p; Owned $p }
if ($Mode -in 'BeforeReceipt','AfterReceipt') {
    $private = if ($OutputRoot) { $approved } else { Join-Path $root 'artifacts' }
    $null = Get-AirkCheckedPath $sessionPath $private
    $null = Assert-AirkOutputPathObservation $sessionPath $private $identity
    if ($Mode -eq 'AfterReceipt') { Owned $sessionPath }
    exit 0
}
if ($Mode -eq 'PrepareGatherReceipts') {
    $logs = Join-Path $sessionPath 'gather'
    Owned $logs
    Parent (Join-Path $logs 'companion-calls.jsonl')
    Parent (Join-Path $logs 'calls.jsonl')
    foreach ($i in 1..64) {
        foreach ($suffix in 'reply.json','wire','scores.json') {
            Parent (Join-Path $logs ('call-{0:d3}.{1}' -f $i,$suffix))
        }
    }
    exit 0
}
if ($Mode -in 'PrepareVerification','BeforeVerification','AfterVerification') {
    $logRoot = Join-Path $sessionPath 'verification'
    if ($Mode -eq 'PrepareVerification') {
        NewDirectory $logRoot
        Parent (Join-Path $sessionPath 'verification-profile.json')
        exit 0
    }
    if ($Call -lt 1) { throw 'Invalid verification call number' }
    $callDir = Join-Path $logRoot ([string]$Call)
    if ($Mode -eq 'BeforeVerification') {
        Parent $work
        Owned $work
        NewDirectory $callDir
        $temp = Join-Path $callDir 'tmp'
        NewDirectory $temp
        Parent (Join-Path $temp 'pytest.ini')
        Parent (Join-Path $callDir 'output.log')
        Parent (Join-Path $callDir 'result.json')
    } else {
        Owned $callDir
        foreach ($item in Get-ChildItem -LiteralPath $callDir -Recurse -Force) { Owned $item.FullName }
    }
    exit 0
}
if ($Mode -eq 'StageSkill') {
    $dir = $sessionPath
    foreach ($part in 'airkctl','skills','airk-tools') {
        $dir = Join-Path $dir $part
        NewDirectory $dir
    }
    $file = Join-Path $dir 'SKILL.md'
    Parent $file
    [IO.File]::Copy($Snapshot, $file)
    Owned $file
    exit 0
}
if ($Mode -in @('BeforeRead','BeforeTool','AfterTool')) {
    try {
        $hook = [Console]::In.ReadToEnd() | ConvertFrom-Json
        if ($Mode -eq 'BeforeRead') {
            $target = switch ($hook.tool_name) {
                'Read' { $hook.tool_input.file_path }
                'Grep' { $hook.tool_input.path }
                'Glob' { $hook.tool_input.path }
                default { throw 'Unexpected tool in study read guard' }
            }
            if (-not $target -and $hook.tool_name -eq 'Read') { throw 'Read file path is missing' }
            if ($target -match '^~') { throw 'Use a path within the working copy' }
            $target = if ($target) { [IO.Path]::GetFullPath([string]$target, $work) } else { $work }
            $null = Get-AirkCheckedPath $target $work
            $glob = if ($hook.tool_name -eq 'Glob') { $hook.tool_input.pattern } else { $hook.tool_input.glob }
            if ($glob -and ($glob -match '(^[\\/]|:|\.\.)')) { throw 'Study glob must stay within the selected folder' }
            exit 0
        }
        $p = [IO.Path]::GetFullPath([string]$hook.tool_input.file_path, $work)
        $null = Get-AirkCheckedPath $p $work
        if ($Mode -eq 'BeforeTool') {
            $missing = [Collections.Generic.Stack[string]]::new()
            $parentDir = [IO.Path]::GetDirectoryName($p)
            while (-not (Test-Path -LiteralPath $parentDir)) {
                $missing.Push($parentDir)
                $parentDir = [IO.Path]::GetDirectoryName($parentDir)
            }
            while ($missing.Count) { NewDirectory ($missing.Pop()) }
        }
        $null = Assert-AirkOutputPathObservation $p $work $identity
        if ($Mode -eq 'AfterTool') { Owned $p }
    } catch { [Console]::Error.WriteLine($_.Exception.Message); exit 2 }
    exit 0
}
if ($Mode -eq 'Audit') {
    Parent $work
    Owned $work
    foreach ($item in Get-ChildItem -LiteralPath $sessionPath -Recurse -Force) { Owned $item.FullName }
    exit 0
}
$source = [IO.Path]::GetFullPath($Snapshot)
if ($ExcludeExact.Count -and $Mode -ne 'CopySnapshot') { throw 'Exact exclusions only apply to baseline creation' }
$excluded = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
foreach ($rel in $ExcludeExact) {
    $path = [IO.Path]::GetFullPath($rel, $source)
    $null = Get-AirkCheckedPath $path $source
    if (-not [IO.File]::Exists($path)) { throw "Missing exact exclusion: $rel" }
    $null = $excluded.Add($path)
}
function CopyChecked($from,$to) {
    Assert-AirkCurrentToken $identity
    Assert-AirkDirectoryPolicy (Get-Acl -LiteralPath $to) $identity
    foreach ($item in Get-ChildItem -LiteralPath $from -Force) {
        if ($excluded.Contains($item.FullName)) { continue }
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Snapshot link $($item.Name)" }
        $dest = [IO.Path]::GetFullPath((Join-Path $to $item.Name))
        if ([IO.Path]::GetDirectoryName($dest) -ne $to -or (Test-Path -LiteralPath $dest)) {throw "Unexpected fixture output $dest"}
        if ($item.PSIsContainer) { NewDirectory $dest; CopyChecked $item.FullName $dest }
        else { [IO.File]::Copy($item.FullName,$dest); Owned $dest }
    }
}
if ($Mode -eq 'CopySnapshot') {
    NewDirectory $sessionPath
    CopyChecked $source $sessionPath
    exit 0
}
NewDirectory $sessionPath
NewDirectory $work
NewDirectory (Join-Path $sessionPath 'gather')
NewDirectory (Join-Path $sessionPath 'tmp')
CopyChecked $source $work
foreach ($name in 'tool.json','native-surface.json','unified-guidance.txt','mcp-config.json','stream.jsonl','stderr.log','answer.md','changes.patch','session.json') {
    Parent (Join-Path $sessionPath $name)
}
$logs = Join-Path $sessionPath 'gather'
Parent (Join-Path $logs 'calls.jsonl')
foreach ($i in 1..64) {
    foreach ($suffix in 'reply.json','wire','scores.json') {
        Parent (Join-Path $logs ('call-{0:d3}.{1}' -f $i,$suffix))
    }
}
