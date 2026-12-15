# SPDX-License-Identifier: Apache-2.0
param(
    [Parameter(Mandatory)][ValidateSet('preflight','parent','audit')][string]$Action,
    [Parameter(Mandatory)][string]$HumanSid,
    [string]$Path
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
. (Join-Path $root 'scripts/dev/assert-human-execution.ps1')
$human = Assert-AirkHumanExecution $HumanSid
if ($Action -ne 'preflight') {
    if ($Action -eq 'parent') { Assert-AirkOutputParent $Path $root $HumanSid | Out-Null }
    else { Assert-AirkCreatedOutput $Path $root $HumanSid | Out-Null }
    '{}'
    exit
}

$hostSystem = Get-CimInstance Win32_ComputerSystem
if ($hostSystem.Model -notmatch 'Virtual Machine|VMware|VirtualBox|KVM|QEMU|HVM domU') {
    throw 'Run the standalone Windows rehearsal in a disposable Windows VM.'
}
$local = [Environment]::GetFolderPath('LocalApplicationData')
$pointer = Join-Path $local 'AIRK/install-pointer/current.json'
$paths = @(
    (Join-Path $local 'AIRK'),
    (Join-Path $local 'AIRK Service'),
    (Join-Path $env:ProgramFiles 'AIRK'),
    (Join-Path ([Environment]::GetFolderPath('ApplicationData')) 'AIRK')
) | Where-Object { Test-Path -LiteralPath $_ -ErrorAction Stop }
$jobs = @(Get-ScheduledTask | Where-Object { $_.TaskName -match 'airk' } | ForEach-Object { $_.TaskPath + $_.TaskName })
$processes = @(Get-CimInstance Win32_Process | Where-Object {
    $_.Name -match '^(airk|airksvc|airkctl|airk-service|airk-launcher)(\.exe)?$'
} | Select-Object Name, ProcessId, ExecutablePath)
$registrations = @(foreach ($base in @('HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall',
    'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall',
    'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall')) {
    if (Test-Path $base) {
        Get-ChildItem $base | ForEach-Object { Get-ItemProperty $_.PSPath } |
            Where-Object { $_.DisplayName -match '^AIRK\b' -or $_.PSChildName -match '1A421FBD-1C33-47AD-9770-AE490F2737CF' } |
            ForEach-Object { $_.PSPath }
    }
})
[pscustomobject]@{
    pointer = $pointer
    identity = $human.UserSid
    paths = @($paths) + $registrations
    jobs = $jobs
    processes = $processes
} | ConvertTo-Json -Depth 4 -Compress
