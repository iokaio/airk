# SPDX-License-Identifier: Apache-2.0
[CmdletBinding(DefaultParameterSetName='Launch')]
param(
    [Parameter(Mandatory,ParameterSetName='Launch')][string]$EncodedArguments,
    [Parameter(ParameterSetName='Launch')][guid]$Id,
    [Parameter(ParameterSetName='Launch')][string]$Marker,
    [Parameter(ParameterSetName='Launch')][string]$EdgeProfile,
    [Parameter(Mandatory,ParameterSetName='Inspect')][string]$Inspect,
    [Parameter(ParameterSetName='Inspect')][switch]$WaitForDrain
)
$ErrorActionPreference = 'Stop'
Add-Type -ReferencedAssemblies 'System.Management.dll' -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Management;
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
    private const int WaitTimeout = 258, DrainDeadlineMilliseconds = 10000;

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

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, ExactSpelling = true, SetLastError = true)]
    private static extern IntPtr CreateJobObjectW(IntPtr attributes, string name);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, ExactSpelling = true, SetLastError = true)]
    private static extern IntPtr OpenJobObjectW(uint access, bool inherit, string name);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern uint WaitForSingleObject(IntPtr handle, uint milliseconds);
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

    private static void WaitUntilEmpty(IntPtr job, IntPtr port, Stopwatch time)
    {
        var active = ActiveCount(job);
        Console.WriteLine("active " + active);
        while (active != 0)
        {
            var remaining = DrainDeadlineMilliseconds - time.ElapsedMilliseconds;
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

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, ExactSpelling = true, SetLastError = true)]
    private static extern IntPtr CreateFileW(string path, uint access, uint share, IntPtr security,
        uint disposition, uint flags, IntPtr template);

    [DllImport("ntdll.dll", ExactSpelling = true)]
    private static extern uint RtlGetLastNtStatus();

    private static bool WaitForProfileEntryRelease(string path, string relative, Stopwatch time)
    {
        bool reported = false;
        while (true)
        {
            var remaining = DrainDeadlineMilliseconds - time.ElapsedMilliseconds;
            if (remaining <= 0) throw new TimeoutException("Browser profile release deadline at " + relative);

            // Request DELETE without deleting. Existing handles that share
            // deletion do not block cleanup. Open a reparse entry itself.
            var handle = CreateFileW(path, 0x00010000 /* DELETE */, 7 /* share read, write, delete */, IntPtr.Zero,
                3 /* OPEN_EXISTING */, 0x02200000 /* BACKUP_SEMANTICS | OPEN_REPARSE_POINT */, IntPtr.Zero);
            if (handle != new IntPtr(-1))
            {
                CloseHandle(handle);
                return true;
            }
            var error = Marshal.GetLastWin32Error();
            // CreateFileW maps a pending deletion to ERROR_ACCESS_DENIED.
            // Check the underlying status from this thread before another Win32 call.
            var status = error == 5 ? RtlGetLastNtStatus() : 0;
            if (error == 2 || error == 3) return false; // Entry disappeared.
            const uint StatusDeletePending = 0xc0000056;
            if (status != StatusDeletePending && error != 32 && error != 33 && error != 1224)
            {
                var detail = error == 5 ? " (NTSTATUS 0x" + status.ToString("x8") + ")" : "";
                throw new Win32Exception(error, "Cannot probe browser profile entry " + relative + ": " + new Win32Exception(error).Message + detail);
            }
            if (!reported) { Console.WriteLine("pending " + relative); reported = true; }

            remaining = DrainDeadlineMilliseconds - time.ElapsedMilliseconds;
            if (remaining > 0) System.Threading.Thread.Sleep((int)Math.Min(remaining, 100));
        }
    }

    private static void WaitForProfileRelease(string path, string relative, Stopwatch time)
    {
        if (!WaitForProfileEntryRelease(path, relative, time)) return;
        try
        {
            var attributes = File.GetAttributes(path);
            var directory = (attributes & (FileAttributes.Directory | FileAttributes.ReparsePoint)) == FileAttributes.Directory;
            if (relative == "." && !directory)
                throw new InvalidOperationException("Refusing a replaced browser profile");
            if (!directory) return;

            // Only the owned profile tree is traversed. Every entry, including
            // directories with open handles, spends the same job drain budget.
            foreach (var child in Directory.EnumerateFileSystemEntries(path))
            {
                var name = Path.GetFileName(child);
                WaitForProfileRelease(child, relative == "." ? name : relative + "/" + name, time);
            }
        }
        // An entry can disappear after the probe, including while the
        // directory enumerator advances. Its handles no longer block cleanup.
        catch (FileNotFoundException) { }
        catch (DirectoryNotFoundException) { }
    }


    public sealed class ProfileProcess
    {
        public readonly int Pid;
        public readonly string Image, CommandLine;
        public readonly long Created;
        public string Role { get; private set; }

        public ProfileProcess(int pid, string image, string commandLine, long created)
        {
            Pid = pid;
            Image = image;
            CommandLine = commandLine;
            Created = created;
            Role = image.Equals("msedge.exe", StringComparison.OrdinalIgnoreCase) ? "browser" : "crashpad-handler";
        }

        public void SetRole(string role)
        {
            if (Regex.IsMatch(role, "^[a-z0-9-]+$")) Role = role;
        }
    }

    private static readonly string[] EdgeImages = { "msedge.exe", "msedge_crashpad_handler.exe", "crashpad_handler.exe" };

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, ExactSpelling = true, SetLastError = true)]
    private static extern IntPtr CommandLineToArgvW(string commandLine, out int count);

    [DllImport("kernel32.dll")]
    private static extern IntPtr LocalFree(IntPtr memory);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr OpenProcess(uint access, bool inherit, int processId);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetProcessTimes(IntPtr process, out long created, out long exited, out long kernel, out long user);

    private static string[] ProcessArguments(string commandLine)
    {
        int count;
        var memory = CommandLineToArgvW(commandLine, out count);
        Check(memory != IntPtr.Zero);
        try
        {
            var arguments = new string[count];
            for (var index = 0; index < count; index++)
                arguments[index] = Marshal.PtrToStringUni(Marshal.ReadIntPtr(memory, index * IntPtr.Size));
            return arguments;
        }
        finally { LocalFree(memory); }
    }

    private static bool UnderProfile(string argument, string root, bool descendants)
    {
        var path = argument.Replace('/', '\\');
        if (path.StartsWith(@"\\?\", StringComparison.Ordinal)) path = path.Substring(4);
        if (!Regex.IsMatch(path, @"^[A-Za-z]:\\")) return false;
        try { path = Path.GetFullPath(path).TrimEnd('\\'); }
        catch (ArgumentException) { return false; }
        catch (NotSupportedException) { return false; }
        return path.Equals(root, StringComparison.OrdinalIgnoreCase) ||
            (descendants && path.StartsWith(root + "\\", StringComparison.OrdinalIgnoreCase));
    }

    private static bool UsesEdgeProfile(ProfileProcess process, string root)
    {
        if (!Array.Exists(EdgeImages, name => name.Equals(process.Image, StringComparison.OrdinalIgnoreCase)) ||
            String.IsNullOrEmpty(process.CommandLine)) return false;
        var arguments = ProcessArguments(process.CommandLine);
        var matched = false;
        for (var index = 1; index < arguments.Length; index++)
        {
            var argument = arguments[index];
            var equals = argument.IndexOf('=');
            var name = equals < 0 ? argument : argument.Substring(0, equals);
            if (name != "--user-data-dir" && name != "--database" && name != "--metrics-dir" &&
                name != "--crash-dumps-dir" && name != "--type") continue;
            var value = equals < 0 ? (index + 1 < arguments.Length ? arguments[++index] : "") : argument.Substring(equals + 1);
            if (name == "--type") process.SetRole(value);
            else if (UnderProfile(value, root, name != "--user-data-dir")) matched = true;
        }
        return matched;
    }

    private static ProfileProcess[] ReadEdgeProcesses(int budget)
    {
        var query = "SELECT ProcessId, Name, CommandLine, CreationDate FROM Win32_Process WHERE " +
            String.Join(" OR ", Array.ConvertAll(EdgeImages, name => "Name = '" + name + "'"));
        var options = new EnumerationOptions { Timeout = TimeSpan.FromMilliseconds(budget), Rewindable = false, BlockSize = 256 };
        var processes = new List<ProfileProcess>();
        using (var finder = new ManagementObjectSearcher(@"root\cimv2", query, options))
        using (var rows = finder.Get())
        {
            foreach (ManagementObject row in rows)
            using (row)
            {
                var commandLine = row["CommandLine"] as string;
                var created = row["CreationDate"] as string;
                if (commandLine != null && created != null)
                    processes.Add(new ProfileProcess(Convert.ToInt32(row["ProcessId"]), (string)row["Name"], commandLine,
                        ManagementDateTimeConverter.ToDateTime(created).ToUniversalTime().ToFileTimeUtc()));
            }
        }
        return processes.ToArray();
    }

    private static bool WaitForProcessExit(ProfileProcess owner, int budget)
    {
        var handle = OpenProcess(0x00101000 /* SYNCHRONIZE | QUERY_LIMITED_INFORMATION */, false, owner.Pid);
        if (handle == IntPtr.Zero)
        {
            var error = Marshal.GetLastWin32Error();
            if (error == 87) return true; // The PID vanished after the inventory.
            throw new Win32Exception(error, "Cannot wait for Edge profile process " + owner.Pid);
        }
        try
        {
            long created, exited, kernel, user;
            Check(GetProcessTimes(handle, out created, out exited, out kernel, out user));
            // WMI truncates creation time to microseconds. Refuse a recycled PID.
            if (created / 10 != owner.Created / 10) return true;
            var result = WaitForSingleObject(handle, (uint)budget);
            Check(result != 0xffffffff);
            return result == 0;
        }
        finally { CloseHandle(handle); }
    }

    public static void WaitForEdgeProfileExit(string profile, Func<int, ProfileProcess[]> read,
        Func<ProfileProcess, int, bool> wait, Func<int> remaining)
    {
        var root = Path.GetFullPath(profile).TrimEnd('\\');
        var processes = new ProfileProcess[0];
        var budget = remaining();
        while (budget > 0)
        {
            try { processes = Array.FindAll(read(budget), owner => UsesEdgeProfile(owner, root)); }
            catch (ManagementException error)
            {
                if (error.ErrorCode != ManagementStatus.Timedout) throw;
                break;
            }
            if (processes.Length == 0) return;
            budget = remaining();
            // A process handle wakes immediately at exit. Rescan after each wake
            // so a holder created by a departing helper still spends this deadline.
            if (budget <= 0 || !wait(processes[0], budget)) break;
            budget = remaining();
        }
        Console.WriteLine("edge-profile-timeout");
        foreach (var owner in processes)
            if (!wait(owner, 0)) Console.WriteLine("edge-profile-holder " + owner.Pid + " " +
                owner.Image.ToLowerInvariant() + " " + owner.Role);
        throw new TimeoutException("Edge profile process exit was not confirmed before the browser teardown deadline");
    }

    private static string JobName(Guid id)
    {
        return @"Local\AIRK-DOM-test-" + id.ToString("D");
    }

    public static void VerifyEmpty(Guid id, bool wait)
    {
        const uint queryAndSynchronize = 0x0004 | 0x00100000;
        var job = OpenJobObjectW(queryAndSynchronize, false, JobName(id));
        if (job == IntPtr.Zero)
        {
            var error = Marshal.GetLastWin32Error();
            if (error == 2) return; // Job object no longer exists.
            throw new Win32Exception(error);
        }
        try
        {
            if (ActiveCount(job) != 0)
            {
                if (!wait) throw new InvalidOperationException("Browser job still active");
                // A crashed owner's kill-on-close may still be completing.
                Check(WaitForSingleObject(job, 10000) != 0xffffffff);
                if (ActiveCount(job) != 0) throw new TimeoutException("Browser job still active");
            }
        }
        finally { CloseHandle(job); }
    }

    public static void Run(string[] arguments, Guid id, string profile, bool edgeProfile)
    {
        var job = CreateJobObjectW(IntPtr.Zero, id == Guid.Empty ? null : JobName(id));
        var existing = Marshal.GetLastWin32Error() == 183;
        Check(job != IntPtr.Zero);
        var port = IntPtr.Zero;
        try
        {
            if (existing) throw new InvalidOperationException("Browser job already exists");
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
            var time = Stopwatch.StartNew();
            if (request == "terminate" || request == null)
            {
                Console.WriteLine("active " + ActiveCount(job));
                Check(TerminateJobObject(job, 1));
            }
            else if (request != "drain") throw new InvalidOperationException("No browser shutdown request");
            WaitUntilEmpty(job, port, time);
            if (edgeProfile) WaitForEdgeProfileExit(profile, ReadEdgeProcesses, WaitForProcessExit,
                () => (int)(DrainDeadlineMilliseconds - time.ElapsedMilliseconds));
            if (!String.IsNullOrEmpty(profile)) WaitForProfileRelease(profile, ".", time);
        }
        finally
        {
            CloseHandle(job);
            if (port != IntPtr.Zero) CloseHandle(port);
        }
    }
}
'@
if ($PSCmdlet.ParameterSetName -eq 'Inspect') {
    foreach ($value in $Inspect.Split(',')) { [BrowserProfileJob]::VerifyEmpty([guid]::ParseExact($value, 'D'), $WaitForDrain.IsPresent) }
    return
}
$arguments = ConvertFrom-Json ([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($EncodedArguments)))
if (!$Marker) {
    [BrowserProfileJob]::Run([string[]]$arguments, [guid]::Empty, $EdgeProfile, [bool]$EdgeProfile)
    return
}
# A stale sweep first renames this marker. A late launcher cannot open it, and
# a running launcher's handle excludes rename until its entire job has closed.
$lease = [IO.File]::Open($Marker, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
try {
    # Keep scratch files and the fixed profile leaf under the same lease.
    # Drain checks cover the whole directory, including component archives in TEMP.
    $scratch = [IO.Path]::Combine([IO.Path]::GetDirectoryName($Marker), ('airk-shared-ui-dom-' + $Id.ToString('D')))
    $profile = [IO.Path]::Combine($scratch, 'profile')
    foreach ($directory in @($scratch, $profile)) {
        $item = Get-Item -LiteralPath $directory -Force
        if (!$item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Refusing a replaced browser profile directory'
        }
    }
    $profileArgument = '--user-data-dir=' + $profile
    foreach ($argument in $arguments) {
        if ($argument -ceq '--user-data-dir' -or
            ($argument.StartsWith('--user-data-dir=', [StringComparison]::Ordinal) -and $argument -cne $profileArgument)) {
            throw 'Browser user-data directory is outside the leased profile leaf'
        }
    }
    $env:TEMP = $scratch
    $env:TMP = $scratch
    [BrowserProfileJob]::Run([string[]]$arguments, $Id, $scratch, $false)
} finally { $lease.Dispose() }
