# SPDX-License-Identifier: Apache-2.0
"""Reorganize docs/ from a reviewed move map, and keep every reference valid.

Inputs, beside this file:

- move-map.txt: `old => new [flags]`. A path ending in `/` is a directory rule
  and covers every tracked file under it, including files added later. The
  most specific rule wins. `=` as the new path keeps a path in place inside a
  moved directory. The flag `no-retarget` moves a file without repointing
  references to it (the old path receives a new file).
- exclusions.txt: files that are never edited, links that are not checked.
- literal-edits.txt: `path :: old text => new text`, for the few path spellings
  the scanners cannot see (a relative link built inside a script, for example).

    python scripts/dev/docs-reorg/docs_reorg.py plan [--verbose]   # dry run
    python scripts/dev/docs-reorg/docs_reorg.py apply              # git mv, edits
    python scripts/dev/docs-reorg/docs_reorg.py check              # exit 1 on a problem

`--map <file>` runs another move map in place of move-map.txt, for a later set
of moves. The shared exclusions.txt still applies. Beside the named map,
`<name>.exclusions.txt` adds exclusions and `<name>.literal-edits.txt` gives its
literal edits (`<name>` is the map's file name without `.txt`); the literal
edits of move-map.txt are not used with a named map. The map and the inputs
beside it are never edited, wherever they are kept.

`apply` computes every edit against the old locations, then moves, then writes.
Files are handled as bytes, so line endings, byte-order marks and non-UTF-8
files are kept; only the ASCII path span that changes is replaced.

Two kinds of reference are rewritten:

- relative links in tracked .md and .html files: inline `](target)`, reference
  definitions and `href`/`src` attributes. Links out of a moved file are
  recomputed from its new location;
- repository-relative path strings (`docs/...`, with `/` or `\\`) in every
  other place: prose, code comments, scripts, manifests, and `main` branch
  GitHub URLs. A path below another folder (`server/docs/...`), an absolute
  local path, a URL pinned to a tag or commit, and a path in a commit
  (`git show <commit>:docs/...`) are left alone.

Running it again is safe: files already at their new path are skipped, and the
string pass is driven by the map, not by what moved in this run.
"""
import argparse
from collections import Counter
import fnmatch
from pathlib import Path
import posixpath
import re
import subprocess
import sys
from urllib.parse import unquote

ROOT = Path(__file__).resolve().parents[3]
HERE = Path(__file__).resolve().parent
SELF_DIR = "scripts/dev/docs-reorg/"
MAX_BYTES = 8 * 1024 * 1024

LINK_SUFFIXES = {".md", ".html"}
BINARY_SUFFIXES = {".png", ".jpg", ".jpeg", ".gif", ".ico", ".pdf", ".docx", ".xlsx", ".pptx", ".zip", ".gz",
                   ".safetensors", ".woff", ".woff2", ".ttf", ".icns", ".bmp", ".webp", ".lock", ".bin", ".exe", ".dll"}
SCHEME = re.compile(rb"^[A-Za-z][A-Za-z0-9+.-]*:")
INLINE = re.compile(rb"\]\(\s*(<[^>\r\n]*>|[^)\s]+)")
REFDEF = re.compile(rb"^[ ]{0,3}\[[^\]\r\n]+\]:[ \t]*(<[^>\r\n]*>|\S+)", re.MULTILINE)
ATTR = re.compile(rb"""\b(?:href|src)\s*=\s*(?:"([^"]*)"|'([^']*)')""", re.IGNORECASE)
TOKEN = re.compile(rb"docs(?:/|\\\\|\\)[A-Za-z0-9_][A-Za-z0-9_.\-/\\]*")
PREFIX_STOP = re.compile(rb"[\s\"'`()<>\[\]{},;=|!?*^]")
RELATIVE_PREFIX = re.compile(rb"^(?:[/\\]+)?(?:\.{1,2}(?:/|\\\\|\\)+)*$")
# `git show <commit>:docs/...` names the file as it was in that commit.
PINNED_REVISION = re.compile(rb"(?:^|[^0-9A-Za-z])(?:[0-9a-f]{7,40}|HEAD|v\d+(?:\.\d+)*)(?:[~^]\d*)*:$")
MAIN_URL = re.compile(rb"(?:github\.com/iokaio/airk/(?:blob|tree)/main/|raw\.githubusercontent\.com/iokaio/airk/main/)$")


def git(root, *args):
    return subprocess.run(["git", *args], cwd=root, capture_output=True, check=True).stdout.decode("utf-8")


def tracked(root):
    return git(root, "-c", "core.quotepath=off", "ls-files", "-z").split("\0")[:-1]


class Config:
    def __init__(self, here=HERE, move_map=None):
        """Read move-map.txt and its inputs, or a named map and the inputs beside it."""
        if move_map is None:
            map_file = here / "move-map.txt"
            exclusion_files = [here / "exclusions.txt"]
            literal_file = here / "literal-edits.txt"
        else:
            map_file = Path(move_map)
            stem = map_file.name[:-4] if map_file.name.endswith(".txt") else map_file.name
            exclusion_files = [here / "exclusions.txt", map_file.with_name(stem + ".exclusions.txt")]
            literal_file = map_file.with_name(stem + ".literal-edits.txt")
            if not map_file.is_file():
                raise SystemExit(f"{map_file}: no such move map")
        # The inputs name old paths on purpose, so the string pass never edits them.
        self.inputs = {path.resolve() for path in (map_file, literal_file, *exclusion_files)}
        self.rules = []            # (old, new, flags)
        self.no_edit = []          # globs of files never edited; a reference found there blocks apply
        self.frozen = []           # globs of dated data never edited; references there are not live
        self.no_link_check = []    # globs of files whose links are not checked
        self.link_ok = set()       # (file, target) pairs accepted as unresolved
        self.literals = []         # (path, old, new)
        for number, line in enumerate(map_file.read_text(encoding="utf-8").splitlines(), 1):
            if not line.strip() or line.startswith("#"):
                continue
            old, arrow, rest = line.partition(" => ")
            if not arrow:
                raise SystemExit(f"{map_file.name}:{number}: expected 'old => new'")
            old, parts = old.strip(), rest.split()
            new, flags = parts[0], set(parts[1:])
            if new == "=":
                new = old
            if old.endswith("/") != new.endswith("/"):
                raise SystemExit(f"{map_file.name}:{number}: a directory rule needs a directory on both sides")
            self.rules.append((old, new, flags))
        for exclusion_file in exclusion_files:
            if not exclusion_file.is_file():
                if exclusion_file.parent == here and exclusion_file.name == "exclusions.txt":
                    raise SystemExit(f"{exclusion_file}: the shared exclusions are missing")
                continue
            for line in exclusion_file.read_text(encoding="utf-8").splitlines():
                line = line.split("#", 1)[0].strip() if not line.startswith("link-ok") else line.strip()
                if not line:
                    continue
                kind, _, rest = line.partition(" ")
                rest = rest.strip()
                if kind == "no-edit":
                    self.no_edit.append(rest)
                elif kind == "frozen":
                    self.frozen.append(rest)
                elif kind == "no-link-check":
                    self.no_link_check.append(rest)
                elif kind == "link-ok":
                    path, _, target = rest.partition(" ")
                    self.link_ok.add((path, target.strip()))
                else:
                    raise SystemExit(f"{exclusion_file.name}: unknown entry {line!r}")
        if literal_file.is_file():
            for line in literal_file.read_text(encoding="utf-8").splitlines():
                if not line.strip() or line.startswith("#"):
                    continue
                path, _, rest = line.partition(" :: ")
                old, _, new = rest.partition(" => ")
                self.literals.append((path.strip(), old.encode("utf-8"), new.encode("utf-8")))

    def excluded(self, path):
        return any(fnmatch.fnmatchcase(path, glob) for glob in self.no_edit)

    def is_frozen(self, path):
        return any(fnmatch.fnmatchcase(path, glob) for glob in self.frozen)

    def link_unchecked(self, path):
        return any(fnmatch.fnmatchcase(path, glob) for glob in self.no_link_check)


class Layout:
    """Old and new paths for the tracked tree, from the rules."""

    def __init__(self, config, files, root):
        self.files = set(files)
        self.pending = {}        # old -> new, file still at its old path
        self.mapping = {}        # old -> new, pending or already applied
        self.keep_target = set() # old paths whose inbound references stay
        self.problems = []
        file_rules = {old: (new, flags) for old, new, flags in config.rules if not old.endswith("/")}
        dir_rules = sorted(((old, new, flags) for old, new, flags in config.rules if old.endswith("/")),
                           key=lambda rule: len(rule[0]), reverse=True)
        by_new = sorted(dir_rules, key=lambda rule: len(rule[1]), reverse=True)
        new_files = {new: (old, flags) for old, (new, flags) in file_rules.items()}

        def forward(path):
            if path in file_rules:
                return file_rules[path]
            for old, new, flags in dir_rules:
                if path.startswith(old):
                    return new + path[len(old):], flags
            return None

        for path in files:
            if not (root / path).is_file():
                continue
            result = forward(path)
            if result and result[0] != path:
                new, flags = result
                if "no-retarget" in flags:
                    self.keep_target.add(path)
                if new in self.files or (root / new).exists():
                    if "no-retarget" not in flags:
                        self.problems.append(f"both paths exist: {path} and {new}")
                    continue
                self.pending[path] = new
                self.mapping[path] = new
        pinned = {path for path in files if forward(path) and forward(path)[0] == path}
        for path in files:  # already applied: derive the old path from the new one
            if path in self.pending or path in pinned:
                continue
            old = None
            if path in new_files:
                old, flags = new_files[path]
            else:
                for rule_old, rule_new, flags in by_new:
                    if rule_old != rule_new and path.startswith(rule_new):
                        candidate = rule_old + path[len(rule_new):]
                        if candidate not in file_rules:
                            old = candidate
                        break
            if old and old != path and old not in self.mapping and "no-retarget" not in flags:
                if old not in self.files:
                    self.mapping[old] = path
        for old in self.keep_target:
            self.mapping.pop(old, None)
        targets = Counter(self.pending.values())
        self.problems += [f"two files map to {new}" for new, count in targets.items() if count > 1]
        # Directories that move as a whole: a directory rule, and each directory below it,
        # when no tracked file stays behind. A file rule never renames its folder for others.
        self.dirs = {}
        stay = set()
        for path in files:
            if path not in self.pending and (root / path).is_file():
                parent = posixpath.dirname(path)
                while parent:
                    stay.add(parent)
                    parent = posixpath.dirname(parent)
        for rule_old, rule_new, _flags in dir_rules:
            if rule_old == rule_new:
                continue
            candidates = {rule_old.rstrip("/")}
            for old in self.mapping:
                if old.startswith(rule_old):
                    parent = posixpath.dirname(old)
                    while len(parent) >= len(rule_old):
                        candidates.add(parent)
                        parent = posixpath.dirname(parent)
            for old_dir in candidates:
                if old_dir in stay or old_dir in self.dirs:
                    continue
                if forward(old_dir + "/probe")[0] == rule_new + (old_dir + "/probe")[len(rule_old):]:
                    self.dirs[old_dir] = (rule_new + (old_dir + "/")[len(rule_old):]).rstrip("/")

    def target(self, path, exists):
        """New location of a referenced path, or the path itself."""
        if path in self.keep_target:
            return path
        if path in self.pending:
            return self.pending[path]
        # A directory that moves as a whole is retargeted before the existence test:
        # before apply it still exists at the old path, and git mv can leave it behind empty.
        if path in self.dirs:
            return self.dirs[path]
        if exists(path):
            return path
        if path in self.mapping:
            return self.mapping[path]
        return path


def link_targets(data, suffix):
    spans = []
    if suffix == ".md":
        for match in INLINE.finditer(data):
            spans.append(("inline", match.start(1), match.end(1)))
        for match in REFDEF.finditer(data):
            spans.append(("reference", match.start(1), match.end(1)))
    for match in ATTR.finditer(data):
        group = 1 if match.group(1) is not None else 2
        spans.append(("attribute", match.start(group), match.end(group)))
    return spans


def split_target(raw):
    if raw.startswith(b"<") and raw.endswith(b">"):
        raw = raw[1:-1]
    if not raw or raw.startswith((b"#", b"/")) or SCHEME.match(raw):
        return None
    try:
        text = raw.decode("ascii")
    except UnicodeDecodeError:
        return None
    cut = min((index for index in (text.find("#"), text.find("?")) if index >= 0), default=len(text))
    return text[:cut], text[cut:]


def resolve(from_file, path):
    return posixpath.normpath(posixpath.join(posixpath.dirname(from_file), unquote(path)))


def relative(from_file, to_path):
    return posixpath.relpath(to_path, posixpath.dirname(from_file) or ".")


def is_text(path, data):
    return posixpath.splitext(path)[1].lower() not in BINARY_SUFFIXES and b"\0" not in data[:8192]


class Plan:
    def __init__(self):
        self.edits = {}            # current path -> [(start, end, bytes)]
        self.counts = Counter()
        self.notes = []            # (path, line, text) reviewed in --verbose
        self.blocked = []          # references in files that are never edited
        self.problems = []


def line_of(data, offset):
    return data.count(b"\n", 0, offset) + 1


def line_text(data, offset):
    start = data.rfind(b"\n", 0, offset) + 1
    end = data.find(b"\n", offset)
    return data[start:end if end >= 0 else len(data)].decode("utf-8", "replace").strip()[:200]


def build_plan(root, config, layout):
    plan = Plan()
    plan.problems += layout.problems
    old_files = set(layout.mapping)
    known_dirs = set(layout.dirs)

    def exists(path):
        return path in layout.files or (root / path).exists()

    for path in sorted(layout.files):
        full = root / path
        if not full.is_file() or full.stat().st_size > MAX_BYTES:
            continue
        data = full.read_bytes()
        if not is_text(path, data) or config.is_frozen(path) or path.startswith(SELF_DIR):
            continue
        if full.resolve() in config.inputs:
            continue
        suffix = posixpath.splitext(path)[1].lower()
        final = layout.pending.get(path, path)
        locked = config.excluded(path)
        edits, covered = [], []
        if suffix in LINK_SUFFIXES:
            for kind, start, end in link_targets(data, suffix):
                covered.append((start, end))
                parts = split_target(data[start:end])
                if parts is None or not parts[0]:
                    continue
                target, tail = parts
                resolved = resolve(path, target)
                if resolved.startswith("../") or resolved == "..":
                    continue
                destination = layout.target(resolved, exists)
                if destination == resolved and final == path:
                    continue
                updated = relative(final, destination)
                if target.endswith("/") and not updated.endswith("/"):
                    updated += "/"
                if posixpath.normpath(updated) == posixpath.normpath(unquote(target)):
                    continue
                raw = data[start:end]
                inner = start + 1 if raw.startswith(b"<") else start
                edits.append((inner, inner + len(target.encode()), updated.encode(), kind))
        for match in TOKEN.finditer(data):
            start = match.start()
            if any(begin <= start < end for begin, end in covered):
                # A link target is handled above, except a main-branch URL.
                if not MAIN_URL.search(data[max(0, start - 80):start]):
                    continue
            raw = match.group(0)
            double = b"\\\\" in raw
            text = raw.decode("ascii").replace("\\\\", "/").replace("\\", "/")
            back = b"\\" in raw
            core = text
            while core and core not in old_files and core not in known_dirs:
                if core[-1] in "./-":
                    core = core[:-1]
                else:
                    break
            new = None
            if core in old_files:
                new = layout.mapping[core]
            elif core in known_dirs:
                new = layout.dirs[core]
            else:
                # A path below a directory that moved as a whole, not a tracked file (a glob, a deleted file).
                probe = posixpath.dirname(text.rstrip("/"))
                while probe and probe != "docs":
                    if probe in known_dirs and not exists(text.rstrip("./-")):
                        core = text.rstrip("./-") if text.rstrip("./-").startswith(probe + "/") else None
                        if core:
                            new = layout.dirs[probe] + core[len(probe):]
                        break
                    probe = posixpath.dirname(probe)
            if not new or new == core:
                continue
            before = data[max(0, start - 200):start]
            stop = None
            for found in PREFIX_STOP.finditer(before):
                stop = found
            prefix = before[stop.end():] if stop else before
            if prefix and not RELATIVE_PREFIX.match(prefix) and not MAIN_URL.search(before):
                if prefix[-1:] in (b"/", b"\\") or re.match(rb"[\w.~-]", prefix[-1:]):
                    continue
                if PINNED_REVISION.search(prefix):
                    continue
            # Rebuild the matched span in the separator style it used.
            if back:
                separator = "\\\\" if double else "\\"
                new_text = new.replace("/", separator)
                length = len(core.replace("/", separator))
            else:
                new_text, length = new, len(core)
            edits.append((start, start + length, new_text.encode(), "path_string"))
        if not edits:
            continue
        if locked:
            for start, _end, _value, kind in edits:
                plan.blocked.append((path, line_of(data, start), line_text(data, start)))
            continue
        seen, clean = set(), []
        for start, end, value, kind in sorted(edits):
            if start in seen:
                continue
            seen.add(start)
            clean.append((start, end, value))
            plan.counts[kind] += 1
            if kind == "path_string" and suffix not in LINK_SUFFIXES:
                plan.notes.append((path, line_of(data, start), line_text(data, start)))
        plan.edits[path] = clean
    return plan


def apply_edits(data, edits):
    for start, end, value in sorted(edits, reverse=True):
        data = data[:start] + value + data[end:]
    return data


def apply(root, config, layout, plan):
    if plan.problems or plan.blocked:
        raise SystemExit("refusing to apply; run plan")
    contents = {path: apply_edits((root / path).read_bytes(), edits) for path, edits in plan.edits.items()}
    for old, new in sorted(layout.pending.items()):
        (root / new).parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["git", "mv", "--", old, new], cwd=root, check=True)
    for old in sorted(layout.pending, reverse=True):  # folders the moves emptied
        parent = (root / old).parent
        while parent != root and parent.is_dir() and not any(parent.iterdir()):
            parent.rmdir()
            parent = parent.parent
    written = []
    for path, data in contents.items():
        final = layout.pending.get(path, path)
        (root / final).write_bytes(data)
        written.append(final)
    for path, old, new in config.literals:
        target = root / path
        if target.is_file():
            data = target.read_bytes()
            if old in data:
                target.write_bytes(data.replace(old, new))
                written.append(path)
    for start in range(0, len(written), 200):
        subprocess.run(["git", "add", "--", *written[start:start + 200]], cwd=root, check=True)


def check_links(root, config, files):
    problems = []
    # A folder counts only when a tracked file is under it, so an empty folder
    # left behind by a move does not hide a link to the old location.
    folders = {posixpath.dirname(path) for path in files}
    for folder in list(folders):
        while folder:
            folder = posixpath.dirname(folder)
            folders.add(folder)
    for path in sorted(files):
        suffix = posixpath.splitext(path)[1].lower()
        full = root / path
        if suffix not in LINK_SUFFIXES or not full.is_file() or config.link_unchecked(path):
            continue
        data = full.read_bytes()
        for kind, start, end in link_targets(data, suffix):
            parts = split_target(data[start:end])
            if not parts or not parts[0] or "${" in parts[0] or (path, parts[0]) in config.link_ok:
                continue
            target = resolve(path, parts[0])
            outside = target == ".." or target.startswith("../")
            if not ((root / target).is_file() or target in folders or target == "."
                    or (outside and (root / target).exists())):
                problems.append(f"broken {kind} link {path}:{line_of(data, start)}: {parts[0]}")
    return problems


def report(layout, plan, verbose):
    if verbose:
        for old, new in sorted(layout.pending.items()):
            print(f"move {old} -> {new}")
        for path, line, text in plan.notes:
            print(f"string {path}:{line}: {text}")
    for path, line, text in plan.blocked:
        print(f"BLOCKED (file is never edited) {path}:{line}: {text}")
    for problem in plan.problems:
        print(f"PROBLEM {problem}")
    kinds = ", ".join(f"{kind} {plan.counts[kind]}" for kind in ("inline", "reference", "attribute", "path_string"))
    print(f"{len(layout.pending)} files to move, {len(plan.edits)} files to edit; rewrites: {kinds}; "
          f"{len(plan.blocked)} blocked, {len(plan.problems)} problems")


def main(argv=None, root=ROOT):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("mode", choices=("plan", "apply", "check"))
    parser.add_argument("--verbose", action="store_true")
    parser.add_argument("--map", dest="move_map", metavar="FILE",
                        help="run this move map in place of move-map.txt, with the inputs named beside it")
    args = parser.parse_args(argv)
    config = Config(move_map=args.move_map)
    files = tracked(root)
    layout = Layout(config, files, root)
    plan = build_plan(root, config, layout)
    if args.mode == "check":
        problems = [f"not moved: {old}" for old in sorted(layout.pending)]
        problems += [f"stale reference {path}: {len(edits)} spans" for path, edits in sorted(plan.edits.items())]
        problems += [f"stale reference in a file that is never edited {path}:{line}: {text}"
                     for path, line, text in plan.blocked]
        problems += plan.problems
        for path, old, _new in config.literals:
            if (root / path).is_file() and old in (root / path).read_bytes():
                problems.append(f"literal edit not applied: {path}")
        problems += check_links(root, config, files)
        for problem in problems:
            print(problem)
        print(f"docs reorg check: {len(problems)} problems")
        return 1 if problems else 0
    report(layout, plan, args.verbose)
    if args.mode == "plan":
        return 1 if plan.problems or plan.blocked else 0
    apply(root, config, layout, plan)
    print(f"applied {len(layout.pending)} moves and edited {len(plan.edits)} files")
    return 0


if __name__ == "__main__":
    sys.exit(main())
