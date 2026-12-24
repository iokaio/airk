# SPDX-License-Identifier: Apache-2.0
#Requires -Version 7.0
[CmdletBinding(DefaultParameterSetName = 'Status')]
param(
    [Parameter(Mandatory, ParameterSetName = 'Prepare')][switch]$Prepare,
    [Parameter(Mandatory, ParameterSetName = 'Outage')][ValidateSet('prepare','batch','restore')][string]$Outage,
    [Parameter(Mandatory, ParameterSetName = 'Outage')][string]$OutageDirectory,
    [Parameter(Mandatory, ParameterSetName = 'Setup')][switch]$Setup,
    [Parameter(ParameterSetName = 'Setup')][ValidateNotNullOrEmpty()][string]$LogPath,
    [Parameter(ParameterSetName = 'Status')][switch]$Status,
    [Parameter(Mandatory, ParameterSetName = 'Teardown')][switch]$Teardown,
    [Parameter(Mandatory, ParameterSetName = 'TestTokenOwner')][switch]$TestTokenOwner
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$account = 'TYAI\tdotn'
$expectedSid = 'S-1-5-21-3678370870-3858642417-826968105-1002'

function Set-ProcessOwnerToCurrentHuman {
    # This bootstrap runs before the ordinary guard can accept a UAC token.
    $session = [Diagnostics.Process]::GetCurrentProcess().SessionId
    $owners = @(Get-CimInstance Win32_Process -Filter "Name = 'explorer.exe' AND SessionId = $session" |
        ForEach-Object {
            $owner = Invoke-CimMethod -InputObject $_ -MethodName GetOwnerSid
            if ($owner.ReturnValue -ne 0 -or -not $owner.Sid) { throw 'Cannot establish interactive Explorer owner' }
            $owner.Sid
        } | Sort-Object -Unique)
    if ($session -le 0 -or $owners.Count -ne 1 -or $owners[0] -ne $expectedSid) {
        throw 'This fixture requires the matching interactive human before changing the process token'
    }
    if (-not ('AirkTestInfra.ProcessOwner' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Security.Principal;
using Microsoft.Win32.SafeHandles;

namespace AirkTestInfra
{
    public static class ProcessOwner
    {
        private const uint TokenAdjustDefault = 0x0080;
        private const int TokenOwner = 4;

        [StructLayout(LayoutKind.Sequential)]
        private struct OwnerInformation
        {
            public IntPtr Sid;
        }

        [DllImport("kernel32.dll")]
        private static extern IntPtr GetCurrentProcess();

        [DllImport("advapi32.dll", SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool OpenProcessToken(IntPtr process, uint access, out SafeAccessTokenHandle token);

        [DllImport("advapi32.dll", SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool SetTokenInformation(
            SafeAccessTokenHandle token, int informationClass, ref OwnerInformation information, int length);

        public static void SetToOwnUser()
        {
            using (WindowsIdentity impersonation = WindowsIdentity.GetCurrent(true))
            {
                if (impersonation != null)
                    throw new InvalidOperationException("Refusing to change the process token while impersonating.");
            }
            using (WindowsIdentity identity = WindowsIdentity.GetCurrent())
            {
                SecurityIdentifier sid = identity.User;
                byte[] bytes = new byte[sid.BinaryLength];
                sid.GetBinaryForm(bytes, 0);
                if (!OpenProcessToken(GetCurrentProcess(), TokenAdjustDefault, out SafeAccessTokenHandle token))
                    throw new Win32Exception(Marshal.GetLastWin32Error(), "OpenProcessToken(TOKEN_ADJUST_DEFAULT)");
                using (token)
                {
                    GCHandle pinned = GCHandle.Alloc(bytes, GCHandleType.Pinned);
                    try
                    {
                        var info = new OwnerInformation { Sid = pinned.AddrOfPinnedObject() };
                        if (!SetTokenInformation(token, TokenOwner, ref info, Marshal.SizeOf<OwnerInformation>()))
                            throw new Win32Exception(Marshal.GetLastWin32Error(), "SetTokenInformation(TokenOwner)");
                    }
                    finally { pinned.Free(); }
                }
            }
        }
    }
}
'@
    }
    [AirkTestInfra.ProcessOwner]::SetToOwnUser()
    $token = [Security.Principal.WindowsIdentity]::GetCurrent()
    try {
        if ($token.User.Value -ne $expectedSid -or $token.Owner.Value -ne $expectedSid) {
            throw 'The process token did not retain the human user and default owner'
        }
    } finally { $token.Dispose() }
}

if (-not $IsWindows) { throw 'This fixture requires Windows' }
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
try {
    if ($identity.Name -ne $account -or $identity.User.Value -ne $expectedSid) { throw "Expected $account ($expectedSid)" }
    $principal = [Security.Principal.WindowsPrincipal]::new($identity)
    $elevated = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    $originalOwner = $identity.Owner.Value
} finally { $identity.Dispose() }
if (($Prepare -or $TestTokenOwner -or $Outage -eq 'prepare') -and $elevated) { throw 'Run this mode from the non-elevated session' }
if ($elevated -or $TestTokenOwner) { Set-ProcessOwnerToCurrentHuman }

. (Join-Path $PSScriptRoot 'assert-human-execution.ps1')
$human = Assert-AirkHumanExecution $expectedSid
if ($TestTokenOwner) {
    [ordered]@{ elevated = $elevated; userSid = $human.UserSid; beforeOwnerSid = $originalOwner; ownerSid = $human.OwnerSid } |
        ConvertTo-Json
    return
}

$prefix = 'airk-test'
$parent = 'D:\code\Github\airk\temp'
$root = Join-Path $parent "$prefix-infra"
$statePath = Join-Path $root "$prefix-state.json"
$mappingClaim = Join-Path $root "$prefix-mapping.json"
$shareDir = Join-Path $root "$prefix-smb"
$sourceDir = Join-Path $root "$prefix-source"
$mountDir = Join-Path $sourceDir "$prefix-mount"
$outputName = "$prefix-output"
$shareName = "$prefix-infra"
$shareTag = "$prefix disposable Windows test fixture ($expectedSid)"
$mappedLetter = 'M:'
$remotePath = '\\localhost\' + $shareName
$devKey = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock'
$devName = 'AllowDevelopmentWithoutDevLicense'
$setupLog = $null
$basicData = '{ebd0a0a2-b9e5-4433-87c0-68b6b72699c7}'
$reserved = '{e3c9e316-0b5c-4db8-817d-f92df00215ae}'
$refs = @{
    Path = Join-Path $root "$prefix-refs.vhdx"; Label = "$prefix-refs"
    Access = 'R:\'; FileSystem = 'ReFS'; PartitionSize = 50GB; DiskSize = 50GB + 32MB
}
$ntfs = @{
    Path = Join-Path $root "$prefix-ntfs.vhdx"; Label = "$prefix-ntfs"
    Access = $mountDir + '\'; FileSystem = 'NTFS'; DiskSize = 512MB
}

function Assert-Output([string]$Path) {
    $null = Assert-AirkOutputPathObservation -Path $Path -Root $parent -Identity $human
}

function Assert-ExistingOutput([string]$Path) {
    Assert-Output $Path
    if (-not (Test-Path -LiteralPath $Path)) { throw "Output is absent: $Path" }
}

function Get-DeveloperMode {
    $value = $null
    $keyExists = Test-Path -LiteralPath $devKey
    if ($keyExists) {
        $key = Get-Item -LiteralPath $devKey
        try {
            if ($devName -in $key.GetValueNames()) {
                if ($key.GetValueKind($devName) -ne 'DWord') { throw "Unexpected registry value kind: $devName" }
                $value = $key.GetValue($devName)
            }
        } finally { $key.Dispose() }
    }
    return @{ KeyExists = $keyExists; Value = $value }
}

function Set-DeveloperMode($Prior, [bool]$Enable) {
    $current = Get-DeveloperMode
    if ($current.Value -ne $Prior.Value -and $current.Value -ne 1) {
        throw "$devName changed outside this fixture"
    }
    $value = if ($Enable) { 1 } else { $Prior.Value }
    if ($current.Value -ne $value) {
        Assert-AirkCurrentToken $human
        if ($null -eq $value) {
            Remove-ItemProperty -LiteralPath $devKey -Name $devName
        } else {
            if (-not $current.KeyExists) { $null = New-Item -Path $devKey }
            $null = New-ItemProperty -LiteralPath $devKey -Name $devName -PropertyType DWord -Value $value -Force
        }
    }
    if (-not $Enable -and -not $Prior.KeyExists -and (Test-Path -LiteralPath $devKey)) {
        $key = Get-Item -LiteralPath $devKey
        try { $empty = $key.ValueCount -eq 0 -and $key.SubKeyCount -eq 0 } finally { $key.Dispose() }
        if ($empty) { Remove-Item -LiteralPath $devKey }
    }
    if ((Get-DeveloperMode).Value -ne $value) { throw "Could not verify $devName" }
}

function Write-Claim([string]$Path, $Data) {
    Assert-Output $Path
    $stream = [IO.File]::Open($Path, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
    try {
        $bytes = [Text.Encoding]::UTF8.GetBytes(($Data | ConvertTo-Json -Depth 4))
        $stream.Write($bytes, 0, $bytes.Length)
    } finally { $stream.Dispose() }
    Assert-ExistingOutput $Path
}

function Get-State {
    Assert-ExistingOutput $statePath
    $state = Get-Content -LiteralPath $statePath -Raw | ConvertFrom-Json -AsHashtable
    if ($state.Tag -ne $shareTag -or $state.Root -ne $root -or
        $state.Prior.KeyExists -isnot [bool] -or
        ($null -ne $state.Prior.Value -and $state.Prior.Value -isnot [long]) -or
        (-not $state.Prior.KeyExists -and $null -ne $state.Prior.Value)) {
        throw "Invalid fixture claim: $statePath"
    }
    return $state
}

function Assert-PrivateDirectory([string]$Path) {
    Assert-ExistingOutput $Path
    if (-not (Test-Path -LiteralPath $Path -PathType Container)) { throw "Expected a fixture directory: $Path" }
    $acl = Get-Acl -LiteralPath $Path
    Assert-AirkDirectoryPolicy $acl $human
    $grants = $acl.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier])
    if (@($grants | Where-Object { $_.IdentityReference.Value -ne $expectedSid }).Count -gt 0) {
        throw "Unexpected access rule on private fixture directory: $Path"
    }
}

function Get-Share {
    $matches = @(Get-SmbShare | Where-Object Name -eq $shareName)
    if ($matches.Count -gt 1) { throw "Ambiguous SMB share name: $shareName" }
    if ($matches.Count -eq 1) { return $matches[0] }
}

function Assert-FixtureShare($Share) {
    Assert-PrivateDirectory $shareDir
    if ($Share.Path -ne $shareDir -or $Share.Description -ne $shareTag -or $Share.Special) {
        throw "SMB share name is in use outside this fixture: $shareName"
    }
    $access = @(Get-SmbShareAccess -InputObject $Share)
    if ($access.Count -ne 1 -or $access[0].AccountName -ne $account -or
        $access[0].AccessRight -ne 'Full' -or $access[0].AccessControlType -ne 'Allow') {
        throw "Unexpected share access rules: $shareName"
    }
}

function Get-Mapping {
    $matches = @(Get-SmbMapping | Where-Object LocalPath -eq $mappedLetter)
    if ($matches.Count -gt 1) { throw "Ambiguous SMB mapping: $mappedLetter" }
    if ($matches.Count -eq 1) { return $matches[0] }
}

function Get-MappingClaim {
    if (Test-Path -LiteralPath $mappingClaim) {
        Assert-ExistingOutput $mappingClaim
        $claim = Get-Content -LiteralPath $mappingClaim -Raw | ConvertFrom-Json
        if ($claim.Tag -ne $shareTag -or $claim.Local -ne $mappedLetter -or $claim.Remote -ne $remotePath) {
            throw "Invalid SMB mapping claim: $mappingClaim"
        }
        return $claim
    }
}

function Assert-FreeLetter([string]$Letter) {
    $dosName = $Letter.TrimEnd('\')
    $visibleDrives = [Environment]::GetLogicalDrives() | ForEach-Object { $_.TrimEnd('\') }
    if ($dosName -in $visibleDrives -or
        $null -ne (Get-PSDrive -Name $dosName.Substring(0, 1) -ErrorAction SilentlyContinue) -or
        @(Get-SmbMapping | Where-Object LocalPath -eq $dosName).Count -gt 0) {
        throw "Drive letter is already in use: $dosName"
    }
}

function Update-UserMapping {
    $claim = Get-MappingClaim
    $mapping = Get-Mapping
    if ($mapping -and (-not $claim -or $mapping.RemotePath -ne $remotePath)) {
        throw "Refusing to change an unclaimed mapping on $mappedLetter"
    }
    if ($Setup) {
        $share = Get-Share
        if (-not $share) { throw 'Run elevated -Setup first' }
        Assert-FixtureShare $share
        if (-not $mapping) { Assert-FreeLetter $mappedLetter }
        if (-not $claim) {
            Write-Claim $mappingClaim @{ Tag = $shareTag; Local = $mappedLetter; Remote = $remotePath }
        }
        if ($mapping -and $mapping.Status -ne 'OK') {
            Remove-SmbMapping -InputObject $mapping -Force -Confirm:$false
            $mapping = $null
        }
        if (-not $mapping) {
            $null = New-SmbMapping -LocalPath $mappedLetter -RemotePath $remotePath -Persistent $false
        }
        $mapping = Get-Mapping
        if (-not $mapping -or $mapping.Status -ne 'OK' -or $mapping.RemotePath -ne $remotePath) {
            throw "SMB mapping is not connected: $mappedLetter"
        }
    } elseif ($claim) {
        if ($mapping) { Remove-SmbMapping -InputObject $mapping -Force -Confirm:$false }
        if (Get-Mapping) { throw "SMB mapping remains: $mappedLetter" }
        Assert-ExistingOutput $mappingClaim
        [IO.File]::Delete($mappingClaim)
    }
}

function Get-CheckedVhd($Spec) {
    Assert-ExistingOutput $Spec.Path
    $vhd = Get-VHD -Path $Spec.Path
    if ($vhd.Path -ne $Spec.Path -or $vhd.VhdType -ne 'Dynamic' -or
        $vhd.VhdFormat -ne 'VHDX' -or $vhd.Size -ne $Spec.DiskSize -or $vhd.ParentPath) {
        throw "Unexpected virtual disk: $($Spec.Path)"
    }
    return $vhd
}

function Get-VhdDisk($Vhd) {
    if ($null -eq $Vhd.DiskNumber) { throw "Attached VHDX has no disk number: $($Vhd.Path)" }
    $disk = Get-Disk -Number $Vhd.DiskNumber
    if (($disk.BusType -replace ' ', '') -ne 'FileBackedVirtual' -or $disk.Size -ne $Vhd.Size) {
        throw "Attached disk does not match the fixture VHDX: $($Vhd.Path)"
    }
    return $disk
}

function Get-VhdDataPartition($Disk, $Spec) {
    $partitions = @(Get-Partition | Where-Object DiskNumber -eq $Disk.Number)
    $data = @($partitions | Where-Object GptType -eq $basicData)
    $unexpected = @($partitions | Where-Object { $_.GptType -notin @($basicData, $reserved) })
    if ($data.Count -gt 1 -or $unexpected.Count -gt 0) { throw "Unexpected partitions: $($Spec.Path)" }
    foreach ($partition in $partitions) {
        foreach ($access in $partition.AccessPaths) {
            if ($access -ne $Spec.Access -and $access -notmatch '^\\\\\?\\Volume\{[0-9a-f-]+\}\\$') {
                throw "Unexpected partition access path: $access"
            }
        }
    }
    if ($data.Count -eq 1) { return $data[0] }
}

function Write-SetupLog([string]$Message) {
    if ($null -ne $setupLog) {
        $setupLog.WriteLine("[$([DateTimeOffset]::Now.ToString('o'))] $Message")
    }
}

function Invoke-LoggedSetup([string]$Path, [scriptblock]$Action) {
    $logRoot = [IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($Path))
    $checked = Assert-AirkOutputPathObservation -Path $Path -Root $logRoot -Identity $human
    if (-not (Test-Path -LiteralPath $checked.Path -PathType Leaf)) {
        throw "Setup log must already exist: $($checked.Path)"
    }
    # Open rather than Append so a deleted or missing file cannot be recreated.
    $stream = [IO.File]::Open($checked.Path, [IO.FileMode]::Open, [IO.FileAccess]::Write, [IO.FileShare]::Read)
    $setupLog = $null
    try {
        $null = $stream.Seek(0, [IO.SeekOrigin]::End)
        $setupLog = [IO.StreamWriter]::new($stream, [Text.UTF8Encoding]::new($false))
        $setupLog.AutoFlush = $true
        $setupLog.WriteLine()
        Write-SetupLog "Starting -Setup (elevated=$elevated, user=$($human.UserSid), owner=$($human.OwnerSid))"
        & $Action
        Write-SetupLog '-Setup completed'
    } catch {
        $failure = $_
        try {
            Write-SetupLog ("-Setup failed ({0}): {1}{2}{3}" -f $failure.FullyQualifiedErrorId,
                $failure.Exception.ToString(), [Environment]::NewLine, $failure.ScriptStackTrace)
        } catch {
            Write-Warning "Unable to append setup failure to $($checked.Path): $($_.Exception.Message)"
        }
        throw
    } finally {
        if ($null -ne $setupLog) { $setupLog.Dispose() } else { $stream.Dispose() }
    }
}

function Get-CheckedVolume($Partition, $Spec, [switch]$IncludeUnformatted) {
    $errors = @()
    $volume = Get-Volume -Partition $Partition -ErrorAction SilentlyContinue -ErrorVariable errors
    foreach ($problem in $errors) {
        if ($problem.CategoryInfo.Category -ne 'ObjectNotFound') { throw $problem }
    }
    if ($volume -and ($volume.FileSystem -notin @('', 'RAW', $null))) {
        if ($volume.FileSystem -ne $Spec.FileSystem -or $volume.FileSystemLabel -ne $Spec.Label) {
            throw "Unexpected filesystem or label: $($Spec.Path)"
        }
        return $volume
    }
    if ($volume -and $volume.FileSystemLabel) { throw "Unexpected unformatted volume label: $($Spec.Path)" }
    if ($IncludeUnformatted) { return $volume }
}

function Initialize-FixtureVolume($Spec) {
    $vhd = Get-CheckedVhd $Spec
    if (-not $vhd.Attached) {
        $null = Mount-VHD -Path $Spec.Path -NoDriveLetter
        $vhd = Get-CheckedVhd $Spec
    }
    $disk = Get-VhdDisk $vhd
    if ($disk.IsOffline -or $disk.IsReadOnly) { throw "Fixture disk is offline or read-only: $($Spec.Path)" }
    if ($disk.PartitionStyle -eq 'RAW') {
        $disk = Initialize-Disk -InputObject $disk -PartitionStyle GPT -PassThru
    }
    if ($disk.PartitionStyle -ne 'GPT') { throw "Expected a GPT fixture disk: $($Spec.Path)" }
    $partition = Get-VhdDataPartition $disk $Spec
    if (-not $partition) {
        $size = if ($Spec.FileSystem -eq 'ReFS') { @{ Size = $Spec.PartitionSize } } else { @{ UseMaximumSize = $true } }
        $partition = New-Partition -InputObject $disk -GptType $basicData @size
        $partition | Set-Partition -NoDefaultDriveLetter $true
        Update-HostStorageCache -ErrorAction Stop
        $partition = Get-VhdDataPartition $disk $Spec
    }
    if (-not $partition) { throw "Missing data partition: $($Spec.Path)" }
    $volume = Get-CheckedVolume $partition $Spec -IncludeUnformatted
    if (-not $volume -or $volume.Path -notmatch '^\\\\\?\\Volume\{[0-9a-f-]+\}\\$' -or
        $volume.Path -notin $partition.AccessPaths) {
        throw "Cannot identify the data volume on $($Spec.Path) (disk $($disk.Number), partition $($partition.PartitionNumber))"
    }
    if ($volume.FileSystem -in @('', 'RAW', $null)) {
        # Bind the identified volume directly. Only the ReFS formatter needs the DevDrive option.
        $format = @{
            FileSystem = $Spec.FileSystem; NewFileSystemLabel = $Spec.Label
            Force = $true; Confirm = $false; ErrorAction = 'Stop'
        }
        if ($Spec.FileSystem -eq 'ReFS') { $format.DevDrive = $true }
        Write-SetupLog "Formatting $($volume.Path) on disk $($disk.Number), partition $($partition.PartitionNumber) as $($Spec.FileSystem) ($($Spec.Label))"
        $result = @(Format-Volume -InputObject $volume @format)
        Write-SetupLog "Format-Volume returned $($result.Count) volume record(s)"
        Update-HostStorageCache -ErrorAction Stop
        $partition = Get-VhdDataPartition $disk $Spec
        if (-not $partition -or $volume.Path -notin $partition.AccessPaths -or
            -not (Get-CheckedVolume $partition $Spec)) {
            throw "Fixture volume did not format: $($Spec.Path) ($($volume.Path), Format-Volume returned $($result.Count) record(s))"
        }
    }
    $partition = Get-VhdDataPartition $disk $Spec
    if ($Spec.Access -notin $partition.AccessPaths) {
        if ($Spec.FileSystem -eq 'ReFS') {
            Assert-FreeLetter $Spec.Access
        } else {
            Assert-EmptyFixtureDirectory $mountDir
        }
        $partition | Add-PartitionAccessPath -AccessPath $Spec.Access
    }
    $partition = Get-VhdDataPartition $disk $Spec
    if ($Spec.Access -notin $partition.AccessPaths) { throw "Mount path is missing: $($Spec.Access)" }
}

function Assert-EmptyFixtureDirectory([string]$Path) {
    Assert-PrivateDirectory $Path
    if (Get-ChildItem -LiteralPath $Path -Force | Select-Object -First 1) {
        throw "Fixture directory contains files; clear the test outputs first: $Path"
    }
}

function Remove-FixtureVolume($Spec) {
    $vhd = Get-CheckedVhd $Spec
    if ($vhd.Attached) {
        $disk = Get-VhdDisk $vhd
        $partition = Get-VhdDataPartition $disk $Spec
        if ($partition) {
            $volume = Get-CheckedVolume $partition $Spec
            if ($Spec.Access -in $partition.AccessPaths) {
                if (-not $volume) { throw "Refusing to remove an unlabelled mount: $($Spec.Access)" }
                $partition | Remove-PartitionAccessPath -AccessPath $Spec.Access -Confirm:$false
            }
        }
        Dismount-VHD -Path $Spec.Path
    }
    if ((Get-CheckedVhd $Spec).Attached) { throw "Fixture VHDX is still attached: $($Spec.Path)" }
    [IO.File]::Delete($Spec.Path)
}

function New-PrivateDirectory([string]$Path) {
    # Apply the private DACL at creation so the directory never inherits grants
    # from the host share or from a newly formatted volume.
    $acl = [Security.AccessControl.DirectorySecurity]::new()
    $acl.SetAccessRuleProtection($true, $false)
    $acl.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new(
        [Security.Principal.SecurityIdentifier]::new($expectedSid),
        'FullControl', 'ContainerInherit, ObjectInherit', 'None', 'Allow'))
    Assert-AirkCurrentToken $human
    [IO.FileSystemAclExtensions]::Create([IO.DirectoryInfo]::new($Path), $acl)
}

function Get-FixtureMount($Spec) {
    if (-not (Test-Path -LiteralPath $Spec.Path)) { return }
    $vhd = Get-CheckedVhd $Spec
    if (-not $vhd.Attached) { return }
    $partition = Get-VhdDataPartition (Get-VhdDisk $vhd) $Spec
    if (-not $partition -or $Spec.Access -notin $partition.AccessPaths) { return }
    $volume = Get-CheckedVolume $partition $Spec
    if (-not $volume -or $volume.Path -notmatch '^\\\\\?\\Volume\{[0-9a-f-]+\}\\$' -or
        $volume.Path -notin $partition.AccessPaths) {
        throw "Cannot identify the mounted volume root: $($Spec.Access)"
    }
    return $volume
}

function Get-OwnerSid([string]$Path) {
    $acl = [IO.FileSystemAclExtensions]::GetAccessControl([IO.DirectoryInfo]::new($Path), 'Owner')
    return $acl.GetOwner([Security.Principal.SecurityIdentifier]).Value
}

function Initialize-UserVolumeOutput($Spec) {
    $volume = Get-FixtureMount $Spec
    if (-not $volume) { throw "Run elevated -Setup before creating the output directory on $($Spec.Label)" }
    $volumeRoot = [IO.DirectoryInfo]::new($volume.Path)
    $output = [IO.DirectoryInfo]::new($volume.Path + $outputName)
    if (-not $output.Exists) {
        # The owner approved creation of one new child of this identified volume
        # even if the volume root itself has a formatter-assigned owner.
        $rootAcl = [IO.FileSystemAclExtensions]::GetAccessControl($volumeRoot)
        $rules = $rootAcl.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier])
        $createDirectory = [Security.AccessControl.FileSystemRights]::CreateDirectories
        $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
        try {
            $principal = [Security.Principal.WindowsPrincipal]::new($identity)
            $allowed = $false
            foreach ($rule in $rules) {
                if (($rule.PropagationFlags -band [Security.AccessControl.PropagationFlags]::InheritOnly) -ne 0 -or
                    ($rule.FileSystemRights -band $createDirectory) -eq 0) { continue }
                $ruleSid = $rule.IdentityReference.Value
                if ($rule.AccessControlType -eq 'Deny' -and $ruleSid -in $human.TokenSids) {
                    throw "An applicable deny prevents creating a child on $($Spec.Label)"
                }
                if ($rule.AccessControlType -eq 'Allow' -and
                    ($ruleSid -eq $expectedSid -or $principal.IsInRole($rule.IdentityReference))) { $allowed = $true }
            }
        } finally { $identity.Dispose() }
        if (-not $allowed) { throw "The human cannot create a child on $($Spec.Label)" }
        New-PrivateDirectory $output.FullName
        $output.Refresh()
    }
    if (-not $output.Exists -or ($output.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
        throw "Expected an ordinary output directory on $($Spec.Label)"
    }
    Assert-AirkDirectoryPolicy ([IO.FileSystemAclExtensions]::GetAccessControl($output)) $human
}

function Initialize-HostFixture {
    if (-not (Test-Path -LiteralPath $root)) {
        if (Get-Share) { throw "Share name already in use: $shareName" }
        Assert-FreeLetter $refs.Access
        Assert-FreeLetter $mappedLetter
        if ((Get-Volume -DriveLetter D).SizeRemaining -lt (200GB + $refs.DiskSize + $ntfs.DiskSize)) {
            throw 'D: cannot reserve both VHDX capacities above the 200 GiB free-space floor'
        }
        $prior = Get-DeveloperMode
        Assert-Output $root
        New-PrivateDirectory $root
        Assert-PrivateDirectory $root
        Write-Claim $statePath @{ Tag = $shareTag; Root = $root; Prior = $prior }
    }
    Assert-PrivateDirectory $root
    $null = Get-State
    foreach ($dir in @($shareDir, $sourceDir, $mountDir)) {
        if ($dir -eq $mountDir -and (Get-FixtureMount $ntfs)) { continue }
        if (-not (Test-Path -LiteralPath $dir)) {
            Assert-Output $dir
            $null = [IO.Directory]::CreateDirectory($dir)
        }
        Assert-PrivateDirectory $dir
    }
    foreach ($disk in @($refs, $ntfs)) {
        if (-not (Test-Path -LiteralPath $disk.Path)) {
            Assert-Output $disk.Path
            $null = New-VHD -Path $disk.Path -Dynamic -SizeBytes $disk.DiskSize
        }
        $vhd = Get-CheckedVhd $disk
        if (-not $vhd.Attached) {
            try {
                $null = Mount-VHD -Path $disk.Path -NoDriveLetter
            } catch {
                # Hyper-V reports Win32 1314 as a generic OperationFailed on this host.
                $privilegeRequired = $_.FullyQualifiedErrorId -eq 'OperationFailed,Microsoft.Vhd.PowerShell.Cmdlets.MountVhd' -and
                    $_.Exception.Message -match '\b0x80070522\b'
                if (-not $privilegeRequired) { throw }
                Write-Warning "Attaching $($disk.Path) requires elevation (0x80070522). Elevated -Setup will attach it."
            }
        }
        $null = Get-CheckedVhd $disk
    }
}

function Get-FixtureStatus {
    $share = Get-Share | Select-Object Name,Path,Description
    $mapping = Get-Mapping | Select-Object LocalPath,RemotePath,Status
    $disks = @{}
    foreach ($disk in @($refs, $ntfs)) {
        $exists = Test-Path -LiteralPath $disk.Path -PathType Leaf
        $vhd = if ($exists) { Get-CheckedVhd $disk }
        $volume = Get-FixtureMount $disk
        $output = $null
        $owner = $null
        if ($volume) {
            $owner = Get-OwnerSid $volume.Path
            if ([IO.Directory]::Exists($volume.Path + $outputName)) {
                $output = [ordered]@{
                    path = Join-Path $disk.Access $outputName
                    ownerSid = Get-OwnerSid ($volume.Path + $outputName)
                }
            }
        }
        $disks[$disk.Label] = [ordered]@{
            vhdx = $disk.Path; exists = $exists; attached = [bool]($vhd -and $vhd.Attached)
            mount = $disk.Access; mounted = [bool]$volume; rootOwnerSid = $owner; output = $output
            volume = $volume | Select-Object DriveLetter,FileSystem,FileSystemLabel
        }
    }
    [ordered]@{
        root = $root
        rootExists = Test-Path -LiteralPath $root -PathType Container
        setupClaimExists = Test-Path -LiteralPath $statePath -PathType Leaf
        mappingClaimExists = Test-Path -LiteralPath $mappingClaim -PathType Leaf
        elevated = $elevated
        developerMode = Get-DeveloperMode
        refs = $disks[$refs.Label]
        ntfs = $disks[$ntfs.Label] + @{ source = $sourceDir }
        smb = [ordered]@{
            share = $share; path = $shareDir; unc = $remotePath
            expectedDrive = $mappedLetter; sessionMapping = $mapping
        }
    } | ConvertTo-Json -Depth 5
}

function New-FixtureShare {
    New-SmbShare -Name $shareName -Path $shareDir -Description $shareTag -CachingMode None -FullAccess $account
}

function Write-OutageEvent([string]$Event) {
    Assert-ExistingOutput $events
    $file = [IO.File]::Open($events, 'Open', 'Write', 'Read')
    try {
        $null = $file.Seek(0, 'End')
        $bytes = [Text.Encoding]::UTF8.GetBytes($Event + [Environment]::NewLine)
        $file.Write($bytes, 0, $bytes.Length)
    } finally { $file.Dispose() }
}

function Wait-OutageRequest([string]$Name, [TimeSpan]$Limit) {
    $request = Join-Path $outageControl $Name
    $stop = Join-Path $outageControl 'batch.stop'
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while ($clock.Elapsed -lt $Limit) {
        if (Test-Path -LiteralPath $stop) {
            Assert-ExistingOutput $stop
            throw 'The harness stopped the outage batch'
        }
        if (Test-Path -LiteralPath $request) {
            Assert-ExistingOutput $request
            if (-not (Test-Path -LiteralPath $request -PathType Leaf)) { throw "Expected a request file: $request" }
            return
        }
        Start-Sleep -Milliseconds 100
    }
    throw "Timed out waiting for $Name"
}

function Restore-OutageShare {
    $share = Get-Share
    if (-not $share) {
        Assert-PrivateDirectory $shareDir
        $share = New-FixtureShare
    }
    Assert-FixtureShare $share
}

function Invoke-Outage {
    Assert-PrivateDirectory $root
    $null = Get-State
    $outageControl = Get-AirkCheckedPath $OutageDirectory $root
    if ([IO.Path]::GetDirectoryName($outageControl) -ne $root -or
        [IO.Path]::GetFileName($outageControl) -notmatch '^airk-test-outage-[0-9a-f]{16}$') {
        throw 'Use a fresh airk-test-outage-<16 hex digits> directory directly under the fixture root'
    }
    $events = Join-Path $outageControl 'events.log'
    if ($Outage -eq 'prepare') {
        if (Test-Path -LiteralPath $outageControl) { throw 'Outage directory already exists' }
        Assert-Output $outageControl
        New-PrivateDirectory $outageControl
        Assert-PrivateDirectory $outageControl
        Assert-Output $events
        $file = [IO.File]::Open($events, 'CreateNew', 'Write', 'Read')
        $file.Dispose()
        Write-OutageEvent 'batch prepared'
        return
    }
    if (-not $elevated) { throw 'Run the batch controller in the owner-approved elevated PowerShell process' }
    Assert-PrivateDirectory $outageControl
    Assert-ExistingOutput $events
    if (-not (Test-Path -LiteralPath $events -PathType Leaf)) { throw 'Expected the prepared outage log' }
    $lock = [Threading.Mutex]::new($false, 'Local\AirkTestInfraShareOutage')
    $locked = $false
    try {
        try { $locked = $lock.WaitOne(0) } catch [Threading.AbandonedMutexException] { $locked = $true }
        if (-not $locked) { throw 'Another outage controller holds this fixture' }
        $history = @(Get-Content -LiteralPath $events)
        if ($history.Count -eq 0 -or $history[0] -ne 'batch prepared') { throw 'Missing outage preparation record' }
        if ($Outage -eq 'restore') {
            if ($history[-1] -notmatch '^(net-agent|net-toggle|net-return|net-eight|group-share) (removing|offline)$') {
                throw 'The log does not record an interrupted share removal'
            }
            Restore-OutageShare
            Write-OutageEvent 'batch restored'
            return
        }
        if ($history.Count -ne 1) { throw 'Prepare a fresh control directory for each batch' }
        $initial = Get-Share
        if (-not $initial) { throw "Expected the active fixture share: $shareName" }
        Assert-FixtureShare $initial
        if ($initial.CachingMode -ne 'None' -or $initial.ScopeName -ne '*' -or
            $initial.EncryptData -or $initial.CompressData -or $initial.ContinuouslyAvailable -or
            $initial.Temporary -or $initial.ConcurrentUserLimit -ne 0 -or
            $initial.FolderEnumerationMode -ne 'Unrestricted' -or $initial.LeasingMode -ne 'Full') {
            throw 'The fixture share no longer has the setup configuration'
        }
        Write-OutageEvent 'batch ready'
        foreach ($scenario in @('net-agent','net-toggle','net-return','net-eight','group-share')) {
            Wait-OutageRequest "$scenario.offline" ([TimeSpan]::FromMinutes(20))
            $share = Get-Share
            if (-not $share) { throw "Fixture share absent before $scenario" }
            Assert-FixtureShare $share
            try {
                Write-OutageEvent "$scenario removing"
                Remove-SmbShare -InputObject $share -Force -Confirm:$false
                if (Get-Share) { throw 'The fixture share is still published' }
                Write-OutageEvent "$scenario offline"
                Wait-OutageRequest "$scenario.online" ([TimeSpan]::FromMinutes(8))
            } finally {
                Restore-OutageShare
                Write-OutageEvent "$scenario online"
            }
        }
        Write-OutageEvent 'batch done'
    } finally {
        if ($locked) { $lock.ReleaseMutex() }
        $lock.Dispose()
    }
}

function Invoke-Fixture {
    if ($Prepare) { Initialize-HostFixture }
    if (-not $Setup -and -not $Teardown) {
        Get-FixtureStatus
        return
    }
    if (-not (Test-Path -LiteralPath $root)) {
        if ($Teardown) { return }
        throw 'Run non-elevated -Prepare first'
    }

    Assert-PrivateDirectory $root
    $state = Get-State
    if (-not $elevated) {
        if ($Setup) {
            Initialize-UserVolumeOutput $refs
            Initialize-UserVolumeOutput $ntfs
        }
        Update-UserMapping
        Get-FixtureStatus
        return
    }
    if ($Setup) {
        Assert-PrivateDirectory $shareDir
        Assert-PrivateDirectory $sourceDir
        foreach ($disk in @($refs, $ntfs)) { $null = Get-CheckedVhd $disk }
        Initialize-FixtureVolume $refs
        Initialize-FixtureVolume $ntfs
        $share = Get-Share
        if (-not $share) {
            $share = New-FixtureShare
        }
        Assert-FixtureShare $share
        Set-DeveloperMode $state.Prior $true
        $scriptArgument = "'" + $PSCommandPath.Replace("'", "''") + "'"
        Write-Host "Run in the non-elevated test PowerShell session: & $scriptArgument -Setup"
        $setupStatus = Get-FixtureStatus
        Write-SetupLog $setupStatus
        $setupStatus
        return
    }

    if (Get-MappingClaim) { throw 'Run non-elevated -Teardown first to remove the test-session mapping' }
    $share = Get-Share
    if ($share) { Assert-FixtureShare $share }
    if (Test-Path -LiteralPath $shareDir) { Assert-EmptyFixtureDirectory $shareDir }
    $expected = @($statePath, $shareDir, $sourceDir, $refs.Path, $ntfs.Path)
    foreach ($item in Get-ChildItem -LiteralPath $root -Force) {
        if ($item.FullName -notin $expected) { throw "Unexpected fixture entry: $($item.FullName)" }
    }
    if (Test-Path -LiteralPath $sourceDir) {
        Assert-PrivateDirectory $sourceDir
        foreach ($item in Get-ChildItem -LiteralPath $sourceDir -Force) {
            if ($item.FullName -ne $mountDir) { throw "Unexpected fixture entry: $($item.FullName)" }
        }
    }
    foreach ($spec in @($ntfs, $refs)) {
        if (Test-Path -LiteralPath $spec.Path) { Remove-FixtureVolume $spec }
    }
    if ($share) { Remove-SmbShare -InputObject $share -Force -Confirm:$false }
    foreach ($dir in @($mountDir, $sourceDir, $shareDir)) {
        if (Test-Path -LiteralPath $dir) {
            Assert-EmptyFixtureDirectory $dir
            [IO.Directory]::Delete($dir)
        }
    }
    Set-DeveloperMode $state.Prior $false
    Assert-ExistingOutput $statePath
    [IO.File]::Delete($statePath)
    Assert-EmptyFixtureDirectory $root
    [IO.Directory]::Delete($root)
    Get-FixtureStatus
}

if ($Outage) {
    Invoke-Outage
} elseif ($LogPath) {
    Invoke-LoggedSetup $LogPath { Invoke-Fixture }
} else {
    Invoke-Fixture
}
