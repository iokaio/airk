# SPDX-License-Identifier: Apache-2.0
# Restrict module autoload in this short-lived verifier to the native PowerShell installation.
$env:PSModulePath = [IO.Path]::Combine($PSHOME, 'Modules')
function Test-AirkLegacyShimOwner {
    param(
        [Security.Principal.SecurityIdentifier]$FileOwner,
        [Security.Principal.SecurityIdentifier]$TokenUser,
        [Security.Principal.SecurityIdentifier]$TokenDefaultOwner
    )
    # Elevated tokens can assign the built-in Administrators group as the default owner.
    return $FileOwner -eq $TokenUser -or
        ($null -ne $TokenDefaultOwner -and $FileOwner -eq $TokenDefaultOwner -and
            $TokenDefaultOwner.IsWellKnown([Security.Principal.WellKnownSidType]::BuiltinAdministratorsSid))
}

# Called only with the extension's storage directory, from native discovery or VS Code.
function Remove-AirkLegacyShim {
    param(
        [Parameter(Mandatory)][string]$Storage,
        [string]$LocalData = [Environment]::GetFolderPath('LocalApplicationData'),
        [Microsoft.Win32.RegistryKey]$EnvironmentKey
    )
    $ErrorActionPreference = 'Stop'
    if (![IO.Path]::IsPathRooted($Storage) -or
        [IO.Path]::GetFullPath($Storage) -ine $Storage -or
        $Storage -notmatch '(?i)\\User\\(?:profiles\\[a-z0-9_-]{1,128}\\)?globalStorage\\iokaio\.airk$') {
        return $false
    }
    $bin = [IO.Path]::Combine($Storage, 'service-cli', 'bin')
    $file = [IO.Path]::Combine($bin, 'airk.cmd')
    if (![IO.File]::Exists($file)) { return $false }

    if (-not ('AirkLegacyShimFile' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.ComponentModel;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

public static class AirkLegacyShimFile {
    [StructLayout(LayoutKind.Sequential)]
    struct Info {
        public uint Attributes, CreationLow, CreationHigh, AccessLow, AccessHigh, WriteLow, WriteHigh;
        public uint Volume, SizeHigh, SizeLow, Links, IndexHigh, IndexLow;
    }
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern SafeFileHandle CreateFile(string name, uint access, uint share, IntPtr security,
        uint creation, uint flags, IntPtr template);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool GetFileInformationByHandle(SafeFileHandle file, out Info info);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool SetFileInformationByHandle(SafeFileHandle file, int kind, ref byte info, uint length);

    // Open the component itself. Pinned ancestors and the leaf deny rename through deletion sharing.
    public static SafeFileHandle Pin(string name, bool directory) {
        uint access = directory ? 0x80u : 0x80010000u; // read attributes, or GENERIC_READ | DELETE
        var handle = CreateFile(name, access, directory ? 3u : 1u, IntPtr.Zero, 3,
            0x00200000u | (directory ? 0x02000000u : 0u), IntPtr.Zero);
        if (handle.IsInvalid) { handle.Dispose(); throw new Win32Exception(Marshal.GetLastWin32Error()); }
        Info info;
        if (!GetFileInformationByHandle(handle, out info)) {
            int error = Marshal.GetLastWin32Error(); handle.Dispose(); throw new Win32Exception(error);
        }
        if ((info.Attributes & 0x400) != 0 || ((info.Attributes & 0x10) != 0) != directory ||
            (!directory && (info.Links != 1 || info.SizeHigh != 0 || info.SizeLow > 8192))) {
            handle.Dispose(); return null;
        }
        return handle;
    }
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool GetFileInformationByHandleEx(SafeFileHandle file, int kind, byte[] info, uint length);
    public static bool OnlyDefaultStream(SafeFileHandle file) {
        byte[] info = new byte[1024];
        // FILE_STREAM_INFO starts with next-offset, name-byte-length, size and allocation size.
        return GetFileInformationByHandleEx(file, 7, info, (uint)info.Length) && IsOnlyDefaultStream(info);
    }

    static bool IsOnlyDefaultStream(byte[] info) {
        if (BitConverter.ToInt32(info, 0) != 0) return false;
        // A single unnamed stream can have an empty name or the explicit NTFS name.
        int nameLength = BitConverter.ToInt32(info, 4);
        return nameLength == 0 || (nameLength == 14 &&
            System.Text.Encoding.Unicode.GetString(info, 24, 14) == "::$DATA");
    }
    public static void Remove(SafeFileHandle file) {
        byte remove = 1; // FILE_DISPOSITION_INFO.DeleteFile
        if (!SetFileInformationByHandle(file, 4, ref remove, 1)) throw new Win32Exception(Marshal.GetLastWin32Error());
    }
}
'@
    }
    $ancestors = New-Object 'System.Collections.Generic.Stack[string]'
    for ($dir = [IO.DirectoryInfo]::new($bin); $null -ne $dir; $dir = $dir.Parent) { $ancestors.Push($dir.FullName) }
    $pins = New-Object 'System.Collections.Generic.Stack[System.IDisposable]'
    try {
        foreach ($name in $ancestors) {
            $pin = [AirkLegacyShimFile]::Pin($name, $true)
            if ($null -eq $pin) { return $false }
            $pins.Push($pin)
        }
        $pin = [AirkLegacyShimFile]::Pin($file, $false)
        if ($null -eq $pin) { return $false }
        $pins.Push($pin)
        if (![AirkLegacyShimFile]::OnlyDefaultStream($pin)) { return $false }
        # A directory containing other commands may have an independent reason to be on PATH.
        $exclusiveBin = @([IO.Directory]::EnumerateFileSystemEntries($bin) | Select-Object -First 2).Count -eq 1
        $stream = [IO.FileStream]::new($pin, [IO.FileAccess]::Read)
        $pins.Push($stream)
        $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
        try {
            $fileOwner = $stream.GetAccessControl().GetOwner([Security.Principal.SecurityIdentifier])
            if (!(Test-AirkLegacyShimOwner $fileOwner $identity.User $identity.Owner)) { return $false }
        } finally {
            $identity.Dispose()
        }
        $reader = [IO.BinaryReader]::new($stream)
        $pins.Push($reader)
        $actual = [Convert]::ToBase64String($reader.ReadBytes(8193))
        $recognized = $false
        foreach ($channel in @('launcher','launcher-preview')) {
            $target = [IO.Path]::Combine($LocalData, 'AIRK', $channel, 'airk-launcher.exe')
            $body = "@echo off`r`n`"$target`" %*`r`nexit /b %errorlevel%`r`n"
            if ($actual -ceq [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($body))) { $recognized = $true; break }
        }
        if (!$recognized) { return $false }
        if ($exclusiveBin -and $null -eq $EnvironmentKey) {
            $EnvironmentKey = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
            if ($null -ne $EnvironmentKey) { $pins.Push($EnvironmentKey) }
        }
        if ($exclusiveBin -and $null -ne $EnvironmentKey -and $EnvironmentKey.GetValueNames() -contains 'Path') {
            $kind = $EnvironmentKey.GetValueKind('Path')
            if ($kind -notin @('String','ExpandString')) { throw 'Unsupported user PATH value kind.' }
            $raw = $EnvironmentKey.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
            $kept = @($raw.Split(';') | Where-Object {
                $_ -ine $bin
            })
            $next = $kept -join ';'
            if ($next -cne $raw) {
                if ($EnvironmentKey.GetValue('Path', '', 'DoNotExpandEnvironmentNames') -cne $raw -or $EnvironmentKey.GetValueKind('Path') -ne $kind) { throw 'User PATH changed during shim cleanup.' }
                $EnvironmentKey.SetValue('Path', $next, $kind)
            }
        }
        [AirkLegacyShimFile]::Remove($pin)
        return $exclusiveBin
    } finally {
        while ($pins.Count) { $pins.Pop().Dispose() }
    }
}

function Invoke-AirkLegacyShimSetup {
    param(
        [string]$RoamingData = [Environment]::GetFolderPath('ApplicationData'),
        [string]$LocalData = [Environment]::GetFolderPath('LocalApplicationData'),
        [Microsoft.Win32.RegistryKey]$EnvironmentKey
    )
    foreach ($editor in @('Code', 'Code - Insiders', 'VSCodium')) {
        $user = [IO.Path]::Combine($RoamingData, $editor, 'User')
        $profiles = [IO.Path]::Combine($user, 'profiles')
        $parents = @($user)
        if ([IO.Directory]::Exists($profiles)) {
            $found = @([IO.Directory]::EnumerateDirectories($profiles) | Select-Object -First 129)
            if ($found.Count -gt 128) { throw 'Editor profile count exceeds the setup discovery limit.' }
            $parents += $found
        }
        foreach ($parent in $parents) {
            $storage = [IO.Path]::Combine($parent, 'globalStorage', 'iokaio.airk')
            $null = Remove-AirkLegacyShim -Storage $storage -LocalData $LocalData -EnvironmentKey $EnvironmentKey
        }
    }
}
