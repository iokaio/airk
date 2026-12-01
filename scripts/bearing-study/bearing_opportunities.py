# SPDX-License-Identifier: Apache-2.0
"""Count event-time failure links in the retained Arbiter coding streams."""
from __future__ import annotations

import argparse
from collections import Counter, defaultdict
from contextlib import ExitStack
from dataclasses import dataclass, field
from datetime import datetime
from difflib import SequenceMatcher
from hashlib import sha256
import json
import math
from pathlib import Path, PurePosixPath
from posixpath import normpath
import random
import re
import subprocess
import sys
from xml.etree import ElementTree

sys.path.insert(0, str(Path(__file__).resolve().parent))
from bearing_opportunity_python import python_links


SERIES = ("Egret", "Firefly", "Gecko", "Heron-part1-r5", "Heron-part1-r6", "Ibis-r1")
EDITS = {"Edit", "MultiEdit", "Write"}
RUN = "mcp__verification__run_tests"
EXIT = re.compile(r"^Test exit (-?\d+)(?: \([^\n]*\))?\n")
SKIP = {".git", ".airk", ".vs", "bin", "obj", "target", "__pycache__", ".venv", "node_modules"}
SOURCE = {".cs", ".csproj", ".props", ".targets", ".py", ".rs", ".toml"}
AUDIT_SEED = 20261201
FAILURE = {
    "dotnet-test": re.compile(r"^\s*Failed ([\w.]+)(?:\(.*\))?\s+\[[^\[\]\n]+\]\s*$", re.M),
    "pytest": re.compile(r"^FAILED (\S+?::\w+(?:::\w+)*)(?:\[[^\n]*\])?(?: - |$)", re.M),
    "cargo-test": re.compile(r"^test ([\w:]+) \.\.\. FAILED\s*$", re.M),
}
DOTNET_FRAME = re.compile(r"^[ \t]+at ([\w.]+)\([^\n]*?\) in ([^\n]+):line (\d+)[ \t]*$", re.M)


class EvidenceError(Exception):
    """A retained input cannot support a claim."""


def read_json(path):
    return json.loads(path.read_bytes())


def clean_path(value):
    if not isinstance(value, str):
        return None
    parts = PurePosixPath(value.replace("\\", "/")).parts
    if not parts or any(p in {"..", "/"} or ":" in p for p in parts):
        return None
    return "/".join(parts)


def work_path(value, work):
    if not isinstance(value, str):
        return None
    value, root = value.replace("\\", "/"), work.as_posix()
    if value.casefold().startswith(root.casefold() + "/"):
        value = value[len(root) + 1:]
    return clean_path(value)


def tool_text(block):
    content = block.get("content")
    if isinstance(content, str):
        return content
    return "".join(part.get("text", "") for part in (content or []) if isinstance(part, dict))


@dataclass
class Call:
    name: str
    args: dict
    start: tuple[int, int]
    finish: tuple[int, int] | None = None
    result: str = ""
    error: bool = False
    returned_at: float | None = None
    original: str | None = None


def transcript(lines):
    calls = {}
    for number, line in enumerate(lines):
        event = json.loads(line)
        blocks = (event.get("message") or {}).get("content")
        if not isinstance(blocks, list):
            continue
        for index, block in enumerate(blocks):
            if not isinstance(block, dict):
                continue
            order = (number, index)
            if block.get("type") == "tool_use":
                calls.setdefault(block["id"], Call(block["name"], block.get("input") or {}, order))
            if block.get("type") == "tool_result" and block.get("tool_use_id") in calls:
                call = calls[block["tool_use_id"]]
                if call.finish is None:
                    call.finish, call.result = order, tool_text(block)
                    call.error = bool(block.get("is_error"))
                    stamp = event.get("timestamp")
                    if isinstance(stamp, str):
                        call.returned_at = datetime.fromisoformat(stamp).timestamp()
                    metadata = event.get("tool_use_result")
                    if isinstance(metadata, dict) and isinstance(metadata.get("originalFile"), str):
                        call.original = metadata["originalFile"].replace("\r\n", "\n").removeprefix("\ufeff")
    return list(calls.values())


def coding_session(calls):
    # Match the census selection while requiring an actual successful response.
    return any(call.name in EDITS and call.finish is not None and not call.error
               and not str(call.args.get("file_path", "")).lower().endswith((".md", ".txt", ".rst"))
               for call in calls)


def load_tree(root):
    files = {}
    for file in root.rglob("*"):
        path = file.relative_to(root)
        if (file.suffix.lower() in SOURCE and not SKIP.intersection(p.lower() for p in path.parts)
                and file.is_file()):
            if not file.resolve().is_relative_to(root):
                raise EvidenceError("snapshot_escape")
            files[path.as_posix()] = file.read_text(encoding="utf-8-sig")
    if not files:
        raise EvidenceError("snapshot_missing")
    return files


def edit_result(call, previous):
    if call.original is not None and previous != call.original:
        raise EvidenceError("edit_origin_mismatch")
    if call.name == "Write":
        return call.args["content"].replace("\r\n", "\n")
    for edit in call.args["edits"] if call.name == "MultiEdit" else [call.args]:
        old, new = (edit[key].replace("\r\n", "\n") for key in ("old_string", "new_string"))
        if previous is None or not old or (previous.count(old) != 1 and not edit.get("replace_all")):
            raise EvidenceError("edit_unreplayable")
        if old not in previous:
            raise EvidenceError("edit_unreplayable")
        previous = previous.replace(old, new, -1 if edit.get("replace_all") else 1)
    return previous


def canonical_path(path, files):
    if path in files or path is None:
        return path
    matches = [name for name in files if name.casefold() == path.casefold()]
    return matches[0] if len(matches) == 1 else path


def exposed_lines(call, work, files):
    """Extract returned source text and any available location."""
    path = work_path(call.args.get("file_path", call.args.get("path")), work)
    path = canonical_path(path, files)
    for line in call.result.splitlines():
        if call.name == "Read":
            match = re.fullmatch(r"\s*(\d+)\t(.*)", line)
            if match:
                yield path, int(match[1]), match[2]
            continue
        match = re.fullmatch(r"(.+?)(?::(\d+):|-(\d+)-)(.*)", line)
        if match:
            candidate = canonical_path(work_path(match[1], work), files)
            yield candidate, int(match[2] or match[3]), match[4]
            continue
        match = re.fullmatch(r"(\d+)[:-](.*)", line)
        if match and path in files:
            yield path, int(match[1]), match[2]
        elif path in files and line and not call.args.get("-o"):
            matches = [i for i, source in enumerate(files[path].splitlines(), 1) if source == line]
            if len(matches) == 1:
                yield path, matches[0], line


@dataclass(frozen=True)
class Event:
    reason: str
    text_unseen: bool = False


@dataclass
class Replay:
    base: dict
    work: Path
    overlay: dict = field(default_factory=dict)
    exposed: dict = field(default_factory=lambda: defaultdict(set))
    exposed_text: set = field(default_factory=set)
    invalid: bool = False

    @property
    def files(self):
        return self.base | self.overlay

    def classify(self, witnesses, reason):
        unseen = [(path, line) for path, line in witnesses if line not in self.exposed[path]]
        if not unseen:
            return Event("shown" if witnesses else reason)
        files = self.files
        witness_texts = {files[path].splitlines()[line - 1].strip() for path, line in unseen}
        witness_texts.discard("")
        return Event("opening", not witness_texts.issubset(self.exposed_text))

    def apply(self, call):
        if call.error:
            return
        if call.name in EDITS:
            path = canonical_path(work_path(call.args.get("file_path"), self.work), self.files)
            if path is None:
                self.invalid = True
                return
            if PurePosixPath(path).suffix.lower() not in SOURCE:
                return
            previous = self.files.get(path)
            try:
                current = edit_result(call, previous)
            except EvidenceError:
                self.invalid = True
                return
            old, new = (previous or "").splitlines(), current.splitlines()
            self.exposed[path] = {
                b + shift + 1
                for a, b, size in SequenceMatcher(None, old, new, autojunk=False).get_matching_blocks()
                for shift in range(size) if a + shift + 1 in self.exposed[path]
            }
            self.overlay[path] = current
        elif call.name == "Read" or (call.name == "Grep" and call.args.get("output_mode") == "content"):
            files = self.files
            for path, number, text in exposed_lines(call, self.work, files):
                trimmed = text.strip()
                if trimmed:
                    self.exposed_text.add(trimmed)
                lines = files[path].splitlines() if path in files else ()
                if 0 < number <= len(lines) and lines[number - 1] == text:
                    self.exposed[path].add(number)


def verified_receipt(folder, call, number, expected, profile):
    receipt_dir = folder / "verification" / str(number)
    if any(not (receipt_dir / name).resolve().is_relative_to(folder.resolve()) for name in ("result.json", "output.log")):
        raise EvidenceError("receipt_escape")
    record = read_json(receipt_dir / "result.json")
    raw = (receipt_dir / "output.log").read_bytes()
    prefix = EXIT.match(call.result)
    if (record != expected or record["kind"] != profile["kind"] or record["exit_code"] != int(prefix[1])
            or sha256(raw).hexdigest() != record["sha256"] or len(raw) != record["raw_bytes"]):
        raise EvidenceError("receipt_mismatch")
    selected = record["selectors"]
    requested = call.args.get("selectors")
    configured = profile.get("allowed_selectors") or profile[
        {"dotnet-test": "projects", "pytest": "modules", "cargo-test": "packages"}[profile["kind"]]]
    # Some retained default pytest invocations selected only the modules present in the checkout.
    expected_selection = requested or [item for item in configured if item in selected]
    if not selected or selected != expected_selection:
        raise EvidenceError("receipt_selection_mismatch")
    output = raw.decode("utf-8", errors="replace").replace("\r\n", "\n")
    displayed = call.result[prefix.end():].replace("\r\n", "\n")
    valid = output.rstrip("\n") == displayed.rstrip("\n")
    if not valid:
        # Claude can trim the verifier's already clipped response a second time.
        clip = re.split(r"\n(?:\[\.\.\. middle of test output omitted \.\.\.\]|"
                        r"\.\.\. \[\d+ characters truncated\] \.\.\.)\n", displayed, maxsplit=1)
        if len(clip) == 2:
            first, last = clip
            valid = bool(first.strip() and last.strip() and output.startswith(first.rstrip("\ufffd\n"))
                         and output.rstrip().endswith(last.lstrip("\ufffd\n").rstrip()))
    if not valid:
        raise EvidenceError("receipt_display_mismatch")
    return record, output


def capture_start_bound(log, call, record):
    """The verifier writes the log before measuring seconds, which gives a lower bound on launch."""
    if call.returned_at is None:
        return None
    modified = log.stat().st_mtime
    elapsed = record["seconds"]
    if not math.isfinite(elapsed) or not 0 < elapsed < 3600 or not 0 <= call.returned_at - modified <= 30:
        return None
    # Receipt seconds and the stream timestamp use milliseconds.
    return modified - elapsed - 0.002


def project_sources(target, files, active=()):
    """Read only literal SDK project ownership and local project references."""
    if target in active or target not in files:
        raise EvidenceError("project_scope")
    project = ElementTree.fromstring(files[target])
    if project.tag != "Project" or project.get("Sdk") not in {"Microsoft.NET.Sdk", "Microsoft.NET.Sdk.Web"}:
        raise EvidenceError("project_scope")
    root = PurePosixPath(target).parent
    sources = {name for name in files if name.endswith(".cs") and PurePosixPath(name).is_relative_to(root)}
    if any(node.tag in {"Compile", "Import", "DefaultItemExcludes", "DefineConstants",
                        "EnableDefaultCompileItems", "EnableDefaultItems"} for node in project.iter()):
        raise EvidenceError("project_scope")
    for ancestor in (root, *root.parents):
        for name in ("Directory.Build.props", "Directory.Build.targets"):
            path = (ancestor / name).as_posix()
            if path in files:
                config = ElementTree.fromstring(files[path])
                if any(node.tag in {"Compile", "ProjectReference", "Import", "Target", "DefaultItemExcludes",
                                    "EnableDefaultCompileItems", "EnableDefaultItems"} for node in config.iter()):
                    raise EvidenceError("project_scope")
    references = {}
    parent_nodes = {child: node for node in project.iter() for child in node}
    for node in project.iter("ProjectReference"):
        raw = node.get("Include", "").replace("\\", "/")
        if not raw or ":" in raw or raw.startswith("/") or re.search(r"[$%*?;]", raw) or any(
                "Condition" in n.attrib for n in (node, parent_nodes[node])):
            raise EvidenceError("project_scope")
        dependency = clean_path(normpath((root / raw).as_posix()))
        refs, indirect = project_sources(dependency, files, (*active, target))
        references[dependency] = refs
        references.update(indirect)
    if any(sources.intersection(paths) for paths in references.values()):
        raise EvidenceError("project_scope")
    return sources, references


class Dotnet:
    def __init__(self, analyzer):
        self.process = subprocess.Popen(["dotnet", str(analyzer)], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=subprocess.DEVNULL, text=True, encoding="utf-8")

    def close(self):
        self.process.stdin.close()
        self.process.stdout.close()
        self.process.wait(timeout=10)
        if self.process.returncode:
            raise EvidenceError("analyzer_failed")

    def resolve(self, target, files, base, names, frames=()):
        owned, dependencies = project_sources(target, files)
        paths = owned.union(*dependencies.values())
        request = {
            "sources": {path: files[path] for path in sorted(paths)},
            "testFiles": sorted(owned),
            "before": {path: base.get(path) for path in sorted(paths) if base.get(path) != files[path]},
            "names": sorted(names),
            "frames": [{"name": name, "path": path, "line": line} for name, path, line in frames if path in owned],
        }
        self.process.stdin.write(json.dumps(request, ensure_ascii=True) + "\n")
        self.process.stdin.flush()
        line = self.process.stdout.readline()
        if not line:
            raise EvidenceError("analyzer_failed")
        result = json.loads(line)
        return {(item["path"], item["line"]) for item in result["witnesses"]}, result["reason"]


def assess(profile, record, output, replay, dotnet):
    kind = profile["kind"]
    if record["output_limit_hit"] or record["timed_out"]:
        # A complete failed-test row can still establish a positive in a partial result.
        output = output[:output.rfind("\n") + 1]
    names = set(FAILURE[kind].findall(output))
    if not names:
        return set(), "run_interrupted" if record["timed_out"] or record["output_limit_hit"] else "no_failed_test_id"
    if kind == "cargo-test":
        return set(), "rust_binding_unavailable"
    if kind == "pytest":
        return python_links(replay.files, replay.base, names, record["selectors"])
    targets = {item.partition("::")[0] for item in record["selectors"]}
    if len(targets) != 1 or not targets <= set(profile["projects"]):
        return set(), "project_scope"
    files = replay.files
    frames = {
        (name, canonical_path(work_path(path, replay.work), files), int(line))
        for name, path, line in DOTNET_FRAME.findall(output) if name in names
    }
    return dotnet.resolve(next(iter(targets)), files, replay.base, names, frames)


def replay_session(calls, work, base, failure, receipt=None):
    replay = Replay(base, work)
    active = {}
    events = []
    operations = sorted((order, call.start, call) for call in calls for order in (call.start, call.finish)
                        if order is not None)
    edits = []
    run_number = 0
    for order, _, call in operations:
        if order == call.start and call.name == RUN and EXIT.match(call.result):
            run_number += 1
            active[call.start] = (run_number, len(edits))
        if order != call.finish:
            continue
        if call.name == RUN and call.start in active:
            number, edits_at_request = active.pop(call.start)
            if not edits or not int(EXIT.match(call.result)[1]):
                continue
            concurrent = edits[edits_at_request:]
            try:
                evidence, bound = receipt(call, number) if receipt else (None, None)
                if any(bound is None or edit.returned_at is None or edit.returned_at > bound for edit in concurrent):
                    # A preceding completed edit proves an event, but overlapping edits leave
                    # the exact source surface at launch uncertain.
                    if edits_at_request:
                        events.append(Event("overlapping_edit"))
                elif replay.invalid:
                    events.append(Event("edit_unreplayable"))
                else:
                    witnesses, reason = failure(call, evidence, replay)
                    events.append(replay.classify(witnesses, reason))
            except EvidenceError as error:
                if edits_at_request:
                    events.append(Event(str(error)))
            except (OSError, UnicodeError, ElementTree.ParseError, KeyError, IndexError):
                if edits_at_request:
                    events.append(Event("evidence_unavailable"))
        else:
            replay.apply(call)
            if call.name in EDITS and not call.error:
                edits.append(call)
    return events


def tally(agent_cost, snapshots, gecko_snapshots, dotnet, audit):
    scanned = Counter()
    groups = defaultdict(Counter)
    reasons = Counter()
    negatives = []
    trees = {}
    for index, series in enumerate(SERIES):
        for folder in sorted((agent_cost / series).iterdir()):
            stream = folder / "stream.jsonl"
            if folder.name.startswith("bookbuilder") or not stream.is_file():
                continue
            scanned["streams"] += 1
            calls = transcript(stream.read_bytes().splitlines())
            if not coding_session(calls):
                continue
            scanned["coding"] += 1
            if folder.name.split(".")[1] != "plain":
                continue
            meta = read_json(folder / "session.json")
            task = meta["task"]
            profile_raw = (folder / "verification-profile.json").read_bytes()
            verification = meta["verification"]
            if sha256(profile_raw).hexdigest() != verification["profile_sha256"] or meta["arm"] != "plain":
                raise EvidenceError("session_identity")
            profile = json.loads(profile_raw)
            code = f"{task['repository'].lower()}-{task['slot']}"
            trees_root = snapshots if index < 2 else gecko_snapshots
            frozen = (trees_root / code).resolve()
            solver, tree = (frozen / "solver.json").resolve(), (frozen / "tree").resolve()
            if (not frozen.is_relative_to(trees_root) or not solver.is_relative_to(frozen)
                    or not tree.is_relative_to(frozen) or sha256(solver.read_bytes()).hexdigest() != task["sha256"]):
                raise EvidenceError("snapshot_identity")
            if frozen not in trees:
                trees[frozen] = load_tree(tree)
            base = trees[frozen]
            group = groups[(task["repository"], task["slot"], profile["kind"])]
            group["sessions"] += 1

            def receipt(call, number):
                run = verified_receipt(folder, call, number, verification["runs"][number - 1], profile)
                log = folder / "verification" / str(number) / "output.log"
                return run, capture_start_bound(log, call, run[0])

            def failure(call, run, replay):
                return assess(profile, *run, replay, dotnet)

            events = replay_session(calls, folder / "work", base, failure, receipt)
            group["events"] += len(events)
            counts = Counter(event.reason for event in events)
            text_unseen = sum(event.text_unseen for event in events)
            group["linked"] += counts["opening"] + counts["shown"]
            group["unseen"] += counts["opening"]
            group["opening_sessions"] += bool(counts["opening"])
            group["text_unseen"] += text_unseen
            group["text_opening_sessions"] += bool(text_unseen)
            reasons.update(counts)
            if not (counts["opening"] or counts["shown"]):
                negatives.append((series, folder.name, [event.reason for event in events]))
    if audit:
        # The numbered selection stays in the worker's private terminal. The report aggregates it.
        for index, (series, label, events) in enumerate(random.Random(AUDIT_SEED).sample(negatives, 20), 1):
            print(f"audit {index:02} {series} {label} {','.join(events) or 'no_event'}", file=sys.stderr)
    rows = [dict(repository=repo, task=task, runner=runner, **counts)
            for (repo, task, runner), counts in sorted(groups.items())]
    totals = Counter()
    for group in groups.values():
        totals.update(group)
    for count in ("opening", "text_opening"):
        totals[f"{count}_tasks"] = len({(row["repository"], row["task"]) for row in rows if row[f"{count}_sessions"]})
    return {"census": dict(scanned), "totals": dict(totals), "groups": rows, "event_reasons": dict(reasons),
            "eligible_negative_sessions": len(negatives)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("agent-cost", "snapshots", "gecko-snapshots", "dotnet-analyzer"):
        parser.add_argument("--" + option, type=Path, required=True)
    parser.add_argument("--audit-sample", action="store_true", help="emit local roster codes for manual audit")
    args = parser.parse_args()
    try:
        with ExitStack() as stack:
            dotnet = Dotnet(args.dotnet_analyzer.resolve(strict=True))
            stack.callback(dotnet.close)
            result = tally(args.agent_cost.resolve(), args.snapshots.resolve(), args.gecko_snapshots.resolve(),
                           dotnet, args.audit_sample)
        print(json.dumps(result, indent=2))
    except (EvidenceError, OSError, ValueError, KeyError, IndexError) as error:
        sys.exit(str(error) if isinstance(error, EvidenceError) else f"Input or analyzer error ({type(error).__name__})")


if __name__ == "__main__":
    main()
