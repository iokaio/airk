# SPDX-License-Identifier: Apache-2.0
"""Paired, actor-free replay of the pre-edit and edit-only ServiceWire G1 hooks."""
import argparse
import json
from pathlib import Path
import re
import uuid

from heron_g1_hook_replay import (
    PIN, check_second_class, command_evidence, completed_calls, delivery, edit_bytes, hook, inputs,
    load, remap, require, sha, tree_hash, verify_returned_sources,
)
from study_series import guard_receipt, prepare_indexed, publish

EARLY = "cover-only"
LATE = "edit-only"
TARGET = "src/ServiceWire/TcpIp/TcpChannel.cs"
TEST = "src/Tests/Unit/ServiceWireTests/IssueRegressionTests.cs"
METHOD = "Issue90_TcpConnectDisposesSocketAsyncEventArgs"
PROJECT = "src/Tests/Unit/ServiceWireTests/ServiceWireTests.csproj"
SELECTOR = "ServiceWireTests.IssueRegressionTests." + METHOD


def frozen_case(tree, events, raw, calls):
    by_line = {row["result_line"]: row for _, _, row in calls}
    read, grep, test_read = (by_line[n] for n in (18, 45, 72))
    require(read["returned_read"]["relative_path"] == TARGET and read["use_line"] == 13,
            "unexpected target read")
    require(grep["tool"] == "Grep" and grep["use_line"] == 40 and test_read["returned_read"]["relative_path"] == TEST,
            "unexpected subsequent targeted Grep or regression Read")
    source = (tree / TARGET).read_text(encoding="utf-8-sig").splitlines()
    tests = (tree / TEST).read_text(encoding="utf-8-sig").splitlines()
    require("public class TcpChannel : StreamingChannel" in source[8]
            and "internal static Socket CreateSocket(" in source[55]
            and tests[111].strip() == "[Fact]" and METHOD + "()" in tests[112]
            and "TcpChannel.CreateSocket(" in tests[122] and "Assert.True(eventArgsDisposed)" in tests[138],
            "frozen direct-call witness or test assertion changed")
    # Enumerate concrete qualified identifiers across the frozen tests independently of AIRK.
    owners = []
    for path in sorted((tree / "src/Tests").rglob("*.cs")):
        for line, text in enumerate(path.read_text(encoding="utf-8-sig").splitlines(), 1):
            if re.search(r"\bTcpChannel\s*\.\s*CreateSocket\s*\(", text):
                owners.append((path.relative_to(tree).as_posix(), line))
    require(owners == [(TEST, 123)], "the independent direct-call expectation no longer describes this fixture")
    ordinary = {}
    for call, _, row in calls:
        n = row["result_line"]
        event = events[n - 1]
        returned = [b for b in event["message"]["content"] if b.get("tool_use_id") == call["id"]]
        require(len(returned) == 1 and isinstance(returned[0]["content"], str), "unjoined actor-visible tool result")
        hook_ids = {events[i - 1]["hook_id"] for phase in ("PreToolUse", "PostToolUse") for i in row[phase]}
        responses = [{"line": i, "hook_name": e["hook_name"], "row_sha256": sha(raw[i - 1]), "stdout": e["stdout"],
                      "output": e["output"], "stderr": e["stderr"]}
                     for i, e in enumerate(events[:138], 1) if e.get("subtype") == "hook_response" and e["hook_id"] in hook_ids]
        require(len(responses) == len(hook_ids), "retained hook response missing")
        content = returned[0]["content"]
        ordinary[n] = {"use_line": row["use_line"], "result_line": n, "tool_use_id": call["id"],
                       "tool_input": call["input"], "actor_visible_tool_result": content,
                       "bytes": len(content.encode()), "row_sha256": sha(raw[n - 1]), "old_hook_responses": responses}
    require(all(METHOD not in ordinary[n]["actor_visible_tool_result"]
                and "TcpChannel.CreateSocket(" not in ordinary[n]["actor_visible_tool_result"] for n in (12, 18)),
            "the preliminary tool results already disclosed the expected test")
    require(any(h["path"] == TEST and h["line"] == 123 and h["matches_snapshot"] for h in grep["returned_grep"])
            and METHOD in ordinary[72]["actor_visible_tool_result"], "recorded later discovery differs")
    witness = {"source": TARGET, "source_declaration": 56, "test": TEST, "fact_attribute": 112, "definition": 113,
               "qualified_call": 123, "assertion": 139, "test_sha256": sha((tree / TEST).read_bytes()),
               "source_sha256": sha((tree / TARGET).read_bytes()), "source_text": source[55], "call_text": tests[122]}
    return ordinary, witness


def product_arm(args, ready, root, calls, old_root, profile):
    session = str(uuid.uuid4())
    base = {"session_id": session, "cwd": str(root)}
    control = ready["control"]
    start = hook(args, control, profile, dict(base, hook_event_name="SessionStart", source="startup"))
    expected = [("session_start", start["bytes"])]
    results = {}
    for _, phase, call, response, provenance in sorted(
        (row[phase][0], phase, call, response, row) for call, response, row in calls
        for phase in ("PreToolUse", "PostToolUse")
    ):
        row = results.setdefault(provenance["result_line"], dict(provenance))
        args_in = remap(call["input"], old_root, root)
        envelope = dict(base, hook_event_name=phase, tool_use_id=call["id"], tool_name=call["name"], tool_input=args_in)
        if phase == "PreToolUse":
            row["pre"] = hook(args, control, profile, envelope)
            expected.append(("pre_tool_use", row["pre"]["bytes"]))
            continue
        returned = remap(response, old_root, root)
        if call["name"] == "Edit":
            path = Path(args_in["file_path"])
            require(path.relative_to(root).as_posix() == TARGET, "unexpected edit target")
            _, row["physical_edit"] = edit_bytes(path, path.read_bytes(), args_in, returned, True)
            require(row["physical_edit"] == row["expected_edit"], "physical write differs from recorded patch")
        row["post"] = hook(args, control, profile, dict(envelope, tool_response=returned))
        expected.append(("post_tool_use", row["post"]["bytes"]))
    digest = ready["profiles"][profile]["settings_digest"]
    return {"session": session, "profile": profile, "settings_digest": digest, "start": start, "events": results,
            "trace": delivery(control, session, digest, expected)}


def restore_private_copy(tree, root, events):
    path = root / TARGET
    before = sha(path.read_bytes())
    original = (tree / TARGET).read_bytes()
    require(before == events[138]["physical_edit"]["after_sha256"]
            and sha(original) == events[127]["physical_edit"]["before_sha256"], "private checkout changed after first arm")
    guard_receipt(path)
    path.write_bytes(original)
    guard_receipt(path, after=True)
    require(tree_hash(root) == PIN["tree"], "private checkout not at identical starting bytes")
    return {"from": before, "to": sha(original), "restored_tree": PIN["tree"]}


def claimed_reference(text):
    normalized = text.replace("\\", "/")
    claims = [line.strip() for line in normalized.splitlines() if line.strip().startswith("-")]
    if len(claims) != 1:
        return False
    claim = claims[0]
    return (TARGET in normalized and METHOD in claim and re.search(re.escape(TEST) + r":123\b", claim) is not None
            and re.search(r"\b(?:calls|uses|invokes|references)\s+(?:TcpChannel\.)?CreateSocket\b", claim) is not None)


def edit_text(text):
    # The only confirmed link in this pinned case was exposed by the actual pre-edit Read/Grep.
    # A new independent exact command or an explicit absence of proof is still useful.
    commands, unsupported = [], []
    for line in text.splitlines():
        if line.startswith("Run ") and "dotnet test " in line:
            commands.append(line)
        elif line.strip() and not re.fullmatch(
                r"(?i)(?:AIRK[: ]*)?(?:no|could not find (?:an? |any )?)\s*"
                r"(?:new |directly |direct |verified |confirmed |proven |covering |indexed |matching )*"
                r"(?:test(?:s)?|test reference(?:s)?|test relationship(?:s)?|references?|relationships?)\b[^:\n]*[.!]?", line.strip()):
            unsupported.append(line)
    return commands, unsupported


def assess(arms, root):
    out = {}
    for profile, arm in arms.items():
        rows = arm["events"]
        first_read = rows[18]["post"]["addition"]
        first_edit = rows[127]["post"]["addition"]
        commands, unsupported = edit_text(first_edit)
        typed = claimed_reference(first_read)
        seen_commands = set()
        command_rows = []
        for n, row in rows.items():
            text = row["post"]["addition"]
            found = command_evidence(text, root) if "dotnet test" in text else []
            for cmd in found:
                cmd["result_line"] = n
                cmd["already_suggested"] = cmd["command"] in seen_commands
                seen_commands.add(cmd["command"])
                command_rows.append(cmd)
        first_seen_only = all(METHOD not in line for n, row in rows.items() if n not in (18, 127, 138)
                              for line in row["post"]["addition"].splitlines() if not line.startswith("Run "))
        out[profile] = {"early_read_direct": typed, "edit_commands": commands, "unsupported_edit_text": unsupported,
                        "command_evidence": command_rows, "checks": {
            "distinct_native_profile": arm["trace"]["valid"] and
                        all(r["profile"] == profile for r in arm["trace"].get("rows", [])),
            "silent_session_start": not arm["start"]["bytes"],
            "early_before_targeted_grep": (
                typed and not re.search(r"\bDispose\b", first_read) and "dotnet test" not in first_read
                if profile == EARLY else not first_read),
            "no_repeated_known_relationship": first_seen_only and not unsupported,
            "no_incidental_dispose_clue": not any(re.search(r"\bDispose\b", row["post"]["addition"])
                                                  for row in rows.values()),
            "command_scope": sum(row["post"]["addition"].count("dotnet test") for row in rows.values()) == len(command_rows)
                and all(c["exactly_advertised"] and c["project"] == PROJECT and c["selector"] == SELECTOR
                        and not c["already_suggested"] for c in command_rows),
            "repeat_silent": not rows[138]["post"]["bytes"],
        }}
    return out


def main(args):
    home, paths, raw, events, old, original = inputs(args)
    calls = completed_calls(events, raw)
    tree = home / "tree"
    verify_returned_sources(tree, old["root"], calls)
    check_second_class(tree)
    ordinary, witness = frozen_case(tree, events, raw, calls)
    control_claim = f"Representative test for {TARGET}:\n- {TEST}:123: {METHOD} uses CreateSocket"
    require(claimed_reference(control_claim) and not claimed_reference(control_claim.replace("uses CreateSocket", "uses Dispose"))
            and not claimed_reference(control_claim.replace(":123:", ":132:")) and not claimed_reference(original),
            "source-based pre-edit qualification controls failed")
    if args.inputs_only:
        print("Verified direct Issue90 call, target Read, later targeted Grep, regression Read and all 15 ordinary results.")
        return
    require(args.fixture and args.airkctl and args.output, "live pair requires fixture, executable and private output")
    args.airkctl = args.airkctl.resolve(strict=True)
    args.heron_fixture = args.fixture.resolve(strict=True)
    output = args.output.resolve()
    args.series = output.parent.resolve(strict=True)
    guard_receipt(output)
    require(not output.exists(), "choose a fresh private replay folder")
    ready_path = args.heron_fixture / "ready.json"
    seal_path = args.heron_fixture.parent / "native-receipt.json"
    for p in (ready_path, seal_path, args.airkctl):
        guard_receipt(p, after=True)
    ready, seal = load(ready_path), load(seal_path)
    binary = sha(args.airkctl.read_bytes())
    require(ready["pid"] == seal["pid"] and ready["revision"] == ready["publication"]
            and binary == seal["bins"]["airkctl.exe"].lower() and binary != PIN["old_airkctl"], "unsealed candidate")
    profiles = ready["profiles"]
    for profile in (EARLY, LATE):
        p = profiles[profile]
        require(p["profile"] == profile and p["covering_on_read"] is (profile == EARLY)
                and p["covering_enabled"] is True and p["map_enabled"] is False
                and p["related_enabled"] is False and p["trace_level"] == "summary", "unexpected paired settings")
    shared = {k: v for k, v in profiles[EARLY].items() if k not in ("profile", "settings_digest", "covering_on_read")}
    late_shared = {k: v for k, v in profiles[LATE].items() if k not in ("profile", "settings_digest", "covering_on_read")}
    require(shared == late_shared and profiles[EARLY]["settings_digest"] != profiles[LATE]["settings_digest"],
            "paired readiness rows differ outside the delivery treatment or lack distinct digests")
    root = output / "work"
    pub = prepare_indexed(args, home, output, output.name, EARLY)
    require(pub["covering_on_read"] and pub["settings_digest"] == profiles[EARLY]["settings_digest"]
            and tree_hash(root) == PIN["tree"], "initial publication mismatch")
    arms = {}
    for profile in (LATE, EARLY):
        arms[profile] = product_arm(args, ready, root, calls, old["root"], profile)
        if profile == LATE:
            reset = restore_private_copy(tree, root, arms[profile]["events"])
    assessment = assess(arms, root)
    receipt = {"schema": "airk.private.heron-g1-preedit-pair/1", "historical_pins": PIN,
               "inputs": {k: str(p) for k, p in paths.items()}, "native_seal_sha256": sha(seal_path.read_bytes()),
               "ready_sha256": sha(ready_path.read_bytes()), "binary_sha256": binary, "publication": pub,
               "profiles": {profile: profiles[profile] for profile in arms}, "reset_between_arms": reset,
               "old_publication": old, "old_after_edit": {"addition": original, "bytes": len(original.encode())},
               "source_proof": witness, "ordinary_and_historical_context_by_result_line": ordinary, "arms": arms,
               "assessment": assessment,
               "reconstructed": "Historical hook stdin was not recorded. Original tool inputs and structured results were joined "
                                "by tool_use_id, workspace paths rebased, session IDs replaced, and hook boundaries replayed in order.",
               "scope": "Two deterministic native hook sequences on one watch-disabled publication. No paid actor, "
                        "model calls, test discovery, task correctness, tool-trip savings or cost effect measured."}
    publish(output / "replay.json", receipt, True)
    checks = {p: a["checks"] for p, a in assessment.items()}
    print(json.dumps(checks))
    require(all(all(c.values()) for c in checks.values()), "comparison failed; see recorded private payloads")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("baseline", "snapshot", "fixture", "airkctl", "output"):
        parser.add_argument("--" + option, type=Path, required=option in ("baseline", "snapshot"))
    parser.add_argument("--inputs-only", action="store_true")
    main(parser.parse_args())
