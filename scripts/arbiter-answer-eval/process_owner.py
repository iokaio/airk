# SPDX-License-Identifier: Apache-2.0
"""Own a bounded private evaluation process and its descendants."""
import ctypes
import importlib.util
import os
from pathlib import Path
import re
import signal
import stat
import subprocess
import sys
import time

MAX_LOG = 64 * 1024 * 1024


def load_script(name):
    spec = importlib.util.spec_from_file_location("evaluation_observer", Path(__file__).resolve().parents[1] / name)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def plain(path, regular=False):
    """Reject aliases in every existing path component, including Windows reparse points."""
    path = Path(os.path.abspath(path))
    for part in (path, *path.parents):
        try:
            metadata = part.lstat()
        except FileNotFoundError:
            continue
        if stat.S_ISLNK(metadata.st_mode) or getattr(metadata, "st_file_attributes", 0) & 0x400:
            raise ValueError("Linked evaluation path: " + str(part))
    if regular:
        metadata = path.lstat()
        if not stat.S_ISREG(metadata.st_mode) or metadata.st_nlink != 1:
            raise ValueError("Evaluation input must be a regular unaliased file: " + str(path))
    return path


def run_evaluation_fixture(argv, cwd, log, timeout, environment=None):
    """Explicit private evaluation observer, declared before trial scores.

    Only the observer duration changes (finite positive, at most 21600s).
    The caller records the scientific phase and independent native fixture
    deadline before launch; this never extends model/read/resource budgets.
    Suspended launch, descendant ownership, logging and cleanup are identical.
    """
    return _run_owned(argv, cwd, log, timeout, environment, 21600)


def _run_owned(argv, cwd, log, timeout, environment, maximum_timeout):
    """Own all descendants through the bounded settlement check."""
    argv = [str(value) for value in argv]
    if (not argv or any("\0" in value for value in argv)
            or type(timeout) not in (int, float) or not 0 < timeout <= maximum_timeout):
        raise ValueError("Invalid owned command/finite positive observer deadline")
    log = plain(log)
    log.parent.mkdir(parents=True, exist_ok=True)
    started = time.monotonic()
    with log.open("xb") as output:
        if os.name == "nt":
            result = run_windows_owned(argv, cwd, output, timeout, environment)
        else:
            result = run_unix_owned(argv, cwd, output, timeout, environment)
    result.update({"argv": argv, "log": str(log), "elapsed_seconds": round(time.monotonic() - started, 3)})
    return result


def darwin_group_members(group):
    """Bounded exact-group observation while our unreaped leader pins its ID.

    Public SDK proc_bsdinfo ABI (136 bytes), PROC_PGRP_ONLY=2,
    PROC_PIDTBSDINFO=3. A failed observation never means an empty group.
    """
    class BsdInfo(ctypes.Structure):
        _fields_ = [(name, ctypes.c_uint32) for name in
                    ("flags", "status", "xstatus", "pid", "ppid", "uid", "gid", "ruid", "rgid", "svuid", "svgid", "rfu1")] + [
                    ("comm", ctypes.c_char * 16), ("name", ctypes.c_char * 32)] + [
                    (name, ctypes.c_uint32) for name in ("nfiles", "pgid", "pjobc", "e_tdev", "e_tpgid")] + [
                    ("nice", ctypes.c_int32), ("start_sec", ctypes.c_uint64), ("start_usec", ctypes.c_uint64)]
    if ctypes.sizeof(BsdInfo) != 136:
        raise ValueError("Unsupported Darwin proc_bsdinfo ABI")
    api = ctypes.CDLL("/usr/lib/libproc.dylib", use_errno=True)
    api.proc_listpids.argtypes = [ctypes.c_uint32, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_int]
    api.proc_listpids.restype = ctypes.c_int
    api.proc_pidinfo.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.c_uint64, ctypes.c_void_p, ctypes.c_int]
    api.proc_pidinfo.restype = ctypes.c_int
    buffer = (ctypes.c_int * 1024)()
    ctypes.set_errno(0)
    count = api.proc_listpids(2, group, buffer, ctypes.sizeof(buffer))
    if count < 0 or (count == 0 and ctypes.get_errno()) or count >= ctypes.sizeof(buffer) or count % ctypes.sizeof(ctypes.c_int):
        raise ValueError("Darwin owned group observation denied/truncated")
    rows = []
    missing = []
    deadline = time.monotonic() + 2
    for pid in sorted(set(buffer[:count // ctypes.sizeof(ctypes.c_int)]) - {0}):
        if time.monotonic() >= deadline:
            raise ValueError("Darwin owned group observation deadline exceeded")
        info = BsdInfo()
        observed = api.proc_pidinfo(pid, 3, 0, ctypes.byref(info), ctypes.sizeof(info))
        if observed != ctypes.sizeof(info):
            try:
                os.kill(pid, 0)
            except ProcessLookupError:
                continue  # Exited between bounded census and detail read.
            # Darwin's public libproc detail API excludes zombies although its
            # group enumeration includes them. Ask the OS ps utility for this
            # one exact PID; accept ONLY an explicit same-user/group zombie.
            # This is observation, never a signal or a generic EPERM waiver.
            missing.append(pid)
            continue
        if info.pid != pid or info.pgid != group or info.uid != os.getuid() or not 1 <= info.status <= 6:
            raise ValueError("Darwin owned group identity/status changed")
        rows.append({"pid": pid, "pgid": group, "uid": info.uid, "status": info.status,
                     "start_sec": info.start_sec, "start_usec": info.start_usec})
    if missing:
        rows.extend(darwin_zombie_members(missing, group, deadline))
    return rows


def darwin_zombie_members(pids, group, deadline):
    remaining = deadline - time.monotonic()
    if not 0 < remaining <= 2 or len(pids) > 1024 or len(set(pids)) != len(pids):
        raise ValueError("Darwin owned zombie observation budget exceeded")
    result = subprocess.run(["/bin/ps", "-ww", "-p", ",".join(str(pid) for pid in pids),
                             "-o", "pid=", "-o", "pgid=", "-o", "uid=", "-o", "stat="],
                            stdin=subprocess.DEVNULL, capture_output=True, timeout=remaining,
                            env={**os.environ, "LC_ALL": "C"})
    if result.returncode != 0 or len(result.stdout) > 64 * 1024 or len(result.stderr) > 4096:
        raise ValueError("Darwin owned zombie observation unavailable")
    rows = []
    seen = set()
    for line in result.stdout.decode("ascii", errors="strict").splitlines():
        values = line.split()
        if (len(values) != 4 or not values[0].isdigit() or int(values[0]) not in pids or values[0] in seen
                or values[1:3] != [str(group), str(os.getuid())]
                # Darwin ps(1) places scheduling and terminal flags after the state.
                or not re.fullmatch(r"Z[+<>AELNSsVWX]*", values[3])):
            raise ValueError("Darwin owned zombie identity/status changed")
        seen.add(values[0])
        rows.append({"pid": int(values[0]), "pgid": group, "uid": os.getuid(), "status": 5, "observation": "os_ps_exact_zombie"})
    if seen != {str(pid) for pid in pids}:
        raise ValueError("Darwin owned zombie observation incomplete")
    return rows


def run_unix_owned(argv, cwd, output, timeout, environment):
    if all(hasattr(os, name) for name in ("waitid", "P_PID", "WNOWAIT", "WEXITED", "WNOHANG")):
        observe = lambda pid: os.waitid(os.P_PID,pid,os.WEXITED | os.WNOHANG | os.WNOWAIT)
        observation_backend = "python-os-waitid-wnowait"
    elif sys.platform == "darwin":
        observe = load_script("darwin-waitid.py").observer()
        observation_backend = "darwin64-libc-waitid-wnowait"
    else:
        raise ValueError("This Unix host cannot retain owned child identity through descendant cleanup")
    process = subprocess.Popen(argv, cwd=cwd, env=environment, stdin=subprocess.DEVNULL,
                               stdout=output, stderr=subprocess.STDOUT, start_new_session=True)
    end = time.monotonic() + timeout
    timed_out = oversized = forced = False
    observed = None
    cleanup_errors = []
    censuses = []
    return_code = None
    try:
        while True:
            # WNOWAIT holds the leader's actual OS identity until group cleanup;
            # its numerical group ID cannot be recycled for an unrelated job.
            observed = observe(process.pid)
            oversized = os.fstat(output.fileno()).st_size > MAX_LOG
            timed_out = time.monotonic() >= end
            if observed is not None or timed_out or oversized:
                break
            time.sleep(0.05)
    except (OSError, ValueError) as error:
        cleanup_errors.append({"stage": "leader_observation", "error": str(error)})
    finally:
        # A group signal addresses only this unreaped session leader and its
        # descendants. No process names, ambient PIDs or global tree sweeps.
        for signal_value, delay in ((signal.SIGTERM, 0.25), (signal.SIGKILL, 0)):
            try:
                if sys.platform == "darwin":
                    members = darwin_group_members(process.pid)
                    censuses.append(members)
                    if not any(row["status"] != 5 for row in members):
                        # Darwin returns EPERM for signaling a zombie-only
                        # group. A complete native census proves no signal is
                        # necessary; generic EPERM never establishes this.
                        break
                os.killpg(process.pid, signal_value)
                forced = True
            except ProcessLookupError:
                break
            except (OSError, ValueError) as error:
                cleanup_errors.append({"stage": "group_cleanup", "error": str(error)})
                break
            if delay:
                time.sleep(delay)
        try:
            return_code = process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            cleanup_errors.append({"stage": "leader_wait", "error": "owned leader did not exit"})
    # Never signal the numerical group again after reaping its leader. A
    # read-only existence probe can conservatively refuse a reused group ID,
    # but cannot authorize killing an unrelated process.
    settled = False
    if return_code is not None:
        cleanup_end = time.monotonic() + 5
        while True:
            try:
                os.killpg(process.pid, 0)
            except ProcessLookupError:
                settled = True
                break
            except OSError as error:
                cleanup_errors.append({"stage": "post_reap_readonly_probe", "error": str(error)})
                break
            if time.monotonic() >= cleanup_end:
                cleanup_errors.append({"stage": "post_reap_readonly_probe", "error": "owned group not absent"})
                break
            time.sleep(0.05)
    return {"exit_code": return_code, "timed_out": timed_out, "log_oversized": oversized,
            "leader_observation_backend": observation_backend,
            "owned_descendants_settled": settled and not cleanup_errors, "owned_group_signaled": forced,
            "owned_leader_pid": process.pid, "observed_exit": None if observed is None else
            {"pid": observed.si_pid, "code": observed.si_code, "status": observed.si_status},
            "darwin_group_censuses": censuses, "cleanup_errors": cleanup_errors}


def run_windows_owned(argv, cwd, output, timeout, environment):
    """Drain actual owned members within one five-second cleanup deadline.

    Leader exit alone is not job settlement. Retain native member handles for
    event waits, then require fresh empty PID and accounting observations. A
    forced or unobserved cleanup remains a failed qualification; emergency
    finally cleanup never upgrades that result.
    """
    from ctypes import wintypes as w
    import msvcrt

    class Startup(ctypes.Structure):
        _fields_ = [("cb", w.DWORD), ("reserved", w.LPWSTR), ("desktop", w.LPWSTR),
                    ("title", w.LPWSTR), ("x", w.DWORD), ("y", w.DWORD), ("xsize", w.DWORD),
                    ("ysize", w.DWORD), ("xchars", w.DWORD), ("ychars", w.DWORD),
                    ("fill", w.DWORD), ("flags", w.DWORD), ("show", w.WORD), ("reserved2", w.WORD),
                    ("reserved_bytes", ctypes.c_void_p), ("stdin", w.HANDLE), ("stdout", w.HANDLE), ("stderr", w.HANDLE)]
    class ExtendedStartup(ctypes.Structure):
        _fields_ = [("startup", Startup), ("attributes", ctypes.c_void_p)]
    class ProcessInfo(ctypes.Structure):
        _fields_ = [("process", w.HANDLE), ("thread", w.HANDLE), ("pid", w.DWORD), ("tid", w.DWORD)]
    class Limits(ctypes.Structure):
        _fields_ = [("process_time", ctypes.c_longlong), ("job_time", ctypes.c_longlong),
                    ("flags", w.DWORD), ("min_working", ctypes.c_size_t), ("max_working", ctypes.c_size_t),
                    ("active_limit", w.DWORD), ("affinity", ctypes.c_size_t), ("priority", w.DWORD), ("scheduling", w.DWORD)]
    class IO(ctypes.Structure):
        _fields_ = [(name, ctypes.c_ulonglong) for name in ("read_ops", "write_ops", "other_ops", "read_bytes", "write_bytes", "other_bytes")]
    class ExtendedLimits(ctypes.Structure):
        _fields_ = [("basic", Limits), ("io", IO), ("process_memory", ctypes.c_size_t), ("job_memory", ctypes.c_size_t),
                    ("peak_process", ctypes.c_size_t), ("peak_job", ctypes.c_size_t)]
    class JobAccounting(ctypes.Structure):
        _fields_ = [(name, ctypes.c_longlong) for name in ("user", "kernel", "period_user", "period_kernel")] + [(name, w.DWORD) for name in ("faults", "total", "active", "terminated")]

    api = ctypes.WinDLL("kernel32", use_last_error=True)
    signatures = {
        "CreateJobObjectW": ([ctypes.c_void_p, w.LPCWSTR], w.HANDLE),
        "SetInformationJobObject": ([w.HANDLE, ctypes.c_int, ctypes.c_void_p, w.DWORD], w.BOOL),
        "AssignProcessToJobObject": ([w.HANDLE, w.HANDLE], w.BOOL),
        "QueryInformationJobObject": ([w.HANDLE, ctypes.c_int, ctypes.c_void_p, w.DWORD, ctypes.c_void_p], w.BOOL),
        "TerminateJobObject": ([w.HANDLE, w.UINT], w.BOOL),
        "TerminateProcess": ([w.HANDLE, w.UINT], w.BOOL),
        "CloseHandle": ([w.HANDLE], w.BOOL),
        "CreateProcessW": ([w.LPCWSTR, w.LPWSTR, ctypes.c_void_p, ctypes.c_void_p, w.BOOL, w.DWORD, ctypes.c_void_p, w.LPCWSTR, ctypes.c_void_p, ctypes.c_void_p], w.BOOL),
        "WaitForSingleObject": ([w.HANDLE, w.DWORD], w.DWORD),
        "GetExitCodeProcess": ([w.HANDLE, ctypes.POINTER(w.DWORD)], w.BOOL),
        "OpenProcess": ([w.DWORD, w.BOOL, w.DWORD], w.HANDLE),
        "QueryFullProcessImageNameW": ([w.HANDLE, w.DWORD, w.LPWSTR, ctypes.POINTER(w.DWORD)], w.BOOL),
        "IsProcessInJob": ([w.HANDLE, w.HANDLE, ctypes.POINTER(w.BOOL)], w.BOOL),
        "ResumeThread": ([w.HANDLE], w.DWORD),
        "InitializeProcThreadAttributeList": ([ctypes.c_void_p, w.DWORD, w.DWORD, ctypes.POINTER(ctypes.c_size_t)], w.BOOL),
        "UpdateProcThreadAttribute": ([ctypes.c_void_p, w.DWORD, ctypes.c_size_t, ctypes.c_void_p, ctypes.c_size_t, ctypes.c_void_p, ctypes.c_void_p], w.BOOL),
        "DeleteProcThreadAttributeList": ([ctypes.c_void_p], None),
    }
    for name, (arguments, result) in signatures.items():
        getattr(api, name).argtypes = arguments
        getattr(api, name).restype = result
    def checked(value):
        if not value:
            raise ctypes.WinError(ctypes.get_last_error())
        return value
    job = checked(api.CreateJobObjectW(None, None))
    info = ProcessInfo()
    assigned = resumed = False
    attributes_initialized = False
    emergency_members = []
    observed_members = {}
    try:
        limits = ExtendedLimits()
        limits.basic.flags = 0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        checked(api.SetInformationJobObject(job, 9, ctypes.byref(limits), ctypes.sizeof(limits)))
        # Inherit exactly the output and null-input handles, not the runner's
        # account/token/pipe handles. Parent is never assigned to this job.
        with open(os.devnull, "rb") as input_file:
            handles = (w.HANDLE * 2)(msvcrt.get_osfhandle(input_file.fileno()), msvcrt.get_osfhandle(output.fileno()))
            for handle in handles:
                os.set_handle_inheritable(handle, True)
            size = ctypes.c_size_t()
            api.InitializeProcThreadAttributeList(None, 1, 0, ctypes.byref(size))
            buffer = ctypes.create_string_buffer(size.value)
            checked(api.InitializeProcThreadAttributeList(buffer, 1, 0, ctypes.byref(size)))
            attributes_initialized = True
            checked(api.UpdateProcThreadAttribute(buffer, 0, 0x20002, handles, ctypes.sizeof(handles), None, None))
            startup = ExtendedStartup()
            startup.startup.cb = ctypes.sizeof(startup)
            startup.startup.flags = 0x100  # STARTF_USESTDHANDLES
            startup.startup.stdin, startup.startup.stdout = handles[0], handles[1]
            startup.startup.stderr = handles[1]
            startup.attributes = ctypes.cast(buffer, ctypes.c_void_p)
            environment_block = None
            if environment is not None:
                environment_block = ctypes.create_unicode_buffer("\0".join(key + "=" + value for key, value in sorted(environment.items(), key=lambda row: row[0].upper())) + "\0\0")
            command = ctypes.create_unicode_buffer(subprocess.list2cmdline(argv))
            try:
                checked(api.CreateProcessW(None, command, None, None, True,
                        0x4 | 0x8000000 | 0x80000 | 0x400, environment_block, str(cwd), ctypes.byref(startup), ctypes.byref(info)))
            finally:
                for handle in handles:
                    os.set_handle_inheritable(handle, False)
            # The child is suspended: it cannot spawn an unowned descendant in
            # the interval between creation and native job assignment.
            checked(api.AssignProcessToJobObject(job, info.process))
            assigned = True
            if api.ResumeThread(info.thread) == 0xFFFFFFFF:
                raise ctypes.WinError(ctypes.get_last_error())
            resumed = True
        end = time.monotonic() + timeout
        timed_out = oversized = False
        while True:
            waited = api.WaitForSingleObject(info.process, 50)
            if waited not in (0, 258):
                raise ctypes.WinError(ctypes.get_last_error())
            oversized = os.fstat(output.fileno()).st_size > MAX_LOG
            timed_out = time.monotonic() >= end
            if waited == 0 or timed_out or oversized:
                break
        code = w.DWORD()
        checked(api.GetExitCodeProcess(info.process, ctypes.byref(code)))
        # A signaled leader can leave a console host finishing natural shutdown.
        # Observe every actual job member under the same five-second deadline.
        cleanup_end = time.monotonic() + 5
        accounting = JobAccounting()

        def job_members(deadline=None):
            deadline = cleanup_end if deadline is None else deadline
            capacity = 16
            while True:
                class Members(ctypes.Structure):
                    _fields_ = [("assigned", w.DWORD), ("listed", w.DWORD),
                                ("pids", ctypes.c_size_t * capacity)]
                members = Members()
                observed = api.QueryInformationJobObject(job, 3, ctypes.byref(members), ctypes.sizeof(members), None)
                if observed:
                    if members.listed > capacity:
                        raise ValueError("Owned job PID census was truncated")
                    return [int(members.pids[index]) for index in range(members.listed)]
                if ctypes.get_last_error() != 234:  # ERROR_MORE_DATA: grow, never truncate.
                    raise ctypes.WinError(ctypes.get_last_error())
                if time.monotonic() >= deadline:
                    raise ValueError("Owned job PID census exceeded cleanup deadline")
                capacity = max(capacity * 2, int(members.assigned))

        def observe_job():
            members = job_members()
            checked(api.QueryInformationJobObject(job, 1, ctypes.byref(accounting), ctypes.sizeof(accounting), None))
            return members, int(accounting.active)

        def retain_owned_members(members):
            retained = []
            try:
                for pid in members:
                    handle = api.OpenProcess(0x100000 | 0x1000, False, pid)
                    if not handle:
                        if ctypes.get_last_error() == 87:
                            continue  # Exited before open; recensus the job.
                        raise ctypes.WinError(ctypes.get_last_error())
                    belongs = w.BOOL()
                    try:
                        checked(api.IsProcessInJob(handle, job, ctypes.byref(belongs)))
                    except BaseException:
                        api.CloseHandle(handle)
                        raise
                    if belongs.value:
                        retained.append(handle)
                        # Diagnostic only; retain ownership BEFORE allocations
                        # and never let image observation replace cleanup proof.
                        if pid not in observed_members and len(observed_members) < 128:
                            try:
                                image = ctypes.create_unicode_buffer(32768)
                                image_size = w.DWORD(len(image))
                                image_ok = api.QueryFullProcessImageNameW(handle, 0, image, ctypes.byref(image_size))
                                observed_members[pid] = {
                                    "pid": pid, "image": image.value[:1024] if image_ok else None,
                                    "image_truncated": bool(image_ok and image_size.value > 1024),
                                    "image_error": 0 if image_ok else ctypes.get_last_error(),
                                    "cleanup_remaining_seconds": round(max(0, cleanup_end - time.monotonic()), 6)}
                            except Exception as observation_error:
                                observed_members[pid] = {"pid": pid, "image": None,
                                    "image_truncated": False, "image_error": None,
                                    "observer_error": type(observation_error).__name__}
                    else:
                        api.CloseHandle(handle)  # A reused foreign PID is never waited on.
                return retained
            except BaseException:
                for handle in retained:
                    api.CloseHandle(handle)
                raise

        forced = timed_out or oversized
        if forced:
            checked(api.TerminateJobObject(job, 77))
        while True:
            members, active = observe_job()
            if not members and active == 0:
                settled = True
                break
            if time.monotonic() >= cleanup_end:
                if not forced:
                    # Retain actual handles BEFORE forcing: immediate accounting
                    # can disappear before inherited log handles finish closing.
                    emergency_members.extend(retain_owned_members(members))
                    checked(api.TerminateJobObject(job, 77))
                    forced = True
                # No fresh grace period after forcing. An immediate fresh proof
                # can establish settlement; otherwise retain an explicit refusal.
                members, active = observe_job()
                settled = not members and active == 0
                break
            handles = retain_owned_members(members)
            try:
                for handle in handles:
                    remaining = cleanup_end - time.monotonic()
                    if remaining <= 0:
                        break
                    milliseconds = max(1, int(remaining * 1000))
                    observed = api.WaitForSingleObject(handle, milliseconds)
                    if observed not in (0, 258):
                        raise ctypes.WinError(ctypes.get_last_error())
                    if observed == 258:
                        break
            finally:
                for handle in handles:
                    api.CloseHandle(handle)
        checked(api.GetExitCodeProcess(info.process, ctypes.byref(code)))
        result = {"exit_code": int(code.value), "timed_out": timed_out, "log_oversized": oversized,
                  "owned_descendants_settled": settled, "owned_job_forced_termination": forced,
                  "owned_job_observed_member_images": list(observed_members.values()),
                  "owned_job_final_active_processes": active, "owned_job_final_member_pids": members,
                  "parent_assigned_to_job": False, "child_assigned_before_resume": True}
        if not settled:
            result["cleanup_refusal"] = "Owned job did not settle within the original five-second cleanup deadline"
        return result
    finally:
        # Emergency cleanup has its original single five-second deadline, shared
        # by ALL retained handles. It never upgrades the qualification result.
        emergency_end = time.monotonic() + 5
        try:
            if info.process:
                if assigned:
                    if "retain_owned_members" in locals():
                        emergency_members.extend(retain_owned_members(job_members(emergency_end)))
                    api.TerminateJobObject(job, 77)
                elif not resumed:
                    api.TerminateProcess(info.process, 77)
                for handle in (info.process, *emergency_members):
                    remaining = max(0, emergency_end - time.monotonic())
                    observed = api.WaitForSingleObject(handle, int(remaining * 1000))
                    if observed != 0:
                        raise ValueError("Emergency owned process exit was not observed; retain all evidence")
        finally:
            if attributes_initialized:
                api.DeleteProcThreadAttributeList(buffer)
            for handle in (*emergency_members, info.thread, info.process, job):
                if handle:
                    api.CloseHandle(handle)


def successful(result):
    return (result["exit_code"] == 0 and not result["timed_out"] and not result["log_oversized"]
            and result["owned_descendants_settled"]
            and not result.get("owned_job_forced_termination", False)
            and "cleanup_refusal" not in result)
