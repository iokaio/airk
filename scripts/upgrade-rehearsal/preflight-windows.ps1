# SPDX-License-Identifier: Apache-2.0
param(
    [Parameter(Mandatory)][ValidateSet('preflight','parent','audit','removal')][string]$Action,
    [Parameter(Mandatory)][string]$HumanSid,
    [string]$Path,
    [string]$TaskName,
    [string]$PathEntry
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
. (Join-Path $root 'scripts/dev/assert-human-execution.ps1')
$human = Assert-AirkHumanExecution $HumanSid
if ($Action -eq 'removal') {
    if (!$Path -or ![IO.Path]::IsPathFullyQualified($Path)) { throw 'A recorded program folder is required' }
    $entrypoint = Join-Path $Path 'bin\airk.exe'
    $tasks = @(Get-ScheduledTask | Where-Object {
        $_.TaskPath -eq '\' -and ($_.TaskName -eq $TaskName -or (
            $_.TaskName -match '^airk-service-[0-9a-f]{32}$' -and
            @($_.Actions | Where-Object { $_.Execute -and $_.Execute.Trim('"') -eq $entrypoint }).Count -gt 0))
    })
    $pathRemains = $false
    if ($PathEntry -and (Test-Path -LiteralPath 'HKCU:\Environment')) {
        $userPath = (Get-Item -LiteralPath 'HKCU:\Environment').GetValue(
            'Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        if ($userPath -isnot [string]) { throw 'The user PATH is not a string' }
        $pathRemains = ($userPath -split ';') -ccontains $PathEntry
    }
    $shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'AIRK Management.lnk'
    $app = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{1A421FBD-1C33-47AD-9770-AE490F2737CF}_is1'
    [pscustomobject]@{
        program = Test-Path -LiteralPath $Path
        startup_task = $tasks.Count -gt 0
        user_path = $pathRemains
        shortcut = Test-Path -LiteralPath $shortcut
        installed_app = Test-Path -LiteralPath $app
    } | ConvertTo-Json -Compress
    exit
}
if ($Action -ne 'preflight') {
    if ($Action -eq 'parent') { Assert-AirkOutputParent $Path $root $HumanSid | Out-Null }
    else { Assert-AirkCreatedOutput $Path $root $HumanSid | Out-Null }
    '{}'
    exit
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
