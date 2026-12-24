# SPDX-License-Identifier: Apache-2.0
"""Read Git state and file metadata without refreshing the project index."""

import hashlib
import os
from pathlib import Path, PureWindowsPath
import re
import stat
import subprocess


class GuardError(Exception):
    """A check could not establish safe, complete evidence."""


def stamp(info):
    return [info.st_dev, info.st_ino, info.st_mode, info.st_nlink,
            info.st_size, info.st_mtime_ns, info.st_ctime_ns]


def same_handle(info, expected_stamp):
    identity = stamp(info)
    if os.name != "nt":
        return identity == expected_stamp
    # Windows reports different creation/change times across these APIs.
    # Only the path-based stat can derive execute bits from the extension.
    mode_mask = ~(stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
    expected = expected_stamp[:6]
    expected[2] &= mode_mask
    identity[2] &= mode_mask
    return identity[:6] == expected


def linked(info):
    return bool(getattr(info, "st_file_attributes", 0)
                & stat.FILE_ATTRIBUTE_REPARSE_POINT) or stat.S_ISLNK(info.st_mode)


def regular(info):
    return stat.S_ISREG(info.st_mode) and not linked(info) and info.st_nlink == 1


def reserved_name(part):
    """Tell whether Windows treats one path component as a device or alters it."""
    if hasattr(os.path, "isreserved"):  # Python 3.13
        return os.path.isreserved(part)
    return part.endswith((".", " ")) or PureWindowsPath(part).is_reserved()


def directory(path):
    info = path.lstat()
    if not stat.S_ISDIR(info.st_mode) or linked(info):
        raise GuardError("A required directory is linked or is not a directory.")
    return info


def read_regular(path, expected, consume):
    if not regular(expected):
        raise GuardError("A file is not a single-linked regular file.")
    flags = os.O_RDONLY | getattr(os, "O_BINARY", 0) | getattr(os, "O_NOFOLLOW", 0)
    flags |= getattr(os, "O_NONBLOCK", 0)
    with os.fdopen(os.open(path, flags), "rb") as stream:
        opened = os.fstat(stream.fileno())
        if not same_handle(opened, stamp(expected)):
            raise GuardError("A file changed before it could be read.")
        result = consume(stream)
        if stamp(os.fstat(stream.fileno())) != stamp(opened):
            raise GuardError("A file changed while it was being read.")
    if stamp(path.lstat()) != stamp(expected):
        raise GuardError("A file changed while it was being read.")
    return result


def digest(stream):
    return hashlib.file_digest(stream, "sha256").hexdigest()


def optional_info(path):
    try:
        return path.lstat()
    except FileNotFoundError:
        return None


def private_metadata(root, names, *, modes=False):
    """Hash Git's own metadata, or report any failure without exposing paths."""
    found = {}

    def visit(path, name):
        info = optional_info(path)
        if info is None:
            return
        if stat.S_ISDIR(info.st_mode) and not linked(info):
            for child in path.iterdir():
                visit(child, name + "/" + child.name)
        else:
            sha = read_regular(path, info, digest)
            found[name] = [sha, stat.S_IMODE(info.st_mode)] if modes else sha

    for name in names:
        visit(root / name, name)
    return found


def git(cwd, *args, payload=None, okay=(0,), git_dir=None):
    env = {key: value for key, value in os.environ.items() if not key.upper().startswith("GIT_")}
    env.update(GIT_OPTIONAL_LOCKS="0", GIT_NO_LAZY_FETCH="1", GIT_NO_REPLACE_OBJECTS="1",
               GIT_TERMINAL_PROMPT="0")
    command = ["git", "--no-optional-locks", "--no-pager", "-c", "core.fsmonitor=false"]
    if git_dir is not None:
        command.extend(("--git-dir", str(git_dir), "--bare"))
    result = subprocess.run(
        [*command, *args],
        cwd=cwd, input=payload, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        env=env, check=False,
    )
    if result.returncode not in okay:
        raise GuardError(f"Git could not read {args[0]} (exit {result.returncode}).")
    return result.stdout


def absolute_from(root, value):
    path = Path(os.fsdecode(value))
    return Path(os.path.abspath(root / path))


def nul(data):
    return data.rstrip(b"\0").split(b"\0") if data else []


# git ls-files --stage --debug -z prints NUL-terminated paths followed by
# unsigned stat fields and hexadecimal flags. Reject an unfamiliar layout
# instead of treating unread flags as unset.
INDEX_DEBUG_ENTRY = re.compile(
    rb"([0-7]{6}) ([0-9a-f]{40}|[0-9a-f]{64}) ([0-3])\t([^\0]+)\0"
    rb"  ctime: [0-9]+:[0-9]+\n"
    rb"  mtime: [0-9]+:[0-9]+\n"
    rb"  dev: [0-9]+\tino: [0-9]+\n"
    rb"  uid: [0-9]+\tgid: [0-9]+\n"
    rb"  size: [0-9]+\tflags: ([0-9a-fA-F]+)\n"
)

# Git's CE_VALID, CE_SKIP_WORKTREE and CE_INTENT_TO_ADD.
INDEX_FLAGS = ((0x00008000, "assume-unchanged"), (0x40000000, "skip-worktree"),
               (0x20000000, "intent-to-add"))


def logical_index(output):
    index = {}
    offset = 0
    while offset < len(output):
        match = INDEX_DEBUG_ENTRY.match(output, offset)
        if match is None:
            raise GuardError("Git did not report index entry flags in the expected format.")
        mode, oid, stage, name, flags = match.groups()
        flag_bits = int(flags, 16)
        entries = index.setdefault(os.fsdecode(name), {})
        key = stage.decode("ascii")
        if key in entries:
            raise GuardError("Git reported a duplicate index entry.")
        entries[key] = {
            "mode": mode.decode("ascii"), "object": oid.decode("ascii"),
            "flags": [label for mask, label in INDEX_FLAGS if flag_bits & mask],
        }
        offset = match.end()
    return index


def object_packs(common):
    objects = common / "objects"
    directory(objects)
    packs = objects / "pack"
    if optional_info(packs) is None:
        return {}
    directory(packs)
    entries = {}
    for path in packs.iterdir():
        info = path.lstat()
        entries[path.name] = [info.st_size, info.st_mtime_ns]
    return entries


WORKTREE_HISTORY = ("logs", "ORIG_HEAD", "MERGE_HEAD", "REBASE_HEAD",
                    "CHERRY_PICK_HEAD", "REVERT_HEAD", "BISECT_LOG", "FETCH_HEAD")


class GitProject:
    def __init__(self, root, evidence_root):
        self.root = root
        directory(root)
        self.gitdir = self.metadata_path(root / ".git", b"gitdir: ")
        common_file = self.gitdir / "commondir"
        self.common = self.metadata_path(common_file, b"") if optional_info(common_file) else self.gitdir
        for path in (self.root, self.gitdir, self.common):
            if evidence_root.is_relative_to(path) or path.is_relative_to(evidence_root):
                raise GuardError("The project and the evidence directory must be separate.")
        if self.gitdir.is_relative_to(root) and self.gitdir != root / ".git":
            raise GuardError("Git metadata points into the test project worktree.")
        if self.common.is_relative_to(root) and self.common != root / ".git":
            raise GuardError("Git metadata points into the test project worktree.")
        self.check_configuration()
        if self.call("rev-parse", "--is-inside-work-tree") != b"true\n":
            raise GuardError("Choose the root of a Git worktree.")
        if absolute_from(root, self.call("rev-parse", "--show-toplevel").rstrip(b"\r\n")).resolve() != root:
            raise GuardError("Choose the root of a Git worktree.")
        self.object_format = self.call("rev-parse", "--show-object-format").strip().decode("ascii")
        if self.object_format not in ("sha1", "sha256"):
            raise GuardError("This Git object format is unsupported.")
        self.identity = {"root": str(root), "gitdir": str(self.gitdir),
                         "common": str(self.common),
                         "directories": [stamp(directory(p))[:2]
                                         for p in (root, self.gitdir, self.common)]}

    @staticmethod
    def metadata_path(path, prefix):
        info = path.lstat()
        if stat.S_ISDIR(info.st_mode) and not linked(info) and prefix:
            return path.resolve()
        raw = read_regular(path, info, lambda stream: stream.read()).rstrip(b"\r\n")
        if not raw.startswith(prefix) or not raw[len(prefix):] or b"\n" in raw or b"\0" in raw:
            raise GuardError("Git metadata has an invalid directory pointer.")
        target = absolute_from(path.parent, raw[len(prefix):])
        directory(target)
        return target.resolve()

    def call(self, *args, **kwargs):
        return git(self.root, *args, **kwargs)

    def check_config_file(self, path):
        info = optional_info(path)
        if info is None:
            return
        if not regular(info):
            raise GuardError("Git configuration is linked or unreadable.")
        keys = self.call("config", "--file", str(path), "--no-includes",
                         "--null", "--name-only", "--list")
        if any(key.lower().startswith((b"include.", b"includeif.")) for key in nul(keys)):
            raise GuardError("Git configuration includes are unsupported for project protection.")

    def check_configuration(self):
        # An include could direct Git to open a private worktree file.
        for path in {self.common / "config", self.gitdir / "config.worktree"}:
            self.check_config_file(path)
        # Git loads the user's normal ignore rules. Do not let them point back
        # into the project or use a repository file as a second ignore source.
        for value in nul(self.call("config", "--null", "--type=path", "--get-all", "core.excludesFile",
                                   okay=(0, 1))):
            if absolute_from(self.root, value).resolve().is_relative_to(self.root):
                raise GuardError("The configured Git excludes file is inside the project.")

    def ignore(self, names):
        if not names:
            return set()
        output = self.call("check-ignore", "-z", "--stdin",
                           payload=b"".join(os.fsencode(name) + b"\0" for name in names),
                           okay=(0, 1))
        return {os.fsdecode(name) for name in nul(output)}

    def nested_gitdirs(self, worktrees, roots):
        listed = {absolute_from(self.root, os.fsencode(entry.removeprefix("worktree ")))
                  for entry in worktrees if entry.startswith("worktree ")}
        wanted = {}
        for name, visible in roots.items():
            folder = self.root / name
            if visible and folder in listed:
                marker = folder / ".git"
                info = marker.lstat()
                if stat.S_ISREG(info.st_mode) and not linked(info):
                    wanted[marker] = name
        if not wanted:
            return {}
        registrations = self.common / "worktrees"
        directory(registrations)
        found = {}
        for gitdir in registrations.iterdir():
            info = gitdir.lstat()
            if linked(info):
                raise GuardError("A linked worktree has a redirected Git registration.")
            if not stat.S_ISDIR(info.st_mode):
                continue
            backlink = gitdir / "gitdir"
            info = optional_info(backlink)
            if info is None:
                continue
            raw = read_regular(backlink, info, lambda stream: stream.read()).rstrip(b"\r\n")
            name = wanted.get(absolute_from(gitdir, raw))
            if name is not None:
                if name in found:
                    raise GuardError("A nested worktree has duplicate Git registrations.")
                common = gitdir / "commondir"
                target = read_regular(common, common.lstat(), lambda stream: stream.read()).rstrip(b"\r\n")
                if absolute_from(gitdir, target) != self.common:
                    raise GuardError("A nested worktree points to a different common Git directory.")
                found[name] = gitdir
        if set(found) != set(wanted.values()):
            raise GuardError("A visible nested worktree's Git registration could not be verified.")
        return found

    def capture_nested_worktrees(self, state, roots):
        indexes = {}
        storage = {}
        history = {}
        for name, gitdir in self.nested_gitdirs(state["worktrees"], roots).items():
            self.check_config_file(gitdir / "config.worktree")
            storage[name] = private_metadata(gitdir, ["index"])
            # Bare, with an explicit registration directory, so Git reads the
            # linked index and its split-index data without opening its worktree.
            indexes[name] = logical_index(self.call("ls-files", "--stage", "--debug", "-z",
                                                    git_dir=gitdir))
            if any(entry["mode"] == "160000" for stages in indexes[name].values()
                   for entry in stages.values()):
                raise GuardError("Submodules require a separately protected test project.")
            history[name] = private_metadata(gitdir, WORKTREE_HISTORY)
        state["nested worktree indexes"] = indexes
        state["index storage"]["nested"] = storage
        state["Git history"]["nested"] = history


    def snapshot(self):
        self.check_configuration()
        head = self.call("rev-parse", "--verify", "--quiet", "HEAD", okay=(0, 1)).strip()
        symbolic = self.call("symbolic-ref", "--quiet", "HEAD", okay=(0, 1)).strip()
        refs = {}
        for line in self.call("for-each-ref", "--format=%(refname)%00%(objectname)%00%(symref)").splitlines():
            name, oid, target = line.split(b"\0")
            refs[os.fsdecode(name)] = [oid.decode("ascii"), os.fsdecode(target)]
        index = logical_index(self.call("ls-files", "--stage", "--debug", "-z"))
        tree = {}
        if head:
            for item in nul(self.call("ls-tree", "-r", "-z", "--full-tree", head.decode("ascii"))):
                header, name = item.split(b"\t", 1)
                mode, _, oid = header.decode("ascii").split()
                tree[os.fsdecode(name)] = [mode, oid]
        hooks_path = absolute_from(self.root, self.call("rev-parse", "--git-path", "hooks").rstrip(b"\r\n"))
        selected_hooks = hooks_path.resolve()
        if selected_hooks != hooks_path:
            raise GuardError("The Git hooks directory has a linked path.")
        if (hooks_path.is_relative_to(self.root) and
                not hooks_path.is_relative_to(self.gitdir) and not hooks_path.is_relative_to(self.common)):
            raise GuardError("The configured Git hooks directory is inside the project worktree.")
        if any(entry["mode"] == "160000" for stages in index.values() for entry in stages.values()):
            raise GuardError("Submodules require a separately protected test project.")
        stash = []
        if "refs/stash" in refs:
            stash = [os.fsdecode(entry) for entry in
                     nul(self.call("reflog", "show", "-z", "--format=%H%x00%gs", "refs/stash"))]
        groups = {"branches": {}, "tags": {}, "remote refs": {}, "other refs": {}}
        for prefix, section in (("refs/heads/", "branches"), ("refs/tags/", "tags"),
                                ("refs/remotes/", "remote refs")):
            groups[section] = {name: entry for name, entry in refs.items() if name.startswith(prefix)}
        known = set(groups["branches"]) | set(groups["tags"]) | set(groups["remote refs"]) | {"refs/stash"}
        groups["other refs"] = {name: entry for name, entry in refs.items() if name not in known}
        staged = {}
        for name in index.keys() | tree.keys():
            content = {stage: [entry["mode"], entry["object"]]
                       for stage, entry in index.get(name, {}).items()}
            if content != {"0": tree.get(name)}:
                staged[name] = content
        state = {
            "HEAD": [os.fsdecode(symbolic), head.decode("ascii")],
            **groups,
            "stash": [refs.get("refs/stash"), stash],
            "configuration": {
                "common": private_metadata(self.common, ["config", "info/exclude", "info/attributes"]),
                "worktree": private_metadata(self.gitdir, ["config.worktree"]),
                "effective": hashlib.sha256(self.call("config", "--null", "--list")).hexdigest(),
            },
            "hooks": {"path": str(hooks_path), "entries": private_metadata(hooks_path, ["."], modes=True)},
            "worktrees": [os.fsdecode(entry) for entry in
                          nul(self.call("worktree", "list", "--porcelain", "-z"))],
            "Git history": {"common": private_metadata(self.common, ["logs"]),
                            "worktree": private_metadata(self.gitdir, WORKTREE_HISTORY)},
            "Git storage": {"packed refs": private_metadata(self.common, ["packed-refs"]),
                            "object packs": object_packs(self.common)},
            "index": index,
            "index storage": private_metadata(self.gitdir, ["index"]),
            "staged": staged,
        }
        return state
