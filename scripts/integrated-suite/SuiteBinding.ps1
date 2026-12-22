# SPDX-License-Identifier: Apache-2.0
param([Alias("Airk")][string]$BindingCli, [Alias("DisposableInstallId")][string]$BindingId)
# One table says which commands and folders a build has. scripts/check-current-macos-install.py reads it too.
$artifactContracts = (Get-Content -LiteralPath (Join-Path $PSScriptRoot '../artifact-contracts.json') -Raw | ConvertFrom-Json).contracts
function Get-ArtifactContract([string]$Version) {
    if ($Version -cnotmatch '^\d+\.\d+\.\d+$') { throw "airk_version_unreadable: '$Version'" }
    @($artifactContracts | Where-Object { [version]$_.from -le [version]$Version })[-1]
}

function Test-PublicCli([string]$Version) { (Get-ArtifactContract $Version).commands -ceq 'airk.cli/1' }

function Get-VersionWords([string]$Version) {
    if (Test-PublicCli $Version) { @('version', '--json') } else { @('version', '--output', 'json') }
}

# The command that a reply to these words names: a group and its verb, or one word.
function Get-PublicName([string[]]$Words) {
    if ($Words[0] -cin 'folder','group','index','job','mcp','service','skills') { "$($Words[0]) $($Words[1])" } else { $Words[0] }
}

# One public command prints one airk.cli/1 line and nothing on stderr. Return
# its data, or its error when the caller expects exactly that refusal:
# @{ code = ...; exit = ...; retryable = ... }.
function Read-PublicReply([string]$Command, [AllowEmptyString()][string]$Stdout, [AllowEmptyString()][string]$Stderr,
    [int]$ExitCode, [hashtable]$Refusal) {
    if ($Stderr) { throw "cli_reply_stderr: a JSON command also wrote to stderr: $Stderr" }
    if ($Stdout.TrimEnd("`r", "`n") -match '[\r\n]') { throw 'cli_reply_lines: expected one JSON line.' }
    $reply = ConvertFrom-Json -InputObject $Stdout -AsHashtable -Depth 100
    if ($reply.schema -cne 'airk.cli/1' -or $reply.ok -isnot [bool] -or !$Command -or $reply.command -cne $Command) {
        throw "cli_reply_schema: expected one airk.cli/1 reply to '$Command'."
    }
    if ($reply.ok -ne ($ExitCode -eq 0)) { throw "cli_reply_exit: ok is $($reply.ok) but the exit code is $ExitCode." }
    if ($Refusal) {
        if (!$Refusal.code -or !$Refusal.exit -or $Refusal.retryable -isnot [bool]) { throw 'cli_reply_expectation: name the code, exit and retryable of the refusal.' }
        if ($reply.ok) { throw "cli_reply_unexpected: expected the refusal $($Refusal.code)." }
        if ($ExitCode -ne $Refusal.exit -or $reply.error.code -cne $Refusal.code -or !$reply.error.message -or
            $reply.error.retryable -isnot [bool] -or $reply.error.retryable -ne $Refusal.retryable) {
            throw "cli_reply_refusal: expected $($Refusal.code), exit $($Refusal.exit), retryable $($Refusal.retryable). Got $($reply.error.code), exit $ExitCode, retryable $($reply.error.retryable)."
        }
        return $reply.error
    }
    if (!$reply.ok) { throw "cli_reply_failed: exit $ExitCode, $($reply.error.code): $($reply.error.message)" }
    if ($reply.Contains('error')) { throw 'cli_reply_contradiction: a successful reply also reports an error.' }
    if ($reply.data -isnot [Collections.IDictionary] -or !$reply.data.Count) { throw 'cli_reply_data: a successful reply has no data.' }
    $reply.data
}

# The health that one `service status --json` run reports, from its two streams and exit code.
function Read-ServiceHealth([AllowEmptyString()][string]$Stdout, [AllowEmptyString()][string]$Stderr, [int]$ExitCode) {
    $health = (Read-PublicReply 'service status' $Stdout $Stderr $ExitCode).service.health
    if ($health -isnot [Collections.IDictionary] -or !$health.Count) { throw 'service_health_missing: the service status has no health.' }
    $health
}

# The storage folders of one installation below its selected base.
function Get-StorageFolders([string]$Version, [string]$InstallId) {
    $below = (Get-ArtifactContract $Version).storage.Replace('{install_id}', $InstallId)
    @{ data = "${below}data/indexes"; state = "${below}state/service"; cache = "${below}cache/service"; logs = "${below}logs/service" }
}

function Assert-DisposableVersion($Version, [string]$InstallId) {
    if ($Version.installation.pair -cne 'exact' -or $Version.installation.install_id -cne $InstallId) {
        throw 'disposable_install_id_mismatch: version did not identify the reviewed fixture pair.'
    }
}

function Get-DisposableProgram([string]$Airk, [string]$InstallId, $pointer, [string]$local) {
    $program = [IO.Path]::GetFullPath($pointer.program)
    $default = Join-Path $local 'AIRK Service'
    if ($pointer.schema -cne 'airk-install-pointer/1' -or $pointer.install_id -cne $InstallId -or
        $pointer.record -cne 'install-record.json' -or $program -ieq $default -or
        $program.StartsWith($default + '\', [StringComparison]::OrdinalIgnoreCase) -or
        [IO.Path]::GetFullPath($Airk) -ine (Join-Path $program 'bin/airk.exe')) {
        throw 'disposable_install_pointer_mismatch: the active per-user slot must belong to the named non-default fixture.'
    }
    return $program
}

function Assert-DisposableLocations($Record, [string]$Program, [string]$InstallId) {
    $root = Split-Path $Program
    if ($Record.install_id -cne $InstallId -or (Split-Path $Program -Leaf) -ine 'program') {
        throw 'disposable_layout_mismatch: the record must name the seed ID and its program directory.'
    }
    $expected = Get-StorageFolders $Record.version $InstallId
    $expected.program = 'program'
    foreach ($key in $expected.Keys) {
        $place = $Record.locations.$key
        if (!$place -or ![IO.Path]::IsPathFullyQualified($place) -or
            [IO.Path]::GetFullPath($place) -ine [IO.Path]::GetFullPath((Join-Path $root $expected[$key]))) {
            throw "disposable_layout_mismatch: $key is outside the seed layout."
        }
    }
}

# The installation in the per-user slot: what its pointer names, with the record that the
# pointer's digest identifies. Nothing when the slot is empty.
function Read-SlotInstallation([string]$Local) {
    $file = Join-Path $Local 'AIRK/install-pointer/current.json'
    if (!(Test-Path -LiteralPath $file)) { return }
    $pointer = Get-Content -Raw -LiteralPath $file | ConvertFrom-Json
    if ($pointer.schema -cne 'airk-install-pointer/1' -or $pointer.record -cne 'install-record.json' -or
        !$pointer.program -or ![IO.Path]::IsPathFullyQualified($pointer.program)) { throw 'seed_slot_unreadable' }
    $program = [IO.Path]::GetFullPath($pointer.program)
    $record = Join-Path $program 'install-record.json'
    $digest = (Get-FileHash -LiteralPath $record).Hash
    if ($digest -ine $pointer.record_sha256) { throw 'disposable_install_record_changed' }
    $descriptor = Get-Content -Raw -LiteralPath $record | ConvertFrom-Json
    if ($descriptor.install_id -cne $pointer.install_id) { throw 'seed_slot_unreadable' }
    @{ install_id = $descriptor.install_id; version = $descriptor.version; program = $program; record_sha256 = $digest; descriptor = $descriptor }
}

# Call this before Setup creates a seed. It requires an empty per-user slot and an unused
# folder, so that what Setup leaves there afterwards is new.
function Start-SeedCreation([string]$Local, [string]$Root, [string]$Installer) {
    if (![IO.Path]::IsPathFullyQualified($Root)) { throw 'seed_root_not_absolute' }
    if (Test-Path -LiteralPath (Join-Path $Local 'AIRK/install-pointer/current.json')) { throw 'seed_slot_occupied: an installation is already registered for this user.' }
    if ((Test-Path -LiteralPath $Root) -and @(Get-ChildItem -LiteralPath $Root -Force).Count) { throw 'seed_root_used: the seed needs an unused folder.' }
    @{ root = [IO.Path]::GetFullPath($Root); installer = [IO.Path]::GetFullPath($Installer)
        installer_sha256 = (Get-FileHash -LiteralPath $Installer).Hash.ToLowerInvariant(); started_utc = [DateTime]::UtcNow.ToString('o') }
}

# Call this after Setup. It binds the new installation to what was started and writes the receipt.
function Save-SeedReceipt($Start, [string]$Local, [string]$File) {
    $seed = Read-SlotInstallation $Local
    if (!$seed) { throw 'seed_not_installed' }
    if ((Get-FileHash -LiteralPath $Start.installer).Hash -ine $Start.installer_sha256) { throw 'seed_installer_changed' }
    if ($seed.program -ine (Join-Path $Start.root 'program')) { throw 'seed_creation_mismatch: Setup used another folder.' }
    Assert-DisposableLocations $seed.descriptor $seed.program $seed.install_id
    $text = [ordered]@{ schema = 'airk-suite-seed/1'; install_id = $seed.install_id; version = $seed.version; root = $Start.root
        record_sha256 = $seed.record_sha256.ToLowerInvariant(); installer_sha256 = $Start.installer_sha256
        started_utc = $Start.started_utc; created_utc = [DateTime]::UtcNow.ToString('o') } | ConvertTo-Json
    $stream = [IO.File]::Open($File, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
    try { $stream.Write([Text.UTF8Encoding]::new($false).GetBytes($text)) } finally { $stream.Dispose() }
}

# Setup or an uninstaller may only touch an installation that the suite created. A matching ID
# and layout are not enough: the receipt written at its creation must name the same ID and root.
# The record and version may be later ones, because a repair or replacement keeps both.
function Assert-SeedCreation([string]$File, $Installed, [string]$InstallId, [string]$Root) {
    if (!$File -or !(Test-Path -LiteralPath $File -PathType Leaf)) { throw 'seed_receipt_required: supply the receipt that Save-SeedReceipt wrote when the seed was created.' }
    try { $created = ConvertFrom-Json -InputObject ([IO.File]::ReadAllText($File)) -AsHashtable } catch { throw 'seed_receipt_unreadable' }
    if ($created -isnot [Collections.IDictionary] -or $created.schema -cne 'airk-suite-seed/1' -or
        $created.install_id -cnotmatch '^[a-f0-9]{32}$' -or $created.version -cnotmatch '^\d+\.\d+\.\d+$' -or
        $created.record_sha256 -cnotmatch '^[a-f0-9]{64}$' -or $created.installer_sha256 -cnotmatch '^[a-f0-9]{64}$' -or
        !$created.created_utc -or !$created.root -or ![IO.Path]::IsPathFullyQualified($created.root)) { throw 'seed_receipt_unreadable' }
    if (!$Installed) { throw 'seed_creation_mismatch: no installation is registered.' }
    $full = [IO.Path]::GetFullPath($Root)
    if ($InstallId -cne $created.install_id -or $Installed.install_id -cne $created.install_id -or $full -ine $created.root -or
        $Installed.program -ine (Join-Path $full 'program') -or [version]$Installed.version -lt [version]$created.version) {
        throw 'seed_creation_mismatch: the receipt describes another installation.'
    }
    Assert-DisposableLocations $Installed.descriptor $Installed.program $created.install_id
}

function Resolve-DisposableInstallation([string]$Airk, [string]$InstallId, $Identity) {
    if (![IO.Path]::IsPathFullyQualified($Airk) -or $InstallId -cnotmatch '^[a-f0-9]{32}$') {
        throw 'disposable_install_input_required: supply the absolute fixture CLI and setup receipt ID.'
    }
    $local = [Environment]::GetFolderPath('LocalApplicationData')
    $pointerFile = Join-Path $local 'AIRK/install-pointer/current.json'
    $null = Assert-AirkOutputPathObservation $pointerFile $local $Identity
    $pointer = Get-Content -Raw -LiteralPath $pointerFile | ConvertFrom-Json
    $program = Get-DisposableProgram $Airk $InstallId $pointer $local
    $cli = Get-AirkCheckedPath $Airk $program
    $record = Get-AirkCheckedPath (Join-Path $program 'install-record.json') $program
    if ((Get-FileHash -LiteralPath $record).Hash -ine $pointer.record_sha256) { throw 'disposable_install_record_changed' }
    $descriptor = Get-Content -Raw -LiteralPath $record | ConvertFrom-Json
    Assert-DisposableLocations $descriptor $program $InstallId
    foreach ($key in 'program','data','state','cache','logs') {
        $null = Assert-AirkOutputPathObservation $descriptor.locations.$key (Split-Path $program) $Identity
    }
    $info = [Diagnostics.ProcessStartInfo]::new($cli)
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    foreach ($argument in Get-VersionWords $descriptor.version) { $info.ArgumentList.Add($argument) }
    $process = [Diagnostics.Process]::Start($info)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        if (!$process.WaitForExit(15000)) { $process.Kill(); throw 'disposable_version_deadline' }
        if ($process.ExitCode -ne 0) { throw "disposable_version_failed: $($stderr.GetAwaiter().GetResult())" }
        $document = $stdout.GetAwaiter().GetResult()
        $version = if (Test-PublicCli $descriptor.version) {
            Read-PublicReply 'version' $document $stderr.GetAwaiter().GetResult() $process.ExitCode
        } else { $document | ConvertFrom-Json }
        Assert-DisposableVersion $version $InstallId
        if ($version.executable_sha256 -ine (Get-FileHash -LiteralPath $cli).Hash) { throw 'disposable_cli_digest_mismatch' }
        return $cli
    } finally { $process.Dispose() }
}

function Assert-CpuProcessBinding($Program, $ProcessId) {
    if (!$Program -or !($ProcessId -as [uint32]) -or $ProcessId -le 0) {
        throw 'installed_process_binding_missing: a program path and positive service PID are required.'
    }
}

function Assert-SelectedCpuResults($Results) {
    foreach ($id in '1.8-modules','1.9-runtime-self-test') {
        if (@($Results | Where-Object { $_.id -ceq $id -and $_.verdict -ceq 'PASS' }).Count -ne 1) {
            throw "selected_cpu_case_missing: $id requires one passing receipt."
        }
    }
}

if ($MyInvocation.InvocationName -ne '.') {
    $ErrorActionPreference = 'Stop'
    . (Join-Path $PSScriptRoot '../dev/assert-human-execution.ps1')
    $boundIdentity = Assert-AirkHumanExecution 'S-1-5-21-3678370870-3858642417-826968105-1002'
    Resolve-DisposableInstallation $BindingCli $BindingId $boundIdentity | Out-Null
}

# Row 61. An AppContainer capability alone grants no ordinary user/group
# access. Windows intersects that grant with the ordinary token's permissions:
# https://learn.microsoft.com/en-us/windows/win32/secauthz/implementing-an-appcontainer#appcontainer-overview
# Windows DeriveCapabilitySidsFromName("lpacContentNetworkService") matches the
# SID observed in the VS Code network caches. Chromium adds it to those roots.
$script:editorNetworkCapability = 'S-1-15-3-1024-395641907-2340533657-1796656376-1949871151-3167452726-3934347287-2361051074-3061173417'

function Test-EditorNetworkOutput([string]$Path, [string]$Run, [string[]]$Cases) {
    $parts = [IO.Path]::GetRelativePath($Run, $Path).Split([IO.Path]::DirectorySeparatorChar)
    $parts.Count -ge 3 -and $parts[0] -in $Cases -and $parts[1] -eq 'profile' -and
        $parts[2] -in 'Cache', 'Network', 'Shared Dictionary'
}

function Test-EditorAgentHostDirectory([string]$Path, [string]$Run, [string[]]$Cases) {
    $parts = [IO.Path]::GetRelativePath($Run, $Path).Split([IO.Path]::DirectorySeparatorChar)
    $parts.Count -in 4, 5 -and $parts[0] -in $Cases -and $parts[1] -eq 'profile' -and
        $parts[2] -eq 'agent-host' -and $parts[3] -eq 'local-endpoint' -and
        ($parts.Count -eq 4 -or $parts[4] -eq 'entries')
}
function Get-EditorTokenSids($Identity) {
    Assert-AirkCurrentToken $Identity
    # WindowsIdentity.Groups omits the logon SID on this host. Include the live
    # token observation only for this post-run audit. No pre-write guard changes.
    $logonSid = (& (Join-Path ([Environment]::SystemDirectory) 'whoami.exe') /logonid | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $logonSid -notmatch '^S-1-5-5-[0-9]+-[0-9]+$') {
        throw 'Could not verify the current human logon SID for the editor output audit'
    }
    @($Identity.TokenSids) + @($logonSid)
}

function Assert-EditorOutputAcl($Acl, [string]$HumanSid, [string[]]$TokenSids,
    [bool]$NetworkOutput, [bool]$WorkspaceAdminGrant, [bool]$AgentHostDirectory = $false) {
    $descriptor = [Security.AccessControl.RawSecurityDescriptor]::new($Acl.GetSecurityDescriptorBinaryForm(), 0)
    if ($descriptor.Owner.Value -ne $HumanSid) { throw 'Editor output is foreign-owned' }
    if ($null -eq $descriptor.DiscretionaryAcl) { throw 'Editor output has no discretionary ACL' }

    $readOnly = [int]([Security.AccessControl.FileSystemRights]::ReadAndExecute -bor
        [Security.AccessControl.FileSystemRights]::Synchronize)
    $fullControl = [int][Security.AccessControl.FileSystemRights]::FullControl
    $capability = $false
    foreach ($ace in $descriptor.DiscretionaryAcl) {
        if ($ace -isnot [Security.AccessControl.CommonAce] -or $ace.IsCallback) {
            throw 'Editor output has an unsupported ACL entry'
        }
        $sid = $ace.SecurityIdentifier.Value
        if ($ace.AceQualifier -eq [Security.AccessControl.AceQualifier]::AccessDenied) {
            if ($sid -in $TokenSids -or $sid -eq 'S-1-3-4') { throw "Editor output denies access to the human token: $sid" }
            continue
        }
        if ($ace.AceQualifier -ne [Security.AccessControl.AceQualifier]::AccessAllowed) {
            throw 'Editor output has an unsupported ACL entry'
        }
        if ($sid -in $HumanSid, 'S-1-5-18') { continue }
        # Preserve the workspace's pre-existing inherited host administration
        # grant. An explicit grant on any editor output is not that policy.
        # VS Code 1.151 also sets its own agent-host endpoint directories.
        # This exact addition grants no ordinary account access.
        if ($sid -eq 'S-1-5-32-544' -and $ace.AccessMask -eq $fullControl -and
            (($WorkspaceAdminGrant -and $ace.IsInherited) -or ($AgentHostDirectory -and !$ace.IsInherited))) { continue }
        if ($sid -in $TokenSids -and $sid -match '^S-1-5-5-[0-9]+-[0-9]+$' -and !($ace.AccessMask -band (-bnot $readOnly))) { continue }
        if ($sid -eq $script:editorNetworkCapability -and $NetworkOutput) {
            # Chromium applies 0x1301bf and inherits the equivalent generic
            # read, write, execute and delete mask (0xe0010000).
            $inheritOnly = $ace.AceFlags -band [Security.AccessControl.AceFlags]::InheritOnly
            if (($ace.AccessMask -band (-bnot 0x1301bf)) -and
                (!$inheritOnly -or ($ace.AccessMask -band (-bnot 0xe0010000)))) {
                throw 'Editor output grants excess network capability rights'
            }
            $capability = $true
            continue
        }
        throw "Editor output has an unapproved access grant to $sid"
    }
    $capability
}

function Assert-EditorOutputTree([string]$Path, [string]$Root, $Identity, [string[]]$Cases) {
    $tokenSids = @(Get-EditorTokenSids $Identity)
    $rootPath = Get-AirkCheckedPath $Path $Root
    if ($rootPath -eq [IO.Path]::GetFullPath($Root).TrimEnd('\', '/')) { throw 'Editor output must be inside the checked root' }
    $full = [Security.AccessControl.FileSystemRights]::FullControl
    $both = [Security.AccessControl.InheritanceFlags]::ContainerInherit -bor [Security.AccessControl.InheritanceFlags]::ObjectInherit
    $admins = @((Get-Acl -LiteralPath $Root).GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier]) |
        Where-Object { $_.IdentityReference.Value -eq 'S-1-5-32-544' -and $_.AccessControlType -eq 'Allow' -and
            $_.FileSystemRights -eq $full -and ($_.InheritanceFlags -band $both) -eq $both -and
            $_.PropagationFlags -eq 'None' }).Count -gt 0
    $pending = [Collections.Generic.Stack[string]]::new()
    $pending.Push($rootPath)
    $total = $capabilities = 0
    while ($pending.Count) {
        $entry = $pending.Pop()
        try {
            Assert-AirkCurrentToken $Identity
            $entry = Get-AirkCheckedPath $entry $rootPath
            $item = Get-Item -LiteralPath $entry -Force -ErrorAction Stop
            $network = Test-EditorNetworkOutput $entry $rootPath $Cases
            $agentHost = $item.PSIsContainer -and (Test-EditorAgentHostDirectory $entry $rootPath $Cases)
            if (Assert-EditorOutputAcl (Get-Acl -LiteralPath $entry -ErrorAction Stop) $Identity.UserSid $tokenSids $network $admins $agentHost) {
                $capabilities++
            }
            $total++
            if ($item.PSIsContainer) {
                foreach ($child in Get-ChildItem -LiteralPath $entry -Force -ErrorAction Stop) {
                    $pending.Push($child.FullName)
                }
            }
        } catch {
            throw "Output audit failed at ${entry}. $($_.Exception.Message)"
        }
    }
    [pscustomobject]@{ Count = $total; NetworkCapabilityCount = $capabilities }
}
