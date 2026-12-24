# SPDX-License-Identifier: Apache-2.0
"""Record, compare and restore named agent settings without displaying their contents."""

import argparse
import base64
from contextlib import ExitStack, contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys

from project_guard_git import GuardError, directory, optional_info, regular, reserved_name, same_handle, stamp

REPO = Path(__file__).resolve().parents[2]
EVIDENCE = REPO / "artifacts" / "agent-settings"
MAX_BYTES = 16 * 1024 * 1024
TOKEN = re.compile(r"[A-Za-z0-9_-]+")


class Refused(Exception):
    """A fixed diagnostic that can safely be printed."""


def require(condition, message):
    if not condition:
        raise Refused(message)


def checked_root(root):
    root = Path(os.path.abspath(root))
    for parent in (*reversed(root.parents), root):
        directory(parent)
    return root


def settings_path(root, name):
    parts = name.split("/")
    require(all(part and part not in (".", "..") and re.fullmatch(r'[^\\:*?"<>|\x00-\x1f]+', part)
                and not (os.name == "nt" and reserved_name(part)) for part in parts),
            "Use exact root-relative settings paths.")
    path = root / name
    require(not path.is_relative_to(EVIDENCE), "Settings paths cannot point into the evidence folder.")
    for parent in reversed(path.parents):
        if parent.is_relative_to(root) and optional_info(parent) is not None:
            directory(parent)
    return path


def check_output(path, root, sid, created=False):
    if os.name == "nt":
        require(sid is not None and re.fullmatch(r"S-\d+(?:-\d+)+", sid),
                "Provide the verified Windows human SID.")
        # Keep owner/account diagnostics out of the terminal.
        env = dict(os.environ, AIRK_GUARD_PATH=str(path), AIRK_GUARD_ROOT=str(root),
                   AIRK_GUARD_SID=sid)
        action = "Assert-AirkCreatedOutput" if created else "Assert-AirkOutputParent"
        command = (
            "$ErrorActionPreference='Stop'; . ./scripts/dev/assert-human-execution.ps1; "
            f"{action} $env:AIRK_GUARD_PATH $env:AIRK_GUARD_ROOT $env:AIRK_GUARD_SID | Out-Null"
        )
        if path.is_relative_to(EVIDENCE):
            command += (
                "; $candidate = $env:AIRK_GUARD_PATH; "
                "$allowed = @($env:AIRK_GUARD_SID, 'S-1-5-18', 'S-1-5-32-544', 'S-1-3-0', 'S-1-3-1'); "
                "while ($candidate -and $candidate -ne $env:AIRK_GUARD_ROOT) { "
                "if (Test-Path -LiteralPath $candidate) { "
                "$rules = (Get-Acl -LiteralPath $candidate).GetAccessRules("
                "$true, $true, [Security.Principal.SecurityIdentifier]); "
                "if ($rules | Where-Object { $_.AccessControlType -eq 'Allow' -and "
                "$_.IdentityReference.Value -notin $allowed }) { throw 'Evidence ACL is not private' } }; "
                "$candidate = [IO.Path]::GetDirectoryName($candidate) }"
            )
        result = subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-Command", command],
                                cwd=REPO, env=env, capture_output=True, timeout=30)
        require(result.returncode == 0, "Windows identity, owner or output policy could not be verified.")
    else:
        require(os.getuid() != 0 and os.getuid() == os.geteuid(),
                "Use the same non-root human account.")
        require(path != root and path.is_relative_to(root), "The output escapes its approved root.")
        for parent in path.parents:
            info = directory(parent)
            require(info.st_uid == os.getuid() and not info.st_mode & 0o022,
                    "The output parent is foreign-owned or writable by another account.")
            if parent == root:
                break
        info = optional_info(path)
        require((info is None and not created) or
                (info is not None and info.st_uid == os.getuid() and not info.st_mode & 0o022),
                "The output has unsafe ownership or access.")


def open_exclusive(path, writable):
    if os.name == "nt":
        import ctypes
        from ctypes import wintypes
        import msvcrt

        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        create = kernel.CreateFileW
        create.argtypes = (wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, wintypes.LPVOID,
                           wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE)
        create.restype = wintypes.HANDLE
        access = 0x80000000 | (0x40000000 if writable else 0)
        # OPEN_EXISTING, no share modes, FILE_FLAG_OPEN_REPARSE_POINT.
        handle = create(str(path), access, 0, None, 3, 0x00200000, None)
        if handle == ctypes.c_void_p(-1).value:
            raise OSError(ctypes.get_last_error(), "Cannot exclusively open settings.")
        try:
            return msvcrt.open_osfhandle(handle, os.O_BINARY | (os.O_RDWR if writable else os.O_RDONLY))
        except BaseException:
            kernel.CloseHandle(wintypes.HANDLE(handle))
            raise
    return os.open(path, (os.O_RDWR if writable else os.O_RDONLY) | os.O_NOFOLLOW | os.O_NONBLOCK)


@contextmanager
def observe(path, writable=False, limit=MAX_BYTES):
    info = optional_info(path)
    if info is None:
        yield None, None, None
        return
    require(regular(info) and (limit is None or info.st_size <= limit),
            "Settings must be bounded, single-linked regular files.")
    if os.name != "nt":
        require(info.st_uid == os.getuid() and not info.st_mode & 0o022, "Unsafe settings ownership or access.")
    with os.fdopen(open_exclusive(path, writable), "r+b" if writable else "rb") as stream:
        if os.name != "nt":
            import fcntl

            fcntl.flock(stream, fcntl.LOCK_EX | fcntl.LOCK_NB)
        opened = os.fstat(stream.fileno())
        require(same_handle(opened, stamp(info)), "Settings changed while opening.")
        data = stream.read(info.st_size + 1)
        require(len(data) == info.st_size and stamp(os.fstat(stream.fileno())) == stamp(opened),
                "Settings changed while reading.")
        summary = {"size": len(data), "sha256": hashlib.sha256(data).hexdigest(),
                   "mode": stat.S_IMODE(info.st_mode), "stamp": stamp(info)}
        yield summary, data, stream


def same_bytes(left, right):
    if left is None or right is None:
        return left is right
    return all(left[key] == right[key] for key in ("size", "sha256", "mode"))


def capture(root, names, backup):
    rows = {}
    for name in names:
        with observe(settings_path(root, name)) as (summary, data, _):
            if summary is not None and backup:
                summary["backup"] = base64.b64encode(data).decode("ascii")
            rows[name] = summary
    return rows


def write_record(path, document, sid):
    check_output(path, EVIDENCE.parent, sid)
    fd = os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as stream:
        json.dump(document, stream, ensure_ascii=True)
        stream.flush()
        os.fsync(stream.fileno())
    check_output(path, EVIDENCE.parent, sid, created=True)


def read_record(path, kind, sid):
    check_output(path, EVIDENCE.parent, sid)
    with observe(path, limit=None) as (_, data, _):
        document = json.loads(data)
    require(document["version"] == 1 and document["kind"] == kind and document["files"],
            "Invalid settings record.")
    return document


def root_id(root):
    info = root.stat()
    return [str(root), info.st_dev, info.st_ino]


def saved_bytes(saved):
    if saved is None:
        return None
    data = base64.b64decode(saved["backup"], validate=True)
    require(len(data) == saved["size"] and hashlib.sha256(data).hexdigest() == saved["sha256"],
            "The saved bytes failed verification.")
    return data


def verify_baseline(root, run, sid):
    """Establish that a named, recoverable baseline still describes the named files."""
    require(root.is_absolute() and TOKEN.fullmatch(run), "Use an absolute root and a simple run name.")
    root = checked_root(root)
    folder = checked_root(EVIDENCE / run)
    original = read_record(folder / "baseline.json", "baseline", sid)
    require(original["root"] == root_id(root), "The settings root differs from the starting record.")
    for name, saved in original["files"].items():
        saved_bytes(saved)
        with observe(settings_path(root, name)) as (current, _, _):
            require(same_bytes(saved, current), "A named settings file differs from the starting record.")
    require(original["root"] == root_id(checked_root(root)), "The settings root changed during verification.")


def restore(root, original, observed, sid):
    require(original.keys() == observed.keys(), "The observation has a different file list.")
    with ExitStack() as handles:
        operations = []
        for name, saved in original.items():
            path = settings_path(root, name)
            data = saved_bytes(saved)
            current, _, stream = handles.enter_context(observe(path, writable=not same_bytes(saved, observed[name])))
            if same_bytes(saved, current):
                continue
            require(current == observed[name], "Settings changed after comparison.")
            check_output(path, root, sid)
            # For deletion, close the Windows no-share handle immediately before unlink.
            operations.append((path, current, saved, data, stream))

        for path, current, saved, data, stream in operations:
            latest = optional_info(settings_path(root, path.relative_to(root).as_posix()))
            require((current is None and latest is None) or
                    (current is not None and latest is not None and stamp(latest) == current["stamp"]),
                    "Settings changed before restoration.")
            if saved is None:
                stream.close()
                path.unlink()
            elif stream is None:
                fd = os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY | getattr(os, "O_BINARY", 0), 0o600)
                with os.fdopen(fd, "wb") as output:
                    output.write(data)
                    output.flush()
                    os.fsync(output.fileno())
                os.chmod(path, saved["mode"])
                check_output(path, root, sid, created=True)
            else:
                stream.seek(0)
                stream.write(data)
                stream.truncate()
                stream.flush()
                os.fsync(stream.fileno())
                if current["mode"] != saved["mode"]:
                    os.chmod(path, saved["mode"])


def display(rows):
    for name, item in rows.items():
        label = json.dumps(name, ensure_ascii=True)
        print(f'{label}\t{item["size"]}\t{item["sha256"]}' if item else f"{label}\t-\t-")


def verify_identity(sid):
    if os.name == "nt":
        require(sid is not None and re.fullmatch(r"S-\d+(?:-\d+)+", sid),
                "Provide the verified Windows human SID.")
        command = ("$ErrorActionPreference='Stop'; . ./scripts/dev/assert-human-execution.ps1; "
                   f"Assert-AirkHumanExecution '{sid}' | Out-Null")
        done = subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-Command", command],
                              cwd=REPO, capture_output=True, timeout=30)
        require(done.returncode == 0, "Windows execution identity could not be verified.")
    else:
        require(os.getuid() != 0 and os.getuid() == os.geteuid() and os.getgid() == os.getegid(),
                "Use the same non-root human account.")
        if sys.platform == "darwin":
            require(Path("/dev/console").stat().st_uid == os.getuid(),
                    "Use the human logged in at the Mac console.")


def run(args):
    verify_identity(args.human_sid)
    require(TOKEN.fullmatch(args.run), "Use a simple run name.")
    observe_name = getattr(args, "observation", None)
    require(observe_name is None or TOKEN.fullmatch(observe_name) and observe_name != "baseline",
            "Use a separate simple observation name.")
    root = checked_root(args.root)
    folder = EVIDENCE / args.run
    baseline = folder / "baseline.json"
    if args.action == "record":
        paths = [settings_path(root, name) for name in args.file]
        require(len(set(paths)) == len(paths), "Duplicate settings path.")
        rows = capture(root, args.file, backup=True)
        for parent in (EVIDENCE.parent, EVIDENCE, folder):
            if optional_info(parent) is None:
                check_output(parent, REPO, args.human_sid)
                parent.mkdir(mode=0o777 if os.name == "nt" else 0o700)
                check_output(parent, REPO, args.human_sid, created=True)
            directory(parent)
        write_record(baseline, {"version": 1, "kind": "baseline", "root": root_id(root), "files": rows},
                     args.human_sid)
        display(rows)
        return 0
    checked_root(folder)
    original = read_record(baseline, "baseline", args.human_sid)
    require(original["root"] == root_id(root), "The settings root differs from the starting record.")
    observation = folder / f"{observe_name}.json"
    if args.action == "restore":
        review = read_record(observation, "observation", args.human_sid)
        require(review["root"] == original["root"], "Observation root mismatch.")
        restore(root, original["files"], review["files"], args.human_sid)
    rows = capture(root, original["files"], backup=False)
    if args.action == "compare":
        write_record(observation, {"version": 1, "kind": "observation", "root": root_id(root), "files": rows},
                     args.human_sid)
    display(rows)
    return int(any(not same_bytes(row, original["files"][name]) for name, row in rows.items()))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_subparsers(dest="action", required=True)
    for name in ("record", "compare", "restore"):
        action = actions.add_parser(name)
        action.add_argument("--root", type=Path, required=True)
        action.add_argument("--run", required=True)
        action.add_argument("--human-sid")
        if name == "record":
            action.add_argument("--file", action="append", required=True)
        else:
            action.add_argument("--observation", required=True)
    try:
        return run(parser.parse_args(argv))
    except Refused as error:
        print(str(error), file=sys.stderr)
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
        print("Settings I/O or evidence check failed. Close settings writers and retain the private record.",
              file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())
