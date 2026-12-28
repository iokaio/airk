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

# Read the finish label only from the setup process we launched or one of its children.
function Read-SetupFinish([int]$SetupPid, [string]$Expected) {
    $roots = @($SetupPid)
    $processes = @(Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId)
    do {
        $previous = $roots.Count
        $roots += @($processes | Where-Object { $_.ParentProcessId -in $roots -and $_.ProcessId -notin $roots } |
            Select-Object -ExpandProperty ProcessId)
    } while ($roots.Count -gt $previous)
    $desktop = [Windows.Automation.AutomationElement]::RootElement
    foreach ($owner in $roots) {
        $windowCondition = [Windows.Automation.PropertyCondition]::new(
            [Windows.Automation.AutomationElement]::ProcessIdProperty, [int]$owner)
        foreach ($window in $desktop.FindAll([Windows.Automation.TreeScope]::Children, $windowCondition)) {
            try {
                $text = [Windows.Automation.PropertyCondition]::new(
                    [Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::Text)
                foreach ($item in $window.FindAll([Windows.Automation.TreeScope]::Descendants, $text)) {
                    $label = $item.Current
                    if (!$label.IsOffscreen -and $label.Name.Contains($Expected)) { return $label.Name }
                }
            } catch [Windows.Automation.ElementNotAvailableException] { }
        }
    }
}

function Invoke-Logged([string]$Name, [string]$Exe, [string[]]$Words, [string]$Directory = $cwd,
    [switch]$Gui, [switch]$Setup, [int]$Seconds = 120, [string]$FinishText) {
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
    if ($FinishText) {
        Require ($Gui -and $Setup) 'Only an interactive setup has a visible finish page.'
        Add-Type -AssemblyName UIAutomationClient
        Add-Type -AssemblyName UIAutomationTypes
    }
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
        $observedFinish = $null
        do {
            if ($FinishText -and !$observedFinish -and !$process.HasExited) {
                $observedFinish = Read-SetupFinish $process.Id $FinishText
                if ($observedFinish) { Write-Json "$label-finish" @{ text = $observedFinish } }
            }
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
        [pscustomobject]@{ exitCode = $exitCode; stdout = $stdout; stderr = $stderr; finish = $observedFinish }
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

# With keep running off the service ends by itself after three idle minutes, and
# `service stop` and `service settings` then refuse. Start it before either.
function Start-FixtureService([string]$Name, [string]$Cli) {
    Invoke-Public "$Name-start" $Cli @('service','start') | Out-Null
}

function Stop-FixtureService([string]$Name, [string]$Cli) {
    Start-FixtureService $Name $Cli
    Invoke-Public $Name $Cli @('service','stop') | Out-Null
}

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

# The receipt that the last setup wrote in the state folder it used.
function Read-SetupReceipt([string]$Name, $Layout) {
    $owner = Read-SetupOwner
    Require ([bool]$owner) 'Setup left no operation record.'
    $operation = $owner.operation.operation_id
    $file = Get-LocalPath (Join-Path $Layout.state "setup/$operation.json")
    Assert-AirkOutputPathObservation $file $local $identity | Out-Null
    Require (Test-Path -LiteralPath $file -PathType Leaf) 'The kept state has no receipt of the last setup.'
    $setup = Get-Content -LiteralPath $file -Raw | ConvertFrom-Json -AsHashtable -Depth 100
    Require ($setup.schema -ceq 'airk-setup-receipt/1' -and $setup.operation_id -ceq $operation) 'The setup receipt is unreadable.'
    Write-Json $Name $setup
    $setup
}

# The last start step shows whether Setup started the service or kept a saved Stop.
function Assert-SetupStart($Setup, [switch]$StaysStopped) {
    Require ($Setup.closed -eq $true -and !$Setup.failure) 'Setup did not finish its receipt.'
    $last = @($Setup.steps | Where-Object { $_.phase -cin 'started', 'healthy' }) | Select-Object -Last 1
    $recorded = "$($last.phase)/$($last.outcome)"
    $expected = if ($StaysStopped) { 'started/stays_stopped' } else { 'healthy/healthy' }
    Require ($recorded -ceq $expected) "Setup recorded '$recorded' instead of '$expected'."
}

# `service status` never starts the service, so a running one here was started by Setup.
function Assert-RunningAfterSetup([string]$Name, [string]$Cli) {
    Assert-InnoSignature $Cli
    $health = (Invoke-Public $Name $Cli @('service','status')).service.health
    Require ($health.version -ceq $CandidateVersion -and $health.instance -and $health.build -and
        !$health.build_error) 'Setup did not leave the reused service running and healthy.'
}

function Read-Installation([string]$Name, $Layout, [string]$Kind, [string]$Version, [switch]$RetainedStorage, [switch]$Start) {
    $cli = Get-LocalPath (Get-CliPath $Layout $Kind)
    Require ([IO.File]::Exists($cli) -and (Test-Path -LiteralPath $pointer) -and
        ((Test-Path -LiteralPath $app) -eq ($Kind -eq 'inno'))) "Expected a registered $Kind installation at $cli."
    Assert-AirkOutputPathObservation $cli $local $identity | Out-Null
    Assert-InnoSignature $cli
    # A saved Stop stays with a kept store, so only a start by command brings that service up.
    if ($Start) { Start-FixtureService $Name $cli }
    $form = if ($Version) { $Version }
        else { (Get-Content -LiteralPath (Join-Path $Layout.program 'install-record.json') -Raw | ConvertFrom-Json).version }
    $public = Test-PublicCli $form
    $installed = if ($public) { Invoke-Public "$Name-version" $cli @('version') } else { Invoke-Json "$Name-version" $cli @('version') }
    Require ($installed.installation.state -eq 'complete' -and $installed.installation.pair -eq 'exact' -and
        $installed.installation.install_id -and (!$Version -or $installed.version -eq $Version)) "Expected an exact $Kind installation of $Version at $cli."
    if (!$RetainedStorage) { Set-ManagedStorage $Layout $form $installed.installation.install_id }
    $slot = if ($public) { Read-SlotInstallation $local }
    if ($public) {
        Require ($slot.install_id -ceq $installed.installation.install_id -and
            $slot.version -ceq $installed.version -and $slot.program -ieq $Layout.program) "The verified pointer does not name the installation of $Name."
        $storage = (Invoke-Public "$Name-inventory" $cli @('doctor')).storage
        Require ($storage.state -eq 'available') "The storage inventory of $Name is unavailable."
        $locations = $storage.inventory.locations
    } else { $locations = (Invoke-Json "$Name-inventory" $cli @('service', 'inventory')).inventory.locations }
    foreach ($key in 'program', 'data', 'state', 'cache', 'logs') {
        if ($public) {
            Require ($slot.descriptor.locations.$key -ieq $Layout[$key]) "The install record has an unexpected $key location for $Name."
            $Layout[$key] = $slot.descriptor.locations.$key
        }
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
    [string]$Sha256 = $InstallerSha256, [switch]$Gui, [string]$Refusal, [switch]$Decision193) {
    Require (Test-EmptySlot) 'Inno setup requires an empty per-user slot.'
    Approve-Layout $Layout
    Resolve-Artifact $Exe $Sha256 -Signed | Out-Null
    $log = Join-Path $receipt "$Name.inno.log"
    Assert-AirkOutputPathObservation $log $checkout $identity | Out-Null
    $words = @("/DIR=$($Layout.program)", "/DATA=$($Layout.root)", "/CACHE=$($Layout.root)", "/LOG=$log")
    if (!$Gui) { $words = $silent + @('/SP-') + $words }
    else { Write-Host "In Setup, keep the supplied locations under $($Layout.root) and continue without reset consent." }
    $publicResult = $null
    $finish = if ($Decision193 -and $Gui) { 'Your indexes and saved service settings were kept.' }
    if ($Decision193) {
        $publicResult = Join-Path $receipt "$Name-result.json"
        Assert-AirkOutputPathObservation $publicResult $checkout $identity | Out-Null
        $words += "/AIRKRESULT=$publicResult"
        if ($Gui) { Write-Host 'Wait at Finish until the receipt records the finish label, then close Setup.' }
    }
    $script:actionUnsettled = $true
    $result = Invoke-Logged $Name $Exe $words -Gui:$Gui -Setup -Seconds 1800 -FinishText $finish
    Assert-AirkCreatedOutput $log $checkout $ExpectedSid | Out-Null
    if ($Refusal) { Check-Refusal $Name $result $Refusal $log }
    else { Require ($result.exitCode -eq 0) "Inno setup exited $($result.exitCode). See $log." }
    $script:actionUnsettled = $false
    if ($Decision193) {
        Assert-AirkCreatedOutput $publicResult $checkout $ExpectedSid | Out-Null
        $result = @{ reply = (Get-Content -LiteralPath $publicResult -Raw | ConvertFrom-Json -AsHashtable)
            finish = $result.finish; graphical = [bool]$Gui }
        $result
    }
}

function Assert-KeptFinish($Observation, $Old, [switch]$Fresh) {
    $result = $Observation.reply
    Require ($result.schema -ceq 'airk-installer-result/1' -and $result.state -ceq 'complete' -and
        $result.package_version -ceq $CandidateVersion) 'Setup did not publish the completed candidate result.'
    $text = if ($Fresh) { 'Add your folders again' } else { 'uses the kept indexes and saved service settings' }
    Require ($result.summary -clike "*$text*") "Setup summary omitted $text."
    foreach ($role in 'data','state','cache','logs') {
        Require ($result.summary -like "*$($Old[$role])*") "Setup summary did not name the $role location of the kept store."
    }
    if ($Observation.graphical) {
        Require ([string]$Observation.finish -clike '*Your indexes and saved service settings were kept.*') 'The visible wizard finish label did not confirm reuse.'
    }
}

function Read-IndexRequests([string]$Name, $Layout) {
    $registry = Join-Path $Layout.state 'service-1.4.sqlite3'
    Assert-AirkOutputPathObservation $registry $local $identity | Out-Null
    (Read-JsonResult (Invoke-Logged $Name $python @('-B', (Join-Path $PSScriptRoot 'keep-data-evidence.py'),
        'index-requests', $registry))).jobs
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
