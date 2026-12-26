# SPDX-License-Identifier: Apache-2.0
"""Collect private before/after evidence for the first signed Windows AIRK upgrade."""

import argparse
from contextlib import ExitStack, contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys

PREFIX = "airk-setup-recovery-"
POINTER = "AIRK/install-pointer"
MAX_FILE = 4 * 1024 * 1024
MAX_RECEIPT = 64 * 1024 * 1024
EXCLUDED = {".exe", ".dll", ".dat"}
FINISHED = {"finished by marker", "finished relay"}

if os.name == "nt":
    import ctypes
    from ctypes import wintypes
    import msvcrt

    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    create = kernel.CreateFileW
    create.argtypes = (wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, wintypes.LPVOID,
                       wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE)
    create.restype = wintypes.HANDLE
    close = kernel.CloseHandle
    close.argtypes = (wintypes.HANDLE,)
    attributes = kernel.GetFileInformationByHandleEx
    attributes.argtypes = (wintypes.HANDLE, ctypes.c_int, wintypes.LPVOID, wintypes.DWORD)


def check(condition, message):
    if not condition:
        raise ValueError(message)


def linked(info):
    return stat.S_ISLNK(info.st_mode) or bool(
        getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
    )


@contextmanager
def windows_handle(path, directory):
    # Prevent moving an open ancestor by omitting FILE_SHARE_DELETE. Detect
    # reparse points on the opened object, including Windows junctions.
    access = 0x00000081 if directory else 0x80000000
    share = 3 if directory else 1
    flags = 0x00200000 | (0x02000000 if directory else 0)
    handle = create(str(path), access, share, None, 3, flags, None)
    if handle == ctypes.c_void_p(-1).value:
        raise ctypes.WinError(ctypes.get_last_error(), str(path))
    try:
        tag = (wintypes.DWORD * 2)()
        if not attributes(handle, 9, tag, ctypes.sizeof(tag)):
            raise ctypes.WinError(ctypes.get_last_error(), str(path))
        check(not tag[0] & 0x400 and bool(tag[0] & 0x10) == directory,
              f"link or unexpected type: {path}")
        yield handle
    finally:
        close(handle)


class Directory:
    def __init__(self, path, fd):
        self.path = path
        self.fd = fd

    def names(self):
        return sorted(os.listdir(self.fd if self.fd is not None else self.path))

    def info(self, name):
        if self.fd is None:
            return os.stat(self.path / name, follow_symlinks=False)
        return os.stat(name, dir_fd=self.fd, follow_symlinks=False)

    def child(self, name):
        return open_directory(self.path / name, self.fd)

    def mkdir(self, name):
        if self.fd is None:
            os.mkdir(self.path / name)
        else:
            os.mkdir(name, 0o700, dir_fd=self.fd)

    def write_new(self, name, data):
        flags = os.O_CREAT | os.O_EXCL | os.O_WRONLY
        if self.fd is None:
            fd = os.open(self.path / name, flags | os.O_BINARY, 0o600)
        else:
            fd = os.open(name, flags | os.O_NOFOLLOW, 0o600, dir_fd=self.fd)
        with os.fdopen(fd, "wb") as stream:
            stream.write(data)

    @contextmanager
    def reader(self, name):
        if self.fd is None:
            # The duplicated handle belongs to the C runtime. The pinned
            # original remains open for the lifetime of the read.
            with windows_handle(self.path / name, False) as handle:
                duplicate = kernel.DuplicateHandle
                duplicate.argtypes = (wintypes.HANDLE, wintypes.HANDLE, wintypes.HANDLE,
                                      ctypes.POINTER(wintypes.HANDLE), wintypes.DWORD,
                                      wintypes.BOOL, wintypes.DWORD)
                process = wintypes.HANDLE(-1)
                copied = wintypes.HANDLE()
                if not duplicate(process, handle, process, ctypes.byref(copied), 0, False, 2):
                    raise ctypes.WinError(ctypes.get_last_error(), str(self.path / name))
                try:
                    fd = msvcrt.open_osfhandle(copied.value, os.O_RDONLY | os.O_BINARY)
                except BaseException:
                    close(copied)
                    raise
                with os.fdopen(fd, "rb") as stream:
                    yield stream
        else:
            fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=self.fd)
            with os.fdopen(fd, "rb") as stream:
                yield stream


@contextmanager
def open_directory(path, parent_fd=None):
    if os.name == "nt":
        with windows_handle(path, True):
            yield Directory(path, None)
    else:
        fd = os.open(path.name if parent_fd is not None else path,
                     os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=parent_fd)
        try:
            yield Directory(path, fd)
        finally:
            os.close(fd)


@contextmanager
def absolute_directory(path):
    check(path.is_absolute() and ".." not in path.parts, f"expected a plain absolute path: {path}")
    with ExitStack() as stack:
        directory = stack.enter_context(open_directory(Path(path.anchor)))
        for component in path.parts[1:]:
            directory = stack.enter_context(directory.child(component))
        yield directory


def row(info):
    mode = info.st_mode
    if linked(info) or (stat.S_ISREG(mode) and info.st_nlink != 1):
        return {"kind": "link"}
    if not (stat.S_ISDIR(mode) or stat.S_ISREG(mode)):
        return {"kind": "other"}
    result = {"kind": "file" if stat.S_ISREG(mode) else "directory",
              "modified_ns": info.st_mtime_ns,
              "created_ns": getattr(info, "st_birthtime_ns", info.st_ctime_ns),
              "identity": [info.st_dev, info.st_ino]}
    if result["kind"] == "file":
        result["bytes"] = info.st_size
    return result


def read_file(directory, name, limit, expected=None):
    path = directory.path / name
    before = row(directory.info(name))
    check(before["kind"] == "file" and before["bytes"] <= limit, f"unsafe or oversized file: {path}")
    check(expected is None or before == expected, f"file changed since listing: {path}")
    with directory.reader(name) as stream:
        check(row(os.fstat(stream.fileno())) == before, f"file changed as it opened: {path}")
        data = stream.read(limit + 1)
        check(len(data) == before["bytes"] and row(os.fstat(stream.fileno())) == before,
              f"file changed during read: {path}")
    return data


def read_absolute(path, limit=MAX_RECEIPT):
    with absolute_directory(path.parent) as directory:
        return read_file(directory, path.name, limit)


def eligible(name, item):
    return item["kind"] == "file" and item["bytes"] <= MAX_FILE and Path(name).suffix.lower() not in EXCLUDED


def digest(data):
    return hashlib.sha256(data).hexdigest()


def scan(directory, prefix="", hash_small=False, depth=0):
    check(depth <= 48, f"directory depth exceeded: {directory.path}")
    result = {}
    for name in directory.names():
        key = prefix + name
        item = row(directory.info(name))
        result[key] = item
        if item["kind"] == "directory":
            with directory.child(name) as child:
                result.update(scan(child, key + "/", hash_small, depth + 1))
        elif hash_small and eligible(name, item):
            item["sha256"] = digest(read_file(directory, name, MAX_FILE, item.copy()))
    return result


def forecast(path):
    classes = {}
    totals = []
    for line in read_absolute(path).decode("utf-8-sig").splitlines():
        if line.startswith(PREFIX):
            parts = line.split("\t", 3)
            check(len(parts) == 4, "malformed recovery row in dry-run log")
            name, category, size, reason = parts
            check(Path(name).name == name and name not in classes, f"invalid or duplicate name: {name}")
            check(category in FINISHED | {"kept"} and size.isdecimal(), f"unclassified folder: {name}")
            classes[name] = {"class": category, "bytes": int(size), "reason": reason}
        if line.startswith("TOTAL\t"):
            totals.append(line)
    marker = sum(item["class"] == "finished by marker" for item in classes.values())
    relay = sum(item["class"] == "finished relay" for item in classes.values())
    kept = len(classes) - marker - relay
    check(classes and totals == [f"TOTAL\t{len(classes)}\tmarker={marker}\trelay={relay}\tkept={kept}"],
          "dry-run rows do not match the forecast total")
    return classes


def observe(local, expected, after=False):
    recovery = {}
    with absolute_directory(local) as root:
        for name in root.names():
            if not name.lower().startswith(PREFIX):
                continue
            folder = row(root.info(name))
            entries = {}
            if folder["kind"] == "directory":
                with root.child(name) as child:
                    entries = scan(child, hash_small=after)
            byte_count = sum(item.get("bytes", 0) for item in entries.values())
            recovery[name] = {"class": expected.get(name, {}).get("class", "new"),
                              "folder": folder, "entries": entries, "bytes": byte_count}
    try:
        with absolute_directory(local / POINTER) as pointer:
            authority = scan(pointer, hash_small=True)
            active = json.loads(read_file(pointer, "active-setup.json", MAX_FILE))
            current = json.loads(read_file(pointer, "current.json", MAX_FILE))
    except FileNotFoundError as error:
        raise ValueError(f"installation pointer or active owner missing: {error.filename}") from error
    check(active.get("stage") == "settled", "active-setup.json is not settled")
    locations = active["operation"]["locations"]
    check(all(isinstance(locations.get(name), str) and Path(locations[name]).is_absolute()
              for name in ("program", "data", "state", "cache", "logs")) and
          current.get("program") == locations["program"], "active owner and current installation do not agree")
    if not after:
        missing = expected.keys() - recovery.keys()
        added = recovery.keys() - expected.keys()
        check(not (missing or added), f"recovery roster changed: missing {sorted(missing)}, added {sorted(added)}")
        changed = [name for name, info in recovery.items() if info["bytes"] != expected[name]["bytes"]]
        check(not changed, f"recovery sizes differ from the dry run: {changed}")
    return {"local": str(local), "phase": "after" if after else "before",
            "forecast": expected, "recovery": recovery, "authority": authority, "locations": locations}


def ensure_outside(local, directory, name):
    check(os.name != "nt" or ":" not in name, "output may not name a Windows alternate stream")
    root = Path(os.path.realpath(local, strict=True))
    candidate = Path(os.path.realpath(directory.path, strict=True)) / name
    check(not candidate.is_relative_to(root / POINTER), "output is inside the installation pointer")
    if candidate.is_relative_to(root):
        parts = candidate.relative_to(root).parts
        check(parts and not parts[0].lower().startswith(PREFIX), "output is inside recovery")


def output_json(local, path, value):
    with absolute_directory(path.parent) as parent:
        ensure_outside(local, parent, path.name)
        parent.write_new(path.name, encode(value) + b"\n")


def encode(value):
    return json.dumps(value, ensure_ascii=True, sort_keys=True, indent=2).encode("utf-8")


def copy_tree(source, target, rows, prefix=""):
    names = source.names()
    check(set(names) == {key[len(prefix):].split("/")[0] for key in rows if key.startswith(prefix)},
          f"entries changed since listing: {source.path}")
    copied = {}
    for name in names:
        key = prefix + name
        info = rows[key]
        check(row(source.info(name)) == info, f"item changed since listing: {source.path / name}")
        if info["kind"] == "directory":
            target.mkdir(name)
            with source.child(name) as left, target.child(name) as right:
                copied.update(copy_tree(left, right, rows, key + "/"))
        elif eligible(name, info):
            raw = read_file(source, name, MAX_FILE, info)
            target.write_new(name, raw)
            saved = read_file(target, name, MAX_FILE)
            check(saved == raw, f"backup verification failed: {target.path / name}")
            copied[key] = digest(raw)
    return copied


def backup(local, before, destination):
    check(before["phase"] == "before" and before["local"] == str(local), "backup needs a matching before list")
    expected = before["recovery"]
    for name, folder in expected.items():
        check(folder["folder"]["kind"] == "directory", f"cannot safely back up recovery root: {name}")
        unsafe = [key for key, info in folder["entries"].items() if info["kind"] in {"link", "other"}]
        check(not unsafe, f"cannot safely back up linked or special entries in {name}: {unsafe}")
    with absolute_directory(local) as source, absolute_directory(destination.parent) as parent:
        ensure_outside(local, parent, destination.name)
        check({name for name in source.names() if name.lower().startswith(PREFIX)} == expected.keys(),
              "recovery roster changed since the before list")
        parent.mkdir(destination.name)
        with parent.child(destination.name) as output:
            copied = {}
            for name, folder in expected.items():
                check(row(source.info(name)) == folder["folder"], f"recovery folder changed: {name}")
                output.mkdir(name)
                with source.child(name) as left, output.child(name) as right:
                    copied[name] = copy_tree(left, right, folder["entries"])
                check(row(source.info(name)) == folder["folder"], f"recovery folder changed: {name}")
            manifest = {"before_sha256": digest(encode(before)), "files": copied}
            output.write_new("backup.json", encode(manifest) + b"\n")
    return sum(map(len, copied.values()))


def compare(before, after, saved, signals, setup_log):
    errors = []

    def verify(condition, message):
        if not condition:
            errors.append(message)

    check(before["phase"] == "before" and after["phase"] == "after" and
          before["local"] == after["local"] and before["forecast"] == after["forecast"],
          "before and after are for different phases, folders or forecasts")
    check(saved["before_sha256"] == digest(encode(before)), "the backup does not match the before list")
    old, new = before["recovery"], after["recovery"]
    expected = before["forecast"]
    verified = {name for name, info in expected.items() if info["class"] in FINISHED}
    verify(signals["review_action"] == "upgrade" and
           signals["review_locations"] == before["locations"] == after["locations"],
           "the review or final installation did not use Upgrade with the recorded locations")
    verify(all(type(signals[name]) is int and signals[name] == 0
               for name in ("doctor_exit", "service_status_exit")),
           "airk doctor --json or airk service status --json failed")
    verify(not verified & new.keys(), f"forecast deletions still present: {sorted(verified & new.keys())}")
    verify(not (old.keys() - new.keys() - verified),
           f"folders outside the forecast disappeared: {sorted(old.keys() - new.keys() - verified)}")
    for name in sorted(old.keys() & new.keys() - verified):
        prior, current = old[name], new[name]
        hashes = saved["files"].get(name, {})
        verify(hashes.keys() == {key for key, info in prior["entries"].items() if eligible(key, info)},
               f"kept folder has an incomplete backup manifest: {name}")
        expected_rows = {key: dict(info, sha256=hashes[key]) if key in hashes else info
                         for key, info in prior["entries"].items()}
        verify(current["folder"] == prior["folder"] and current["entries"] == expected_rows,
               f"kept folder changed: {name}")

    def protected(snapshot):
        return {key: info for key, info in snapshot["authority"].items()
                if key.split("/")[0] in {"setup-history", "removal-operations"}}

    verify(protected(before) == protected(after), "setup-history or removal-operations changed")
    # Older runs are covered by the forecast. Current recovery images can
    # remain only if Setup named the path and a reason for keeping it.
    helpers = signals["temporary_helper_paths"]
    check(isinstance(helpers, list) and helpers, "record the temporary helper path observed during Setup")
    current_images = []
    for value in helpers:
        path = Path(value)
        check(path.is_absolute() and path.name.lower() == "airk-setup.exe", f"invalid helper path: {path}")
        try:
            with absolute_directory(path.parent) as parent:
                parent.info(path.name)
            current_images.append(str(path))
        except FileNotFoundError:
            pass
    for name in new.keys() - old.keys():
        current_images.extend(str(Path(after["local"]) / name / key)
                              for key, info in new[name]["entries"].items()
                              if info["kind"] == "file" and Path(key).suffix.lower() in EXCLUDED)
    log = [line.lower() for line in setup_log.splitlines()]
    for image in sorted(set(current_images)):
        verify(any(image.lower() in line and ("kept" in line or "could not" in line) for line in log),
               f"current image or helper remains without a named reason: {image}")
    check(not errors, "\n".join(errors))
    return {"retired": len(verified), "kept": len(expected) - len(verified)}


def check_idle(local):
    if os.name != "nt":
        return
    # Product-name and path checks cover the signed Setup, Inno uninstallers,
    # their spool images, and their relay. The operator also checks the desktop.
    current = json.loads(read_absolute(local / POINTER / "current.json", MAX_FILE))
    program = current["program"]
    check(isinstance(program, str) and Path(program).is_absolute(), "invalid installed program path")
    command = (
        "$ErrorActionPreference='Stop'; $program=$env:AIRK_W0_PROGRAM; "
        "Get-CimInstance Win32_Process | Where-Object { "
        "$_.Name -match '(?i)^(airk.*(?:installer|setup)|headless-setup)\\.(exe|tmp)$' -or "
        "($_.Name -match '(?i)^(unins\\d+|_iu.*)\\.(exe|tmp)$' -and ("
        "$_.CommandLine -match '(?i)\\\\AIRK(?: Service|[- ])' -or "
        "($_.CommandLine -and $_.CommandLine.IndexOf($program,[StringComparison]::OrdinalIgnoreCase) -ge 0))) -or "
        "($_.Name -match '(?i)\\.(exe|tmp)$' -and "
        "$_.ExecutablePath -match '(?i)\\\\airk-setup-recovery-') "
        "} | ForEach-Object { '{0} (PID {1})' -f $_.Name,$_.ProcessId }"
    )
    shell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
    result = subprocess.run([shell, "-NoProfile", "-NonInteractive", "-Command", command],
                            env=dict(os.environ, AIRK_W0_PROGRAM=program), capture_output=True,
                            text=True, errors="replace", timeout=30, check=True)
    check(not result.stdout.strip(), f"an AIRK Setup or uninstaller is running: {result.stdout.strip()}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--local", type=Path, required=True, help="absolute native LocalAppData")
    commands = parser.add_subparsers(dest="command", required=True)
    listing = commands.add_parser("list")
    listing.add_argument("--dry-run", type=Path, required=True)
    listing.add_argument("--after", action="store_true")
    listing.add_argument("--out", type=Path, required=True)
    copying = commands.add_parser("copy")
    copying.add_argument("--before", type=Path, required=True)
    copying.add_argument("--out", type=Path, required=True, help="new private directory")
    comparison = commands.add_parser("compare")
    for name in ("before", "after", "backup", "observations", "setup-log"):
        comparison.add_argument(f"--{name}", type=Path, required=True)
    args = parser.parse_args()
    check(args.local.is_absolute() and ".." not in args.local.parts, "expected an absolute LocalAppData path")
    local = args.local
    check_idle(local)
    if args.command == "list":
        result = observe(args.local, forecast(args.dry_run), after=args.after)
        output_json(args.local, args.out, result)
        print(f"Listed {len(result['recovery'])} recovery folders.")
    elif args.command == "copy":
        count = backup(args.local, json.loads(read_absolute(args.before)), args.out)
        print(f"Copied and verified {count} small files.")
    else:
        inputs = [json.loads(read_absolute(path)) for path in
                  (args.before, args.after, args.backup, args.observations)]
        logs = read_absolute(args.setup_log)
        encoding = "utf-16" if logs.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
        result = compare(*inputs, logs.decode(encoding))
        print(json.dumps(result))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        raise SystemExit(f"W0 stopped: {error}") from None
