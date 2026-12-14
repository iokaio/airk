# SPDX-License-Identifier: Apache-2.0
"""Protect a Git test project during a user scenario. See README.md."""

import argparse
import base64
import binascii
import hashlib
import json
import os
from pathlib import Path, PureWindowsPath
import re
import stat
import sys

sys.dont_write_bytecode = True
from project_guard_git import (  # noqa: E402
    GitProject, GuardError, digest, directory, linked, optional_info,
    read_regular, regular, same_handle, stamp,
)


VERSION = 2
EVIDENCE = Path(__file__).resolve().parents[2] / "artifacts" / "user-scenarios"
FILE_KINDS = {"index", "staged", "unstaged", "tracked files", "untracked files", "ignored files"}
EDIT_KINDS = {"tracked files", "untracked files", "unstaged"}
STATE_KINDS = FILE_KINDS | {"HEAD", "branches", "tags", "remote refs", "other refs", "stash",
                           "configuration", "hooks", "worktrees", "Git history", "Git storage",
                           "index storage"}
SAFE_NAME = re.compile(r"[A-Za-z0-9_-]+")


def name_key(name):
    return os.path.normcase(name).replace("\\", "/") if os.name == "nt" else name


def file_name(name):
    parts = name.split("/")
    windows = PureWindowsPath(name)
    if (not name or "\\" in name or ":" in name or windows.drive or "\0" in name or
            any(part in ("", ".", "..") or part.casefold() == ".git" for part in parts) or
            (os.name == "nt" and any(os.path.isreserved(part) for part in parts))):
        raise GuardError("Use exact project-relative file names with forward slashes.")
    return name


def evidence_file(run, name, create=False):
    if not SAFE_NAME.fullmatch(run) or not name.endswith(".json") or not SAFE_NAME.fullmatch(name[:-5]):
        raise GuardError("Use a simple run name and a simple .json record name.")
    for folder in (EVIDENCE.parent, EVIDENCE, EVIDENCE / run):
        if create:
            folder.mkdir(mode=0o700, exist_ok=True)
        directory(folder)
    return EVIDENCE / run / name


def read_evidence(path, kind):
    data = read_regular(path, path.lstat(), json.load)
    if (not isinstance(data, dict) or type(data.get("version")) is not int or
            data["version"] != VERSION or data.get("kind") != kind):
        raise GuardError("The evidence is from a different tool version or is the wrong type.")
    identity = data.get("project")
    if (not isinstance(identity, dict) or identity.keys() != {"root", "gitdir", "common", "directories"}
            or not isinstance(data.get("data"), dict)):
        raise GuardError("The evidence is incomplete.")
    return data


def write_evidence(run, name, kind, project, data):
    path = evidence_file(run, name, create=True)
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as stream:
        json.dump({"version": VERSION, "kind": kind, "project": project.identity, "data": data},
                  stream, ensure_ascii=True, sort_keys=True, separators=(",", ":"))
        stream.write("\n")
    return path


def same_project(left, right):
    if left != right:
        raise GuardError("The evidence belongs to another project or worktree.")


def inventory(project, index, protected):
    """Walk by depth. Git never receives an ignored directory's descendants."""
    seen = {}
    pending = [(project.root, "", False)]
    tracked = {name_key(name) for name in index}
    protected = {name_key(name) for name in protected}
    while pending:
        entries = []
        for folder, prefix, inherited in pending:
            directory(folder)
            with os.scandir(folder) as children:
                for child in children:
                    key = prefix + child.name
                    if child.name.casefold() == ".git":
                        if prefix and not inherited:
                            raise GuardError("A nested Git worktree needs its own protection record.")
                        if not prefix:
                            continue
                    # On Windows DirEntry.stat can omit file identity/link counts.
                    info = Path(child.path).lstat() if os.name == "nt" else child.stat(follow_symlinks=False)
                    is_tracked = name_key(key) in tracked
                    is_private = name_key(key) in protected
                    if child.name.casefold() == ".gitignore" and not inherited:
                        # Git reads the ignore file to classify its neighbours.
                        if not is_tracked or is_private or not regular(info):
                            raise GuardError("A visible .gitignore must be a tracked regular file.")
                    if is_tracked and is_private:
                        raise GuardError("A previously ignored path is now tracked. Stop the scenario.")
                    entries.append((child.path, key, inherited or is_private, is_tracked, info))
        ignored = project.ignore([key for _, key, private, tracked_here, _ in entries
                                  if not private and not tracked_here])
        pending = []
        for path, key, private, tracked_here, info in entries:
            private = not tracked_here and (private or key in ignored)
            if stat.S_ISDIR(info.st_mode) and not linked(info):
                pending.append((Path(path), key + "/", private))
                seen[key] = ("directory", info)
            else:
                seen[key] = ("ignored files" if private else
                             "tracked files" if tracked_here else "untracked files", info)
    return seen


def fingerprint(project, name, info):
    path = project.root / name
    blob = hashlib.new(project.object_format)
    if stat.S_ISLNK(info.st_mode):
        data = os.fsencode(os.readlink(path))
        if stamp(path.lstat()) != stamp(info):
            raise GuardError("A link changed while recording it.")
        blob.update(f"blob {len(data)}\0".encode("ascii"))
        blob.update(data)
        return {"sha256": hashlib.sha256(data).hexdigest(), "blob": blob.hexdigest(),
                "type": "symlink", "stamp": stamp(info)}

    def hash_bytes(stream):
        sha = hashlib.sha256()
        blob.update(f"blob {info.st_size}\0".encode("ascii"))
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            sha.update(chunk)
            blob.update(chunk)
        return sha.hexdigest()

    sha = read_regular(path, info, hash_bytes)
    executable = os.name != "nt" and bool(info.st_mode & stat.S_IXUSR)
    return {"sha256": sha, "blob": blob.hexdigest(), "type": "file",
            "executable": executable, "mode": stat.S_IMODE(info.st_mode), "stamp": stamp(info)}


def inventory_stamps(entries):
    return {name: (kind, stamp(info)) for name, (kind, info) in entries.items()}


def capture(project, protected=()):
    before = project.snapshot()
    index = before["index"]
    entries = inventory(project, index, protected)
    for kind in ("tracked files", "untracked files", "ignored files", "unstaged"):
        before[kind] = {}
    for name, (kind, info) in entries.items():
        if kind == "ignored files":
            before[kind][name] = [info.st_size, info.st_mtime_ns]
        elif kind != "directory":
            before[kind][name] = fingerprint(project, name, info)
    for name, stages in index.items():
        live = before["tracked files"].get(name)
        indexed = stages.get("0")
        if live is None or indexed is None or live["blob"] != indexed["object"]:
            before["unstaged"][name] = live
        elif (live["type"] == "symlink" and indexed["mode"] != "120000") or (
                os.name != "nt" and indexed["mode"] != "120000"
                and live.get("executable") != (indexed["mode"] == "100755")):
            before["unstaged"][name] = live
    if inventory_stamps(entries) != inventory_stamps(inventory(project, index, protected)):
        raise GuardError("The worktree changed during the record. Stop the writer and record again.")
    after = project.snapshot()
    if any(before[key] != value for key, value in after.items()):
        raise GuardError("Git state changed during the record. Stop the writer and record again.")
    return before


def file_content(item):
    if isinstance(item, dict) and "stamp" in item:
        return {key: value for key, value in item.items() if key != "stamp"}
    return item


def index_refreshed(before, after):
    return before["index storage"] != after["index storage"] and before["index"] == after["index"]


def differences(before, after, allowed):
    if before.keys() != STATE_KINDS or after.keys() != STATE_KINDS:
        raise GuardError("The records do not contain the same complete evidence kinds.")
    refreshed = index_refreshed(before, after)
    for kind in before:
        if kind == "index storage" and refreshed:
            continue
        old, new = before[kind], after[kind]
        if kind in FILE_KINDS:
            if not isinstance(old, dict) or not isinstance(new, dict):
                raise GuardError("The record contains invalid file evidence.")
            paths = [name for name in sorted(old.keys() | new.keys())
                     if name not in old or name not in new
                     or file_content(old[name]) != file_content(new[name])]
            if kind in EDIT_KINDS:
                paths = [name for name in paths if name_key(name) not in allowed]
            if paths:
                yield kind, paths
        elif old != new:
            yield kind, None


def selected_files(record):
    return record["tracked files"] | record["untracked files"]


def checked_path(project, name):
    path = project.root
    for part in file_name(name).split("/")[:-1]:
        path /= part
        directory(path)
    return project.root / name


def require_candidate(snapshot, name):
    key = name_key(name)
    if any(name_key(path) == key for path in snapshot["ignored files"]):
        raise GuardError("A named scenario file is ignored.")
    matches = [item for path, item in selected_files(snapshot).items() if name_key(path) == key]
    if len(matches) > 1 or (matches and matches[0].get("type") != "file"):
        raise GuardError("A named scenario file is ambiguous or is not a regular file.")
    return matches[0] if matches else None


def confirm_path(path, expected):
    info = optional_info(path)
    if expected is None:
        if info is not None:
            raise GuardError("A named scenario file appeared after the record.")
    elif info is None or not regular(info) or stamp(info) != expected["stamp"]:
        raise GuardError("A named scenario file changed after the record.")
    return info


def save(project, baseline, names):
    backups = {}
    for name in names:
        expected = require_candidate(baseline, name)
        path = checked_path(project, name)
        info = confirm_path(path, expected)
        if info is None:
            # A missing path can be ignored by a pattern too.
            if project.ignore([name]):
                raise GuardError("A named scenario file is ignored.")
            backups[name] = None
        else:
            data = read_regular(path, info, lambda stream: stream.read())
            if hashlib.sha256(data).hexdigest() != expected["sha256"]:
                raise GuardError("A named scenario file changed after the record.")
            backups[name] = {"bytes": base64.b64encode(data).decode("ascii"),
                             "sha256": expected["sha256"], "mode": stat.S_IMODE(info.st_mode)}
    return backups


def restore(project, backups, baseline, result):
    names = {name_key(file_name(name)) for name in backups}
    if not names or len(names) != len(backups):
        raise GuardError("The backup contains invalid or duplicate file names.")
    if list(differences(baseline, result, names)):
        raise GuardError("The scenario changed something outside its named files. Stop the scenario.")
    # Compare the whole project again before any edit, including ignore policy.
    current = capture(project, baseline["ignored files"])
    if list(differences(result, current, set())):
        raise GuardError("The project changed after the scenario result. Stop the scenario.")
    operations = []
    for name, saved in backups.items():
        expected_original = require_candidate(baseline, name)
        expected_result = require_candidate(result, name)
        path = checked_path(project, name)
        confirm_path(path, expected_result)
        if saved is None:
            if expected_original is not None:
                raise GuardError("The backup is missing the original file.")
            data = None
        else:
            data = base64.b64decode(saved["bytes"], validate=True)
            if (expected_original is None or hashlib.sha256(data).hexdigest() != saved["sha256"]
                    or saved["sha256"] != expected_original["sha256"]
                    or saved["mode"] != stat.S_IMODE(expected_original["stamp"][2])):
                raise GuardError("A saved file does not match its starting record.")
        if file_content(expected_original) != file_content(expected_result):
            operations.append((name, expected_result, saved, data))

    for name, expected, saved, data in operations:
        path = checked_path(project, name)
        info = confirm_path(path, expected)
        if saved is None:
            path.unlink()
            continue
        if info is None:
            with path.open("xb") as stream:
                stream.write(data)
        else:
            flags = os.O_RDWR | getattr(os, "O_BINARY", 0) | getattr(os, "O_NOFOLLOW", 0)
            flags |= getattr(os, "O_NONBLOCK", 0)
            with os.fdopen(os.open(path, flags), "r+b") as stream:
                opened = os.fstat(stream.fileno())
                if not same_handle(opened, expected["stamp"]) or digest(stream) != expected["sha256"]:
                    raise GuardError("A named scenario file changed before restoration.")
                if stamp(os.fstat(stream.fileno())) != stamp(opened) or stamp(path.lstat()) != expected["stamp"]:
                    raise GuardError("A named scenario file changed before restoration.")
                stream.seek(0)
                stream.write(data)
                stream.truncate()
        os.chmod(path, saved["mode"])
    return len(operations)


def arguments():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for verb in ("record", "compare", "save", "restore"):
        sub = commands.add_parser(verb)
        sub.add_argument("--run", required=True)
        if verb != "compare":
            sub.add_argument("--project", required=True, type=Path)
        if verb == "record":
            sub.add_argument("record")
            sub.add_argument("--baseline")
        if verb in ("compare", "restore"):
            sub.add_argument("baseline")
            sub.add_argument("result")
        if verb == "compare":
            sub.add_argument("--allow", action="append", type=file_name, default=[])
        if verb in ("save", "restore"):
            sub.add_argument("backup")
        if verb == "save":
            sub.add_argument("baseline")
            sub.add_argument("--file", action="append", type=file_name, required=True)
    return parser


def run(args):
    def evidence(name, kind="record"):
        return read_evidence(evidence_file(args.run, name), kind)

    if args.command == "compare":
        baseline, result = evidence(args.baseline), evidence(args.result)
        same_project(baseline["project"], result["project"])
        allowed = {name_key(path) for path in args.allow}
        delta = list(differences(baseline["data"], result["data"], set()))
        unexpected = False
        tracked = {name_key(name) for record in (baseline, result)
                   for name in record["data"]["tracked files"].keys() | record["data"]["index"].keys()}
        for kind, paths in delta:
            if paths is None:
                print(f"{kind}: changed")
                unexpected = True
            else:
                permitted = {name for name in paths if kind in EDIT_KINDS and name_key(name) in allowed}
                unexpected |= len(permitted) != len(paths)
                suffix = f" ({len(permitted)} allowed)" if permitted else ""
                print(f"{kind}: {len(paths)} changed{suffix}")
                if kind == "ignored files":
                    print(f"  See private records under artifacts/user-scenarios/{args.run}/")
                    continue
                for name in paths:
                    if name_key(name) in tracked or name_key(name) in allowed:
                        print("  " + json.dumps(name, ensure_ascii=True))
        if index_refreshed(baseline["data"], result["data"]):
            print("Index file refreshed, staged content unchanged.")
        elif not unexpected:
            print("No unexpected differences.")
        return int(unexpected)

    directory(args.project.absolute())
    project = GitProject(args.project.resolve(strict=True), EVIDENCE)
    baseline = evidence(args.baseline) if args.baseline else None
    if baseline:
        same_project(project.identity, baseline["project"])
    if args.command == "record":
        state = capture(project, baseline["data"]["ignored files"] if baseline else ())
        output = write_evidence(args.run, args.record, "record", project, state)
        counts = ", ".join(f"{len(state[kind])} {kind}"
                           for kind in ("tracked files", "untracked files", "ignored files"))
        print(f"Recorded {counts} in {output.relative_to(EVIDENCE.parent.parent).as_posix()}")
    elif args.command == "save":
        if len({name_key(name) for name in args.file}) != len(args.file):
            raise GuardError("Name each scenario file once.")
        state = capture(project, baseline["data"]["ignored files"])
        if list(differences(baseline["data"], state, set())):
            raise GuardError("The project changed after the starting record. Stop the scenario.")
        backups = save(project, state, args.file)
        output = write_evidence(args.run, args.backup, "backup", project, backups)
        print(f"Saved {len(backups)} named files in {output.relative_to(EVIDENCE.parent.parent).as_posix()}")
    else:
        result, backups = evidence(args.result), evidence(args.backup, "backup")
        same_project(project.identity, result["project"])
        same_project(project.identity, backups["project"])
        count = restore(project, backups["data"], baseline["data"], result["data"])
        print(f"Restored {count} named files. Take another record and compare it with the baseline.")
    return 0


def main():
    try:
        return run(arguments().parse_args())
    except GuardError as error:
        print(f"Project protection stopped: {error}", file=sys.stderr)
    except (OSError, KeyError, ValueError, TypeError, binascii.Error):
        # Exception messages can contain private source paths, command output, or
        # contents of malformed evidence. Keep them out of the terminal transcript.
        print("Project protection stopped: an item or record could not be read or written.",
              file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())
