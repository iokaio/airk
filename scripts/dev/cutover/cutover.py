# SPDX-License-Identifier: Apache-2.0
"""Plan and apply reviewed executable renames without guessing executable roles."""

import argparse
from bisect import bisect_left
from collections import Counter
from dataclasses import dataclass
from fnmatch import fnmatchcase
from functools import cache
from hashlib import sha256
import json
from pathlib import Path
import re
import stat
import subprocess
import sys

from rules import (
    BIN_SELECTOR, CODE_SUFFIXES, EDITS, EXECUTABLE_LITERALS, GENERATED_FILES, GENERATED_PREFIXES, HISTORY, JSX_TEXT, IDENTITY, KEEP, NAMES, PREDECESSOR,
    RETAINED_FILES, REVIEW_PATHS, SELF_RULE_SOURCES, SOURCE_IDENTITY, SOURCE_SUFFIXES, SOURCE_TEXT, VISIBLE_EDITS, WIRE_IDENTITY,
)


@dataclass(frozen=True)
class Change:
    path: str
    before: bytes
    after: bytes


def git(root, *args):
    return subprocess.check_output(["git", "--no-optional-locks", "-C", root, *args])


def redirected(metadata):
    return stat.S_ISLNK(metadata.st_mode) or bool(
        getattr(metadata, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
    )


def tracked_files(root, revision):
    if revision is None:
        tracked = git(root, "ls-files", "-z", "--cached", "--others", "--exclude-standard")
        deleted = set(git(root, "ls-files", "-z", "--deleted").split(b"\0"))
        @cache
        def safe_parent(parent):
            if parent == root:
                return True
            if not safe_parent(parent.parent):
                return False
            metadata = parent.lstat()
            return stat.S_ISDIR(metadata.st_mode) and not redirected(metadata)

        for name in sorted(set(tracked.split(b"\0")) - deleted - {b""}):
            path = name.decode("utf-8")
            entry = root / path
            try:
                if not safe_parent(entry.parent):
                    yield path, None, "Symbolic link or redirected path"
                    continue
                metadata = entry.lstat()
            except FileNotFoundError:
                yield path, None, "Missing working file or non-regular Git entry"
                continue
            if redirected(metadata):
                yield path, None, "Symbolic link or redirected path"
            elif not stat.S_ISREG(metadata.st_mode):
                yield path, None, "Missing working file or non-regular Git entry"
            else:
                yield path, entry.read_bytes(), None
        return

    tree = git(root, "rev-parse", "--verify", "--end-of-options", revision + "^{tree}").strip()
    entries = git(root, "ls-tree", "-rz", "--full-tree", tree.decode("ascii")).split(b"\0")
    with subprocess.Popen(
        ["git", "--no-optional-locks", "-C", root, "cat-file", "--batch"],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
    ) as objects:
        for entry in entries:
            if not entry:
                continue
            details, name = entry.split(b"\t", 1)
            mode, kind, oid = details.split()
            path = name.decode("utf-8")
            if kind != b"blob" or mode not in (b"100644", b"100755"):
                yield path, None, f"Git entry has mode {mode.decode('ascii')}"
                continue
            objects.stdin.write(oid + b"\n")
            objects.stdin.flush()
            actual_oid, actual_kind, size = objects.stdout.readline().split()
            if actual_oid != oid or actual_kind != kind:
                raise ValueError(f"Unexpected Git object response for {path}")
            content = objects.stdout.read(int(size))
            if len(content) != int(size) or objects.stdout.read(1) != b"\n":
                raise ValueError(f"Incomplete Git object response for {path}")
            yield path, content, None
        objects.stdin.close()
        if objects.wait():
            raise ValueError("Git object reader failed")


def plan_file(path, content):
    if not NAMES.search(content):
        return content, Counter(), []

    if b"\0" in content:
        return content, Counter(), [{"reason": "Matching binary data needs review"}]
    try:
        content.decode("utf-8")
    except UnicodeDecodeError:
        return content, Counter(), [{"reason": "Matching non-UTF-8 data needs review"}]

    if path in SELF_RULE_SOURCES:
        return content, Counter({"tool grammar or test vector": len(list(NAMES.finditer(content)))}), []

    spans = []
    replacements = []
    explicit = set()
    identity = {}
    predecessor = any(fnmatchcase(path, pattern) for pattern in PREDECESSOR)

    def stage(rule, protect):
        if not fnmatchcase(path, rule.path):
            return
        for match in re.finditer(rule.pattern, content):
            start, end = match.span("name")
            if any(i in protect for i in range(start, end)):
                continue
            explicit.update(range(start, end))
            spans.append((start, end, rule.reason))
            if match["name"] == rule.before:
                replacements.append((start, end, rule.after))

    for rule in (() if predecessor else EDITS):
        stage(rule, explicit)
    suffix = Path(path).suffix
    source = suffix in SOURCE_SUFFIXES
    unowned_bins = {option.start("name") for option in BIN_SELECTOR.finditer(content) if option.start("name") not in explicit}
    cargo_metadata = Path(path).name in ("Cargo.lock", "Cargo.toml")
    audit_examples = path == "docs/campaigns/workbench-v2/rename-plan.md"
    for expression in (*IDENTITY, *WIRE_IDENTITY, *(SOURCE_IDENTITY if source else ())):
        for match in re.finditer(expression, content):
            if not any(i in explicit for i in range(match.start(), match.end())):
                identity[(match.start(), match.end())] = "identity: unchanged"
    if path.startswith("fixtures/split/receipts/"):
        for match in re.finditer(rb'"name"\s*:\s*"[^"\n]+"', content):
            identity[match.span()] = "identity: unchanged"
    if suffix in (".ts", ".tsx", ".js", ".mjs", ".cjs"):
        for test_name in re.finditer(rb"(?m)^\s*(?:test|it|describe)\((['\"])(?:\\.|(?!\1)[^\n])*?\1,", content):
            identity[test_name.span()] = "identity: unchanged"
    if path.startswith("fixtures/split/i4/"):
        for record in re.finditer(rb'(?m)^\s*"text":.*?airk-install-record/1[\\"]+.*$', content):
            identity[record.span()] = "predecessor: retain the exact signed I4 test vector"
    if cargo_metadata:
        for name in NAMES.finditer(content):
            line_start = content.rfind(b"\n", 0, name.start()) + 1
            if name.start() not in explicit and not content[line_start:name.start()].lstrip().startswith(b"#"):
                identity[name.span()] = "identity: unchanged"
    if audit_examples:
        for name in NAMES.finditer(content):
            if name[0].startswith(b"CARGO_BIN_EXE_"):
                identity[name.span()] = "audit: comparison between predecessor and current targets"
    jsx_text = {i for match in JSX_TEXT.finditer(content)
                if b"airkctl" in match[1] for i in range(*match.span(1))} if suffix == ".tsx" else set()
    if suffix in CODE_SUFFIXES:
        current_text = iter(SOURCE_TEXT.finditer(content))
        quoted = next(current_text, None)
        for name in NAMES.finditer(content):
            while quoted is not None and quoted.end() <= name.start():
                quoted = next(current_text, None)
            if name.start() not in explicit and name.start() not in jsx_text and name[0] in (b"airkctl", b"airk", b"airksvc") and (
                quoted is None or quoted.start() > name.start()
            ):
                identity[name.span()] = "identity: unchanged"
    for expression, reason in KEEP:
        for match in re.finditer(expression, content):
            if not any(i in explicit for i in range(match.start(), match.end())):
                identity[(match.start(), match.end())] = reason
    protected = {i for start, end in identity for i in range(start, end)}
    if not predecessor:
        for rule in VISIBLE_EDITS:
            stage(rule, explicit | protected)
    for name in NAMES.finditer(content):
        if name[0] == b"airkctl" and name.start() in jsx_text and name.start() not in explicit | protected:
            replacements.append((*name.span(), b"airk"))
            spans.append((*name.span(), "visible: JSX text"))
    spans.extend((start, end, reason) for (start, end), reason in identity.items())

    dispositions = Counter()
    unresolved = []
    newlines = [match.start() for match in re.finditer(rb"\n", content)]
    executable = {i for m in EXECUTABLE_LITERALS.finditer(content) for i in range(m.start(), m.end())}
    spans.sort()
    first_span = 0
    for match in NAMES.finditer(content):
        while first_span < len(spans) and spans[first_span][1] <= match.start():
            first_span += 1
        covering = []
        for index in range(first_span, len(spans)):
            start, end, reason = spans[index]
            if start >= match.end():
                break
            if end > match.start():
                covering.append((end, reason))
        if match.start() in unowned_bins and not predecessor and not audit_examples:
            unresolved.append({
                "line": bisect_left(newlines, match.start()) + 1,
                "token": match[0].decode("ascii"),
                "reason": "Bin selector has no reviewed package role",
            })
        elif match[0] in (b"airk", b"airk.exe") and match.start() in executable and match.start() not in explicit and not predecessor:
            unresolved.append({
                "line": bisect_left(newlines, match.start()) + 1,
                "token": match[0].decode("ascii"),
                "reason": "Executable context needs a reviewed client or service role",
            })
        elif covering:
            dispositions[min(covering)[1]] += 1
        elif predecessor:
            dispositions["predecessor: original executable layout"] += 1
        elif match[0] in (b"airksvc", b"airksvc.exe") or (
            match[0] in (b"airk", b"airk.exe") and match.start() not in executable
        ):
            dispositions["identity: unchanged" if match[0] == b"airk" else "visible: current executable"] += 1
        else:
            unresolved.append({
                "line": bisect_left(newlines, match.start()) + 1,
                "token": match[0].decode("ascii"),
                "reason": "Unclassified content",
            })
    for (start, end), reason in identity.items():
        if not NAMES.search(content[start:end]):
            dispositions[reason] += 1
    end = 0
    chunks = []
    for start, stop, replacement in sorted(replacements):
        if start < end:
            raise ValueError(f"Overlapping edit rules for {path}")
        chunks.extend((content[end:start], replacement))
        end = stop
    chunks.append(content[end:])
    return b"".join(chunks), dispositions, unresolved


def exclusion(path):
    return RETAINED_FILES.get(path) or next(
        (reason for prefix, reason in HISTORY if path.startswith(prefix)), None)


def generated(path):
    return path in GENERATED_FILES or path.startswith(GENERATED_PREFIXES)


def inspect_generated(path, content):
    # Minified bundles can put the complete program on one line. Examine local
    # text around each old basename without running whole-source rewrite rules.
    if path.startswith(GENERATED_PREFIXES) and path.endswith(".js"):
        guidance = re.compile(
            rb'(?i)(?:^|[\x22\x27\x60 \t\r\n>(/\\])(?P<client>airkctl(?:\.exe)?)(?=[\x22\x27\x60\s<>,.)]|$)'
        )
        matches = list(guidance.finditer(content))
        return content, Counter({"generated: classified names": len(list(NAMES.finditer(content)))}), [
            {"line": content.count(b"\n", 0, match.start("client")) + 1, "reason": "Regenerate bundle with its current client spelling"}
            for match in matches
        ]
    edited, classifications, refusals = plan_file(path, content)
    if edited != content:
        refusals.append({"reason": "Regenerate this output from its source owner"})
    return content, classifications, refusals


def audit(root, revision):
    commit = "HEAD" if revision is None else revision + "^{commit}"
    report = {"revision": git(root, "rev-parse", "--verify", "--end-of-options", commit)
              .decode("ascii").strip(),
              "input": "working tree" if revision is None else "Git revision",
              "files_scanned": 0, "retained_paths": {}, "classifications": {},
              "planned_changes": [], "refusals": [], "security_review_paths": []}
    changes = []
    for path, content, problem in tracked_files(root, revision):
        report["files_scanned"] += 1
        if problem:
            report["refusals"].append({"path": path, "reason": problem})
            continue

        retained = exclusion(path)
        if retained:
            if NAMES.search(content) or NAMES.search(path.encode("utf-8")):
                report["retained_paths"][path] = retained
            continue
        if any(fnmatchcase(path, pattern) for pattern in REVIEW_PATHS) and NAMES.search(content):
            report["security_review_paths"].append(path)
        leaf = Path(path).name.encode("utf-8")
        if leaf.lower() in (b"airkctl", b"airkctl.exe", b"airk", b"airk.exe", b"airksvc", b"airksvc.exe"):
            report["refusals"].append({"path": path, "reason": "Executable filename needs review"})

        inspect = inspect_generated if generated(path) else plan_file
        edited, classifications, unresolved = inspect(path, content)
        if classifications:
            report["classifications"][path] = dict(sorted(classifications.items()))
        report["refusals"].extend({"path": path, **row} for row in unresolved)
        if edited != content:
            changes.append(Change(path, content, edited))
            report["planned_changes"].append({
                "path": path,
                "before_sha256": sha256(content).hexdigest(),
                "after_sha256": sha256(edited).hexdigest(),
            })
    return changes, report


WINDOWS_AUDIT = r"""
$ErrorActionPreference = 'Stop'
$request = [Console]::In.ReadToEnd() | ConvertFrom-Json
. ./scripts/dev/assert-human-execution.ps1
$identity = Assert-AirkHumanExecution $request.sid
foreach ($entry in $request.paths) {
    $path = Join-Path $request.root $entry
    $check = Assert-AirkOutputPathObservation -Path $path -Root $request.root -Identity $identity
    if ($request.created -and -not (Test-Path -LiteralPath $check.Path -PathType Leaf)) {
        throw "Expected output not found: $entry"
    }
}
"""


def verify_writes(root, changes, sid, created):
    if sys.platform != "win32":
        return
    if not sid:
        raise ValueError("--apply on Windows requires the verified Windows --expected-sid")
    subprocess.run(
        ["pwsh", "-NoProfile", "-NonInteractive", "-Command", WINDOWS_AUDIT],
        cwd=root, input=json.dumps({"root": str(root), "sid": sid, "created": created,
                                   "paths": [change.path for change in changes]}),
        encoding="utf-8", check=True, stdout=sys.stderr,
    )


def apply(root, changes, sid):
    verify_writes(root, changes, sid, False)
    for change in changes:
        if (root / change.path).read_bytes() != change.before:
            raise ValueError(f"File changed during planning: {change.path}")
    written = []
    try:
        for change in changes:
            (root / change.path).write_bytes(change.after)
            written.append(change.path)
    finally:
        verify_writes(root, changes, sid, True)
    return written


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path.cwd())
    parser.add_argument("--revision", help="Audit this commit instead of the working tree")
    parser.add_argument("--apply", action="store_true", help="Write only when the audit is complete")
    parser.add_argument("--expected-sid", help="Verified interactive human SID for Windows writes")
    args = parser.parse_args()
    if args.apply and args.revision:
        parser.error("--apply requires the working tree")
    try:
        root = Path(git(args.root.resolve(), "rev-parse", "--show-toplevel")
                    .decode("utf-8").strip()).resolve(strict=True)
        changes, report = audit(root, args.revision)
        report["applied_paths"] = []
        if args.apply and not report["refusals"]:
            report["applied_paths"] = apply(root, changes, args.expected_sid)
        json.dump(report, sys.stdout, indent=2, sort_keys=True)
        print()
        return 2 if report["refusals"] else 0
    except (OSError, subprocess.SubprocessError, ValueError) as error:
        print(f"Cutover could not complete: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
