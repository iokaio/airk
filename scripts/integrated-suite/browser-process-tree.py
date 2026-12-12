# SPDX-License-Identifier: Apache-2.0
"""Write Windows process-tree snapshots until the browser runner closes stdin."""
import ctypes
from ctypes import wintypes as win
import json
import sys
from threading import Event, Thread


POLL_SECONDS = 0.025
TH32CS_SNAPPROCESS = 0x00000002
PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
ERROR_NO_MORE_FILES = 18
INVALID_HANDLE_VALUE = ctypes.c_void_p(-1).value


class ProcessEntry(ctypes.Structure):
    _fields_ = [
        ("dwSize", win.DWORD), ("cntUsage", win.DWORD), ("th32ProcessID", win.DWORD),
        ("th32DefaultHeapID", ctypes.c_size_t), ("th32ModuleID", win.DWORD),
        ("cntThreads", win.DWORD), ("th32ParentProcessID", win.DWORD),
        ("pcPriClassBase", win.LONG), ("dwFlags", win.DWORD), ("szExeFile", win.WCHAR * win.MAX_PATH),
    ]


kernel = ctypes.WinDLL("kernel32", use_last_error=True)


def bind(name, result, *args):
    function = getattr(kernel, name)
    function.restype = result
    function.argtypes = args
    return function


create_snapshot = bind("CreateToolhelp32Snapshot", win.HANDLE, win.DWORD, win.DWORD)
process_first = bind("Process32FirstW", win.BOOL, win.HANDLE, ctypes.POINTER(ProcessEntry))
process_next = bind("Process32NextW", win.BOOL, win.HANDLE, ctypes.POINTER(ProcessEntry))
open_process = bind("OpenProcess", win.HANDLE, win.DWORD, win.BOOL, win.DWORD)
filetime_pointer = ctypes.POINTER(win.FILETIME)
process_times = bind("GetProcessTimes", win.BOOL, win.HANDLE, *([filetime_pointer] * 4))
system_time = bind("GetSystemTimePreciseAsFileTime", None, filetime_pointer)
close_handle = bind("CloseHandle", win.BOOL, win.HANDLE)


def ticks(filetime):
    return (filetime.dwHighDateTime << 32) | filetime.dwLowDateTime


def creation_time(pid):
    handle = open_process(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
    if not handle:
        return None
    try:
        values = [win.FILETIME() for _ in range(4)]
        if process_times(handle, *(ctypes.byref(value) for value in values)):
            return ticks(values[0])
        return None
    finally:
        close_handle(handle)


def snapshot(root_pid):
    started = win.FILETIME()
    system_time(ctypes.byref(started))
    cutoff = ticks(started)
    handle = create_snapshot(TH32CS_SNAPPROCESS, 0)
    if handle == INVALID_HANDLE_VALUE:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        entry = ProcessEntry(dwSize=ctypes.sizeof(ProcessEntry))
        if not process_first(handle, ctypes.byref(entry)):
            raise ctypes.WinError(ctypes.get_last_error())
        children = {}
        root = None
        while True:
            row = (entry.th32ProcessID, entry.th32ParentProcessID, entry.szExeFile)
            if row[0] == root_pid:
                root = row
            children.setdefault(row[1], []).append(row)
            if not process_next(handle, ctypes.byref(entry)):
                error = ctypes.get_last_error()
                if error != ERROR_NO_MORE_FILES:
                    raise ctypes.WinError(error)
                break
    finally:
        close_handle(handle)

    root_birth = creation_time(root_pid) if root else None
    if root_birth is None or root_birth > cutoff:
        raise RuntimeError("The watched service process was absent from the process snapshot")
    tree = [(*root, root_birth)]
    seen = {root_pid}
    for pid, _, _, birth in tree:
        for child in children.get(pid, ()):
            if child[0] in seen:
                continue
            created = creation_time(child[0])
            # A recycled PID newer than the enumeration cannot prove ancestry.
            if created is not None and birth <= created <= cutoff:
                tree.append((*child, created))
                seen.add(child[0])
    return [{"pid": pid, "parent": parent, "image": image, "created": str(birth)}
            for pid, parent, image, birth in tree]


def main(root_pid):
    stopped = Event()

    def wait_for_close():
        sys.stdin.buffer.read(1)
        stopped.set()

    Thread(target=wait_for_close, daemon=True).start()
    print(json.dumps(snapshot(root_pid)), flush=True)
    while not stopped.wait(POLL_SECONDS):
        print(json.dumps(snapshot(root_pid)), flush=True)
    print(json.dumps(snapshot(root_pid)), flush=True)


if __name__ == "__main__":
    main(int(sys.argv[1]))
