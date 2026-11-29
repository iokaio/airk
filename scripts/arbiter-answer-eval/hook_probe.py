# SPDX-License-Identifier: Apache-2.0
"""Delivery probe for Claude Code hooks (back-to-rust.md, Phase 0 step 0.1).

Answers, with receipts and harmless markers in a synthetic folder, whether hooks
run in headless mode in a folder the client has no trust record for; whether
context a hook adds reaches the model at session start, at sub-agent start,
before and after a tool and at prompt submission; whether tool hooks fire inside
a sub-agent; what a deliberately slow hook does; and what a session-start
addition does to the prompt cache.

No repository content is sent. Each call writes ``stream.jsonl``, ``hooks.jsonl``
(every hook input the client delivered, as received) and ``call.json`` under the
output folder.

    python -B hook_probe.py run --output <new folder> [--calls A B C D]
    python -B hook_probe.py hook --log <file> --event <Name> [--sleep S] [--size N]   (called by the client)
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import common  # noqa: E402

SCHEMA = "airk.private.hook-probe/1"
EVENTS = ("SessionStart", "SubagentStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "PreCompact",
          "SubagentStop", "Stop", "SessionEnd")
# The marker each event adds. Facts, not instructions, as the design requires of real additions.
MARKS = {
    "SessionStart": "PROBE-MARK-SS: the probe folder's codename is AMBER-41.",
    "SubagentStart": "PROBE-MARK-SA: the sub-agent's codename is BLUE-17.",
    "UserPromptSubmit": "PROBE-MARK-UP: the prompt was received at hook time.",
    "PreToolUse": "PROBE-MARK-PRE: a tool is about to run.",
    "PostToolUse": "PROBE-MARK-POST: notes.txt is covered by test probe_notes_test.",
}
NOTES = "This is a synthetic probe file.\nIt holds nothing of value.\n"
PROMPT = ("Read notes.txt with the Read tool. Then use the Agent tool once, with subagent_type general-purpose, "
          "asking the sub-agent to read notes.txt and to reply with every line it can see anywhere in its own "
          "context that contains the text PROBE-MARK, copied exactly, or NONE. When it returns, reply with three "
          "sections: MINE: every line containing PROBE-MARK that you can see anywhere in your context, copied exactly "
          "(or NONE); SUBAGENT: what the sub-agent reported; WHERE: for each of your lines, whether it appeared in "
          "a system reminder, a tool result or elsewhere.")
SIMPLE = "Reply with the single word READY."


def hook_main(args: argparse.Namespace) -> int:
    """What the client runs for one event: log the input, optionally wait, add the event's marker."""
    raw = sys.stdin.buffer.read()
    started = time.time()
    try:
        data = json.loads(raw.decode("utf-8") or "{}")
    except ValueError:
        data = {"unparsed": raw.decode("utf-8", errors="replace")}
    if args.sleep:
        time.sleep(args.sleep)
    with Path(args.log).open("a", encoding="utf-8", newline="\n") as log:
        log.write(json.dumps({"event": args.event, "at": started, "slept": args.sleep, "input": data}) + "\n")
    text = MARKS.get(args.event)
    if args.text_file:
        # An exact recorded addition (surface_token_measurement.md): the bytes, nothing else.
        text = Path(args.text_file).read_text(encoding="utf-8")
    if args.size:
        # A sized addition for the cache measurement: neutral filler lines.
        text = (text or "") + "\n" + "\n".join(f"PROBE-FILL line {n}: component c{n} lives in src/c{n}." for n in range(args.size))
    if args.silent:
        text = None
    if text and args.event in MARKS:
        print(json.dumps({"hookSpecificOutput": {"hookEventName": args.event, "additionalContext": text}}))
    return 0


def hooks_settings(log: Path, events: tuple[str, ...], sleep: dict[str, float] | None = None,
                   timeout: dict[str, int] | None = None, size: int = 0) -> dict:
    hooks: dict = {}
    for event in events:
        # Claude Code on Windows runs hook commands through Git Bash: backslashes would be eaten.
        argv = [Path(sys.executable).as_posix(), "-B", (HERE / "hook_probe.py").as_posix(), "hook", "--log", log.as_posix(), "--event", event]
        if sleep and event in sleep:
            argv += ["--sleep", str(sleep[event])]
        if size and event == "SessionStart":
            argv += ["--size", str(size)]
        entry: dict = {"type": "command", "command": subprocess.list2cmdline(argv)}
        if timeout and event in timeout:
            entry["timeout"] = timeout[event]
        group: dict = {"hooks": [entry]}
        if event in ("PreToolUse", "PostToolUse"):
            group["matcher"] = "Read"
        hooks[event] = [group]
    return {"hooks": hooks}


MEASURE_PROMPTS = {
    "SessionStart": SIMPLE,
    "PostToolUse": "Read notes.txt with the Read tool, then reply with the single word DONE.",
}


def measure_main(args: argparse.Namespace) -> int:
    """Cold and cached provider usage with and without one exact addition at one event.

    For each event the control (no addition) and the treatment (the exact text) each run twice
    back to back: the first request is cold for the added span, the second warm. Every request's
    usage is kept; deltas are treatment minus control per request position.
    """
    out = args.output.resolve()
    out.mkdir(parents=False)
    text = args.text_file.resolve(strict=True)
    event = args.event
    rows = {}
    for arm in ("control", "treatment"):
        for turn in ("cold", "warm"):
            folder = out / f"{arm}-{turn}"
            folder.mkdir()
            log = folder / "hooks.jsonl"
            settings = hooks_settings(log, (event,))
            if arm == "treatment":
                entry = settings["hooks"][event][0]["hooks"][0]
                entry["command"] += " " + subprocess.list2cmdline(["--text-file", text.as_posix()])
            else:
                entry = settings["hooks"][event][0]["hooks"][0]
                entry["command"] += " --size 0 --silent"
            rows[f"{arm}-{turn}"] = run_call(f"{arm}-{turn}", folder, ["--setting-sources", ""],
                                             MEASURE_PROMPTS[event], "Read", settings, None)
    def counters(usage):
        usage = usage or {}
        creation = usage.get("cache_creation") or {}
        return {"input": usage.get("input_tokens"), "cache_read": usage.get("cache_read_input_tokens"),
                "cache_write": usage.get("cache_creation_input_tokens"),
                "cache_write_1h": creation.get("ephemeral_1h_input_tokens"),
                "cache_write_5m": creation.get("ephemeral_5m_input_tokens"), "output": usage.get("output_tokens")}
    table = {}
    for turn in ("cold", "warm"):
        control = [counters(r["usage"]) for r in rows[f"control-{turn}"]["requests"]]
        treatment = [counters(r["usage"]) for r in rows[f"treatment-{turn}"]["requests"]]
        deltas = []
        for position, (c, t) in enumerate(zip(control, treatment)):
            deltas.append({"request": position, **{k: (t[k] - c[k]) if isinstance(t[k], int) and isinstance(c[k], int) else None
                                                   for k in c}})
        table[turn] = {"control": control, "treatment": treatment, "treatment_minus_control": deltas,
                       "requests_match": len(control) == len(treatment)}
    raw = text.read_bytes()
    import hashlib
    report = {"schema": "airk.private.surface-token-measurement/1", "event": event, "text": str(text),
              "text_bytes": len(raw), "text_sha256": hashlib.sha256(raw).hexdigest(),
              "delivered": {k: v["hook_events_delivered"] for k, v in rows.items()},
              "table": table, "total_cost_usd": sum(r.get("cost_usd") or 0 for r in rows.values())}
    (out / "measurement.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(json.dumps({"event": event, "bytes": len(raw), "cold": table["cold"]["treatment_minus_control"],
                      "warm": table["warm"]["treatment_minus_control"], "cost": report["total_cost_usd"]}))
    return 0


def run_call(name: str, folder: Path, argv_extra: list[str], prompt: str, tools: str, settings: dict | None,
             project_settings: dict | None) -> dict:
    work = folder / "work"
    work.mkdir(parents=True)
    (work / "notes.txt").write_text(NOTES, encoding="utf-8", newline="\n")
    if project_settings is not None:
        (work / ".claude").mkdir()
        (work / ".claude" / "settings.json").write_text(json.dumps(project_settings, indent=2), encoding="utf-8")
    claude = common.find_claude()
    argv = [claude, "-p", "--model", "claude-sonnet-5-5", "--tools", tools, "--allowedTools", tools,
            "--permission-mode", "dontAsk", "--no-session-persistence", "--max-turns", "12",
            "--output-format", "stream-json", "--verbose", "--include-hook-events", "--disable-slash-commands",
            *argv_extra]
    if settings is not None:
        argv += ["--settings", json.dumps(settings)]
    env = common.clean_child_env()
    started = time.monotonic()
    with (folder / "stream.jsonl").open("wb") as out, (folder / "stderr.log").open("wb") as err:
        proc = subprocess.run(argv, cwd=work, input=prompt.encode("utf-8"), stdout=out, stderr=err, env=env,
                              timeout=900, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    wall = round(time.monotonic() - started, 3)
    events = common.read_jsonl(folder / "stream.jsonl")
    result = next((e for e in reversed(events) if e.get("type") == "result"), {})
    requests = []
    for event in events:
        message = event.get("message") or {}
        if event.get("type") == "assistant" and message.get("id") and message["id"] not in {r["id"] for r in requests}:
            requests.append({"id": message["id"], "parent_tool_use_id": event.get("parent_tool_use_id"),
                             "usage": message.get("usage")})
    hooks_log = folder / "hooks.jsonl"
    delivered = common.read_jsonl(hooks_log) if hooks_log.is_file() else []
    record = {"schema": SCHEMA, "call": name, "claude": common.claude_version(claude), "argv": argv[1:],
              "exit_code": proc.returncode, "wall_seconds": wall, "cost_usd": result.get("total_cost_usd"),
              "usage": result.get("usage"), "requests": requests,
              "final": result.get("result"), "hook_events_delivered": [row["event"] for row in delivered],
              "hook_inputs_with_agent_id": sum(1 for row in delivered if (row.get("input") or {}).get("agent_id")),
              "hook_stream_events": sum(1 for e in events if e.get("type") == "system" and "hook" in str(e.get("subtype", ""))),
              "project_settings": project_settings is not None}
    (folder / "call.json").write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(f"{name}: exit={proc.returncode} wall={wall}s cost=${record['cost_usd']} events={record['hook_events_delivered']}",
          flush=True)
    return record


def run_main(args: argparse.Namespace) -> int:
    out = args.output.resolve()
    out.mkdir(parents=False)
    calls = args.calls
    rows = []
    all_events = ("SessionStart", "SubagentStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "SubagentStop", "Stop",
                  "SessionEnd")
    if "A" in calls:  # flag-level settings, no setting sources, a folder with no trust record
        folder = out / "A-flag-settings"
        folder.mkdir()
        rows.append(run_call("A", folder, ["--setting-sources", ""], PROMPT, "Read,Agent",
                             hooks_settings(folder / "hooks.jsonl", all_events), None))
    if "B" in calls:  # project-level settings file in the untrusted folder
        folder = out / "B-project-settings"
        folder.mkdir()
        rows.append(run_call("B", folder, ["--setting-sources", "project"], PROMPT, "Read,Agent", None,
                             hooks_settings(folder / "hooks.jsonl", all_events)))
    if "C" in calls:  # a slow after-tool hook against its own time limit
        folder = out / "C-timeout"
        folder.mkdir()
        rows.append(run_call("C", folder, ["--setting-sources", ""], "Read notes.txt, then reply DONE and list any line "
                             "containing PROBE-MARK you can see, or NONE.", "Read",
                             hooks_settings(folder / "hooks.jsonl", ("SessionStart", "PostToolUse"),
                                            sleep={"PostToolUse": 20}, timeout={"PostToolUse": 3}), None))
    if "D" in calls:  # prompt cache: two plain calls, then two with a sized session-start addition
        for label, size in (("D1-plain", 0), ("D2-plain", 0), ("D3-ss-addition", 120), ("D4-ss-addition", 120)):
            folder = out / label
            folder.mkdir()
            settings = hooks_settings(folder / "hooks.jsonl", ("SessionStart",), size=size) if size else None
            rows.append(run_call(label, folder, ["--setting-sources", ""], SIMPLE, "Read", settings, None))
    total = sum(row.get("cost_usd") or 0 for row in rows)
    (out / "probe.json").write_text(json.dumps({"schema": SCHEMA, "calls": rows, "total_cost_usd": total}, indent=2) + "\n",
                                    encoding="utf-8", newline="\n")
    print(f"total ${total:.4f}")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="cmd", required=True)
    run = sub.add_parser("run")
    run.add_argument("--output", required=True, type=Path)
    run.add_argument("--calls", nargs="+", default=["A", "B", "C", "D"])
    hook = sub.add_parser("hook")
    hook.add_argument("--log", required=True)
    hook.add_argument("--event", required=True)
    hook.add_argument("--sleep", type=float, default=0.0)
    hook.add_argument("--size", type=int, default=0)
    hook.add_argument("--text-file", help="add this exact text instead of the event's marker")
    hook.add_argument("--silent", action="store_true", help="log the event and add nothing (a measurement control)")
    measure = sub.add_parser("measure")
    measure.add_argument("--output", required=True, type=Path)
    measure.add_argument("--event", required=True, choices=sorted(MEASURE_PROMPTS))
    measure.add_argument("--text-file", required=True, type=Path)
    args = parser.parse_args(argv)
    if args.cmd == "measure":
        return measure_main(args)
    return hook_main(args) if args.cmd == "hook" else run_main(args)


if __name__ == "__main__":
    sys.exit(main())
