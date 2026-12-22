# SPDX-License-Identifier: Apache-2.0
# Shared Windows mechanics for Invoke-KeepDataSuite.ps1. Loaded only for a live run.

function Require([bool]$Condition, [string]$Message) {
    if (!$Condition) { throw $Message }
}

function Get-LocalPath([string]$Path) {
    Get-AirkCheckedPath $Path $local
}

function New-OwnedDirectory([string]$Path, [string]$Root) {
    if ([IO.Directory]::Exists($Path)) { return }
    New-OwnedDirectory ([IO.Path]::GetDirectoryName($Path)) $Root
    Assert-AirkOutputPathObservation $Path $Root $identity | Out-Null
    [IO.Directory]::CreateDirectory($Path) | Out-Null
    Assert-AirkCreatedOutput $Path $Root $ExpectedSid | Out-Null
}

function Write-Json([string]$Name, $Value, [string]$Folder = $receipt) {
    $file = Join-Path $Folder "$Name.json"
    Assert-AirkOutputPathObservation $file $checkout $identity | Out-Null
    $stream = [IO.File]::Open($file, [IO.FileMode]::CreateNew)
    try {
        $writer = [IO.StreamWriter]::new($stream, [Text.UTF8Encoding]::new($false))
        try { $writer.Write((ConvertTo-Json -InputObject $Value -Depth 100)) } finally { $writer.Dispose() }
    } finally { $stream.Dispose() }
    Assert-AirkCreatedOutput $file $checkout $ExpectedSid | Out-Null
}

function Resolve-Artifact([string]$Path, [string]$Sha256, [switch]$Signed) {
    $resolved = (Resolve-Path -LiteralPath $Path).Path
    Require ((Get-FileHash -LiteralPath $resolved -Algorithm SHA256).Hash -eq $Sha256) "Artifact digest mismatch for $resolved."
    if ($Signed) { Assert-InnoSignature $resolved }
    $resolved
}

function Assert-InnoSignature([string]$Path) {
    $signature = Get-AuthenticodeSignature -LiteralPath $Path
    Require ($signature.Status -eq 'Valid' -and $signature.SignerCertificate.Subject -match '(?:^|,\s*)(?:CN|O)=Ioka LLC(?:,|$)') "Unverified Inno executable at $Path."
}

function Get-FreeBytes([string]$Path) {
    [IO.DriveInfo]::new([IO.Path]::GetPathRoot($Path)).AvailableFreeSpace
}

function Check-FreeSpace([long]$Additional = 0) {
    Require ((Get-FreeBytes $local) -ge ($FreeFloorGiB * 1GB + $Additional)) 'LocalAppData lacks the remaining write capacity.'
    foreach ($path in @($receipt, $env:TEMP)) {
        Require ((Get-FreeBytes $path) -ge ($FreeFloorGiB * 1GB)) "The run reached its disk-space floor at $path."
    }
    Require ((Get-FreeBytes $local) -ge ($startFree - $ReserveGiB * 1GB + $Additional)) 'The run reached its LocalAppData write reservation.'
}

function Get-OwnedEntries([string]$Path) {
    $Path = Get-LocalPath $Path
    if (!(Test-Path -LiteralPath $Path)) { return }
    Assert-AirkOutputPathObservation $Path $local $identity | Out-Null
    $item = Get-Item -LiteralPath $Path -Force
    $item
    if ($item.PSIsContainer) {
        Assert-AirkDirectoryPolicy (Get-Acl -LiteralPath $Path) $identity
        foreach ($child in Get-ChildItem -LiteralPath $Path -Force) {
            Get-OwnedEntries $child.FullName
        }
    }
}

function Remove-OwnedTree([string]$Path) {
    $owned = Get-AirkCheckedPath $Path $scratch
    # Inspect the complete settled tree before a recursive delete. No reparse
    # points or foreign-owned descendants may enter the delete set.
    Get-OwnedEntries $owned | Out-Null
    if (Test-Path -LiteralPath $owned) { Remove-Item -LiteralPath $owned -Recurse -Force }
    Require (!(Test-Path -LiteralPath $owned)) "Cleanup left $owned."
}

function Get-Census([string[]]$Roots) {
    foreach ($root in $Roots) {
        foreach ($entry in Get-OwnedEntries $root | Where-Object { !$_.PSIsContainer } | Sort-Object FullName) {
            [pscustomobject]@{ root = $root; path = $entry.FullName; bytes = $entry.Length
                sha256 = (Get-FileHash -LiteralPath $entry.FullName -Algorithm SHA256).Hash }
        }
    }
}

function Assert-KeptData($Layout, $Before) {
    Require ([IO.Directory]::Exists($Layout.data) -and [IO.Directory]::Exists($Layout.state)) 'Keep removed a data or state directory.'
    # Uninstall adds native state receipts and clears service-specific runtime
    # files. The stopped index-data bytes themselves must survive unchanged.
    $after = @(Get-Census @($Layout.data))
    $expected = @($Before | Where-Object root -eq $Layout.data)
    Require ($expected.Count -gt 0 -and (ConvertTo-Json -InputObject $after -Compress) -ceq
        (ConvertTo-Json -InputObject $expected -Compress)) 'Stopped index data changed during removal or between fixture cases.'
}

function Get-RecoveryParents {
    @(Get-ChildItem -LiteralPath $local -Force -Directory -Filter 'airk-setup-recovery-*').FullName
}

function Invoke-Logged([string]$Name, [string]$Exe, [string[]]$Words, [string]$Directory = $cwd,
    [switch]$Gui, [switch]$Setup, [int]$Seconds = 120) {
    Assert-AirkCurrentToken $identity
    Check-FreeSpace
    $script:serial++
    $label = '{0:D4}-{1}' -f $serial, $Name
    $stdout = Join-Path $receipt "$label.stdout.txt"
    $stderr = Join-Path $receipt "$label.stderr.txt"
    foreach ($file in $stdout, $stderr) {
        Assert-AirkOutputPathObservation $file $checkout $identity | Out-Null
    }
    $privateTemp = Join-Path $processTemp $label
    New-OwnedDirectory $privateTemp $local
    if ($Setup) {
        $before = @(Get-RecoveryParents)
        Assert-AirkDirectoryPolicy (Get-Acl -LiteralPath $local) $identity
        Assert-AirkDirectoryPolicy (Get-Acl -LiteralPath $processTemp) $identity
        if ([IO.Directory]::Exists($authority)) {
            Get-OwnedEntries $authority | Out-Null
        } else {
            $authorityParent = [IO.Path]::GetDirectoryName($authority)
            if ([IO.Directory]::Exists($authorityParent)) {
                Assert-AirkOutputPathObservation $authority $local $identity | Out-Null
            } else {
                Assert-AirkOutputPathObservation $authorityParent $local $identity | Out-Null
            }
        }
    }
    # Start-Process joins ArgumentList into a Windows command line. Quote each
    # whole argument, including an Inno /DIR=... or /LOG=... containing spaces.
    $arguments = ($Words | ForEach-Object {
        Require ($_ -notmatch '["\x00-\x1f]') 'An argument contains an unsupported quote or control character.'
        '"' + ($_ -replace '(\\+)$', '$1$1') + '"'
    }) -join ' '
    $options = @{
        FilePath = $Exe; ArgumentList = $arguments; WorkingDirectory = $Directory
        RedirectStandardOutput = $stdout; RedirectStandardError = $stderr; PassThru = $true
    }
    if (!$Gui) { $options.WindowStyle = 'Hidden' }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $oldTemp = $env:TEMP
    $oldTmp = $env:TMP
    try {
        $env:TEMP = $privateTemp
        $env:TMP = $privateTemp
        $process = Start-Process @options
    } finally {
        $env:TEMP = $oldTemp
        $env:TMP = $oldTmp
    }
    try {
        $overBudget = $false
        do {
            $finished = $process.WaitForExit(1000)
            try { Check-FreeSpace } catch { $overBudget = $true }
        } until ($finished -or $clock.Elapsed.TotalSeconds -ge $Seconds)
        $exitCode = if ($finished) { $process.ExitCode }
        Write-Json $label @{
            exe = $Exe; argv = $Words; cwd = $Directory; started_pid = $process.Id
            exit_code = $exitCode; elapsed_ms = $clock.ElapsedMilliseconds; stdout = $stdout; stderr = $stderr
        }
        if (!$finished) {
            $script:actionUnsettled = $true
            throw "$Name did not exit within $Seconds seconds. Its process and original recovery information are in $label.json."
        }
        Assert-AirkCreatedOutput $stdout $checkout $ExpectedSid | Out-Null
        Assert-AirkCreatedOutput $stderr $checkout $ExpectedSid | Out-Null
        if ($Setup) {
            foreach ($recovery in @(Get-RecoveryParents | Where-Object { $_ -notin $before })) {
                Get-OwnedEntries $recovery | Out-Null
            }
            Get-OwnedEntries $authority | Out-Null
        }
        Get-OwnedEntries $privateTemp | Out-Null
        Require (!$overBudget) "$Name crossed the admitted disk budget."
        [pscustomobject]@{ exitCode = $exitCode; stdout = $stdout; stderr = $stderr }
    } finally { $process.Dispose() }
}

function Read-JsonResult($Result) {
    Require ($Result.exitCode -eq 0) "Command exited $($Result.exitCode). See $($Result.stderr)."
    Get-Content -LiteralPath $Result.stdout -Raw | ConvertFrom-Json -AsHashtable -Depth 100
}

function Invoke-Json([string]$Name, [string]$Cli, [string[]]$Words, [string]$Directory = $cwd) {
    Read-JsonResult (Invoke-Logged $Name $Cli ($Words + @('--output', 'json')) $Directory)
}

# One public command of the candidate. An expected refusal returns that error instead of the data.
function Invoke-Public([string]$Name, [string]$Cli, [string[]]$Words, [string]$Directory = $cwd, [hashtable]$Refusal) {
    $result = Invoke-Logged $Name $Cli ($Words + '--json') $Directory
    Read-PublicReply (Get-PublicName $Words) (Read-Captured $result.stdout) (Read-Captured $result.stderr) $result.exitCode $Refusal
}

function Read-Captured([string]$Path) { [IO.File]::ReadAllText($Path) }

# Setup chooses the storage folders of a managed installation. Name them once
# its install ID is known.
function Set-ManagedStorage($Layout, [string]$Version, [string]$InstallId) {
    $places = Get-StorageFolders $Version $InstallId
    foreach ($key in $places.Keys) { $Layout[$key] = Join-Path $Layout.root $places[$key] }
}

function New-Layout([string]$Root, [string]$Program) {
    @{
        root = $Root; program = $Program; data = Join-Path $Root 'data/indexes'
        state = Join-Path $Root 'state/service'; cache = Join-Path $Root 'cache/service'; logs = Join-Path $Root 'logs/service'
    }
}

function Get-CliPath($Layout, [string]$Kind) {
    Require ($Kind -eq 'inno') 'The keep-data runner supports managed Inno installations only.'
    Join-Path $Layout.program 'bin/airk.exe'
}

function Get-Integration($Layout) {
    $bin = Join-Path $Layout.program 'bin'
    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    $login = @(foreach ($task in Get-ScheduledTask) {
        foreach ($action in $task.Actions) {
            if (!$action.Execute) { continue }
            $executable = $action.Execute.Trim('"')
            if ($executable.StartsWith($Layout.program + '\', [StringComparison]::OrdinalIgnoreCase) -and
                $action.Arguments -match 'service-login') {
                $principal = $task.Principal.UserId
                if ($principal -notmatch '^S-1-') {
                    $principal = ([Security.Principal.NTAccount]::new($principal)).Translate([Security.Principal.SecurityIdentifier]).Value
                }
                if ($principal -eq $ExpectedSid) { "$($task.TaskPath)$($task.TaskName)" }
            }
        }
    })
    @{
        path = @($userPath -split ';' | Where-Object { $_.Trim().Trim('"').TrimEnd('\', '/') -ieq $bin }).Count -gt 0
        login = $login
    }
}

function Read-SetupOwner {
    # Native setup owns this format and admission. The harness only observes
    # the stage and location so cleanup cannot erase a still-needed receipt.
    $file = Join-Path $authority 'active-setup.json'
    if (![IO.File]::Exists($file)) { return }
    Assert-AirkOutputPathObservation $file $local $identity | Out-Null
    $owner = Get-Content -LiteralPath $file -Raw | ConvertFrom-Json -AsHashtable -Depth 100
    Require ($owner.schema -eq 'airk-active-setup/1' -and $owner.operation.operation_id -match '^[a-f0-9]{32}$') 'The setup owner is unreadable.'
    $owner
}

function Test-EmptySlot {
    if ((Test-Path -LiteralPath $pointer) -or (Test-Path -LiteralPath $app)) { return $false }
    $owner = Read-SetupOwner
    !$owner -or ($owner.stage -eq 'settled' -and $owner.operation.kind -in 'uninstall','purge')
}

function Read-Installation([string]$Name, $Layout, [string]$Kind, [string]$Version, [switch]$RetainedStorage) {
    $cli = Get-LocalPath (Get-CliPath $Layout $Kind)
    Require ([IO.File]::Exists($cli) -and (Test-Path -LiteralPath $pointer) -and
        ((Test-Path -LiteralPath $app) -eq ($Kind -eq 'inno'))) "Expected a registered $Kind installation at $cli."
    Assert-AirkOutputPathObservation $cli $local $identity | Out-Null
    Assert-InnoSignature $cli
    $form = if ($Version) { $Version }
        else { (Get-Content -LiteralPath (Join-Path $Layout.program 'install-record.json') -Raw | ConvertFrom-Json).version }
    $public = Test-PublicCli $form
    $installed = if ($public) { Invoke-Public "$Name-version" $cli @('version') } else { Invoke-Json "$Name-version" $cli @('version') }
    Require ($installed.installation.state -eq 'complete' -and $installed.installation.pair -eq 'exact' -and
        $installed.installation.install_id -and (!$Version -or $installed.version -eq $Version)) "Expected an exact $Kind installation of $Version at $cli."
    if (!$RetainedStorage) { Set-ManagedStorage $Layout $form $installed.installation.install_id }
    if ($public) {
        $storage = (Invoke-Public "$Name-inventory" $cli @('doctor')).storage
        Require ($storage.state -eq 'available') "The storage inventory of $Name is unavailable."
        $locations = $storage.inventory.locations
    } else { $locations = (Invoke-Json "$Name-inventory" $cli @('service', 'inventory')).inventory.locations }
    foreach ($key in 'program', 'data', 'state', 'cache', 'logs') {
        $places = @($locations | Where-Object kind -eq $key)
        Require ($places.Count -eq 1 -and (Get-LocalPath ($places[0].path -replace '^\\\\\?\\', '')) -ieq $Layout[$key]) "Unverified $key location for $Name."
    }
    # From the public CLI on, `service health` is a private command that needs a control folder.
    $health = if ($public) { (Invoke-Public "$Name-health" $cli @('service', 'status')).service.health }
        else { (Invoke-Json "$Name-health" $cli @('service', 'health')).observation }
    Require ($health.version -eq $installed.version -and $health.instance -and $health.build -and !$health.build_error) "Missing or unverified service health for $Name."
    $installed
}

function Get-Uninstaller($Layout) {
    $command = Get-ItemPropertyValue -LiteralPath $app -Name UninstallString
    Require ($command -match '^"([^"]+\\unins[0-9]+\.exe)"$') 'Unexpected signed uninstall registration.'
    $executable = Get-AirkCheckedPath $Matches[1] $Layout.program
    Require ([IO.Path]::GetDirectoryName($executable) -ieq $Layout.program) 'The uninstall image does not belong to the expected program root.'
    foreach ($path in @($executable, [IO.Path]::ChangeExtension($executable, '.dat'))) {
        Assert-AirkOutputPathObservation $path $local $identity | Out-Null
        Require ([IO.File]::Exists($path)) "Missing registered uninstall input $path."
    }
    Assert-InnoSignature $executable
    $executable
}

function Approve-Layout($Layout) {
    foreach ($key in 'program', 'data', 'state', 'cache', 'logs') {
        $place = Get-LocalPath $Layout[$key]
        New-OwnedDirectory ([IO.Path]::GetDirectoryName($place)) $local
        Assert-AirkOutputPathObservation $place $local $identity | Out-Null
        Get-OwnedEntries $place | Out-Null
    }
}

function Install-Inno([string]$Name, $Layout, [string]$Exe = $InstallerPath,
    [string]$Sha256 = $InstallerSha256, [switch]$Gui, [string]$Refusal) {
    Require (Test-EmptySlot) 'Inno setup requires an empty per-user slot.'
    Approve-Layout $Layout
    Resolve-Artifact $Exe $Sha256 -Signed | Out-Null
    $log = Join-Path $receipt "$Name.inno.log"
    Assert-AirkOutputPathObservation $log $checkout $identity | Out-Null
    $words = @("/DIR=$($Layout.program)", "/DATA=$($Layout.root)", "/CACHE=$($Layout.root)", "/LOG=$log")
    if (!$Gui) { $words = $silent + @('/SP-') + $words }
    else { Write-Host "In Setup, keep the supplied locations under $($Layout.root) and continue without reset consent." }
    $script:actionUnsettled = $true
    $result = Invoke-Logged $Name $Exe $words -Gui:$Gui -Setup -Seconds 1800
    Assert-AirkCreatedOutput $log $checkout $ExpectedSid | Out-Null
    if ($Refusal) { Check-Refusal $Name $result $Refusal $log }
    else { Require ($result.exitCode -eq 0) "Inno setup exited $($result.exitCode). See $log." }
    $script:actionUnsettled = $false
}

function Wait-Until([string]$Message, [scriptblock]$Probe, [int]$Seconds = 60) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ((& $Probe) -and $clock.Elapsed.TotalSeconds -le $Seconds) { return }
        Start-Sleep -Milliseconds 250
    } while ($clock.Elapsed.TotalSeconds -lt $Seconds)
    $errorRecord = [TimeoutException]::new("keep_data_deadline: $Message (limit ${Seconds}s, elapsed $($clock.ElapsedMilliseconds)ms)")
    $errorRecord.Data['code'] = 'keep_data_deadline'
    $errorRecord.Data['step'] = $Message
    $errorRecord.Data['timeout_ms'] = $Seconds * 1000
    $errorRecord.Data['elapsed_ms'] = $clock.ElapsedMilliseconds
    throw $errorRecord
}

function Check-Refusal([string]$Name, $Result, [string]$Pattern, [string]$Log = $Result.stderr) {
    $message = Get-Content -LiteralPath $Log -Raw
    Require ($Result.exitCode -ne 0 -and $message -match $Pattern) "$Name lacks the expected nonzero refusal and diagnostic. See $Log."
}

function Assert-UninstallConsentRefusal([int]$ExitCode, [string]$Stderr) {
    $reply = $null
    try { $reply = ConvertFrom-Json -InputObject $Stderr -AsHashtable -ErrorAction Stop } catch { }
    $marker = $reply.airkctl_error
    $refused = ($marker -is [long] -or $marker -is [int]) -and $marker -eq 1 -and
        $reply.class -ceq 'usage' -and $reply.code -ceq 'usage' -and $reply.retryable -is [bool] -and !$reply.retryable -and
        $reply.message -cmatch 'requires --yes.*confirm removal'
    Require ($ExitCode -eq 2 -and $refused) 'Private CLI removal must exit 2 with an airkctl_error:1 on stderr requiring --yes to confirm removal.'
}

function Remove-Inno([string]$Name, $Layout, [string[]]$Flags, [switch]$Gui,
    [string]$Refusal, [string]$ExpectedDat) {
    $exe = Get-Uninstaller $Layout
    if ($ExpectedDat) {
        Require ($Flags.Count -eq 0 -and !$Gui -and
            (Get-FileHash -LiteralPath ([IO.Path]::ChangeExtension($exe, '.dat'))).Hash -eq $ExpectedDat) 'Working removal is restricted to the qualified silent default keep.'
    } else {
        Get-AirkCheckedPath $Layout.root $scratch | Out-Null
    }
    Approve-Layout $Layout
    $log = Join-Path $receipt "$Name.inno.log"
    Assert-AirkOutputPathObservation $log $checkout $identity | Out-Null
    $words = @("/LOG=$log")
    if (!$Gui) { $words += $silent + $Flags }
    else { Write-Host 'In the uninstall wizard, choose "Keep my indexes and settings (recommended)".' }
    $script:actionUnsettled = $true
    $result = Invoke-Logged $Name $exe $words -Gui:$Gui -Setup -Seconds 1800
    Assert-AirkCreatedOutput $log $checkout $ExpectedSid | Out-Null
    if ($Refusal) { Check-Refusal $Name $result $Refusal $log }
    else {
        Require ($result.exitCode -eq 0) "Inno uninstall exited $($result.exitCode). See $log."
        Wait-Until "$Name did not clear the slot." { (Test-EmptySlot) -and ![IO.File]::Exists((Get-CliPath $Layout 'inno')) }
    }
    $script:actionUnsettled = $false
}
