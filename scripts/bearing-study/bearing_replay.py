# SPDX-License-Identifier: Apache-2.0
"""Replay recorded Claude Code hook inputs through a private AIRK runtime."""
from __future__ import annotations

import argparse
import json
import os
import re
import shlex
import subprocess
import sys
import tempfile
import uuid
from collections import Counter
from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import _paths  # noqa: E402,F401
import common
from agent_cost_run import product_hook_command
from bearing_arms import PROFILES, S1_SWITCHES, SETTINGS_SOURCE, switch_scopes, write_settings
from bearing_exposure import classify, load_classes
from bearing_mcp import verify_sources
from heron_hook_text import decode_response, service_kind

CASE_SWITCH = {
    "N3": "acceptanceCriteria", "N1": "callerRegressions", "N38": "captionMeasures",
    "A21": "commandReceipts", "N42": "demoCheckpoints", "C4": "dependencyTargets",
    "N7": "findingReview", "C2": "generatedOwner", "N24": "incidentTimeline",
    "N25": "measureDenominators", "N29": "planPrerequisites", "N17": "proseInvariants",
    "N10": "releaseParameters", "N39": "renderedAccessibility", "N34": "requirementObligations",
    "N35": "researchSources", "C10": "revertedChange", "N4": "rolloutCompatibility",
    "N37": "speakerAttribution", "N26": "supportSources", "N19": "termDefinitions",
    "N30": "testMatrix",
}
SWITCHES = sorted(f"hooks.facts.{name}" for name in CASE_SWITCH.values())
TRACE_NAME = "agent-trace.jsonl"
TASK_ID = re.compile(r"[A-Z][0-9]{1,4}")
SESSION_FOLDER = re.compile(r"[0-9]{4,}-S1")
REASONS = {
    "added", "already_supplied", "budget_spent", "disabled", "ended", "failed", "late",
    "nothing_to_add", "not_indexed", "observed", "silenced",
}


class ReplayError(ValueError):
    """An error message that is safe to surface from private input processing."""


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ReplayError(message)


def read_json(path: Path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def events(rows: list[dict], prompt: str) -> list[tuple[str, dict]]:
    # The actor transcript logs each finished tool result after its PostToolUse handler.
    # PreToolUse follows the tool request, including guard-refused or failed invocations.
    planned = [("SessionStart", {"source": "startup"}), ("UserPromptSubmit", {"prompt": prompt})]
    pending = {}
    seen = set()
    for row in rows:
        contents = row.get("message", {}).get("content", [])
        if row.get("type") not in {"assistant", "user"} or not isinstance(contents, list):
            continue
        require(not row.get("parent_tool_use_id"), "nested tool calls are unsupported")
        tool_results = [block for block in contents if block.get("type") == "tool_result"]
        require(len(tool_results) <= 1, "tool result cannot be attributed to one response")
        for block in contents:
            if block.get("type") == "tool_use":
                tool_id = block["id"]
                require(tool_id not in seen, "duplicate tool invocation")
                seen.add(tool_id)
                pending[tool_id] = {
                    "tool_name": block["name"],
                    "tool_input": row["wire_tool_inputs"][tool_id],
                }
                planned.append(("PreToolUse", pending[tool_id]))
            elif block.get("type") == "tool_result":
                require(block["tool_use_id"] in pending, "uncorrelated tool result")
                call = pending.pop(block["tool_use_id"])
                if not block.get("is_error"):
                    planned.append(("PostToolUse", {**call, "tool_response": row["tool_use_result"]}))
    require(not pending, "tool invocation lacks a recorded result")
    return [*planned, ("SessionEnd", {})]


@dataclass(frozen=True)
class Task:
    task_id: str
    work: Path
    index: str
    events: list[tuple[str, dict]]
    timeouts: dict[str, float]


def load_task(folder: Path, index: str) -> Task:
    receipt = read_json(folder / "session.json")
    meta = receipt["task"]
    task_id = meta["slot"]
    require(TASK_ID.fullmatch(task_id), "invalid task identifier")
    delivery = receipt["hook_delivery"]
    require(receipt.get("completed") is True and receipt.get("exit_code") == 0
            and delivery.get("valid") is True and delivery.get("profile") == PROFILES["S1"],
            "the recorded task lacks a verified completed S1 session")
    require(not receipt.get("guidance"), "input uses a prompt reconstruction this replay does not support")
    work = Path(receipt["prepared_workspace"]["work"]).resolve(strict=True)
    require(work.samefile(folder / "work"), "recorded work folder differs from the session checkout")
    solver = Path(meta["path"])
    require(common.sha256_file(solver) == meta["sha256"], "the recorded solver input changed")
    rows = common.read_jsonl(folder / "stream.jsonl")
    starts = [row for row in rows if row.get("type") == "system" and row.get("subtype") == "init"]
    ends = [row for row in rows if row.get("type") == "result"]
    require(len(starts) == len(ends) == 1
            and starts[0]["session_id"] == ends[0]["session_id"] == delivery["session_id"]
            and Path(starts[0]["cwd"]).samefile(work), "the recorded stream has a different actor identity")
    planned = events(rows, read_json(solver)["instruction"])
    require(Counter(service_kind(kind) for kind, _ in planned)
            == {key: row["count"] for key, row in delivery["events"].items()},
            "recorded hook counts differ from the replay plan")
    argv = receipt["command"]
    registered = json.loads(argv[argv.index("--settings") + 1])["hooks"]
    command = shlex.split(product_hook_command(receipt["product_hooks"]))
    timeouts = {}
    for kind in {name for name, _ in planned}:
        timeouts[kind], = [handler["timeout"] for group in registered[kind] for handler in group["hooks"]
                           if shlex.split(handler["command"]) == command]
    return Task(task_id, work, index, planned, timeouts)


def measure_trace(rows: list[dict], session: str, profile: str, digest: str,
                  sent: list[tuple[str, int]]) -> Counter:
    rows = [row for row in rows if row.get("session") == session]
    require(len(rows) == len(sent), "incomplete replay hook trace")
    reasons = Counter()
    for row, (kind, size) in zip(rows, sent, strict=True):
        reason = row.get("reason")
        require(row.get("client") == "claude-code" and row.get("agent") is None
                and row.get("profile") == row.get("label") == profile and row.get("digest") == digest
                and row.get("event") == service_kind(kind) and row.get("shadow") is False and "text" not in row
                and row.get("bytes") == size and reason in REASONS and (reason == "added") == (size > 0),
                "replay trace differs from the pinned treatment or client response")
        reasons[reason] += 1
    require(reasons["not_indexed"] == reasons["silenced"] == 0 and sent[0][1] > 0,
            "indexed replay did not receive the ordinary session map")
    return reasons


def replay(task: Task, cli: Path, control: Path, arm: str, digest: str, rules: list) -> dict:
    session = f"bearing-replay-{uuid.uuid4()}"
    profile = PROFILES[arm]
    command = [str(cli), "--service-runtime-dir", str(control), "hook", "claude-code"]
    env = {**os.environ, "AIRK_ASSIST_PROFILE": profile}
    cases = dict.fromkeys(SWITCHES, 0)
    addition_counts, sent = Counter(), []
    for kind, data in task.events:
        payload = {"session_id": session, "cwd": str(task.work), "hook_event_name": kind, **data}
        child = subprocess.run(command, input=json.dumps(payload, ensure_ascii=False).encode("utf-8"),
                               capture_output=True, cwd=task.work, env=env, timeout=task.timeouts[kind])
        require(child.returncode == 0 and not child.stderr, "AIRK hook process failed")
        state, text = decode_response({"outcome": "success", "exit_code": 0,
                                       "stdout": child.stdout.decode("utf-8")}, kind)
        require(state in {"addition", "empty"}, "unrecognized AIRK hook response")
        sent.append((kind, len(text.encode("utf-8")) if text else 0))
        if text:
            label = classify(text, rules)
            addition_counts[label["class"]] += 1
            if label["class"] == "bearing":
                cases[f"hooks.facts.{CASE_SWITCH[label['name']]}"] += 1
    rows = common.read_jsonl(control / "agent-trace.1.jsonl") + common.read_jsonl(control / TRACE_NAME)
    reasons = measure_trace(rows, session, profile, digest, sent)
    return {"cases": cases, "bearing": sum(cases.values()), "ordinary": addition_counts["ordinary"],
            "ambiguous": addition_counts["ambiguous"], "unclassified": addition_counts["unclassified"],
            "hook_events": len(sent), "reasons": dict(sorted(reasons.items()))}


def replace_settings(path: Path, content: bytes) -> None:
    # Create alongside the target so the private control directory supplies the ACL
    # and a concurrent hook observes one complete settings file.
    temp = None
    try:
        with tempfile.NamedTemporaryFile(dir=path.parent, prefix=".bearing-replay-", delete=False) as handle:
            temp = Path(handle.name)
            handle.write(content)
        os.replace(temp, path)
    finally:
        if temp is not None:
            temp.unlink(missing_ok=True)


@contextmanager
def private_settings(control: Path):
    path = control / "agent-settings.json"
    lock = control / ".bearing-replay.lock"
    try:
        with lock.open("x", encoding="ascii") as lease:
            lease.write(f"{os.getpid()}\n")
    except FileExistsError:
        raise ReplayError("another replay owns the private control root") from None
    try:
        require(not path.is_symlink(), "replay settings path is a symlink")
        saved = path.read_bytes() if path.exists() else None
        try:
            yield path
        finally:
            if saved is None:
                path.unlink(missing_ok=True)
            else:
                replace_settings(path, saved)
    finally:
        lock.unlink()


def summarize(reports: dict, arm: str) -> dict:
    measured = [task[arm] for task in reports.values() if not task[arm].get("unavailable")]
    return {"tasks": len(reports), "measured_tasks": len(measured),
            "unavailable_tasks": len(reports) - len(measured),
            "exposed_tasks": sum(result["bearing"] > 0 for result in measured),
            "bearing": sum(result["bearing"] for result in measured),
            "cases": {key: sum(result["cases"][key] for result in measured) for key in SWITCHES}}


def run(args: argparse.Namespace) -> dict:
    control = args.private_control.resolve(strict=True)
    cli = args.airkctl.resolve(strict=True)
    sessions = args.sessions.resolve(strict=True)
    require(not args.output.exists(), "replay report output already exists")
    require(not args.output.resolve().is_relative_to(Path(__file__).resolve().parents[2]),
            "write the replay report outside this checkout")
    indexes = read_json(args.indexes)
    require(indexes and all(SESSION_FOLDER.fullmatch(name) for name in indexes)
            and len(set(indexes.values())) == len(indexes), "expected distinct indexes for S1 session folders")
    arm_pins = read_json(args.arms)["arms"]
    pinned = {arm: arm_pins[arm]["settings_digest"] for arm in PROFILES}
    require(all(re.fullmatch(r"[0-9a-f]{16}", digest) for digest in pinned.values())
            and len(set(pinned.values())) == 2, "invalid arm digest pins")
    classes = read_json(args.classes)
    rules = load_classes(classes)
    require({name for kind, name, _ in rules if kind == "bearing"} == CASE_SWITCH.keys(),
            "the class file must cover each S1 switch")
    require(sorted(read_json(S1_SWITCHES)) == SWITCHES, "the S1 switch map differs from the frozen catalog")
    scopes = switch_scopes(SETTINGS_SOURCE.read_text(encoding="utf-8"))
    global_only = frozenset(key for key in SWITCHES if scopes[key])
    tasks = []
    for name, index in sorted(indexes.items()):
        folder = sessions / name
        original = Path(read_json(folder / "session.json")["product_hooks"]["control"]).resolve()
        require(control != original and not control.is_relative_to(original)
                and not original.is_relative_to(control), "replay requires a control root separate from the study installation")
        tasks.append(load_task(folder, index))
    require(len({task.task_id for task in tasks}) == len(tasks), "duplicate task identifier")
    health = subprocess.run([str(cli), "--output", "json", "service", "health", "--runtime-dir", str(control)],
                            capture_output=True, check=True, timeout=30)
    require(json.loads(health.stdout)["observation"]["executable_sha256"] == common.sha256_file(args.service),
            "the private service image differs from the selected build")
    for task in tasks:
        verify_sources(cli, control, task.index, task.work)
    reports = {task.task_id: {} for task in tasks}
    with private_settings(control) as settings:
        for arm in PROFILES:
            payload = write_settings({}, SWITCHES, arm=arm, global_only=global_only)
            replace_settings(settings, json.dumps(payload).encode("utf-8"))
            for task in tasks:
                try:
                    reports[task.task_id][arm] = replay(task, cli, control, arm, pinned[arm], rules)
                except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
                    message = str(error) if isinstance(error, ReplayError) else "invalid private hook response or process failure"
                    print(f"Replay unavailable for {task.task_id} {arm}: {message}", file=sys.stderr)
                    reports[task.task_id][arm] = {"unavailable": 1}
    totals = {arm: summarize(reports, arm) for arm in PROFILES}
    return {"schema": "airk.bearing.replay/1", "tasks": reports, "totals": totals}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("airkctl", "service", "private-control", "sessions", "indexes", "arms", "classes", "output"):
        parser.add_argument(f"--{name}", required=True, type=Path, metavar="PATH")
    args = parser.parse_args()
    try:
        report = run(args)
        with args.output.open("x", encoding="utf-8", newline="\n") as output:
            json.dump(report, output, indent=2, sort_keys=True)
            output.write("\n")
        return int(any(arm["unavailable_tasks"] for arm in report["totals"].values()))
    except ReplayError as error:
        print(f"Replay refused: {error}", file=sys.stderr)
        return 1
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
        print("Replay refused: private input format, scope, or runtime verification failed", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
