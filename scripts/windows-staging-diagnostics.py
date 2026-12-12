# SPDX-License-Identifier: Apache-2.0
"""Read-only Windows evidence for a runtime directory that could not be published."""
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import subprocess


class IoStatus(ctypes.Structure):
    _fields_ = [("status", ctypes.c_void_p), ("information", ctypes.c_size_t)]


class FileUsers(ctypes.Structure):
    _fields_ = [("count", wintypes.DWORD), ("pids", ctypes.c_size_t * 256)]


kernel = ctypes.WinDLL("kernel32", use_last_error=True)
open_file = kernel.CreateFileW
open_file.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p,
                      wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
open_file.restype = wintypes.HANDLE
kernel.CloseHandle.argtypes = [wintypes.HANDLE]
query_file = ctypes.WinDLL("ntdll").NtQueryInformationFile
query_file.argtypes = [wintypes.HANDLE, ctypes.POINTER(IoStatus), ctypes.c_void_p,
                       wintypes.DWORD, wintypes.DWORD]
query_file.restype = wintypes.LONG


def file_users(path):
    # FILE_READ_ATTRIBUTES, share read/write/delete, OPEN_EXISTING,
    # FILE_FLAG_BACKUP_SEMANTICS (also admits directories).
    handle = open_file(str(path), 0x80, 7, None, 3, 0x02000000, None)
    if handle == ctypes.c_void_p(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        users = FileUsers()
        status = query_file(handle, ctypes.byref(IoStatus()), ctypes.byref(users),
                            ctypes.sizeof(users), 47)  # FileProcessIdsUsingFileInformation
        if status or users.count > len(users.pids):
            raise OSError(f"File user query failed or overflowed (NTSTATUS {status:#x})")
        return list(users.pids[:users.count])
    finally:
        kernel.CloseHandle(handle)


def snapshot(staging, destination, *, images_only=False):
    entries = staging.rglob("*.exe" if images_only else "*")
    paths = [staging, *entries]
    files_by_pid, unavailable = {}, {}
    for path in paths:
        relative = str(path.relative_to(staging))
        try:
            for pid in file_users(path):
                files_by_pid.setdefault(pid, []).append(relative)
        except OSError as error:
            unavailable[relative] = str(error)

    result = {"staging": str(staging), "destination_exists": os.path.lexists(destination),
              "paths": len(paths), "file_users": files_by_pid, "unavailable": unavailable}
    # CIM can report a staged image even after its loader closes the executable
    # file handle. Emit process details only for the relevant PIDs.
    command = (
        "[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); "
        "$p = Get-CimInstance Win32_Process -ErrorAction Stop "
        "-Property ProcessId,ParentProcessId,Name,ExecutablePath,CommandLine; "
        "ConvertTo-Json -Compress -InputObject @($p | Where-Object ProcessId -ne $PID | "
        "Select-Object ProcessId,ParentProcessId,Name,ExecutablePath,CommandLine)"
    )
    try:
        output = subprocess.check_output(["powershell.exe", "-NoProfile", "-NonInteractive",
                                          "-Command", command], encoding="utf-8", timeout=10)
        rows = json.loads(output)
        descendants = {os.getpid()}
        while True:
            children = {row["ProcessId"] for row in rows if row["ParentProcessId"] in descendants}
            if children <= descendants:
                break
            descendants.update(children)
        names = {row["ProcessId"]: row["Name"] for row in rows}
        result["processes"] = [{**row, "ParentName": names.get(row["ParentProcessId"])}
                               for row in rows if row["ProcessId"] in files_by_pid
                               or (row["Name"] or "").lower() == "vctip.exe"
                               or (row["ProcessId"] in descendants and row["ProcessId"] != os.getpid())
                               or (row["ExecutablePath"] and Path(row["ExecutablePath"]).is_relative_to(staging))]
    except (OSError, subprocess.SubprocessError, ValueError) as error:
        result["process_query_error"] = str(error)
    if images_only:
        # Release logs must not expose command-line credentials.
        for row in result.get("processes", []):
            row.pop("CommandLine", None)
    return result


if __name__ == "__main__":
    import sys

    for argument in sys.argv[1:]:
        root = Path(argument).resolve()
        if root.is_dir():
            print(json.dumps(snapshot(root, root, images_only=True)))
