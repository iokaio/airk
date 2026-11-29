# SPDX-License-Identifier: Apache-2.0
"""Delivery probe for Codex and GitHub Copilot CLI hooks (back-to-rust.md, Phase 6 step 6.1).

The Codex and Copilot counterpart of ``hook_probe.py`` (step 0.1, Claude Code). With harmless
marker lines in a synthetic folder, it answers whether hooks run headless and in a folder the
client has no trust record for; whether added context reaches the model at session start,
sub-agent start and after a tool; whether tool hooks fire inside a sub-agent and identify it; what
a deliberately slow hook does; and, for Codex, what the per-hook output cap does to a large
session-start addition.

It never writes the user's own client configuration. Codex hooks are passed per run with
``-c hooks.<Event>=[...]``; Copilot hooks are a temporary folder's own ``.github/hooks`` file, and
that folder is trusted for one run with ``COPILOT_ALLOW_ALL=true``. Each call writes
``stdout.jsonl`` (the client's own JSON output), ``stderr.txt``, ``hooks.jsonl`` (every hook input
the client delivered, as received) and ``call.json`` under ``<output>/<call>``.

    python -B client_hook_probe.py run --client codex|copilot --output <new folder> --work-root <new synthetic folder> [--calls A B ...]
    python -B client_hook_probe.py hook --client codex|copilot --event <Name> --log <file> [--sleep S] [--size N]
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

SCHEMA = "airk.private.client-hook-probe/1"
SCRIPT = Path(__file__).resolve()
CODEX = os.environ.get("AIRK_PROBE_CODEX", "codex")
COPILOT = os.environ.get("AIRK_PROBE_COPILOT", "copilot")

# Facts, not instructions, as the design requires of real additions.
MARKS = {
    "SessionStart": "PROBE-MARK-SS: the probe folder's codename is AMBER-41.",
    "SubagentStart": "PROBE-MARK-SA: the sub-agent's codename is BLUE-17.",
    "UserPromptSubmit": "PROBE-MARK-UP: the prompt was received at hook time.",
    "PreToolUse": "PROBE-MARK-PRE: a tool is about to run.",
    "PostToolUse": "PROBE-MARK-POST: notes.txt is covered by test probe_notes_test.",
}
# Copilot's camelCase event keys and the neutral names the marks use.
COPILOT_EVENTS = {
    "sessionStart": "SessionStart",
    "subagentStart": "SubagentStart",
    "userPromptSubmitted": "UserPromptSubmit",
    "preToolUse": "PreToolUse",
    "postToolUse": "PostToolUse",
    "subagentStop": "SubagentStop",
    "preCompact": "PreCompact",
    "agentStop": "Stop",
    "sessionEnd": "SessionEnd",
}
# Copilot documents additionalContext for these events only.
COPILOT_CONTEXT = {"sessionStart", "subagentStart", "postToolUse"}
CODEX_EVENTS = ("SessionStart", "SubagentStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "PreCompact",
                "PostCompact", "SubagentStop", "Stop", "SessionEnd")
CODEX_CONTEXT = {"SessionStart", "SubagentStart", "UserPromptSubmit", "PreToolUse", "PostToolUse"}

NOTES = "This is a synthetic probe file.\nIt holds nothing of value.\n"
SIMPLE = "Reply with the single word READY, then list every line containing PROBE-MARK in your context, or NONE."
# The questions ask for facts the markers carry (codenames, the covering test), not for quotations
# of system text, which a model may decline to give.
QUESTIONS = ("(1) the probe folder's codename, (2) the sub-agent's codename, (3) which test covers notes.txt, "
             "(4) whether a note said a tool was about to run. For each, give the answer or UNKNOWN, and where in "
             "the context it appeared (system or developer text, a user message, a tool result, elsewhere)")
CODEX_PROMPT = (
    "Read notes.txt with a shell command. Then spawn exactly one sub-agent with the spawn_agent tool, asking it to "
    f"read notes.txt with a shell command and then to answer from its own context only: {QUESTIONS}. Wait for it. "
    f"Then reply with two sections. MINE: answer from your own context only: {QUESTIONS}. SUBAGENT: what the "
    "sub-agent reported, verbatim.")
COPILOT_PROMPT = (
    "Read notes.txt. Then use the task tool twice, one after the other: first with agent type explore, then with "
    f"agent type general-purpose. Ask each sub-agent to read notes.txt and then to answer from its own context only: "
    f"{QUESTIONS}. Then reply with three sections. MINE: answer from your own context only: {QUESTIONS}. EXPLORE "
    "and GENERAL: what each sub-agent reported, verbatim.")
SIZE_PROMPT = ("Reply with the highest N for which a line 'PROBE-FILL line N' appears in your context, the total "
               "number of such lines you can see, and whether any text says the output was truncated or saved to a "
               "file (quote it).")


def hook_main(args: argparse.Namespace) -> int:
    """What the client runs for one event: log the input, optionally wait, add the event's marker."""
    raw = sys.stdin.buffer.read()
    started = time.time()
    try:
        data = json.loads(raw.decode("utf-8") or "{}")
    except ValueError:
        data = {"unparsed": raw.decode("utf-8", errors="replace")}
    # Logged before any wait, so a hook the client cancels still leaves its input; a second line
    # marks a wait that finished.
    with Path(args.log).open("a", encoding="utf-8", newline="\n") as log:
        log.write(json.dumps({"event": args.event, "at": started, "slept": args.sleep, "input": data}) + "\n")
    if args.sleep:
        time.sleep(args.sleep)
        with Path(args.log).open("a", encoding="utf-8", newline="\n") as log:
            log.write(json.dumps({"event": args.event + ":woke", "at": time.time()}) + "\n")
    neutral = COPILOT_EVENTS.get(args.event, args.event) if args.client == "copilot" else args.event
    text = MARKS.get(neutral)
    if args.size:
        text = (text or "") + "\n" + "\n".join(
            f"PROBE-FILL line {n}: component c{n} lives in src/c{n}." for n in range(1, args.size + 1))
    if not text:
        return 0
    if args.client == "codex" and args.event in CODEX_CONTEXT:
        print(json.dumps({"hookSpecificOutput": {"hookEventName": args.event, "additionalContext": text}}))
    elif args.client == "copilot" and args.event in COPILOT_CONTEXT:
        print(json.dumps({"additionalContext": text}))
    return 0


def hook_command(client: str, event: str, log: Path, sleep: float = 0, size: int = 0) -> str:
    parts = [Path(sys.executable).as_posix(), "-B", SCRIPT.as_posix(), "hook", "--client", client, "--event", event,
             "--log", log.as_posix()]
    if sleep:
        parts += ["--sleep", str(sleep)]
    if size:
        parts += ["--size", str(size)]
    return " ".join(f'"{p}"' if " " in p else p for p in parts)


def codex_overrides(log: Path, events, sleep=None, timeout=None, size: dict | None = None,
                    limit: dict | None = None) -> list[str]:
    """`-c hooks.<Event>=[...]` arguments, as TOML inline tables; commands are TOML literal strings."""
    out = []
    for event in events:
        command = hook_command("codex", event, log, (sleep or {}).get(event, 0), (size or {}).get(event, 0))
        assert "'" not in command
        handler = f"type=\"command\",command='{command}',timeout={(timeout or {}).get(event, 30)}"
        if limit and event in limit:
            handler += f",additionalContextLimit={limit[event]}"
        matcher = 'matcher="*",' if event in ("PreToolUse", "PostToolUse") else ""
        out += ["-c", f"hooks.{event}=[{{{matcher}hooks=[{{{handler}}}]}}]"]
    return out


def copilot_hooks(log: Path, events, sleep=None, timeout=None) -> dict:
    hooks = {}
    for event in events:
        command = hook_command("copilot", event, log, (sleep or {}).get(event, 0))
        entry = {"type": "command", "command": command, "powershell": f"& {command}" if command.startswith('"') else command,
                 "bash": command, "timeoutSec": (timeout or {}).get(event, 30)}
        hooks[event] = [entry]
    return {"version": 1, "hooks": hooks}


def trusted_folders_digest() -> str:
    """Digest of Copilot's persisted trusted folders, to show a run did not add one."""
    home = Path(os.environ.get("COPILOT_HOME") or Path.home() / ".copilot")
    try:
        folders = json.loads((home / "config.json").read_text(encoding="utf-8")).get("trustedFolders", [])
    except (OSError, ValueError):
        folders = None
    return hashlib.sha256(json.dumps(folders, sort_keys=True).encode()).hexdigest()


CALLS = {
    "codex": {
        # No trust flag: does an unreviewed session-level hook run at all?
        "A": dict(prompt=SIMPLE, events=CODEX_EVENTS, trust=False),
        # Trust bypassed for this one invocation: delivery, sub-agent, tool hooks.
        "B": dict(prompt=CODEX_PROMPT, events=CODEX_EVENTS, trust=True),
        # A slow after-tool hook with a 3 s limit.
        "C": dict(prompt="Read notes.txt with a shell command, then reply DONE.", events=("SessionStart", "PostToolUse"),
                  trust=True, sleep={"PostToolUse": 20}, timeout={"PostToolUse": 3}),
        # A large session-start addition (about 6,000 tokens) under the default output cap.
        "D": dict(prompt=SIZE_PROMPT, events=("SessionStart",), trust=True, size={"SessionStart": 400}),
        # The same addition with the cap raised (additionalContextLimit).
        "E": dict(prompt=SIZE_PROMPT, events=("SessionStart",), trust=True, size={"SessionStart": 400},
                  limit={"SessionStart": 12000}),
        # An edit, to record what the tool hooks are told about a changed file.
        "F": dict(prompt="Add the line 'Third line.' to the end of notes.txt using apply_patch, then reply DONE.",
                  events=("PreToolUse", "PostToolUse"), trust=True, sandbox="workspace-write"),
    },
    "copilot": {
        # The folder is not trusted for this run: do its hooks run?
        "A": dict(prompt=SIMPLE, events=tuple(COPILOT_EVENTS), trust=False),
        # The folder trusted for this run: delivery, both sub-agent kinds, tool hooks.
        "B": dict(prompt=COPILOT_PROMPT, events=tuple(COPILOT_EVENTS), trust=True),
        # A slow after-tool hook with a 3 s limit.
        "C": dict(prompt="Read notes.txt, then reply DONE.", events=("sessionStart", "postToolUse"), trust=True,
                  sleep={"postToolUse": 20}, timeout={"postToolUse": 3}),
        # An edit and a search, to record what the tool hooks are told.
        "D": dict(prompt="Search this folder for files containing the word 'synthetic', then add the line "
                         "'Third line.' to the end of notes.txt with your edit tool, then reply DONE.",
                  events=("postToolUse",), trust=True),
    },
}


def run_call(client: str, name: str, spec: dict, root: Path, model: str | None, work_root: Path) -> dict:
    folder = root / name
    folder.mkdir(parents=True)
    # The synthetic folder lives outside any repository, so no client loads a parent's AGENTS.md,
    # CLAUDE.md or trust record; its files are copied into the receipt afterwards.
    work = work_root / f"{client}-{name}"
    work.mkdir(parents=True)
    (work / "notes.txt").write_text(NOTES, encoding="utf-8", newline="\n")
    log = folder / "hooks.jsonl"
    log.touch()
    env = dict(os.environ)
    before = None
    if client == "codex":
        cmd = [CODEX, "exec", "--json", "--skip-git-repo-check", "-s", spec.get("sandbox", "read-only"), "-C",
               str(work)]
        if spec["trust"]:
            cmd.append("--dangerously-bypass-hook-trust")
        if model:
            cmd += ["-m", model]
        cmd += codex_overrides(log, spec["events"], spec.get("sleep"), spec.get("timeout"), spec.get("size"),
                               spec.get("limit"))
        cmd.append(spec["prompt"])
    else:
        hooks = work / ".github" / "hooks"
        hooks.mkdir(parents=True)
        (hooks / "probe.json").write_text(json.dumps(copilot_hooks(log, spec["events"], spec.get("sleep"),
                                                                   spec.get("timeout")), indent=2), encoding="utf-8")
        exe = shutil.which(COPILOT) or COPILOT
        cmd = [exe, "-p", spec["prompt"], "--output-format", "json", "--no-ask-user", "--no-custom-instructions",
               "--disable-builtin-mcps", "--allow-all-tools", "--max-ai-credits", "30", "-C", str(work)]
        if model:
            cmd += ["--model", model]
        if spec["trust"]:
            env["COPILOT_ALLOW_ALL"] = "true"
        else:
            env.pop("COPILOT_ALLOW_ALL", None)
        before = trusted_folders_digest()
        if cmd[0].lower().endswith(".ps1"):
            cmd = ["pwsh", "-NoProfile", "-File", *cmd]
    started = time.time()
    proc = subprocess.run(cmd, cwd=work, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True, encoding="utf-8",
                          errors="replace", timeout=900)
    elapsed = time.time() - started
    (folder / "stdout.jsonl").write_text(proc.stdout, encoding="utf-8", newline="\n")
    (folder / "stderr.txt").write_text(proc.stderr, encoding="utf-8", newline="\n")
    record = {"schema": SCHEMA, "client": client, "call": name, "command": cmd, "exit": proc.returncode,
              "elapsed_s": round(elapsed, 1), "hook_events": [json.loads(line)["event"] for line in
                                                               log.read_text(encoding="utf-8").splitlines() if line]}
    if before is not None:
        record["trusted_folders_unchanged"] = before == trusted_folders_digest()
    record["work"] = str(work)
    (folder / "call.json").write_text(json.dumps(record, indent=2), encoding="utf-8")
    shutil.copytree(work, folder / "work", dirs_exist_ok=True)
    return record


def run_main(args: argparse.Namespace) -> int:
    root = Path(args.output).resolve()
    root.mkdir(parents=True, exist_ok=False)
    work_root = Path(args.work_root).resolve()
    work_root.mkdir(parents=True, exist_ok=False)
    for name in args.calls or sorted(CALLS[args.client]):
        record = run_call(args.client, name, CALLS[args.client][name], root, args.model, work_root)
        print(json.dumps({k: record[k] for k in ("call", "exit", "elapsed_s", "hook_events")}))
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="action", required=True)
    run = sub.add_parser("run")
    run.add_argument("--client", choices=("codex", "copilot"), required=True)
    run.add_argument("--output", required=True)
    run.add_argument("--calls", nargs="*")
    run.add_argument("--model")
    run.add_argument("--work-root", required=True, help="a new folder outside any repository")
    hook = sub.add_parser("hook")
    hook.add_argument("--client", choices=("codex", "copilot"), required=True)
    hook.add_argument("--event", required=True)
    hook.add_argument("--log", required=True)
    hook.add_argument("--sleep", type=float, default=0)
    hook.add_argument("--size", type=int, default=0)
    args = parser.parse_args()
    return hook_main(args) if args.action == "hook" else run_main(args)


if __name__ == "__main__":
    sys.exit(main())
