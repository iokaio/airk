# SPDX-License-Identifier: Apache-2.0
"""Compare retained CLI reads and construct the disposable future-format registry."""

from contextlib import ExitStack, closing, contextmanager
from copy import deepcopy
import hashlib
import json
from itertools import islice
import os
from pathlib import Path
import re
import sqlite3
import stat
import struct
import sys

from importlib import import_module

reads = import_module("compare-reads")
census = import_module("recovery-census")
# `airk_core::index_catalog::REGISTRY_SCHEMA`, the only version this AIRK reads.
CURRENT_VERSION = 15
FUTURE_VERSION = 777077
REGISTRY = "service-1.4.sqlite3"
# The files of a stopped registry and the most that this tool holds of each in memory.
LIMITS = {REGISTRY: 64 << 20, REGISTRY + "-wal": 64 << 20, REGISTRY + "-shm": 1 << 20}
# The states whose `checked_unix_ms` is the time of the report itself. For
# `current` it is the completion time of the reconciliation, which kept data
# keeps (docs/architecture/service/service-freshness.md).
REPORT_TIMED = ("unknown", "changes_detected", "refreshing")


def set_report_times_aside(search):
    """A copy of one search without the time at which it reported each folder's freshness."""
    search = deepcopy(search)
    for place, folder in enumerate(search["data"].get("folders", [])):
        checked = folder.get("checked_unix_ms") if isinstance(folder, dict) else None
        # An unsigned 64-bit time that is set. Two equal invalid times prove no observation.
        if type(checked) is not int or not 0 < checked < 2**64:
            raise ValueError(f"A search has no valid time at /data/folders/{place}/checked_unix_ms.")
        if folder.get("state") in REPORT_TIMED:
            folder["checked_unix_ms"] = "<report time>"
    return search


def compare_controls(path):
    """The complete replies to the same searches before and after.

    Each search reports the freshness of its folders anew. Only the time of that
    report may differ. Every other field is compared exactly.
    """
    controls = reads.load(path)
    if not controls["before"]:
        raise ValueError("The controls contain no search.")
    for before, after in zip(controls["before"], controls["after"], strict=True):
        # Two equal empty or failed replies prove nothing about kept data.
        for side in (before, after):
            results = (side.get("data") or {}).get("results")
            if not side.get("query") or not results or not all(row.get("citation") for row in results):
                raise ValueError("A control is not a search with cited results.")
        before, after = set_report_times_aside(before), set_report_times_aside(after)
        differences = list(islice(reads.difference_paths(before, after), 12))
        if differences:
            raise ValueError("Search result changed at " + ", ".join(differences))


def future_registry(path):
    """Edit one stopped, harness-owned registry through SQLite's format API."""
    check_stopped_registry(path)
    with closing(sqlite3.connect(path.resolve().as_uri() + "?mode=rw", uri=True)) as db, db:
        original = db.execute("PRAGMA user_version").fetchone()[0]
        if original != CURRENT_VERSION:
            raise ValueError(f"Fixture did not begin with the current registry version: {original}.")
        db.execute(f"PRAGMA user_version = {FUTURE_VERSION}")
        if db.execute("PRAGMA user_version").fetchone()[0] != FUTURE_VERSION:
            raise ValueError("Could not set the fixture's future registry format.")
    return {"original_user_version": original, "fixture_user_version": FUTURE_VERSION}


def check_stopped_registry(path):
    if path.name != "service-1.4.sqlite3" or not path.is_file():
        raise ValueError("Expected the disposable service registry.")
    if any(path.with_name(path.name + suffix).exists() for suffix in ("-journal", "-wal", "-shm")):
        raise ValueError("The disposable registry still has SQLite sidecars.")


def same_sid(security, first, second):
    """`EqualSid` is defined for valid SIDs only."""
    return bool(first and second and security.IsValidSid(first) and security.IsValidSid(second)
                and security.EqualSid(first, second))


def owned_by_this_user(stream):
    """Whether the open file belongs to the user, or the default owner, of this process."""
    if os.name != "nt":
        return os.fstat(stream.fileno()).st_uid == os.geteuid()
    import ctypes
    from ctypes import wintypes
    import msvcrt

    pointer = ctypes.c_void_p
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    security = ctypes.WinDLL("advapi32", use_last_error=True)
    kernel.GetCurrentProcess.restype = wintypes.HANDLE
    kernel.CloseHandle.argtypes = (wintypes.HANDLE,)
    kernel.LocalFree.argtypes = (pointer,)
    security.GetSecurityInfo.argtypes = (
        wintypes.HANDLE, ctypes.c_int, wintypes.DWORD, pointer, pointer, pointer, pointer, pointer)
    security.GetSecurityInfo.restype = wintypes.DWORD
    security.OpenProcessToken.argtypes = (wintypes.HANDLE, wintypes.DWORD, pointer)
    security.GetTokenInformation.argtypes = (wintypes.HANDLE, ctypes.c_int, pointer, wintypes.DWORD, pointer)
    security.IsValidSid.argtypes = (pointer,)
    security.EqualSid.argtypes = (pointer, pointer)

    owner, descriptor, token = pointer(), pointer(), wintypes.HANDLE()
    # SE_FILE_OBJECT and OWNER_SECURITY_INFORMATION, then TOKEN_QUERY.
    failed = security.GetSecurityInfo(msvcrt.get_osfhandle(stream.fileno()), 1, 1, ctypes.byref(owner),
                                      None, None, None, ctypes.byref(descriptor))
    if failed:
        raise ctypes.WinError(failed)
    try:
        if not security.OpenProcessToken(kernel.GetCurrentProcess(), 8, ctypes.byref(token)):
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            identities = []
            for kind in (1, 4):  # TokenUser and TokenOwner. Both begin with the address of a SID.
                facts, size = ctypes.create_string_buffer(1024), wintypes.DWORD()
                if not security.GetTokenInformation(token, kind, facts, len(facts), ctypes.byref(size)):
                    raise ctypes.WinError(ctypes.get_last_error())
                census.check(size.value >= ctypes.sizeof(pointer), "Windows did not name the user of this process.")
                identities.append(facts)
            return any(same_sid(security, owner, pointer.from_buffer(facts)) for facts in identities)
        finally:
            kernel.CloseHandle(token)
    finally:
        kernel.LocalFree(descriptor)


def registry_names(folder):
    """The registry and everything beside it that SQLite could read as a part of it."""
    return [name for name in folder.names()
            if name.lower() == REGISTRY or name.lower().startswith(REGISTRY + "-")]


def read_registry(folder, stack):
    """The identity and bytes of each registry file. `stack` keeps the files open, and on
    Windows no other process can then write to them."""
    names, files = registry_names(folder), {}
    # AIRK keeps the log and its index after a stop. One of them alone, or a journal, means lost or unfinished
    # work. Only the names decide that, so nothing unexpected is opened.
    census.check(REGISTRY in names, "Expected the disposable service registry.")
    census.check(set(names) in ({REGISTRY}, set(LIMITS)),
                 "The stopped registry has missing or unexpected SQLite sidecars.")
    for name in names:
        stream = stack.enter_context(folder.reader(name))
        facts = os.fstat(stream.fileno())
        census.check(stat.S_ISREG(facts.st_mode) and facts.st_nlink == 1, f"{name} is not a plain file of its own.")
        census.check(owned_by_this_user(stream), f"{name} belongs to another user.")
        census.check(facts.st_size <= LIMITS[name], f"{name} is too large.")
        data = stream.read(LIMITS[name] + 1)
        census.check(len(data) == facts.st_size, f"{name} changed its size.")
        files[name] = (facts.st_dev, facts.st_ino, facts.st_mtime_ns), data
    census.check(registry_names(folder) == names, "The registry files changed during the read.")
    return files


def checksum(data, state=(0, 0)):
    """The running checksum of https://sqlite.org/fileformat.html#checksum_algorithm, in the
    little-endian form that every platform of AIRK writes."""
    first, second = state
    for left, right in struct.iter_unpack("<II", data):
        first = (first + left + second) & 0xFFFFFFFF
        second = (second + right + first) & 0xFFFFFFFF
    return first, second


def committed_pages(log, shared, page_size):
    """The newest committed copy of each page in the log, the database size in pages after
    the last commit, and the size that the shared index names. The first size is None when
    the log holds no commit. The second is then 0 or the size at the last checkpoint.

    The shared index records the last commit too. SQLite would silently ignore a commit
    that is cut off or damaged, so the log must hold exactly the commit that the index names.
    """
    # https://sqlite.org/walformat.html: two equal copies of a header.
    header = shared[:48]
    census.check(len(shared) >= 136 and shared[48:96] == header, "The shared index is incomplete.")
    version, ready, big_endian, indexed_size, frames, pages, first, second, salt, *own = struct.unpack(
        "<I8xBBHIIII8sII", header)
    census.check(version == 3007000 and ready == 1 and big_endian == 0 and tuple(own) == checksum(header[:40]),
                 "The shared index is damaged.")
    # 65536 does not fit, so SQLite writes it as 1. Both sizes are 0 in an index that SQLite built from a log
    # without a commit. The checksum and the salts can then be left from an earlier log, so they prove nothing.
    encoded = page_size & 0xFFFF | page_size >> 16
    census.check(indexed_size == (encoded if frames or pages else 0), "The shared index belongs to another registry.")
    if not log:
        census.check(frames == 0, "The write-ahead log is empty but the shared index names a commit in it.")
        return {}, None, pages

    census.check(len(log) >= 32, "The write-ahead log is incomplete.")
    magic, version, log_page_size = struct.unpack(">III", log[:12])
    census.check(magic == 0x377F0682 and version == 3007000 and log_page_size == page_size,
                 "The write-ahead log has an unexpected format.")
    state = checksum(log[:24])
    census.check(state == struct.unpack(">II", log[24:32]), "The write-ahead log header is damaged.")

    log = memoryview(log)
    committed, pending, last, ended = {}, {}, (0, None, None), False
    for count, start in enumerate(range(32, len(log), 24 + page_size), 1):
        frame = log[start:start + 24 + page_size]
        census.check(len(frame) >= 16, "The write-ahead log ends inside a frame.")
        # A log that starts again keeps the frames of its last round after the new ones.
        current = frame[8:16] == log[16:24]
        census.check(not (current and ended), "The write-ahead log continues after its end.")
        if not current:
            ended = True
            continue
        census.check(len(frame) == 24 + page_size, "The write-ahead log ends inside a frame.")
        number, pages_after = struct.unpack(">II", frame[:8])
        state = checksum(frame[24:], checksum(frame[:8], state))
        census.check(number and state == struct.unpack(">II", frame[16:24]), "A frame of the write-ahead log is damaged.")
        pending[number] = frame[24:]
        if pages_after:
            committed |= pending
            pending, last = {}, (count, pages_after, state)
    # Frames without a commit are left out, as SQLite does.
    census.check(last[0] == frames, "The write-ahead log and its shared index name different commits.")
    if frames:
        census.check((pages, (first, second), salt) == (*last[1:], log[16:24]),
                     "The write-ahead log and its shared index name different commits.")
    return committed, last[1], pages


def committed_database(files):
    """One database image with every committed page, in the format that SQLite reads from memory."""
    main = files[REGISTRY][1]
    modes = main[18:20]
    census.check(len(main) >= 100 and main[:16] == b"SQLite format 3\0" and modes in (b"\1\1", b"\2\2"),
                 "The registry is not a SQLite database.")
    census.check(set(files) == ({REGISTRY} if modes == b"\1\1" else set(LIMITS)),
                 "The stopped registry has missing or unexpected SQLite sidecars.")
    page_size = int.from_bytes(main[16:18], "big")
    page_size = 65536 if page_size == 1 else page_size
    census.check(page_size >= 512 and page_size & (page_size - 1) == 0 and len(main) % page_size == 0,
                 "The registry ends inside a page.")

    pages, count, indexed = {}, None, 0
    if modes == b"\2\2":
        pages, count, indexed = committed_pages(files[REGISTRY + "-wal"][1], files[REGISTRY + "-shm"][1], page_size)
    held = len(main) // page_size
    count = count or held
    census.check(count * page_size <= LIMITS[REGISTRY], "The registry is too large.")
    census.check(all(number in pages for number in range(held + 1, count + 1)), "The registry has lost a page.")
    image = bytearray(main[:count * page_size].ljust(count * page_size, b"\0"))
    for number, page in pages.items():
        if number <= count:
            image[(number - 1) * page_size:number * page_size] = page
    census.check(image[18:20] == modes and int.from_bytes(image[28:32], "big") == count,
                 "The registry does not have the size that its header names.")
    census.check(indexed in (0, count), "The shared index belongs to another registry.")
    # A database in memory has no log. Its pages are complete, so only the journal mode changes.
    image[18:20] = b"\1\1"
    return image


@contextmanager
def stopped_database(folder):
    """The files of a stopped registry and its complete, checked database in memory."""
    with ExitStack() as stack:
        files = read_registry(folder, stack)
        with closing(sqlite3.connect(":memory:")) as db:
            db.deserialize(committed_database(files))
            db.execute("PRAGMA temp_store = MEMORY")
            if db.execute("PRAGMA user_version").fetchone()[0] != CURRENT_VERSION:
                raise ValueError("The stopped fixture registry has an unexpected format.")
            if db.execute("PRAGMA integrity_check(1)").fetchone()[0] != "ok":
                raise ValueError("The stopped fixture registry is damaged.")
            yield files, db
        census.check(registry_names(folder) == list(files) and read_registry(folder, stack) == files,
                     "The registry files changed during the read.")


def index_requests(path):
    """Read durable index requests of a stopped service from memory.

    A stopped service can leave committed requests in its write-ahead log only. SQLite would
    need to write beside the registry to read them, so this reads the files itself.
    """
    if path.name != REGISTRY:
        raise ValueError("Expected the disposable service registry.")
    # The path is walked as it was given, so a link or `..` in it is refused.
    with census.absolute_directory(path.parent) as folder, stopped_database(folder) as (_, db):
        rows = db.execute(
            "SELECT seq, id, kind, project FROM service_jobs "
            "WHERE kind IN ('index', 'rebuild') ORDER BY seq"
        ).fetchall()
    return {"jobs": rows}


def settle_registry(path):
    """Let SQLite remove the empty log and the shared index of the stopped format fixture.

    AIRK keeps both after a stop, and `future_registry` refuses them. SQLite removes them when
    its last user closes, and would then also write what a log holds to the main file. So the
    registry is compared with the proof again while no other process can write to it. The proof,
    the close and the last read are still separate observations, not one atomic step.
    """
    census.check(sys.platform == "win32", "Only Windows refuses to read a registry that another process can write.")
    census.check(path.name == REGISTRY and any(
        re.fullmatch("AIRK KeepData Suite [0-9a-f]{32}", suite) and case == "15.10-inno"
        for suite, case in zip(path.parts, path.parts[1:])), "Expected the registry of the disposable format fixture.")
    with census.absolute_directory(path.parent) as folder:
        with stopped_database(folder) as (files, _):
            census.check(set(files) == set(LIMITS), "The stopped fixture kept no log and shared index.")
            census.check(not files[REGISTRY + "-wal"][1], "The write-ahead log of the stopped fixture is not empty.")
        identity, main = files[REGISTRY]
        # After a refusal the reader closes last. A connection that can only read removes and writes nothing.
        with (closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as reader,
              closing(sqlite3.connect(path.as_uri() + "?mode=rw", uri=True, isolation_level=None)) as db):
            reader.execute("PRAGMA user_version").fetchone()
            db.execute("BEGIN IMMEDIATE")
            info = folder.info(REGISTRY)
            census.check(registry_names(folder) == list(files) and (info.st_ino, info.st_mtime_ns) == identity[1:]
                         and folder.info(REGISTRY + "-wal").st_size == 0 and db.serialize() == main,
                         "The registry changed after it was proven.")
            reader.close()
        with ExitStack() as stack:
            after = read_registry(folder, stack)
        census.check(after == {REGISTRY: files[REGISTRY]}, "SQLite kept a companion or changed the registry.")
    return {"before": describe(files), "after": describe(after)}


def describe(files):
    return [{"name": name, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest(),
             "device": device, "inode": inode, "modified_ns": modified}
            for name, ((device, inode, modified), data) in files.items()]


def main():
    mode, raw_path = sys.argv[1:]
    path = Path(raw_path)
    if mode == "compare":
        compare_controls(path)
        observation = {"equal": True}
    elif mode == "future-registry":
        observation = future_registry(path)
    elif mode == "settle-registry":
        observation = settle_registry(path)
    elif mode == "index-requests":
        observation = index_requests(path)
    else:
        raise ValueError(f"Unknown operation {mode!r}.")
    print(json.dumps(observation))


if __name__ == "__main__":
    try:
        main()
    except (OSError, sqlite3.Error, ValueError) as error:
        raise SystemExit(str(error)) from None
