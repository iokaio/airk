# SPDX-License-Identifier: Apache-2.0
"""Small Windows job owner for the disposable CLI probe."""
import ctypes as c
import time
from ctypes import wintypes as w


kernel = c.WinDLL("kernel32", use_last_error=True)


def api(name, result, *arguments):
    function = getattr(kernel, name)
    function.restype = result
    function.argtypes = arguments
    return function


create = api("CreateJobObjectW", w.HANDLE, c.c_void_p, w.LPCWSTR)
set_info = api("SetInformationJobObject", w.BOOL, w.HANDLE, c.c_int, c.c_void_p, w.DWORD)
query = api("QueryInformationJobObject", w.BOOL, w.HANDLE, c.c_int, c.c_void_p, w.DWORD,
            c.POINTER(w.DWORD))
assign = api("AssignProcessToJobObject", w.BOOL, w.HANDLE, w.HANDLE)
open_process = api("OpenProcess", w.HANDLE, w.DWORD, w.BOOL, w.DWORD)
wait = api("WaitForSingleObject", w.DWORD, w.HANDLE, w.DWORD)
close = api("CloseHandle", w.BOOL, w.HANDLE)


class BasicLimits(c.Structure):
    _fields_ = [
        ("process_time", c.c_int64), ("job_time", c.c_int64), ("flags", w.DWORD),
        ("min_working_set", c.c_size_t), ("max_working_set", c.c_size_t),
        ("active_process_limit", w.DWORD), ("affinity", c.c_size_t),
        ("priority", w.DWORD), ("scheduling", w.DWORD),
    ]


class ExtendedLimits(c.Structure):
    _fields_ = [
        ("basic", BasicLimits), ("io", c.c_uint64 * 6),
        ("memory", c.c_size_t * 4),
    ]


class Members(c.Structure):
    _fields_ = [
        ("assigned", w.DWORD), ("listed", w.DWORD), ("pids", c.c_size_t * 64),
    ]


def checked(result):
    if not result:
        raise c.WinError(c.get_last_error())
    return result


class Job:
    def __init__(self):
        self.handle = checked(create(None, None))
        limits = ExtendedLimits()
        limits.basic.flags = 0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        try:
            checked(set_info(self.handle, 9, c.byref(limits), c.sizeof(limits)))
        except BaseException:
            self.close()
            raise

    def attach(self, pid):
        # PROCESS_SET_QUOTA | PROCESS_TERMINATE
        process = checked(open_process(0x0101, False, pid))
        try:
            checked(assign(self.handle, process))
        finally:
            checked(close(process))

    def members(self):
        members = Members()
        checked(query(self.handle, 3, c.byref(members), c.sizeof(members), None))
        if members.assigned != members.listed:
            raise RuntimeError("Job membership snapshot was incomplete")
        return list(members.pids[:members.listed])

    def close(self):
        if self.handle is not None:
            checked(close(self.handle))
            self.handle = None

    def close_and_observe(self, timeout):
        handles = {}
        try:
            for pid in self.members():
                try:
                    handles[pid] = checked(open_process(0x100000, False, pid))
                except OSError as error:
                    if error.winerror != 87 or pid in self.members():
                        raise
            self.close()
            deadline = time.monotonic() + timeout
            exited = {}
            for pid, handle in handles.items():
                status = wait(handle, max(0, int((deadline - time.monotonic()) * 1000)))
                if status not in (0, 258):
                    raise c.WinError(c.get_last_error())
                exited[str(pid)] = status == 0
            return exited
        finally:
            self.close()
            for handle in handles.values():
                checked(close(handle))