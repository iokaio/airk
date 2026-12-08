# SPDX-License-Identifier: Apache-2.0
"""Run one acting agent on one task, with or without Gather Context, and record what it cost.

Evaluation tooling for the cost comparison of 27 November 2026 (plan
``docs/history/campaigns/arbiter/retrieval-strategy-combined.md``, "Strategy from 27 November
2026"). The result of that comparison is the percentage lower model cost
with the tool, guarded by a result that is no less correct.

One session is headless Claude Code working in a fresh private copy of the
repository snapshot, with its ordinary file tools (Read, Grep, Glob, Edit,
Write) and nothing else. In the ``tool`` arm it also has the one Gather
Context tool, served by ``gather_context_mcp.py`` exactly as the build under
test advertises it. No first call is prescribed in either arm, so the
measure includes whether the agent chooses the tool and returns to it.

The session folder gets ``session.json`` (the command, the model, the
agent's own reported usage and cost, round trips, times, tool use by name,
Gather Context calls with seconds and bytes), ``stream.jsonl`` (the
transcript), ``answer.md`` (the final message) and ``changes.patch`` (what
the agent changed in its copy). Correctness is judged afterwards against the
task's frozen truth; this script does not judge.

    python -B agent_cost_run.py --task <task.json> --snapshot <source dir> --arm tool|plain \
        --model claude-sonnet-5-5 --output <new session dir> [--handle <handle.json> --repo <name>]
"""

from __future__ import annotations

import argparse
import difflib
import json
import os
import shlex
import shutil
import subprocess
import sys
import time
from pathlib import Path, PureWindowsPath

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import common  # noqa: E402
import tool_names  # noqa: E402
import product_skill  # noqa: E402
import session_verify  # noqa: E402

SCHEMA = "airk.private.agent-cost-session/1"
SERVER = "airk"
FILE_TOOLS = ("Read", "Grep", "Glob", "Edit", "Write")
DENIED = ("Bash", "PowerShell", "MultiEdit", "NotebookEdit", "LS", "WebFetch", "WebSearch", "Agent", "Task",
          "TodoWrite", "Skill", "ToolSearch", "SlashCommand", "BashOutput", "KillShell", "ExitPlanMode", "Monitor")
SYSTEM_PROMPT = """You are a software engineer working in a checkout of a repository. Carry out the task you are given.

- If the task asks for a change, make it by editing the files. Do not run builds, tests or any command; you have no shell.
- If the task asks a question or asks for a document, answer it in your final message, or write the document to a file if the task says where it belongs.
- Work the way you normally would. Stop when the task is done.
- End with a short final message: what you changed or found, citing each location as path:line."""
PUBLIC_TOOL = "gather_context"


def summarize(events: list[dict]) -> dict:
    """What a stream-json transcript says the session cost: the agent's own reported numbers."""
    requests, uses, result, init, final = set(), [], None, None, ""
    named: dict[str, str] = {}
    returned: dict[str, int] = {}
    for event in events:
        kind = event.get("type")
        if kind == "system" and event.get("subtype") == "init" and init is None:
            init = event
        elif kind == "assistant":
            message = event.get("message") or {}
            if message.get("id"):
                requests.add(message["id"])
            for block in message.get("content") or []:
                if block.get("type") == "tool_use":
                    uses.append(block.get("name"))
                    named[block.get("id")] = block.get("name")
                elif block.get("type") == "text" and block.get("text", "").strip():
                    final = block["text"]
        elif kind == "user":
            # What each tool handed back: this is what the agent then carries on every later round trip.
            for block in (event.get("message") or {}).get("content") or []:
                if isinstance(block, dict) and block.get("type") == "tool_result":
                    content = block.get("content")
                    text = content if isinstance(content, str) else "".join(
                        part.get("text", "") for part in content or [] if isinstance(part, dict))
                    name = named.get(block.get("tool_use_id"), "unknown")
                    returned[name] = returned.get(name, 0) + len(text.encode("utf-8"))
        elif kind == "result":
            result = event
    usage = (result or {}).get("usage") or {}
    by_tool: dict[str, int] = {}
    for name in uses:
        by_tool[name] = by_tool.get(name, 0) + 1
    return {
        "completed": bool(result) and result.get("is_error") is not True and result.get("subtype") == "success",
        "result_subtype": (result or {}).get("subtype"),
        # One model request is one round trip: the distinct assistant messages of the transcript.
        "round_trips": len(requests),
        "reported_turns": (result or {}).get("num_turns"),
        "cost_usd": (result or {}).get("total_cost_usd"),
        "tokens": {"input": usage.get("input_tokens"), "cache_read": usage.get("cache_read_input_tokens"),
                   "cache_write": usage.get("cache_creation_input_tokens"), "output": usage.get("output_tokens")},
        "elapsed_ms": (result or {}).get("duration_ms"), "model_ms": (result or {}).get("duration_api_ms"),
        "tool_uses": by_tool, "tool_use_total": len(uses),
        # Bytes each tool returned to the agent, and the share that came from its own file tools.
        "tool_result_bytes": returned,
        "own_read_bytes": sum(size for name, size in returned.items() if name in FILE_TOOLS),
        "tools_offered": (init or {}).get("tools"), "mcp_servers": [s.get("name") for s in (init or {}).get("mcp_servers") or []],
        "permission_denials": len((result or {}).get("permission_denials") or []),
        "final_message": final,
    }


def changes(snapshot: Path, work: Path) -> tuple[str, list[dict]]:
    """A unified diff of what the session changed in its copy, and the changed line ranges by file."""
    patch, rows = [], []
    before = {path.relative_to(snapshot).as_posix(): path for path in snapshot.rglob("*") if path.is_file()}
    after = {path.relative_to(work).as_posix(): path for path in work.rglob("*") if path.is_file()}
    for name in sorted(set(before) | set(after)):
        old = before[name].read_bytes() if name in before else b""
        new = after[name].read_bytes() if name in after else b""
        if old == new:
            continue
        left = old.decode("utf-8", errors="replace").splitlines(keepends=True)
        right = new.decode("utf-8", errors="replace").splitlines(keepends=True)
        patch += list(difflib.unified_diff(left, right, f"a/{name}", f"b/{name}"))
        ranges = [[i1 + 1, max(i2, i1 + 1)] for tag, i1, i2, _, _ in
                  difflib.SequenceMatcher(None, left, right, autojunk=False).get_opcodes() if tag != "equal"]
        rows.append({"path": name, "state": "added" if name not in before else "removed" if name not in after
                     else "modified", "snapshot_lines": ranges})
    return "".join(line if line.endswith("\n") else line + "\n" for line in patch), rows


def mcp_names(arm: str, product: bool, verification: bool) -> list[str]:
    names = tool_names.mcp_tools() if product else ([PUBLIC_TOOL] if arm in ("tool", "oracle", "live") else [])
    return [f"mcp__{SERVER}__{name}" for name in names] + ([session_verify.NAME] if verification else [])


def heron_delivery(events, rows, product):
    """Correlate the actor's identity with source-free observations from the private service."""
    starts = [e.get("session_id") for e in events if e.get("type") == "system" and e.get("subtype") == "init"]
    ends = [e.get("session_id") for e in events if e.get("type") == "result"]
    if len(starts) != 1 or starts != ends or not isinstance(starts[0], str) or not starts[0]:
        raise ValueError("actor init and result lack a unique matching session ID")
    session_id = starts[0]
    expected = product["fixture_publication"]
    profile, digest = product["profile"], expected["settings_digest"]
    kinds = {"session_start", "subagent_start", "user_prompt_submit", "pre_tool_use", "post_tool_use", "pre_compact", "session_end"}
    reasons = {"added", "not_indexed", "silenced", "nothing_to_add", "already_supplied", "budget_spent",
               "observed", "ended", "failed", "disabled", "late"}
    counts = {}
    start_seen = False
    for row in rows:
        if row.get("client") != "claude-code" or row.get("session") != session_id:
            continue
        if (row.get("profile") != profile or row.get("digest") != digest or row.get("label") != profile
                or row.get("shadow") is not False or "text" in row):
            raise ValueError("observed treatment, digest or summary trace mode differs from the fixture")
        event, reason, size, elapsed = (row.get(k) for k in ("event", "reason", "bytes", "elapsed_ms"))
        if (event not in kinds or reason not in reasons or type(size) is not int or size < 0
                or type(elapsed) is not int or elapsed < 0 or (reason == "added") != (size > 0)):
            raise ValueError("invalid hook event, byte count or duration in trace")
        if event == "session_start" and not row.get("agent"):
            if not start_seen:
                if expected["map_enabled"] and not (reason == "added" and size > 0):
                    raise ValueError("session-start map was not delivered")
                start_seen = True
            if not expected["map_enabled"] and (size or reason != "disabled"):
                raise ValueError("cover-only session-start map was not disabled")
        bucket = counts.setdefault(event, {"count": 0, "additions": 0, "bytes": 0, "max_elapsed_ms": 0, "reasons": {}})
        bucket["count"] += 1
        bucket["additions"] += int(size > 0)
        bucket["bytes"] += size
        bucket["max_elapsed_ms"] = max(bucket["max_elapsed_ms"], elapsed)
        bucket["reasons"][reason] = bucket["reasons"].get(reason, 0) + 1
    if not start_seen:
        raise ValueError("no coordinator session-start record for the actor session")
    delivery = {"valid": True, "session_id": session_id, "profile": profile, "settings_digest": digest, "events": counts}
    if profile in ("study-no4b", "study-4b"):
        delivery["rank_decisions"] = [
            audit for row in rows
            if row.get("client") == "claude-code" and row.get("session") == session_id
            and not row.get("agent") and row.get("profile") == profile and row.get("digest") == digest
            and row.get("event") == "post_tool_use" and row.get("reason") == "added"
            for audit in row.get("ranking", []) if audit.get("mode") == profile]
    return delivery


def hook_path(path):
    """Render a path for Git Bash without exposing the Windows verbatim namespace to MSYS."""
    value = str(path)
    if os.name == "nt" or value.startswith(("\\\\?\\", "//?/")):
        value = PureWindowsPath(value).as_posix()
        if value.startswith("//?/UNC/"):
            return "//" + value[len("//?/UNC/"):]
        if value.startswith("//?/"):
            value = value[len("//?/"):]
            if not (len(value) >= 3 and value[0].isascii() and value[0].isalpha() and value[1:3] == ":/"):
                raise ValueError("unsupported Windows hook path namespace")
    return value


def product_hook_command(product):
    return shlex.join([hook_path(product["airkctl"]), "--service-runtime-dir",
                       hook_path(product["control"]), "hook", "claude-code"])


def positive_dollars(value: str) -> str:
    from decimal import Decimal, InvalidOperation
    try:
        amount = Decimal(value)
    except InvalidOperation as error:
        raise argparse.ArgumentTypeError("budget must be a positive dollar amount") from error
    if not amount.is_finite() or amount <= 0:
        raise argparse.ArgumentTypeError("budget must be a positive dollar amount")
    return format(amount, "f")


def command(claude: str, model: str, arm: str, mcp_config: Path, max_round_trips: int, skill: bool = False,
            product: bool = False, verification: bool = False) -> list[str]:
    allowed = list(FILE_TOOLS) + mcp_names(arm, product, verification)
    skill_name = "airk-eval:gather-evidence"
    plugin = HERE / "airk-eval"
    if product:
        skill_name, plugin = product_skill.QUALIFIED_NAME, mcp_config.parent / "airkctl"
    permissions = allowed + ([f"Skill({skill_name})"] if skill else [])
    offered = allowed + (["Skill"] if skill else [])
    denied = [name for name in DENIED if not (skill and name == "Skill")]
    if skill:
        denied.extend(["Skill(doctor)", "Skill(plugin-authoring)"])
    discovery = ["--plugin-dir", str(plugin)] if skill else ["--disable-slash-commands"]
    system_prompt = SYSTEM_PROMPT if not verification else SYSTEM_PROMPT.replace(
        "Do not run builds, tests or any command; you have no shell.",
        "Use run_tests on your current changes when verification helps. You can inspect failures, edit and run tests again.")
    return [claude, "-p", "--model", model, "--setting-sources", "", "--strict-mcp-config",
            "--mcp-config", str(mcp_config), "--tools", ",".join(offered), "--allowedTools", ",".join(permissions),
            "--disallowedTools", ",".join(denied), "--permission-mode", "dontAsk", *discovery,
            "--no-session-persistence", "--system-prompt", system_prompt, "--max-turns", str(max_round_trips),
            "--output-format", "stream-json", "--verbose"]


def advertised_tool(handle: common.Handle, timeout: float = 120.0) -> dict:
    """The Gather Context tool as the build under test lists it: name, description and input schema."""
    listed = subprocess.run([*handle.cli, "--output", "json", "--service-runtime-dir", handle.control, "tools", "list"],
                            capture_output=True, env=common.tool_env(handle), timeout=timeout)
    document = json.loads(listed.stdout)
    tools = document.get("tools", document) if isinstance(document, dict) else document
    found = [tool for tool in tools if tool_names.native(tool.get("name", "")) == "airk_answer"]
    common.require(len(found) == 1, "the build does not list exactly one Gather Context tool")
    return {"name": PUBLIC_TOOL, "description": found[0].get("description", ""), "inputSchema": found[0]["inputSchema"],
            "listed_name": found[0]["name"]}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--task", required=True, type=Path)
    parser.add_argument("--snapshot", required=True, type=Path)
    parser.add_argument("--arm", required=True, choices=("tool", "plain", "oracle", "live"),
                        help="oracle: the tool answers with the task's truth (gather_context_oracle.py); "
                             "live: it answers from the live files and --live-map (live_gather.py)")
    parser.add_argument("--live-map", type=Path, help="topical map of the snapshot, for the live arm")
    parser.add_argument("--live-layout", choices=("full", "focus", "qwen-focus", "qwen-finalist"), default="full")
    parser.add_argument("--live-decline", action="store_true", help="live arm: apply the decline rule first")
    parser.add_argument("--oracle-layout", default="passages", help="oracle arm: passages or ranges")
    parser.add_argument("--oracle-trust", action="store_true", help="oracle arm: add the line saying what need not be read again")
    parser.add_argument("--oracle-complete", action="store_true", help="oracle arm: add the completeness line when every need is covered")
    parser.add_argument("--model", required=True)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--handle", type=Path)
    parser.add_argument("--repo")
    parser.add_argument("--instructions-file", type=Path, help="server guidance the build gives an MCP client")
    parser.add_argument("--description-file", type=Path, help="serve this tool description in place of the build's own")
    parser.add_argument("--tool-file", type=Path, help="a saved tool listing, in place of asking a running fixture")
    parser.add_argument("--judge", type=Path, help="state file of a running arbiter_judge_service.py (model-dose experiment)")
    parser.add_argument("--dose", type=int, default=0, help="judgments a call the model spends choosing passages")
    parser.add_argument("--max-round-trips", type=int, default=80)
    parser.add_argument("--max-budget-usd", type=positive_dollars, help="hard USD cap passed to this actor invocation")
    parser.add_argument("--timeout", type=float, default=2400.0)
    parser.add_argument("--checked-windows", action="store_true", help="preflight and audit Windows session outputs")
    parser.add_argument("--output-root", type=Path, help="approved private parent for checked session outputs")
    parser.add_argument("--native-mcp-index", help="installed MCP index limited to the private session work folder")
    parser.add_argument("--skill-mode", choices=("explicit", "natural"))
    parser.add_argument("--product-tools", action="store_true", help="offer the native seven-tool catalog and use the shipping skill source")
    parser.add_argument("--product-http", action="store_true", help="use the fixture MCP endpoint for both discovery and native calls")
    parser.add_argument("--verification", type=Path, help="public checked test profile, identical across comparison arms")
    parser.add_argument("--prepared-work", action="store_true", help="adopt a fresh checked session/work, retaining it for index teardown")
    parser.add_argument("--guidance-file", type=Path, action="append", default=[],
                        help="project guidance (the repository's AGENTS.md, or a study map) placed before the task; repeatable")
    parser.add_argument("--keep-work", action="store_true",
                        help="leave the session's working checkout in place afterwards, for grading against a hidden check")
    parser.add_argument("--product-hooks", type=Path,
                        help="JSON {airkctl, control}: install AIRK's own hook entries (airk hook claude-code) for this session")
    parser.add_argument("--study-hooks", type=Path,
                        help="Gecko hook config (study_hook.py): session-start map and/or covering tests after an edit")
    parser.add_argument("--research-frozen-index", type=Path, help="eligible-source receipt for four frozen final-text tasks")
    parser.add_argument("--finalist-freeze", type=Path, help="selected policy source and prompt/frame parity freeze")
    parser.add_argument("--companion-admission", type=Path, help="lifetime and native dispatch proof for the finalist")
    args = parser.parse_args(argv)
    if args.output_root and not (args.checked_windows and args.output_root.is_absolute()):
        parser.error("--output-root needs --checked-windows and an absolute approved path")
    if args.native_mcp_index and not (args.arm == "plain" and args.output_root and args.prepared_work
                                      and args.product_hooks and args.max_budget_usd and not args.skill_mode):
        parser.error("native MCP comparison needs plain, checked private prepared work, product hooks and a budget cap")
    native = args.native_mcp_index
    product = common.read_json(args.product_hooks) if args.product_hooks else None
    guard_scope = ["-OutputRoot", str(args.output_root)] if args.output_root else []
    if args.live_layout == "qwen-finalist" and not (args.arm == "live" and args.product_http and args.product_tools and args.prepared_work and args.skill_mode == "natural" and args.companion_admission and args.finalist_freeze and not args.live_decline and args.dose == 0):
        parser.error("finalist requires natural shipping skill, live prepared work and pure scoped HTTP companion surface")
    if args.research_frozen_index and not (args.checked_windows and args.prepared_work and args.product_http and
                                           args.product_tools and args.skill_mode == "natural" and
                                           args.arm in ("tool", "live")):
        parser.error("frozen research needs checked prepared work, native HTTP, seven tools, natural skill and a text-only arm")
    if (args.prepared_work or args.verification) and not args.checked_windows:
        parser.error("prepared work and session verification need --checked-windows")
    if args.prepared_work and args.arm == "live" and args.live_map:
        parser.error("prepared work builds its candidate map from the current checkout")
    if args.product_http and (not args.product_tools or args.arm not in ("tool", "live", "oracle")):
        parser.error("--product-http needs --product-tools and a tool, live or oracle Gather arm")
    if args.product_tools and (args.arm not in ("tool", "oracle", "live") or not args.handle or args.skill_mode == "explicit"):
        parser.error("--product-tools requires a scoped fixture and a tool arm, with natural discovery or no skill")
    if (args.dose > 0 or (args.arm == "live" and args.live_layout.startswith("qwen-"))) and args.judge is None:
        parser.error("model scoring needs --judge")
    task = json.loads(args.task.read_text(encoding="utf-8"))
    snapshot = args.snapshot.resolve(strict=True)
    args.output = args.output.resolve()
    work = args.output / "work"
    if args.prepared_work:
        common.require(work.is_dir() and not snapshot.is_relative_to(work) and not work.is_relative_to(snapshot),
                       "prepared working checkout must be separate from the immutable diff base")
    profile_sha = common.sha256_file(args.verification.resolve(strict=True)) if args.verification else None
    test_profile = session_verify.profile(args.verification.resolve(strict=True)) if args.verification else None
    if args.product_tools:
        handle = common.load_handle(args.handle.resolve(strict=True))
        if args.live_layout == "qwen-finalist":
            import arbiter_judge_service
            import companion_admission
            import finalist_route
            finalist_route.check_policy(args.finalist_freeze.resolve(strict=True))
            scorer_path = args.judge.resolve(strict=True)
            arbiter_judge_service.verified_client(scorer_path)
            scorer_hash = common.sha256_file(scorer_path)
            scorer_record = common.read_json(scorer_path)
            companion_before = companion_admission.observe(handle, args.companion_admission.resolve(strict=True))
        index = handle.index_id(args.repo)
        records = common.read_json(handle.path)["indexes"]
        selected = [row for row in records.values() if row["index_id"] == index]
        roots = {Path(row["root"]).resolve(strict=True) for row in selected}
        if args.prepared_work:
            import workspace_scope
            common.require(len(selected) == 1, "prepared native registration must be unambiguous")
            workspace_scope.check_denies(set(), selected[0].get("denies"))
        if args.research_frozen_index:
            import research_frozen_index as frozen
            frozen_task = frozen.admit(args.task, task, args.repo, args.research_frozen_index)
            common.require(frozen_task["index_id"] == index, "selected index differs from the frozen research design")
            before = frozen.observe(handle, args.repo, args.research_frozen_index, snapshot, work)
        else:
            common.require(roots == {work if args.prepared_work else snapshot}, "native fixture index and working checkout differ")
        common.require(args.tool_file is None and args.description_file is None and args.instructions_file is None, "product tools use the fixture catalog")
        if args.product_http:
            import product_skill_http
            surface = product_skill_http.read_surface(handle, args.repo)
            product_catalog, product_instructions = surface["tools"], surface["instructions"]
        else:
            product_catalog = product_skill.catalog(handle)
            product_instructions = product_skill.guidance()
    guard = HERE / "checked_cost_fixture.ps1"
    if args.live_layout == "qwen-finalist":
        subprocess.run(["pwsh", "-NoProfile", "-File", str(guard), "-Mode", "PrepareGatherReceipts",
                        "-Session", str(args.output)], check=True)
    if args.prepared_work:
        common.require(not any((args.output / name).exists() for name in ("stream.jsonl", "mcp-config.json", "session.json")),
                       "prepared session already contains a model run")
        subprocess.run(["pwsh", "-NoProfile", "-File", str(guard), "-Mode", "Audit", "-Session", str(args.output),
                        *guard_scope], check=True)
        common.require(not changes(snapshot, work)[1], "prepared checkout differs from immutable snapshot before the session")
    elif args.checked_windows:
        subprocess.run(["pwsh", "-NoProfile", "-File", str(guard), "-Mode", "Prepare",
                        "-Session", str(args.output), "-Snapshot", str(snapshot), *guard_scope], check=True)
    else:
        args.output.mkdir(parents=True)
        shutil.copytree(snapshot, work)
    if args.product_tools and args.skill_mode:
        copy = args.output / "airkctl" / "skills" / "airk-tools" / "SKILL.md"
        if args.checked_windows:
            subprocess.run(["pwsh", "-NoProfile", "-File", str(guard), "-Mode", "StageSkill",
                            "-Session", str(args.output), "-Snapshot", str(product_skill.SKILL)], check=True)
        else:
            copy.parent.mkdir(parents=True)
            shutil.copyfile(product_skill.SKILL, copy)
        common.require(common.sha256_file(copy) == common.sha256_file(product_skill.SKILL), "skill bytes differ")
    servers: dict = {}
    tool = None
    if args.arm in ("tool", "oracle", "live"):
        common.require(bool(args.repo) and (args.handle is not None or (args.tool_file is not None and args.arm != "tool")),
                       "the tool arm needs --handle and --repo; the oracle and live arms need --repo and --handle or --tool-file")
        if args.product_tools:
            tool = dict(next(tool for tool in product_catalog if tool["name"] == PUBLIC_TOOL))
            tool.update(listed_name=PUBLIC_TOOL, description_source="build")
        elif args.tool_file is not None:
            # A saved listing: the oracle and live arms then need no running fixture.
            tool = json.loads(args.tool_file.read_text(encoding="utf-8"))
            tool["description_source"] = args.tool_file.name
        else:
            tool = advertised_tool(common.load_handle(args.handle.resolve(strict=True)))
            tool["description_source"] = "build"
        if args.description_file:
            # A description under test replaces the build's own (tool_descriptions/README.md).
            tool["description"] = args.description_file.read_text(encoding="utf-8").strip()
            tool["description_source"] = args.description_file.name
        tool_file = args.output / "tool.json"
        tool_file.write_text(json.dumps(tool, indent=2, sort_keys=True) + "\n", encoding="utf-8", newline="\n")
        server = [sys.executable, "-B", str(HERE / "gather_context_mcp.py"),
                  "--repo", args.repo, "--tool-file", str(tool_file), "--log-dir", str(args.output / "gather")]
        if args.handle is not None:
            server += ["--handle", str(args.handle.resolve())]
        if args.product_tools:
            args.instructions_file = args.output / "unified-guidance.txt"
            args.instructions_file.write_text(product_instructions, encoding="utf-8")
        if args.instructions_file:
            server += ["--instructions-file", str(args.instructions_file.resolve(strict=True))]
        if args.dose > 0 or (args.arm == "live" and args.live_layout.startswith("qwen-")):
            server += ["--judge", str(args.judge.resolve(strict=True)), "--dose", str(args.dose)]
        if args.arm == "oracle":
            server += ["--oracle-task", str(args.task.resolve()), "--oracle-snapshot", str(snapshot),
                       "--oracle-layout", args.oracle_layout] + (["--oracle-trust"] if args.oracle_trust else [])
            server += ["--oracle-complete"] if args.oracle_complete else []
        if args.arm == "live":
            map_args = ["--workspace-map"] if args.prepared_work else ["--live-map", str(args.live_map.resolve(strict=True))]
            server += ["--live-source", str(work if args.prepared_work else snapshot), *map_args,
                       "--live-layout", args.live_layout] + (["--live-decline"] if args.live_decline else [])
        if args.live_layout == "qwen-finalist":
            server += ["--finalist-freeze", str(args.finalist_freeze.resolve(strict=True))]
        if args.product_http:
            surface_file = args.output / "native-surface.json"
            surface_file.write_text(json.dumps(surface, sort_keys=True), encoding="utf-8")
            server += ["--native-surface", str(surface_file)]
        elif args.product_tools:
            server.append("--product-tools")
        servers[SERVER] = {"command": server[0], "args": server[1:]}
    if native:
        from contextlib import closing
        bearing = HERE.parent / "bearing-study"
        sys.path.insert(0, str(bearing))
        import bearing_mcp

        control = Path(product["control"])
        bearing_mcp.verify_sources(Path(product["airkctl"]), control, native, work)
        surface_file = args.output / "native-surface.json"
        with closing(bearing_mcp.Client(control, native)) as client:
            surface = bearing_mcp.read_surface(client)
        with surface_file.open("x", encoding="utf-8") as output:
            json.dump(surface, output)
        servers[SERVER] = {"command": sys.executable, "args": ["-I", "-B", str(bearing / "bearing_mcp.py"),
                                                               str(control), native, str(surface_file)]}
    if test_profile:
        session_verify.guard("PrepareVerification", args.output, output_root=args.output_root)
        frozen_profile = args.output / "verification-profile.json"
        frozen_profile.write_text(json.dumps(test_profile, indent=2), encoding="utf-8")
        servers["verification"] = {"command": sys.executable, "args": ["-B", str(HERE / "session_verify.py"),
                                   "--session", str(args.output), "--profile", str(frozen_profile)]}
    mcp_config = args.output / "mcp-config.json"
    mcp_config.write_text(json.dumps({"mcpServers": servers}, indent=2) + "\n", encoding="utf-8", newline="\n")
    product_roster = args.product_tools or native is not None
    argv_out = command(common.find_claude(), args.model, args.arm, mcp_config, args.max_round_trips,
                       bool(args.skill_mode), product_roster, bool(test_profile))
    if args.max_budget_usd is not None:
        argv_out.extend(["--max-budget-usd", args.max_budget_usd])
    env = common.clean_child_env()
    if native:
        env.pop("CLAUDE_CODE_EFFORT_LEVEL", None)
    if args.output_root:
        env["AIRK_COST_OUTPUT_ROOT"] = str(args.output_root)
    env.pop("AIRK_ASSIST_PROFILE", None)
    settings = {}
    if args.skill_mode:
        settings["enabledPlugins"] = {"cc-plugin-plugin-authoring@builtin": False}
        settings["skillOverrides"] = {"doctor": "off", "plugin-authoring": "off"}
        env["DISABLE_DOCTOR_COMMAND"] = "1"
    if args.checked_windows:
        bash = Path(os.environ["ProgramFiles"]) / "Git" / "bin" / "bash.exe"
        common.require(bash.is_file(), "checked Windows sessions require Git for Windows bin/bash.exe")
        env["CLAUDE_CODE_GIT_BASH_PATH"] = str(bash)
        argv_out.append("--include-hook-events")
        hooks = {}
        policies = [("PreToolUse", "BeforeTool", "Edit|Write"), ("PostToolUse", "AfterTool", "Edit|Write")]
        if native:
            policies.append(("PreToolUse", "BeforeRead", "Read|Grep|Glob"))
        for event, mode, matcher in policies:
            cmd = shlex.join(["pwsh", "-NoProfile", "-File", hook_path(guard), "-Mode", mode,
                              "-Session", hook_path(args.output.resolve()),
                              *(["-OutputRoot", hook_path(args.output_root)] if args.output_root else [])])
            hooks.setdefault(event, []).append({"matcher": matcher, "hooks": [{"type": "command", "command": cmd}]})
        settings["hooks"] = hooks
        env.update({name: str(args.output / "tmp") for name in ("TEMP", "TMP", "TMPDIR", "CLAUDE_CODE_TMPDIR")})
    if args.study_hooks:
        # Delivered as a client hook, as the product will deliver it (back-to-rust.md section 5.8, step 0.1).
        # Git Bash runs hook commands on Windows, so every path is written with forward slashes.
        hook = shlex.join([hook_path(sys.executable), "-B", hook_path(HERE / "study_hook.py"), "--config",
                           hook_path(args.study_hooks.resolve(strict=True))])
        hooks = settings.setdefault("hooks", {})
        hooks.setdefault("SessionStart", []).append({"hooks": [{"type": "command", "command": hook, "timeout": 5}]})
        hooks.setdefault("PostToolUse", []).append({"matcher": "Edit|Write",
                                                    "hooks": [{"type": "command", "command": hook, "timeout": 10}]})
    if args.product_hooks:
        # The product's own entries (contract decision A7), pointed at the series' private service.
        if product.get("profile"):
            env["AIRK_ASSIST_PROFILE"] = product["profile"]
        hook = product_hook_command(product)
        hooks = settings.setdefault("hooks", {})
        for event, matcher, timeout in (("SessionStart", None, 5), ("SubagentStart", None, 5), ("UserPromptSubmit", None, 3),
                                        ("PreToolUse", "*", 3), ("PostToolUse", "*", 10), ("PreCompact", None, 3),
                                        ("SessionEnd", None, 3)):
            group = {"hooks": [{"type": "command", "command": hook, "timeout": timeout}]}
            if matcher:
                group["matcher"] = matcher
            hooks.setdefault(event, []).append(group)
    if settings:
        argv_out.extend(["--settings", json.dumps(settings)])
    prompt = task["instruction"]
    guidance = []
    for path in args.guidance_file:
        # A client loads project guidance at session start only in a folder it trusts, and a session
        # folder made for a run is never one. This places the same text before the task, in the form the
        # client uses, as a stated stand-in (docs/history/campaigns/arbiter/agent-needs-sessions.md, section 11.4).
        text = path.resolve(strict=True).read_text(encoding="utf-8-sig")
        guidance.append({"name": path.name, "bytes": len(text.encode("utf-8")), "sha256": common.sha256_file(path.resolve())})
        prompt = "\n".join(["<system-reminder>",
                            f"Contents of {path.name} (project instructions, checked into the codebase):", "",
                            text.rstrip(), "</system-reminder>", "", prompt])
    if args.skill_mode:
        env["CLAUDE_CODE_DISABLE_BUNDLED_SKILLS"] = "1"
        if args.skill_mode == "explicit":
            prompt = "Invoke the airk-eval:gather-evidence skill for this task.\n\n" + prompt
    started, timed_out = time.monotonic(), False
    with (args.output / "stream.jsonl").open("wb") as stream, (args.output / "stderr.log").open("wb") as errors:
        process = subprocess.Popen(argv_out, cwd=work, stdin=subprocess.PIPE, stdout=stream, stderr=errors,
                                   env=env, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        try:
            process.communicate(prompt.encode("utf-8"), timeout=args.timeout)
        except subprocess.TimeoutExpired:
            timed_out = True
            common.kill_tree(process.pid)
            process.wait()
    wall = round(time.monotonic() - started, 3)
    if args.checked_windows:
        subprocess.run(["pwsh", "-NoProfile", "-File", str(guard), "-Mode", "Audit", "-Session", str(args.output),
                        *guard_scope], check=True)
    actor_events = common.read_jsonl(args.output / "stream.jsonl")
    summary = summarize(actor_events)
    answer = summary.pop("final_message")
    (args.output / "answer.md").write_text(answer, encoding="utf-8", newline="\n")
    patch, changed = changes(snapshot, work)
    (args.output / "changes.patch").write_text(patch, encoding="utf-8", newline="\n")
    if not args.prepared_work and not args.keep_work:
        shutil.rmtree(work)  # externally indexed work is retired by its owner first
    calls = common.read_jsonl(args.output / "gather" / "calls.jsonl") if (args.output / "gather" / "calls.jsonl").is_file() else []
    session = {"schema": SCHEMA, "at": common.now_iso(), "task": {"path": str(args.task), "sha256": common.sha256_file(args.task),
                                                                 "repository": task.get("repository"), "slot": task.get("slot")},
               "arm": args.arm, "model": args.model, "claude": common.claude_version(argv_out[0]), "command": argv_out,
               "exit_code": process.returncode, "timed_out": timed_out, "wall_seconds": wall, **summary,
               "gather_context": {"calls": len(calls), "seconds": round(sum(row["seconds"] for row in calls), 3),
                                  "reply_bytes": sum(row["reply_bytes"] for row in calls),
                                  "errors": sum(bool(row["is_error"]) for row in calls),
                                  "dose": args.dose,
                                  "judgments": sum((row.get("dose") or {}).get("judgments") or 0 for row in calls),
                                  "dose_applied": sum(bool((row.get("dose") or {}).get("applied")) for row in calls),
                                  "advertised": None if tool is None else {"listed_name": tool["listed_name"],
                                                                           "description_bytes": len(tool["description"]),
                                                                           "description_source": tool["description_source"],
                                                                           "description_sha256": common.sha256_bytes(
                                                                               tool["description"].encode("utf-8")),
                                                                           "guidance": args.instructions_file.name if args.instructions_file else None}},
               "changed_files": changed}
    if args.skill_mode:
        session["skill"] = {"mode": args.skill_mode, "sha256": common.sha256_file(
            copy if args.product_tools else HERE / "airk-eval" / "skills" / "gather-evidence" / "SKILL.md")}
    if args.product_http:
        session["native_mcp"] = {"surface_sha256": common.sha256_file(surface_file), "index": index,
                                 "fixture": str(handle.path), "handle_sha256": handle.sha256}
    if native:
        session["native_mcp"] = {"surface_sha256": common.sha256_file(surface_file), "index": native}
    expected_mcp = set(mcp_names(args.arm, product_roster, bool(test_profile)))
    offered_mcp = {name for name in session["tools_offered"] or [] if name.startswith("mcp__")}
    if guidance:
        session["guidance"] = guidance
    if args.study_hooks:
        hook_config = json.loads(args.study_hooks.read_text(encoding="utf-8"))
        hook_log = Path(hook_config["log"])
        session["study_hooks"] = {"config": hook_config, "events": common.read_jsonl(hook_log) if hook_log.is_file() else []}
    if args.checked_windows:
        session["git_bash"] = env["CLAUDE_CODE_GIT_BASH_PATH"]
    if args.output_root:
        session["output_root"] = str(args.output_root)
    if args.product_hooks:
        session["product_hooks"] = product
    if args.prepared_work:
        session["prepared_workspace"] = {"work": str(work), "baseline": str(snapshot),
                                         "mcp_catalog_valid": offered_mcp == expected_mcp}
    if test_profile:
        receipts = sorted((args.output / "verification").glob("*/result.json"), key=lambda p: int(p.parent.name))
        session["verification"] = {"profile_sha256": common.sha256_file(frozen_profile), "source_sha256": profile_sha,
                                   "surface_valid": offered_mcp == expected_mcp,
                                   "runs": [common.read_json(path) for path in receipts],
                                   "incomplete_calls": [p.name for p in (args.output / "verification").iterdir()
                                                        if p.is_dir() and not (p / "result.json").is_file()]}
    if args.product_tools:
        events = common.read_jsonl(args.output / "stream.jsonl")
        init = next((e for e in events if e.get("subtype") == "init"), {})
        session["product_surface_valid"] = (expected_mcp == offered_mcp and set(init.get("skills") or []) ==
                                            ({product_skill.QUALIFIED_NAME} if args.skill_mode else set()))
    if args.live_layout == "qwen-finalist":
        session["single_arbiter"] = {"instance": scorer_record["instance"], "state_sha256": scorer_hash,
                                     "verified_model": scorer_record["verified_model"]}
        proof = {"valid": False, "before": companion_before}
        session["companion_admission"] = proof
        try:
            proof["policy_sha256"] = finalist_route.check_policy(args.finalist_freeze.resolve(strict=True))
            proof["after"] = companion_admission.observe(handle, args.companion_admission.resolve(strict=True))
            proof["valid"] = proof["before"] == proof["after"] and scorer_hash == common.sha256_file(scorer_path)
            arbiter_judge_service.verified_client(scorer_path)
        except (OSError, ValueError, RuntimeError, KeyError, subprocess.SubprocessError) as error:
            proof["valid"] = False
            proof["failure"] = str(error)
        reports = args.output / "gather" / "companion-calls.jsonl"
        session["companion_calls"] = common.read_jsonl(reports) if reports.is_file() else []
    if args.research_frozen_index:
        proof = {"valid": False, "before": before, "design_sha256": common.sha256_file(args.task.parent.parent / "freeze.json"), "task": frozen_task["id"]}
        session["research_frozen_index"] = proof
        try:
            frozen.admit(args.task, task, args.repo, args.research_frozen_index)
            proof["after"] = frozen.observe(handle, args.repo, args.research_frozen_index, snapshot, work)
            proof["valid"] = frozen.finish(before, proof["after"], session["tool_uses"], changed, answer)
        except (OSError, ValueError, RuntimeError, KeyError) as error:
            proof["error"] = str(error)
    if args.product_hooks and product.get("profile"):
        control = Path(product["control"])
        try:
            rows = common.read_jsonl(control / "agent-trace.1.jsonl") + common.read_jsonl(control / "agent-trace.jsonl")
            session["hook_delivery"] = heron_delivery(actor_events, rows, product)
        except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
            # Write the paid actor receipt, including its cost, even when the treatment is invalid.
            session["hook_delivery"] = {"valid": False, "error": str(error)}
    with (args.output / "session.json").open("x", encoding="utf-8", newline="\n") as file:
        file.write(json.dumps(session, indent=2, sort_keys=True) + "\n")
    print(f"{task.get('repository')}-{task.get('slot')} {args.arm} {args.model} completed={session['completed']} "
          f"round_trips={session['round_trips']} cost=${session['cost_usd']} gather_calls={len(calls)} "
          f"changed={len(changed)} wall={wall}s", flush=True)
    if args.checked_windows:
        session_verify.guard("Audit", args.output, output_root=args.output_root)
    if args.product_tools or test_profile or args.prepared_work or args.max_budget_usd:
        valid = (offered_mcp == expected_mcp and session.get("product_surface_valid", True)
                 and session.get("hook_delivery", {}).get("valid", True))
        if args.live_layout == "qwen-finalist":
            valid = valid and session["companion_admission"]["valid"]
        if args.research_frozen_index:
            valid = valid and session["research_frozen_index"]["valid"]
        return int(not (valid and session["completed"] and session["exit_code"] == 0))
    return 0


if __name__ == "__main__":
    sys.exit(main())
