# SPDX-License-Identifier: Apache-2.0
"""Same-human output and Job custody for native CUDA provider tooling."""
import ctypes
import importlib.util
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import time

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
SID = 'S-1-5-21-3678370870-3858642417-826968105-1002'
ANCHOR = Path('C:/Users/tdotn/AppData/Local/airk-final-exec-20261116T052942Z')


def require(ok, message):
    if not ok:
        raise ValueError(message)


def base():
    path = ROOT / 'scripts/cuda-native-execution.py'
    spec = importlib.util.spec_from_file_location('component_existing_nn0', path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def finite(value, low=0, high=math.inf):
    return type(value) in (int, float) and math.isfinite(value) and low <= value <= high


def audit_timeout(deadline):
    remaining = 10.0 if deadline is None else min(10.0, deadline - time.monotonic())
    require(finite(remaining, 0, 10) and remaining > 0, 'original output audit deadline expired')
    return remaining


def guard_many(plan, paths, created=False, *, deadline=None, collect_errors=False):
    """One same-user process; fresh token/ancestry/ACL checks for every path."""
    paths = [Path(path) for path in paths]
    require(0 < len(paths) <= 16380 and len(set(paths)) == len(paths), 'invalid output audit path roster')
    b = base()
    b.pinned(plan['checked_guard'])
    b.pinned(plan['powershell'])
    entries = [{'path': str(path), 'root': str(ROOT if path.is_relative_to(ROOT) else ANCHOR),
                'created': created} for path in paths]
    budget = audit_timeout(deadline)
    code = ("$ErrorActionPreference='Stop'; $v=[Console]::In.ReadToEnd()|ConvertFrom-Json; . $v.guard; "
            'Assert-AirkOutputBatch -Entries @($v.entries) -ExpectedSid $v.sid -BudgetSeconds $v.budget '
            '| ConvertTo-Json -Depth 5 -Compress')
    payload = json.dumps({'guard': plan['checked_guard']['path'], 'sid': SID, 'entries': entries, 'budget': budget})
    require(len(payload.encode('utf-8')) <= 4 << 20, 'output audit request oversized')
    result = subprocess.run([plan['powershell']['path'], '-NoLogo', '-NoProfile', '-NonInteractive', '-Command', code],
                            input=payload, text=True, check=True, timeout=budget, capture_output=True)
    require(len(result.stdout.encode('utf-8')) <= 4 << 20, 'output audit reply oversized')
    value = json.loads(result.stdout)
    require(value.get('schema') == 'airk.human-output-audit/1' and type(value.get('expired')) is bool
            and finite(value.get('elapsed_seconds'), 0) and isinstance(value.get('results'), list)
            and len(value['results']) == len(paths), 'output audit reply differs')
    errors = {}
    late = value['expired'] or value['elapsed_seconds'] >= budget or (deadline is not None and time.monotonic() >= deadline)
    for index, (path, row) in enumerate(zip(paths, value['results'])):
        require(type(row.get('index')) is int and row['index'] == index and type(row.get('passed')) is bool
                and ((row['passed'] and row.get('error') is None)
                     or (not row['passed'] and isinstance(row.get('error'), str) and row['error'])),
                'output audit path result differs')
        error = row['error']
        if late:
            error = 'original output audit deadline expired' + (': ' + error if error else '')
        errors[str(path)] = error
    if not collect_errors:
        require(not any(errors.values()), 'output custody audit refused: ' + json.dumps(errors))
    return errors


def guard(plan, path=None, created=False, *, deadline=None):
    if path is not None:
        return guard_many(plan, [path], created, deadline=deadline)
    b = base()
    b.pinned(plan['checked_guard'])
    b.pinned(plan['powershell'])
    code = ("$ErrorActionPreference='Stop'; $v=[Console]::In.ReadToEnd()|ConvertFrom-Json; . $v.guard; "
            'Assert-AirkHumanExecution -ExpectedSid $v.sid | Out-Null')
    payload = {'guard': plan['checked_guard']['path'], 'sid': SID}
    subprocess.run([plan['powershell']['path'], '-NoLogo', '-NoProfile', '-NonInteractive', '-Command', code],
                   input=json.dumps(payload), text=True, check=True, timeout=audit_timeout(deadline), capture_output=True)
    audit_timeout(deadline)


def mkdir(plan, path, *, deadline=None):
    guard(plan, path, deadline=deadline)
    Path(path).mkdir()
    guard(plan, path, True, deadline=deadline)


def mkdir_siblings(plan, paths, *, deadline):
    guard_many(plan, paths, deadline=deadline)
    for path in paths:
        Path(path).mkdir()
    guard_many(plan, paths, True, deadline=deadline)


def write_new(plan, path, value):
    # Plan preparation and final receipt retention only. Receipt retention is
    # explicitly outside finish's measured phase, still bounded to 10s per audit.
    guard(plan, path)
    with Path(path).open('x', encoding='utf-8', newline='\n') as stream:
        json.dump(value, stream, indent=2, allow_nan=False)
        stream.write('\n')
        stream.flush()
        os.fsync(stream.fileno())
    guard(plan, path, True)


def token_owner(process):
    from ctypes import wintypes as w
    api = ctypes.WinDLL('advapi32', use_last_error=True)
    kernel = ctypes.WinDLL('kernel32', use_last_error=True)
    api.OpenProcessToken.argtypes = [w.HANDLE, w.DWORD, ctypes.POINTER(w.HANDLE)]
    api.GetTokenInformation.argtypes = [w.HANDLE, ctypes.c_int, ctypes.c_void_p, w.DWORD, ctypes.POINTER(w.DWORD)]
    api.ConvertSidToStringSidW.argtypes = [ctypes.c_void_p, ctypes.POINTER(w.LPWSTR)]
    kernel.CloseHandle.argtypes = [w.HANDLE]
    kernel.LocalFree.argtypes = [ctypes.c_void_p]
    handle = w.HANDLE()
    if not api.OpenProcessToken(process, 8, ctypes.byref(handle)):
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        needed = w.DWORD()
        api.GetTokenInformation(handle, 4, None, 0, ctypes.byref(needed))  # TokenOwner
        require(0 < needed.value <= 65536, 'token owner size unavailable')
        storage = ctypes.create_string_buffer(needed.value)
        if not api.GetTokenInformation(handle, 4, storage, len(storage), ctypes.byref(needed)):
            raise ctypes.WinError(ctypes.get_last_error())
        pointer = ctypes.cast(storage, ctypes.POINTER(ctypes.c_void_p))[0]
        text = w.LPWSTR()
        if not api.ConvertSidToStringSidW(pointer, ctypes.byref(text)):
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            return text.value
        finally:
            kernel.LocalFree(ctypes.cast(text, ctypes.c_void_p))
    finally:
        kernel.CloseHandle(handle)


def configure_job(api, job):
    from ctypes import wintypes as w
    class Basic(ctypes.Structure):
        _fields_ = [('process_time', ctypes.c_longlong), ('job_time', ctypes.c_longlong), ('flags', w.DWORD),
                    ('minimum', ctypes.c_size_t), ('maximum', ctypes.c_size_t), ('active', w.DWORD),
                    ('affinity', ctypes.c_size_t), ('priority', w.DWORD), ('scheduling', w.DWORD)]
    class IO(ctypes.Structure):
        _fields_ = [(n, ctypes.c_ulonglong) for n in ['read_ops', 'write_ops', 'other_ops', 'read', 'write', 'other']]
    class Limits(ctypes.Structure):
        _fields_ = [('basic', Basic), ('io', IO), ('process', ctypes.c_size_t), ('job', ctypes.c_size_t),
                    ('peak_process', ctypes.c_size_t), ('peak_job', ctypes.c_size_t)]
    limits = Limits()
    def query():
        if not api.QueryInformationJobObject(job, 9, ctypes.byref(limits), ctypes.sizeof(limits), None):
            raise ctypes.WinError(ctypes.get_last_error())
    query()
    require(limits.process == limits.job == 16 << 30 and limits.basic.flags == 0x2308
            and limits.basic.active == 2, 'original suspended Job policy differs')
    limits.job = 24 << 30
    if not api.SetInformationJobObject(job, 9, ctypes.byref(limits), ctypes.sizeof(limits)):
        raise ctypes.WinError(ctypes.get_last_error())
    query()
    require(limits.process == 16 << 30 and limits.job == 24 << 30 and limits.basic.flags == 0x2308
            and limits.basic.active == 2, 'frozen component Job bounds readback differs')
    return {'process_bytes': limits.process, 'job_bytes': limits.job, 'flags': limits.basic.flags, 'active_limit': limits.basic.active}
