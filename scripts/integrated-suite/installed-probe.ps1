# SPDX-License-Identifier: Apache-2.0
# Read-only observations. The suite bounds the lifetime of this process.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('modules','wal','program','forced-exit')][string]$Probe,
    [Parameter(Mandatory)][string]$Location,
    [Parameter(Mandatory)][string]$ExpectedSid,
    [int]$ServiceProcessId,
    [string]$ImageSha256,
    [string]$Instance,
    [string]$InstallId,
    [string]$Version,
    [string]$InventorySha256
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../dev/assert-human-execution.ps1')
. (Join-Path $PSScriptRoot 'SuiteBinding.ps1')
$PSNativeCommandUseErrorActionPreference = $false
$identity = Assert-AirkHumanExecution $ExpectedSid
function Check([bool]$Condition, [string]$Code, [string]$Detail) {
    if (!$Condition) { throw "${Code}: $Detail" }
}
$locationPath = (Resolve-Path -LiteralPath $Location).ProviderPath
function OwnedFile([string]$Path) {
    $file = Get-Item -Force -LiteralPath $Path
    Check (!$file.PSIsContainer -and !($file.Attributes -band [IO.FileAttributes]::ReparsePoint)) 'unexpected_file_type' $Path
    Check ((Get-Acl -LiteralPath $Path).GetOwner([Security.Principal.SecurityIdentifier]).Value -eq $ExpectedSid) 'foreign_file_owner' $Path
    $file
}

function Read-Registry {
    $database = Join-Path $locationPath 'service-1.4.sqlite3'
    Get-AirkCheckedPath $database $locationPath | Out-Null
    $file = OwnedFile $database
    # A SQLite connection may create or checkpoint sidecars. Read the format
    # header directly so the probe cannot change the observation it reports.
    $stream = [IO.File]::Open($file.FullName, 'Open', 'Read', [IO.FileShare]'ReadWrite, Delete')
    try {
        $header = [byte[]]::new(100)
        $stream.ReadExactly($header)
    } finally { $stream.Dispose() }
    Check ([Text.Encoding]::ASCII.GetString($header,0,16) -ceq "SQLite format 3`0") 'registry_header_invalid' $database
    Check ($header[18] -eq 2 -and $header[19] -eq 2) 'registry_journal_mode' "expected $Probe, got $($header[18])/$($header[19])"
    $files = @($file.FullName)
    foreach ($suffix in '-wal','-shm') { $files += (OwnedFile ($database + $suffix)).FullName }
    @{ journal = $Probe; files = $files; owner_sid = $identity.UserSid }
}

function Read-Modules {
    $image = OwnedFile $locationPath
    Check ($image.Name -ieq 'airksvc.exe' -and $ImageSha256 -match '^[a-f0-9]{64}$' -and
        (Get-FileHash -LiteralPath $image.FullName).Hash -ieq $ImageSha256) 'service_image_mismatch' $locationPath
    $process = [Diagnostics.Process]::GetProcessById($ServiceProcessId)
    try {
        $null = $process.Handle
        $cim = Get-CimInstance Win32_Process -Filter "ProcessId = $ServiceProcessId"
        Check ($null -ne $cim -and (Invoke-CimMethod -InputObject $cim -MethodName GetOwnerSid).Sid -eq $ExpectedSid -and
            $process.MainModule.FileName -ieq $image.FullName -and $cim.ExecutablePath -ieq $image.FullName) 'service_process_mismatch' "$ServiceProcessId"
        $started = $process.StartTime.ToUniversalTime().ToString('o')
        if ($Probe -eq 'forced-exit') {
            $airk = (OwnedFile (Join-Path $image.Directory.Parent.FullName 'bin/airk.exe')).FullName
            $printed = @(& $airk service status --json 2>&1)
            $exit = $LASTEXITCODE
            $complaint = @($printed | Where-Object { $_ -is [Management.Automation.ErrorRecord] })
            $health = Read-ServiceHealth (@($printed | Where-Object { $_ -isnot [Management.Automation.ErrorRecord] }) -join "`n") ($complaint -join "`n") $exit
            Check ($Instance -cmatch '^[a-f0-9]{32}$' -and $health.instance -ceq $Instance -and
                $health.user -eq $ExpectedSid -and $health.process_id -eq $process.Id -and $health.executable_sha256 -ieq $ImageSha256 -and
                !$process.HasExited) 'forced_stop_identity_changed' $Instance
            $process.Kill()
            Check ($process.WaitForExit(12000)) 'forced_stop_deadline' $Instance
            return @{ instance = $Instance; pid = $ServiceProcessId; started_utc = $started; sha256 = $ImageSha256 }
        }
        $modules = @($process.Modules | ForEach-Object FileName | Sort-Object -Unique)
        Check (!$process.HasExited -and $modules.Count -gt 0 -and $image.FullName -in $modules) 'service_module_census_incomplete' "$ServiceProcessId"
        $accelerators = @($modules | Where-Object { [IO.Path]::GetFileName($_) -match '^(?:nvcuda|nvml|cudart|cudnn|cublas|cufft|curand|nvinfer|vulkan|opencl|directml|d3d12|dxcore|amdhip|hipblas|rocblas|ze_loader|openvino_intel_(?:gpu|npu))' })
        Check (!$accelerators.Count) 'accelerator_module_loaded' ($accelerators -join ', ')
        @{ pid = $ServiceProcessId; image = $image.FullName; sha256 = $ImageSha256; created_utc = $started; modules = $modules }
    } finally { $process.Dispose() }
}

function Read-GeneratedProgramFiles($Record) {
    $target = Get-AirkCheckedPath (Join-Path $locationPath $Record.executables.airkctl.path) $locationPath
    $notePath = Join-Path $locationPath 'airkctl-aliases.txt'
    $noteOwnerPath = Join-Path $locationPath 'cli-alias-note-owner.json'
    $aliasOwnerPath = Join-Path $locationPath 'cli-alias-owner.json'
    $note = OwnedFile $notePath
    $owner = OwnedFile $noteOwnerPath
    Check ($note.Length -le 32768 -and $owner.Length -le 32768) 'alias_note_size' $locationPath
    $receipt = Get-Content -LiteralPath $owner.FullName -Raw | ConvertFrom-Json -AsHashtable
    Check ($receipt.schema -ceq 'airk-cli-alias-note/1' -and $receipt.install_id -ceq $InstallId -and
        $receipt.target -ieq $target -and $receipt.note_sha256 -cmatch '^[a-f0-9]{64}$' -and
        (Get-FileHash -LiteralPath $note.FullName).Hash -ieq $receipt.note_sha256) 'alias_note_binding' $locationPath
    'airkctl-aliases.txt'
    'cli-alias-note-owner.json'
    if ($null -ne $receipt.alias) {
        Check ($receipt.alias -cmatch '^[A-Za-z][A-Za-z0-9_-]{0,31}$') 'alias_note_name' $locationPath
        $launcher = OwnedFile (Join-Path (Split-Path $target) ($receipt.alias + '.cmd'))
        $aliasOwner = OwnedFile $aliasOwnerPath
        Check ($launcher.Length -le 32768 -and $aliasOwner.Length -le 32768) 'alias_launcher_size' $locationPath
        $alias = Get-Content -LiteralPath $aliasOwner.FullName -Raw | ConvertFrom-Json -AsHashtable
        Check ($alias.schema -ceq 'airk-cli-alias-owner/1' -and $alias.install_id -ceq $InstallId -and
            $alias.alias -ceq $receipt.alias -and $alias.target -ieq $target -and $alias.launcher_path -ieq $launcher.FullName -and
            $alias.launcher_sha256 -cmatch '^[a-f0-9]{64}$' -and
            (Get-FileHash -LiteralPath $launcher.FullName).Hash -ieq $alias.launcher_sha256) 'alias_launcher_binding' $locationPath
        'cli-alias-owner.json'
        [IO.Path]::GetRelativePath($locationPath, $launcher.FullName).Replace('\','/')
    }
    $pathReceipt = Join-Path $locationPath 'user-path-owner.txt'
    if (Test-Path -LiteralPath $pathReceipt) {
        $file = OwnedFile $pathReceipt
        Check ($file.Length -le 262144) 'path_receipt_size' $locationPath
        $lines = [IO.File]::ReadAllLines($file.FullName)
        Check ($lines.Count -eq 6 -and $lines[0] -ceq 'airk-user-path/1' -and
            $lines[1] -ceq 'owned' -and $lines[2] -ieq (Split-Path $target) -and $lines[3] -cin '0','1' -and
            $lines[5] -ceq ($lines[2] + $(if ($lines[4]) { ';' + $lines[4] }))) 'path_receipt_binding' $locationPath
        'user-path-owner.txt'
    }
}

function Read-Program {
    $inventoryPath = Join-Path $locationPath 'payload-inventory.json'
    Check ($InventorySha256 -match '^[a-f0-9]{64}$' -and (Get-FileHash -LiteralPath $inventoryPath).Hash -ieq $InventorySha256) 'payload_inventory_digest' $inventoryPath
    $inventory = Get-Content -LiteralPath $inventoryPath -Raw | ConvertFrom-Json -AsHashtable
    $record = Get-Content -LiteralPath (Join-Path $locationPath 'install-record.json') -Raw | ConvertFrom-Json -AsHashtable
    $handoff = Get-Content -LiteralPath (Join-Path $locationPath 'wrapper-handoff.json') -Raw | ConvertFrom-Json -AsHashtable
    Check ($inventory.schema -ceq 'airk-service-payload/1' -and $inventory.version -ceq $Version -and $inventory.files.Count -gt 0 -and
        $record.install_id -ceq $InstallId -and $record.version -ceq $Version -and $record.installed_by.installer -ceq 'inno' -and
        $handoff.schema -ceq 'airk-inno-handoff/1' -and $handoff.install_id -ceq $InstallId -and $handoff.version -ceq $Version -and
        $handoff.operation_id -ceq $record.installed_by.operation_id -and $handoff.uninstaller.path -cmatch '^unins[0-9]{3}\.exe$' -and
        $handoff.data.path -ceq [IO.Path]::ChangeExtension($handoff.uninstaller.path,'dat')) 'program_inventory_binding' $locationPath
    $expected = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($name in @($inventory.files.Keys) + @('payload-inventory.json','install-record.json','wrapper-handoff.json',$handoff.uninstaller.path,$handoff.data.path)) {
        Check ($expected.Add($name)) 'duplicate_program_entry' $name
    }
    $generated = @(Read-GeneratedProgramFiles $record)
    foreach ($name in $generated) { Check ($expected.Add($name)) 'duplicate_program_entry' $name }
    $messages = [IO.Path]::ChangeExtension($handoff.uninstaller.path,'msg')
    $found = @()
    foreach ($entry in Get-ChildItem -LiteralPath $locationPath -Recurse -Force) {
        $name = [IO.Path]::GetRelativePath($locationPath,$entry.FullName).Replace('\','/')
        Check (!($entry.Attributes -band [IO.FileAttributes]::ReparsePoint)) 'linked_program_entry' $name
        if ($entry.PSIsContainer) {
            Check ([bool](Get-ChildItem -Force -LiteralPath $entry.FullName | Select-Object -First 1)) 'empty_program_directory' $name
        } else {
            if ($name -ceq $messages -or $name -cin $generated) {
                $null = OwnedFile $entry.FullName
                $streams = @(Get-Item -LiteralPath $entry.FullName -Stream '*')
                Check ($entry.LinkType -ne 'HardLink' -and $streams.Count -eq 1 -and $streams[0].Stream -ceq ':$DATA') 'unsafe_generated_program_file' $name
                if ($name -cin $generated) { Check ($expected.Remove($name)) 'unlisted_program_file' $name }
            } else {
                Check ($expected.Remove($name)) 'unlisted_program_file' $name
            }
            $expectedBytes = $inventory.files[$name]
            if ($name -ceq $handoff.uninstaller.path) { $expectedBytes = $handoff.uninstaller }
            if ($name -ceq $handoff.data.path) { $expectedBytes = $handoff.data }
            if ($expectedBytes) {
                Check ($entry.Length -eq $expectedBytes.bytes -and (Get-FileHash -LiteralPath $entry.FullName).Hash -ieq $expectedBytes.sha256) 'program_file_changed' $name
            }
            $found += $name
        }
    }
    Check ($expected.Count -eq 0) 'missing_program_files' ($expected -join ', ')
    @{ install_id = $InstallId; version = $Version; inventory_sha256 = $InventorySha256; files = @($found | Sort-Object) }
}

try {
    $result = switch ($Probe) {
        'modules' { Read-Modules }
        'forced-exit' { Read-Modules }
        'program' { Read-Program }
        default { Read-Registry }
    }
    $result | ConvertTo-Json -Depth 8
} catch {
    [Console]::Error.WriteLine("$Probe probe failed: $($_.Exception.Message)")
    exit 1
}
