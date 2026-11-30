# SPDX-License-Identifier: Apache-2.0
param([Parameter(Mandatory = $true)][string]$EncodedArguments)
$ErrorActionPreference = 'Stop'
$arguments = ConvertFrom-Json ([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($EncodedArguments)))
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;

public static class BrowserProfileJob
{
    private const uint JobListAttribute = 0x0002000D;
    private const uint ExtendedStartupInfoPresent = 0x00080000;
    private const uint CreateNoWindow = 0x08000000;
    private const uint KillOnJobClose = 0x00002000;
    private const int BasicAccounting = 1, AssociateCompletionPort = 7, ExtendedLimits = 9;
    private const int WaitTimeout = 258;

    [StructLayout(LayoutKind.Sequential)]
    private struct BasicLimits
    {
        public long ProcessTime, JobTime;
        public uint Flags;
        public UIntPtr MinWorkingSet, MaxWorkingSet;
        public uint ActiveProcessLimit;
        public UIntPtr Affinity;
        public uint Priority, Scheduling;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct JobLimits
    {
        public BasicLimits Basic;
        public ulong ReadOps, WriteOps, OtherOps, ReadBytes, WriteBytes, OtherBytes;
        public UIntPtr ProcessMemoryLimit, JobMemoryLimit, PeakProcessMemory, PeakJobMemory;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Accounting
    {
        public long UserTime, KernelTime, PeriodUserTime, PeriodKernelTime;
        public uint PageFaults, TotalProcesses, ActiveProcesses, TerminatedProcesses;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct CompletionPort { public IntPtr Key, Port; }

    [StructLayout(LayoutKind.Sequential)]
    private struct StartupInfo
    {
        public uint Size;
        public IntPtr Reserved, Desktop, Title;
        public uint X, Y, XSize, YSize, XCount, YCount, FillAttribute, Flags;
        public ushort ShowWindow, ReservedBytes;
        public IntPtr ReservedData, StdInput, StdOutput, StdError;
        public IntPtr AttributeList;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ProcessInfo
    {
        public IntPtr Process, Thread;
        public uint ProcessId, ThreadId;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr CreateJobObjectW(IntPtr attributes, IntPtr name);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr CreateIoCompletionPort(IntPtr file, IntPtr port, IntPtr key, uint threads);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetInformationJobObject(IntPtr job, int kind, ref JobLimits limits, int size);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetInformationJobObject(IntPtr job, int kind, ref CompletionPort port, int size);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool QueryInformationJobObject(IntPtr job, int kind, out Accounting data, int size, IntPtr result);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetQueuedCompletionStatus(IntPtr port, out uint message, out IntPtr key, out IntPtr process, uint timeout);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool TerminateJobObject(IntPtr job, uint exitCode);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool CloseHandle(IntPtr handle);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool InitializeProcThreadAttributeList(IntPtr list, int count, int flags, ref IntPtr size);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool UpdateProcThreadAttribute(IntPtr list, uint flags, UIntPtr attribute, IntPtr value,
        UIntPtr size, IntPtr previous, IntPtr resultSize);
    [DllImport("kernel32.dll")]
    private static extern void DeleteProcThreadAttributeList(IntPtr list);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, ExactSpelling = true, SetLastError = true)]
    private static extern bool CreateProcessW(string executable, StringBuilder command, IntPtr processAttributes,
        IntPtr threadAttributes, bool inheritHandles, uint flags, IntPtr environment, string directory,
        ref StartupInfo startup, out ProcessInfo process);

    private static void Check(bool success)
    {
        if (!success) throw new Win32Exception(Marshal.GetLastWin32Error());
    }

    private static string QuoteArgument(string argument)
    {
        // Windows argv doubles backslashes before a quote and at the end of a quoted argument.
        return "\"" + Regex.Replace(argument, @"(\\*)(""|\z)", match =>
            match.Groups[1].Value + match.Groups[1].Value + (match.Groups[2].Length == 0 ? "" : "\\\"")) + "\"";
    }

    private static uint StartInJob(IntPtr job, string[] arguments)
    {
        var size = IntPtr.Zero;
        InitializeProcThreadAttributeList(IntPtr.Zero, 1, 0, ref size);
        Check(size != IntPtr.Zero);
        var list = Marshal.AllocHGlobal(size);
        var jobList = Marshal.AllocHGlobal(IntPtr.Size);
        var initialized = false;
        try
        {
            Check(InitializeProcThreadAttributeList(list, 1, 0, ref size));
            initialized = true;
            Marshal.WriteIntPtr(jobList, job);
            Check(UpdateProcThreadAttribute(list, 0, new UIntPtr(JobListAttribute), jobList,
                new UIntPtr((uint)IntPtr.Size), IntPtr.Zero, IntPtr.Zero));
            var startup = new StartupInfo { Size = (uint)Marshal.SizeOf(typeof(StartupInfo)), AttributeList = list };
            var command = new StringBuilder(String.Join(" ", Array.ConvertAll(arguments, QuoteArgument)));
            ProcessInfo process;
            Check(CreateProcessW(arguments[0], command, IntPtr.Zero, IntPtr.Zero, false,
                ExtendedStartupInfoPresent | CreateNoWindow, IntPtr.Zero, null, ref startup, out process));
            CloseHandle(process.Thread);
            CloseHandle(process.Process);
            return process.ProcessId;
        }
        finally
        {
            if (initialized) DeleteProcThreadAttributeList(list);
            Marshal.FreeHGlobal(jobList);
            Marshal.FreeHGlobal(list);
        }
    }

    private static uint ActiveCount(IntPtr job)
    {
        Accounting accounting;
        Check(QueryInformationJobObject(job, BasicAccounting, out accounting, Marshal.SizeOf(typeof(Accounting)), IntPtr.Zero));
        return accounting.ActiveProcesses;
    }

    private static void WaitUntilEmpty(IntPtr job, IntPtr port)
    {
        var time = Stopwatch.StartNew();
        var active = ActiveCount(job);
        Console.WriteLine("active " + active);
        while (active != 0)
        {
            var remaining = 10000 - time.ElapsedMilliseconds;
            if (remaining <= 0) throw new TimeoutException("Browser profile job still has " + active + " active processes");
            uint message;
            IntPtr key, process;
            // An event wakes the wait immediately. Recheck the kernel count periodically
            // because Windows does not guarantee delivery of job completion messages.
            if (!GetQueuedCompletionStatus(port, out message, out key, out process, (uint)Math.Min(remaining, 100)))
            {
                var error = Marshal.GetLastWin32Error();
                if (error != WaitTimeout) throw new Win32Exception(error);
            }
            var current = ActiveCount(job);
            if (current != active) Console.WriteLine("active " + current);
            active = current;
        }
    }

    public static void Run(string[] arguments)
    {
        var job = CreateJobObjectW(IntPtr.Zero, IntPtr.Zero);
        Check(job != IntPtr.Zero);
        var port = IntPtr.Zero;
        try
        {
            var limits = new JobLimits { Basic = new BasicLimits { Flags = KillOnJobClose } };
            Check(SetInformationJobObject(job, ExtendedLimits, ref limits, Marshal.SizeOf(typeof(JobLimits))));
            port = CreateIoCompletionPort(new IntPtr(-1), IntPtr.Zero, IntPtr.Zero, 1);
            Check(port != IntPtr.Zero);
            var association = new CompletionPort { Key = job, Port = port };
            Check(SetInformationJobObject(job, AssociateCompletionPort, ref association, Marshal.SizeOf(typeof(CompletionPort))));

            // Assign at creation. Even a launcher that exits immediately cannot leave
            // its descendants outside the job. Breakaway is disabled.
            Console.WriteLine("started " + StartInJob(job, arguments));
            var request = Console.ReadLine();
            if (request == "terminate") Check(TerminateJobObject(job, 1));
            else if (request != "drain") throw new InvalidOperationException("No browser shutdown request");
            WaitUntilEmpty(job, port);
        }
        finally
        {
            CloseHandle(job);
            if (port != IntPtr.Zero) CloseHandle(port);
        }
    }
}
'@
[BrowserProfileJob]::Run([string[]]$arguments)
