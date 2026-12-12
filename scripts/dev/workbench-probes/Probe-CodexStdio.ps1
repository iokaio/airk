# SPDX-License-Identifier: Apache-2.0
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('worker', 'terminal')][string]$Context,
    [Parameter(Mandatory)][string]$ExpectedSid,
    [switch]$IsolatedHome
)

$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../../..'))
. (Join-Path $root 'scripts/dev/assert-human-execution.ps1')
$identity = Assert-AirkHumanExecution $ExpectedSid
$ancestry = @()
$current = $PID
for ($index = 0; $index -lt 10 -and $current -gt 0; $index++) {
    $process = Get-CimInstance Win32_Process -Filter "ProcessId = $current"
    if (-not $process) { break }
    $ancestry += $process.Name
    $current = $process.ParentProcessId
}
$markers = @(Get-ChildItem Env: | Where-Object Name -Match '^CODEX_' | Select-Object -ExpandProperty Name)
$stamp = [DateTime]::UtcNow.ToString('yyyyMMddTHHmmssfff')
$init = '{"id":1,"method":"initialize","params":{"clientInfo":{"name":"airk_wb1c","version":"0.1.0"},"capabilities":{"experimentalApi":false}}}'
$launcher = Join-Path $PSScriptRoot 'Invoke-Probe.ps1'
$probe = @{
    Client = 'codex'
    Name = "wb1c-codex-$Context-$stamp"
    ExpectedSid = $ExpectedSid
    TimeoutSeconds = 20
    ClientArguments = @(
        '-c', "log_dir='{probeDir}'", '-c', "sqlite_home='{probeDir}'",
        '-c', 'project_doc_max_bytes=0', '-c', 'notify=[]', '-c', 'mcp_servers={}',
        'app-server', '--listen', 'stdio://'
    )
    ProtocolArguments = @('--input', $init, '--keep-stdin', '--stop-on', 'id=1')
}
if ($IsolatedHome) {
    $probe.ChildEnvironment = @{ CODEX_HOME = '{probeDir}' }
}
$result = & $launcher @probe
$receipt = Get-Content -LiteralPath $result.receipt -Raw | ConvertFrom-Json
$reply = @($receipt.events | Where-Object stream -eq stdout | ForEach-Object {
    try { $_.line | ConvertFrom-Json } catch { }
} | Where-Object id -eq 1 | Select-Object -First 1)
[pscustomobject]@{
    context = $Context
    isolatedHome = [bool]$IsolatedHome
    user = $identity.UserName
    ancestry = $ancestry
    codexEnvironmentNames = $markers
    initializeAcknowledged = ($reply.Count -eq 1 -and $null -ne $reply[0].result)
    rpcError = if ($reply.Count -eq 1) { $reply[0].error.code }
    outcome = $receipt.reason
    seconds = $receipt.elapsed_seconds
    jobMembers = $receipt.job_member_exits.PSObject.Properties.Name.Count
    allObservedMembersExited = $receipt.job_member_exits.PSObject.Properties.Value -notcontains $false
    stdoutLines = @($receipt.events | Where-Object stream -eq stdout).Count
    stderrLines = @($receipt.events | Where-Object stream -eq stderr).Count
    receipt = $result.receipt
} | ConvertTo-Json -Compress
