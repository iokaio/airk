# SPDX-License-Identifier: Apache-2.0
#Requires -Version 7.0
param([Parameter(Mandatory)][string]$ExpectedSid)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../assert-human-execution.ps1')
$human = Assert-AirkHumanExecution -ExpectedSid $ExpectedSid

if (-not ('AirkStarterJob.Inspection' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;

namespace AirkStarterJob {
    public static class Inspection {
        [StructLayout(LayoutKind.Sequential)]
        private struct BasicLimits {
            public long ProcessTime, JobTime;
            public uint Flags;
            public UIntPtr MinimumWorkingSet, MaximumWorkingSet;
            public uint ActiveProcessLimit;
            public UIntPtr Affinity;
            public uint PriorityClass, SchedulingClass;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct ExtendedLimits {
            public BasicLimits Basic;
            public ulong ReadOperations, WriteOperations, OtherOperations;
            public ulong ReadBytes, WriteBytes, OtherBytes;
            public UIntPtr ProcessMemory, JobMemory, PeakProcessMemory, PeakJobMemory;
        }

        [DllImport("kernel32.dll")]
        private static extern IntPtr GetCurrentProcess();

        [DllImport("kernel32.dll", SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool IsProcessInJob(IntPtr process, IntPtr job, [MarshalAs(UnmanagedType.Bool)] out bool member);

        [DllImport("kernel32.dll", SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool QueryInformationJobObject(
            IntPtr job, int informationClass, out ExtendedLimits limits, uint size, IntPtr returnedSize);

        public static uint? ReadImmediateJob() {
            if (!IsProcessInJob(GetCurrentProcess(), IntPtr.Zero, out bool member))
                throw new Win32Exception(Marshal.GetLastWin32Error(), "IsProcessInJob");
            if (!member)
                return null;
            const int extendedLimitInformation = 9;
            if (!QueryInformationJobObject(IntPtr.Zero, extendedLimitInformation,
                    out ExtendedLimits limits, (uint)Marshal.SizeOf<ExtendedLimits>(), IntPtr.Zero))
                throw new Win32Exception(Marshal.GetLastWin32Error(), "QueryInformationJobObject");
            return limits.Basic.Flags;
        }
    }
}
'@
}

$flags = [AirkStarterJob.Inspection]::ReadImmediateJob()
[ordered]@{
    pid = $PID
    userSid = $human.UserSid
    ownerSid = $human.OwnerSid
    inJob = $null -ne $flags
    immediateLimitFlags = if ($null -ne $flags) { '0x{0:X8}' -f $flags }
    breakawayOk = ($flags -band 0x0800) -ne 0
    silentBreakawayOk = ($flags -band 0x1000) -ne 0
    killOnClose = ($flags -band 0x2000) -ne 0
} | ConvertTo-Json -Compress
