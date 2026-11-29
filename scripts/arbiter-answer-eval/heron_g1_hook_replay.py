# SPDX-License-Identifier: Apache-2.0
"""Replay the retained ServiceWire G1 r2 hook exchange against a sealed native fixture."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import uuid

from study_series import guard_receipt, prepare_indexed, publish

PROFILE = "cover-only"
KNOWN = ("Issue90_TcpConnectDisposesSocketAsyncEventArgs", "Issue97_RepeatedProxyCreationAcceptsChannelSubclass")
PIN = {
    "stream": "92e949541912b9862242b34c15f1a667a4d871957e359dac26eaec6443e00bf1",
    "session": "bef1240e42d7593a262bf0afacc509268f148c5064b4949c29d2478533a5ce0f",
    "product": "b1ed91e59e3e33568a7ccfab9048c201e383e165b08e86530cf05a2d5ec9bd65",
    "prepared": "4ee68050b31d17f21147ea768b3cac9757712a9577fd1548c22ca515a43cd0d1",
    "tree": "07ff7154559474f78e234a0116290d88e2d0b24e2493c448b4812efbe8925b71",
    "old_addition": "e8e9638a0152dac070beb368d7d730923621b8c6ac689622fb8ed1ae535fb799",
    "old_airkctl": "74e124004f19dbd365858ee993c400e3192041934216f59e157487656f84331a",
}


def require(value, why):
    if not value:
        raise ValueError(why)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def encoded(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode()


def load(path):
    return json.loads(path.read_bytes())


def tree_hash(root):
    files = sorted((p.relative_to(root).as_posix(), sha(p.read_bytes())) for p in root.rglob("*") if p.is_file())
    return sha(encoded(files))


def inputs(args):
    base = args.baseline.resolve(strict=True)
    home = args.snapshot.resolve(strict=True)
    paths = {"stream": base / "stream.jsonl", "session": base / "session.json",
             "product": base.with_name(base.name + ".product-hooks.json"), "prepared": home / "prepared.json"}
    for key, path in paths.items():
        require(sha(path.read_bytes()) == PIN[key], "frozen input mismatch: " + key)
    require(tree_hash(home / "tree") == PIN["tree"], "frozen snapshot differs")
    stream = paths["stream"].read_bytes().splitlines()
    events = [json.loads(row) for row in stream]
    original = json.loads(events[124]["stdout"])["hookSpecificOutput"]["additionalContext"]
    session = load(paths["session"])
    old = load(paths["product"])["fixture_publication"]
    require(session["hook_delivery"]["valid"] and session["hook_delivery"]["events"]["session_start"]["bytes"] == 0
            and old == session["product_hooks"]["fixture_publication"], "unbound historical treatment")
    require(len(original.encode()) == 859 and sha(original.encode()) == PIN["old_addition"]
            and all(name in original for name in KNOWN), "unexpected historical addition")
    require(all(name in events[71]["tool_use_result"]["file"]["content"] for name in KNOWN),
            "expected definitions absent from returned Read")
    return home, paths, stream, events, old, original


def completed_calls(events, raw):
    calls = {}
    completed = []
    for line, event in enumerate(events[:138], 1):
        for block in event.get("message", {}).get("content", []):
            if block.get("type") == "tool_use":
                calls[block["id"]] = (line, block)
            if block.get("type") != "tool_result":
                continue
            use_line, call = calls[block["tool_use_id"]]
            require(not block.get("is_error"), "unexpected failed tool before the two recorded edits")
            require(call["name"] in {"Read", "Grep", "Glob", "Edit"}, "unhandled tool in recorded prefix")
            completed.append((call, event["tool_use_result"], {
                "tool": call["name"], "tool_use_id": call["id"], "use_line": use_line, "result_line": line,
                "use_row_sha256": sha(raw[use_line - 1]), "result_row_sha256": sha(raw[line - 1]),
            }))
    require([row[2]["result_line"] for row in completed if row[0]["name"] == "Edit"] == [127, 138],
            "wrong historical edit sequence")
    starts = {}
    for number, event in enumerate(events[:138], 1):
        key = event.get("hook_name")
        if event.get("subtype") == "hook_started" and key and key.startswith(("PreToolUse:", "PostToolUse:")):
            starts.setdefault(key, []).append(number)
    for call, _, row in sorted(completed, key=lambda item: item[2]["use_line"]):
        for phase in ("PreToolUse", "PostToolUse"):
            # For Edit the checked ownership helper and product hook both run at the same boundary.
            lines = starts[phase + ":" + call["name"]]
            count = 2 if call["name"] == "Edit" else 1
            taken = lines[:count]
            require(len(taken) == count and row["use_line"] < min(taken) <= max(taken) < row["result_line"],
                    "ambiguous historical hook boundary")
            row[phase] = taken
            del lines[:count]
    require(not any(starts.values()), "unmatched historical hook")
    return completed


def verify_returned_sources(root, old_root, calls):
    target = root / "src/ServiceWire/TcpIp/TcpChannel.cs"
    initial = target.read_bytes()
    for call, response, row in calls:
        name = call["name"]
        row["recorded_tool_input_sha256"] = sha(encoded(call["input"]))
        row["recorded_tool_use_result_sha256"] = sha(encoded(response))
        if name == "Read":
            file = response["file"]
            path = root / Path(file["filePath"]).relative_to(old_root)
            source = path.read_text(encoding="utf-8-sig").split("\n")
            start, count = file["startLine"], file["numLines"]
            lines = file["content"].split("\n")
            require(source[start - 1:start - 1 + count] == lines, "Read differs from frozen source")
            row["returned_read"] = {"relative_path": path.relative_to(root).as_posix(), "start": start,
                                    "end": start + count - 1, "source_sha256": sha(path.read_bytes()),
                                    "returned_text_sha256": sha(file["content"].encode())}
        elif name == "Grep" and response["mode"] == "content":
            evidence = []
            for line in response["content"].splitlines():
                match = re.match(r"^(.+?):(\d+):(.*)$", line)
                if not match:
                    continue
                filename, number, text = match.groups()
                relative = Path(filename)
                if relative.is_absolute():
                    relative = relative.relative_to(old_root)
                path = root / relative
                source = path.read_text(encoding="utf-8-sig").split("\n")
                evidence.append({"path": relative.as_posix(), "line": int(number),
                                 "returned_line_sha256": sha(text.encode()),
                                 "matches_snapshot": source[int(number) - 1] == text})
            require(all(hit["matches_snapshot"] for hit in evidence), "numbered Grep evidence differs from frozen source")
            row["returned_grep"] = evidence
        elif name == "Edit":
            initial, row["expected_edit"] = edit_bytes(target, initial, call["input"], response, False)


def remap(value, old_root, new_root):
    if isinstance(value, dict):
        return {key: remap(item, old_root, new_root) for key, item in value.items()}
    if isinstance(value, list):
        return [remap(item, old_root, new_root) for item in value]
    if isinstance(value, str) and value.startswith(old_root + "\\"):
        return str(new_root / Path(value).relative_to(old_root))
    return value


def edit_bytes(path, before, call, response, commit):
    require(path.name == "TcpChannel.cs" and not before.startswith(b"\xef\xbb\xbf"), "unexpected edited file")
    text = before.decode()
    eol = "\r\n" if "\r\n" in text else "\n"
    original = text.replace("\r\n", "\n")
    old, new = call["old_string"], call["new_string"]
    require(original == response["originalFile"] and (old, new) == (response["oldString"], response["newString"])
            and not call["replace_all"] and original.count(old) == 1, "recorded edit preimage mismatch")
    changed = original.replace(old, new, 1).replace("\n", eol).encode()
    if commit:
        guard_receipt(path)
        path.write_bytes(changed)
        guard_receipt(path, after=True)
        require(path.read_bytes() == changed, "edit postimage mismatch")
    return changed, {"before_sha256": sha(before), "after_sha256": sha(changed), "eol": repr(eol),
                     "patch_ranges": [{k: h[k] for k in ("oldStart", "oldLines", "newStart", "newLines")}
                                      for h in response["structuredPatch"]]}


def hook(args, control, profile, payload):
    command = [str(args.airkctl), "--service-runtime-dir", control, "hook", "claude-code"]
    raw = encoded(payload)
    p = subprocess.run(command, input=raw, capture_output=True, timeout=60,
                       env={**{k: v for k, v in os.environ.items() if not k.upper().startswith("AIRK_STUDY_4B_")},
                            "AIRK_ASSIST_PROFILE": profile})
    require(p.returncode == 0, f"native hook exited {p.returncode}")
    output = p.stdout.decode("utf-8")
    add = json.loads(output)["hookSpecificOutput"]["additionalContext"] if output.strip() else ""
    return {"stdout": output, "stderr": p.stderr.decode("utf-8"), "addition": add, "bytes": len(add.encode()),
            "input_sha256": sha(raw)}


def trace(control, session, digest, expected):
    rows = []
    for name in ("agent-trace.1.jsonl", "agent-trace.jsonl"):
        path = Path(control) / name
        if path.exists():
            rows.extend(json.loads(line) for line in path.read_bytes().splitlines() if line)
    selected = [r for r in rows if r.get("session") == session and r.get("client") == "claude-code"]
    require(len(selected) == len(expected), "native summary trace has missing or extra replay events")
    for row, (event, size) in zip(selected, expected):
        require(row["event"] == event and row["digest"] == digest and row["bytes"] == size
                and row["reason"] not in ("failed", "late", "not_indexed")
                and not row["shadow"], "native delivery trace disagrees with replay")
    return selected


def delivery(control, session, digest, expected):
    try:
        return {"valid": True, "rows": trace(control, session, digest, expected)}
    except (OSError, ValueError, KeyError) as error:
        return {"valid": False, "detail": str(error)}


# Skip non-code before counting braces. Retain offsets and newlines for source evidence.
CS_NONCODE = re.compile(r"""//[^\n]*|/\*.*?\*/|@"(?:""|[^"])*"|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'""", re.S)
CS_SCOPE = re.compile(
    r"(?P<namespace>\bnamespace\s+(?P<ns>[\w.]+))"
    r"|(?P<class>\bclass\s+(?P<cls>\w+))"
    r"|(?P<method>\[(?:Fact|Theory)\b[^\]]*\](?:\s*\[[^\]]+\])*\s+public\s+(?:async\s+)?[\w<>,.]+\s+(?P<name>\w+)\s*\()"
    r"|(?P<punct>[{};])"
)


def xunit_definitions(source):
    code = CS_NONCODE.sub(lambda m: re.sub(r"[^\n]", " ", m[0]), source)
    scopes = []
    pending = None
    file_namespace = ""
    for token in CS_SCOPE.finditer(code):
        if token["ns"]:
            pending = ("namespace", token["ns"])
        elif token["cls"]:
            pending = ("class", token["cls"])
        elif token["punct"] == "{":
            scopes.append(pending or ("block", ""))
            pending = None
        elif token["punct"] == "}":
            if scopes:
                scopes.pop()
            pending = None
        elif token["punct"] == ";":
            if pending and pending[0] == "namespace":
                file_namespace = pending[1]
            pending = None
        elif token["name"] and scopes and scopes[-1][0] == "class":
            namespaces = [name for kind, name in scopes if kind == "namespace"]
            classes = [name for kind, name in scopes if kind == "class"]
            method = token["name"]
            qualified = ".".join(filter(None, [file_namespace, *namespaces, "+".join(classes), method]))
            yield qualified, code.count("\n", 0, token.start("name")) + 1


def command_evidence(addition, root):
    # Compare selectors with lexical declarations in the pinned source. Framework discovery is separate.
    inventory = []
    for path in sorted((root / "src/Tests").rglob("*.cs")):
        projects = list(path.parent.glob("*.csproj"))
        if len(projects) != 1:
            continue
        project = projects[0].relative_to(root).as_posix()
        for name, line in xunit_definitions(path.read_text(encoding="utf-8-sig")):
            inventory.append((project, name, path.relative_to(root).as_posix(), line))
    pattern = r"dotnet test ([^\s;]+) --filter [\x22']?FullyQualifiedName([~=])([\w.]+)"
    rows = []
    for m in re.finditer(pattern, addition):
        project, op, selector = m.groups()
        matched = [(name, path, line) for proj, name, path, line in inventory if proj == project
                   and (selector.lower() in name.lower() if op == "~" else selector.lower() == name.lower())]
        prefix = addition[addition.rfind("\n", 0, m.start()) + 1:m.start()]
        label = re.fullmatch(r"Run ([\w.]+): ", prefix)
        advertised = label[1] if label else None
        exact = (op == "=" and len(matched) == 1 and matched[0][0] == selector
                 and advertised == selector.rsplit(".", 1)[-1])
        rows.append({"advertised_method": advertised, "exactly_advertised": exact, "command": m[0], "project": project, "selector": selector, "operator": op,
                     "matched_test_methods": [name for name, _, _ in matched],
                     "definitions": [{"path": path, "line": line} for _, path, line in matched],
                     "matched_paths": sorted({path for _, path, _ in matched})})
    return rows


def check_second_class(root):
    method = "DisposeWithPendingCall_FaultsThePendingCaller"
    prefix = f"Run {method}: dotnet test src/Tests/Unit/ServiceWireTests/ServiceWireTests.csproj --filter FullyQualifiedName="
    actual, decoy = command_evidence("\n".join(prefix + f"ServiceWireTests.{cls}.{method}"
                                                 for cls in ("PipeliningTests", "ConcurrencyTester")), root)
    require(actual["exactly_advertised"] and actual["definitions"] == [{
        "path": "src/Tests/Unit/ServiceWireTests/PipeliningTests.cs", "line": 172
    }] and not decoy["matched_test_methods"], "frozen second-class selector control failed")
    return {"accepted": actual, "rejected": decoy}


def run(args):
    home, paths, raw, events, old, original = inputs(args)
    calls = completed_calls(events, raw)
    verify_returned_sources(home / "tree", old["root"], calls)
    selector_control = check_second_class(home / "tree")
    if args.inputs_only:
        print(f"Verified frozen tree, stream, delivery and {len(calls)} completed tool calls.")
        print("Verified second-class [Fact] at PipeliningTests.cs:172 and rejected the unrelated first-class selector.")
        return
    require(args.fixture and args.airkctl and args.output, "live replay needs --fixture, --airkctl and --output")
    args.heron_fixture = args.fixture.resolve(strict=True)
    args.airkctl = args.airkctl.resolve(strict=True)
    output = args.output.resolve()
    args.series = output.parent.resolve(strict=True)
    guard_receipt(output)
    require(not output.exists(), "choose a fresh replay directory")
    ready_path = args.heron_fixture / "ready.json"
    seal_path = args.heron_fixture.parent / "native-receipt.json"
    for p in (ready_path, seal_path, args.airkctl):
        guard_receipt(p, after=True)
    ready, seal = load(ready_path), load(seal_path)
    binary = sha(args.airkctl.read_bytes())
    require(ready["pid"] == seal["pid"] and ready["revision"] == ready["publication"]
            and binary == seal["bins"]["airkctl.exe"].lower() and binary != PIN["old_airkctl"],
            "native fixture does not match new candidate seal")
    publication = prepare_indexed(args, home, output, output.name, PROFILE)
    root = output / "work"
    require(tree_hash(root) == PIN["tree"] and
            ready["profiles"][PROFILE]["settings_digest"] == publication["settings_digest"], "replay publication mismatch")
    control = ready["control"]
    session = str(uuid.uuid4())
    base = {"session_id": session, "cwd": str(root)}
    start = dict(base, hook_event_name="SessionStart", source="startup")
    start_result = hook(args, control, PROFILE, start)
    map_session = str(uuid.uuid4())
    map_result = hook(args, control, "small-map", dict(start, session_id=map_session))
    map_result["trace"] = delivery(control, map_session, ready["profiles"]["small-map"]["settings_digest"],
                                   [("session_start", map_result["bytes"])])
    results = []
    scheduled = sorted((row[phase][0], phase, call, response, row) for call, response, row in calls
                       for phase in ("PreToolUse", "PostToolUse"))
    expected_trace = [("session_start", start_result["bytes"])]
    for _, phase, call, response, row in scheduled:
        args_in = remap(call["input"], old["root"], root)
        payload = dict(base, hook_event_name=phase, tool_use_id=call["id"], tool_name=call["name"], tool_input=args_in)
        if phase == "PreToolUse":
            row["native_pre"] = hook(args, control, PROFILE, payload)
            expected_trace.append(("pre_tool_use", row["native_pre"]["bytes"]))
            continue
        returned = remap(response, old["root"], root)
        if call["name"] == "Edit":
            path = Path(args_in["file_path"])
            require(path.relative_to(root).as_posix() == "src/ServiceWire/TcpIp/TcpChannel.cs", "unexpected write target")
            _, row["physical_edit"] = edit_bytes(path, path.read_bytes(), args_in, returned, True)
            require(row["physical_edit"] == row["expected_edit"], "physical write differs from historical patch")
        row["native"] = hook(args, control, PROFILE, dict(payload, tool_response=returned))
        expected_trace.append(("post_tool_use", row["native"]["bytes"]))
        results.append(row)
    first, repeat = [row["native"] for row in results if row["tool"] == "Edit"]
    commands = command_evidence(first["addition"], root)
    # This numbered Grep showed the Interop file but a different line, not the Dispose call.
    witnesses = {
        "src/Tests/Interop/InteropTests/InteropMatrixTests.cs": (60, "process.Dispose()", "StopPeerHost"),
        "src/Tests/Unit/ServiceWireTests/CompiledDispatchTests.cs": (111, "_client.Dispose()", "Dispose"),
    }
    unseen = []
    for path, (line, code, symbol) in witnesses.items():
        require(code in (root / path).read_text(encoding="utf-8-sig").splitlines()[line - 1],
                "frozen reference witness changed")
        seen = any((read := r.get("returned_read")) and read["relative_path"] == path
                   and read["start"] <= line <= read["end"] for r in results)
        seen |= any(hit["path"] == path and hit["line"] == line for r in results for hit in r.get("returned_grep", []))
        if not seen and any(path in row and symbol in row and "Dispose" in row
                            for row in first["addition"].splitlines() if row.startswith("- ")):
            unseen.append({"path": path, "line": line, "reference": code,
                           "scope": "matching identifier; receiver identity is not resolved"})
    relationships = [line for line in first["addition"].splitlines() if line.startswith("- ")]
    checks = {
        "cover_start_silent": start_result["bytes"] == 0, "example_map_nonempty": map_result["bytes"] > 0,
        "known_relationships_omitted": all(name not in line for line in relationships for name in KNOWN),
        "new_relationship": bool(unseen),
        "repeat_silent": not repeat["addition"],
        "command_scope": bool(commands) and len(commands) == first["addition"].count("dotnet test ")
                         and all(cmd["exactly_advertised"] for cmd in commands),
    }
    native_trace = delivery(control, session, publication["settings_digest"], expected_trace)
    checks["valid_delivery"] = native_trace["valid"] and map_result["trace"]["valid"]
    receipt = {"schema": "airk.private.heron-g1-observation-replay/1", "pins": PIN,
               "inputs": {k: str(v) for k, v in paths.items()}, "ready_sha256": sha(ready_path.read_bytes()),
               "seal_sha256": sha(seal_path.read_bytes()), "new_airkctl": binary,
               "multi_class_selector_control": selector_control, "old_publication": old, "new_publication": publication, "session": session,
               "reconstructed_fields": {"tool_input": "assistant tool_use.input; absolute working paths rebased",
                   "tool_response": "user tool_use_result, joined by message.content.tool_use_id; absolute working paths rebased",
                   "hook_event_name": "recorded PreToolUse and PostToolUse hook_started boundaries; sibling Edit identity guard shares each boundary",
                   "session_id": "fresh private replay session", "cwd": "new fixture's physical copy of frozen tree",
                   "source": "SessionStart startup from hook_started line 1; fresh session, no actor prompt or model call"},
               "old": {"hook_response_line": 125, "row_sha256": sha(raw[124]), "stdout": events[124]["stdout"],
                       "addition": original, "bytes": len(original.encode()), "session_start_bytes": 0,
                       "commands": command_evidence(original, root)},
               "new": {"session_start": start_result, "events": results, "trace": native_trace, "new_reference_witnesses": unseen,
                       "commands": commands, "relationships": relationships,
                       "known_names_in_command_labels": [c["advertised_method"] for c in commands if c["advertised_method"] in KNOWN]},
               "new_example_only": {"profile": "small-map", "session": map_session,
                       "working_tree_sha256": PIN["tree"], "session_start": map_result},
               "checks": checks, "scope": "source-based filter matches; no test discovery, paid actor or effectiveness measurement"}
    publish(output / "replay.json", receipt, True)
    print(json.dumps(checks))
    require(all(checks.values()), "replay acceptance failed; see private receipt")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("baseline", "snapshot", "fixture", "airkctl", "output"):
        parser.add_argument("--" + option, type=Path, required=option in ("baseline", "snapshot"))
    parser.add_argument("--inputs-only", action="store_true")
    run(parser.parse_args())
