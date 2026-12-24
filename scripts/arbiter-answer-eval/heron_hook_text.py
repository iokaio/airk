# SPDX-License-Identifier: Apache-2.0
"""Export exact client-observed Heron hook additions to a fresh private comparison directory."""
from __future__ import annotations

import argparse
import base64
import difflib
import hashlib
import html
import json
import os
import re
import shlex
import subprocess
from collections import Counter, defaultdict
from pathlib import Path, PureWindowsPath
from urllib.parse import quote

HERE = Path(__file__).resolve().parent
PRIVATE = HERE.parents[1] / "artifacts"
ARMS = ("small-map", "default-map", "cover-only", "edit-only", "study-no4b", "study-4b", "plain")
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


def sha(data):
    return hashlib.sha256(data).hexdigest()


def service_kind(event):
    return re.sub(r"(?<!^)(?=[A-Z])", "_", event).lower()


def hook_owners(receipt, folder):
    """Recognize the product command and the checked Windows file guards from frozen settings."""
    argv = receipt["command"]
    settings = json.loads(argv[argv.index("--settings") + 1])
    product = receipt.get("product_hooks")
    native = ([hook_path(product["airkctl"]), "--service-runtime-dir", hook_path(product["control"]), "hook", "claude-code"]
              if product else None)
    root = receipt.get("output_root")
    guard_suffix = ["-Session", hook_path(folder), *(["-OutputRoot", hook_path(root)] if root else [])]
    owners = defaultdict(list)
    for event, groups in settings["hooks"].items():
        for group in groups:
            for handler in group["hooks"]:
                args = shlex.split(handler["command"])
                if len(args) == 5 and args[1] == "--service-runtime-dir":
                    args[0], args[2] = hook_path(args[0]), hook_path(args[2])
                mode = "BeforeTool" if event == "PreToolUse" else "AfterTool"
                if event == "PreToolUse" and group.get("matcher") == "Read|Grep|Glob" and root:
                    mode = "BeforeRead"
                guard = ["pwsh", "-NoProfile", "-File", hook_path(HERE / "checked_cost_fixture.ps1"), "-Mode",
                         mode, *guard_suffix]
                if args == native:
                    owner = "airk"
                elif args == guard and event in {"PreToolUse", "PostToolUse"}:
                    owner = "guard"
                else:
                    raise ValueError(f"unrecognized hook command in {event}; attribution would be ambiguous")
                owners[event].append((group.get("matcher", "*"), owner))
    return owners


def decode_response(row, event):
    if row is None:
        return "missing-response", None
    if row.get("outcome") != "success" or row.get("exit_code") != 0:
        return "failed", None
    stdout = row.get("stdout")
    if stdout == "":
        return "empty", None
    if not isinstance(stdout, str):
        return "missing-stdout", None
    try:
        data = json.loads(stdout)["hookSpecificOutput"]
        text = data["additionalContext"]
        if data["hookEventName"] != event or not isinstance(text, str):
            raise ValueError()
        return ("addition", text) if text else ("empty", None)
    except (KeyError, ValueError, TypeError):
        return "unrecognized-stdout", None


def next_decisions(assistant_rows, session, additions):
    """Associate a hook with the next new coordinator message; batched sibling calls can arrive later."""
    messages = {}
    for number, row in assistant_rows:
        if row.get("session_id") != session or row.get("parent_tool_use_id"):
            continue
        message = row.get("message") or {}
        message_id = message.get("id")
        if not isinstance(message_id, str) or not message_id:
            messages[number] = {"status": "missing_message_id", "first_line": number}
            continue
        observed = messages.setdefault(message_id, {
            "status": "observed", "id": message_id, "first_line": number, "blocks": [],
        })
        for block in message.get("content") or []:
            if block.get("type") == "text":
                observed["blocks"].append({"line": number, "type": "text", "text": block["text"]})
            elif block.get("type") == "tool_use":
                observed["blocks"].append({"line": number, "type": "tool_use", "tool": block["name"],
                                           "tool_use_id": block["id"], "input": block["input"]})
    for item in additions:
        item["next_decision"] = next((m for m in messages.values() if m["first_line"] > item["hook_response"]),
                                     {"status": "no_later_assistant_message"})


def extract(raw, owners):
    calls, sessions, assistant_rows = {}, set(), []
    for number, line in enumerate(raw.splitlines(), 1):
        row = json.loads(line)
        if row.get("type") == "system" and row.get("subtype") == "init":
            sessions.add(row["session_id"])
        if row.get("type") == "assistant":
            assistant_rows.append((number, row))
        kind = row.get("subtype")
        if kind not in ("hook_started", "hook_response"):
            continue
        key = row["session_id"], row["hook_id"]
        call = calls.setdefault(key, {"session_id": key[0], "hook_id": key[1], "name": row["hook_name"],
                                      "event": row["hook_event"]})
        if kind in call or call["event"] != row["hook_event"] or call["name"] != row["hook_name"]:
            raise ValueError("inconsistent hook lifecycle identity")
        call[kind] = number
        if kind == "hook_response":
            call["status"], call["text"] = decode_response(row, call["event"])
    if len(sessions) != 1:
        raise ValueError("transcript lacks a unique actor init session")
    session = sessions.pop()
    by_name = defaultdict(list)
    for call in calls.values():
        if call["session_id"] != session:
            raise ValueError("foreign hook session in actor transcript")
        call.setdefault("status", "missing-response")
        call.setdefault("text", None)
        by_name[call["name"]].append(call)
    additions, groups = [], {}
    for name, rows in by_name.items():
        event = rows[0]["event"]
        tool = name.partition(":")[2]
        registered = [owner for matcher, owner in owners.get(event, []) if matcher == "*" or tool in matcher.split("|")]
        if "airk" not in registered:
            continue
        if registered.count("airk") != 1:
            raise ValueError(f"ambiguous AIRK configuration for {name}")
        statuses = Counter(row["status"] for row in rows)
        details = []
        for row in rows:
            if row["status"] == "addition":
                additions.append(row)
            elif row["status"] != "empty" or "hook_started" not in row:
                details.append({k: v for k, v in row.items() if k != "text"})
        if len(registered) == 1:
            counts = dict(statuses)
        elif (all("hook_started" in row and "hook_response" in row for row in rows)
              and not (statuses.keys() - {"addition", "empty"}) and len(rows) % len(registered) == 0):
            # The silent guards cannot return additionalContext. All handlers succeeded in this group.
            empty = len(rows) // len(registered) - statuses["addition"]
            if empty < 0:
                raise ValueError("more additions than registered AIRK invocations")
            counts = {"empty": empty, "addition": statuses["addition"]}
        else:
            # Overlapping Edit/Write hook IDs omit command identity. Do not assign empty/failing guard calls to AIRK.
            counts = {"addition": statuses["addition"], "empty": None, "overlapping_handler_outcomes": dict(statuses)}
        groups[name] = {"counts": counts, "incomplete_or_failed_lifecycle": details}
    next_decisions(assistant_rows, session, additions)
    return session, sorted(additions, key=lambda r: r["hook_response"]), groups


SOURCE_SUFFIXES = {".rs", ".py", ".cs", ".js", ".jsx", ".mjs", ".cjs", ".ts", ".tsx", ".go", ".java",
                   ".c", ".h", ".cc", ".cpp", ".hpp", ".swift", ".kt", ".rb", ".php", ".fs", ".vb"}


def first_source_read(raw, session, work):
    """First successful explicit Read result for a source file under this actor's working tree."""
    pending = {}
    for number, line in enumerate(raw.splitlines(), 1):
        row = json.loads(line)
        if row.get("session_id") != session or row.get("parent_tool_use_id"):
            continue
        blocks = (row.get("message") or {}).get("content")
        if not isinstance(blocks, list):
            continue
        for block in blocks:
            if not isinstance(block, dict):
                continue
            if row.get("type") == "assistant" and block.get("type") == "tool_use" and block.get("name") == "Read":
                args = block.get("input") or {}
                file = args.get("file_path")
                if not isinstance(file, str) or not file:
                    continue
                path = Path(hook_path(file))
                # Resolve lexical actor paths only; a session may have already cleaned its work copy.
                path = Path(os.path.abspath(work / path))
                relative = path.relative_to(work) if path.is_relative_to(work) else None
                if relative and relative.suffix.lower() in SOURCE_SUFFIXES:
                    pending[block["id"]] = {"path": relative.as_posix(), "request_line": number,
                                            "offset": args.get("offset"), "limit": args.get("limit")}
            elif row.get("type") == "user" and block.get("type") == "tool_result":
                call = pending.get(block.get("tool_use_id"))
                if call and not block.get("is_error"):
                    return {**call, "result_line": number, "tool_use_id": block["tool_use_id"]}
    return None


def map_difference(pair, outputs):
    maps = {}
    for arm in ("small-map", "default-map"):
        additions = pair["arms"].get(arm, {}).get("additions", [])
        start = [a for a in additions if a["event"] == "SessionStart"
                 and a["name"].partition(":")[2].lower() in ("", "startup")]
        if len(start) != 1:
            return None
        maps[arm] = start[0]
    a, b = maps.values()
    left, right = (outputs[item["file"]].decode("utf-8").splitlines() for item in (a, b))
    changes = difflib.SequenceMatcher(a=left, b=right, autojunk=False).get_opcodes()
    return {"small": a["file"], "default": b["file"], "same_bytes": a["sha256"] == b["sha256"],
            "default_minus_small_bytes": b["bytes"] - a["bytes"],
            "removed_lines": sum(j - i for tag, i, j, _, __ in changes if tag != "equal"),
            "added_lines": sum(j - i for tag, _, __, i, j in changes if tag != "equal"),
            "diff": list(difflib.unified_diff(left, right, fromfile="small-map", tofile="default-map", lineterm=""))}


def scan(folder, arm, outputs, prefix):
    stream, settled = folder / "stream.jsonl", folder / "session.json"
    if not stream.is_file() or not settled.is_file():
        return {"status": "missing actor receipt or transcript", "additions": []}
    receipt = json.loads(settled.read_bytes())
    plan = receipt.get("product_hooks") or {}
    plain = arm == "plain"
    if (plain and (receipt["arm"] != "plain" or plan)) or (not plain and plan.get("profile") != arm):
        raise ValueError(f"receipt treatment differs from directory: {folder.name}")
    raw = stream.read_bytes()
    session, rows, groups = extract(raw, hook_owners(receipt, folder))
    if plain:
        for line in raw.splitlines():
            record = json.loads(line)
            if record.get("subtype") == "hook_response" and decode_response(record, record["hook_event"])[0] == "addition":
                raise ValueError("plain control transcript contains an unexpected context addition")
    evidence = receipt.get("hook_delivery") or {}
    if evidence.get("session_id") and evidence["session_id"] != session:
        raise ValueError("service and client session IDs differ")
    additions = []
    for ordinal, row in enumerate(rows, 1):
        text = row["text"]
        data = text.encode("utf-8")
        file = f"{prefix}/{ordinal:03d}-{row['event']}.txt"
        if not re.fullmatch(r"[A-Za-z]+", row["event"]):
            raise ValueError("invalid hook event name")
        outputs[file] = data
        additions.append({"file": file, "event": row["event"], "name": row["name"], "id": row["hook_id"],
                          "response_line": row["hook_response"], "start_line": row.get("hook_started"),
                          "bytes": len(data), "lines": len(text.splitlines()), "sha256": sha(data),
                          "next_decision": row["next_decision"]})
    observed = Counter(service_kind(item["event"]) for item in additions)
    native = evidence.get("events", {})
    differences = {kind: {"service_additions": native.get(kind, {}).get("additions"), "client_stdout_additions": observed[kind]}
                   for kind in set(observed) | set(native) if native.get(kind, {}).get("additions") != observed[kind]}
    seen = {service_kind(name.partition(":")[0]) for name in groups}
    missing = [] if plain else sorted((set(native) | {"session_start"}) - seen)
    status = ("verified plain control" if plain else
              "observed" if evidence.get("valid") is True else "invalid or unverified native treatment")
    return {"status": status,
            "session_id": session, "first_source_read": first_source_read(raw, session, folder.resolve() / "work"),
            "stream": str(stream), "stream_sha256": sha(raw), "receipt": str(settled),
            "receipt_sha256": sha(settled.read_bytes()), "groups": groups, "service_count_differences": differences, "events_without_client_records": missing,
            "additions": additions}


def view(manifest, outputs, destination):
    esc = html.escape
    fragments = ['<!doctype html><meta charset="utf-8"><title>Heron hook additions</title>',
                 '<style>body{font:16px system-ui;margin:2rem}table{table-layout:fixed;width:100%;border-collapse:collapse}'
                 'td,th{vertical-align:top;border:1px solid #aaa;padding:1rem;text-align:left;overflow-wrap:anywhere}'
                 'pre{white-space:pre-wrap;background:#f4f4f4;padding:.6rem;color:#161616}</style>',
                 "<h1>Heron hook additions</h1><p>Text is the decoded additionalContext in successful native hook stdout. "
                 "The transcript does not expose the client’s final concatenated model prompt. Empty successful Edit/Write guard responses "
                 "are excluded from AIRK counts. Failed or incomplete overlapping handlers have unknown attribution. Raw UTF-8 files preserve "
                 "all whitespace. Line counts use Python splitlines(). Source line numbers are one-based JSONL records.</p>",
                 '<a href="manifest.json">Manifest and hashes</a><ul>']
    for i, pair in enumerate(manifest["pairs"]):
        fragments.append(f'<li><a href="#p{i}">{esc(pair["task"])} · repeat {pair["repeat"]}</a></li>')
    fragments.append("</ul>")
    for i, pair in enumerate(manifest["pairs"]):
        fragments.append(f'<h2 id="p{i}">{esc(pair["task"])} · repeat {pair["repeat"]}</h2><table><tr>')
        for arm in manifest["arms"]:
            fragments.append(f"<th>{esc(arm)}</th>")
        fragments.append("</tr><tr>")
        for arm in manifest["arms"]:
            item = pair["arms"][arm]
            fragments.append(f'<td><p>{esc(item["status"])}</p>')
            if "session_id" in item:
                src = quote(os.path.relpath(item["stream"], destination).replace(os.sep, "/"), safe="/.")
                fragments.append(f'<p>Session <code>{esc(item["session_id"])}</code> · <a href="{src}">Transcript</a></p>')
                if item["events_without_client_records"]:
                    fragments.append("<p>Events without client lifecycle records: " +
                                     esc(", ".join(item["events_without_client_records"])) + ".</p>")
                first = item.get("first_source_read")
                if first:
                    fragments.append(f'<p>First returned source Read: <code>{esc(first["path"])}</code> · '
                                     f'<a href="{src}#L{first["result_line"]}">line {first["result_line"]}</a></p>')
                if item["service_count_differences"]:
                    fragments.append("<p>Service counts differ from captured client additions; see manifest.</p>")
                fragments.append("<details><summary>Zero, failed and missing responses by hook</summary><pre>")
                fragments.append(esc(json.dumps({k: v["counts"] for k, v in item["groups"].items()}, indent=2)))
                fragments.append("</pre></details>")
                for row in item["additions"]:
                    text = outputs[row["file"]].decode("utf-8")
                    fragments.append(f'<h3>{esc(row["name"])}</h3><p>{row["bytes"]} bytes · {row["lines"]} lines · '
                                     f'<a href="{quote(row["file"])}">Exact text</a> · '
                                     f'<a href="{src}#L{row["response_line"]}">Transcript line {row["response_line"]}</a></p>'
                                     f'<pre><span>{esc(text)}</span></pre>')
                    next_message = row["next_decision"]
                    if next_message["status"] == "observed":
                        fragments.append(f'<p>Next new assistant message · <a href="{src}#L{next_message["first_line"]}">'
                                         f'Transcript line {next_message["first_line"]}</a></p>')
                        fragments.append(f'<pre>{esc(json.dumps(next_message["blocks"], ensure_ascii=False, indent=2))}</pre>')
                    else:
                        fragments.append(f'<p>Next assistant decision: {esc(next_message["status"])}</p>')
                if not item["additions"]:
                    fragments.append("<p>No nonempty successful AIRK hook stdout captured.</p>")
            fragments.append("</td>")
        fragments.append("</tr></table>")
        comparison = pair.get("startup_map_comparison")
        if comparison:
            fragments.append(f'<details><summary>Startup map line diff · '
                             f'{comparison["added_lines"]} added, {comparison["removed_lines"]} removed '
                             f'(default versus small)</summary><pre>{esc(chr(10).join(comparison["diff"]))}</pre></details>')
    return "\n".join(fragments).encode("utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--series", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True, help="fresh directory under artifacts, with existing parent")
    parser.add_argument("--arms", nargs="+", choices=ARMS, default=list(ARMS[:2]))
    parser.add_argument("--task", action="append", help="specific task to include; repeatable")
    parser.add_argument("--repeat", type=int, action="append")
    parser.add_argument("--roster", type=Path, help="include expected tasks even when both arms are missing (with --repeat)")
    args = parser.parse_args()
    series, dest = args.series.resolve(strict=True), args.out.resolve()
    if any(not p.is_relative_to(PRIVATE) for p in (series, dest)) or dest == series or dest.exists():
        parser.error("select a private series and a fresh separate private destination")
    jobs = set()
    for folder in series.iterdir():
        parts = folder.name.rsplit(".", 2)
        if (folder.is_dir() and len(parts) == 3 and parts[1] in args.arms and re.fullmatch(r"r[1-9]\d*", parts[2])
                and (not args.task or parts[0] in args.task) and (not args.repeat or int(parts[2][1:]) in args.repeat)):
            jobs.add((parts[0], int(parts[2][1:])))
    tasks = args.task
    if args.roster:
        if not args.repeat:
            parser.error("supply --repeat with a frozen roster")
        roster = json.loads(args.roster.read_bytes())
        eligible = {row["id"] for row in roster["tasks"]} - set(roster.get("excluded", []))
        if tasks and not set(tasks) <= eligible:
            parser.error("requested task outside frozen roster")
        tasks = tasks or eligible
    if tasks and args.repeat:
        jobs.update((task, repeat) for task in tasks for repeat in args.repeat)
    if not jobs:
        parser.error("no matching sessions; supply expected --task or --roster and --repeat to report missing arms")
    manifest = {"schema": "airk.private.heron-hook-text/1", "series": str(series), "arms": args.arms, "pairs": []}
    outputs = {}
    for task, repeat in sorted(jobs):
        if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.-]*", task) or repeat <= 0:
            raise ValueError("invalid task or repeat")
        pair = {"task": task, "repeat": repeat, "arms": {}}
        for arm in args.arms:
            folder = series / f"{task}.{arm}.r{repeat}"
            pair["arms"][arm] = scan(folder, arm, outputs, f"{task}.r{repeat}/{arm}")
        pair["startup_map_comparison"] = map_difference(pair, outputs)
        manifest["pairs"].append(pair)
    outputs["index.html"] = view(manifest, outputs, dest)
    outputs["manifest.json"] = json.dumps(manifest, indent=2).encode("utf-8")
    plan = {file: base64.b64encode(data).decode("ascii") for file, data in outputs.items()}
    subprocess.run(["pwsh", "-NoProfile", "-File", str(HERE / "write_heron_hook_text.ps1"), "-Destination", str(dest)],
                   input=json.dumps(plan).encode("ascii"), check=True)
    print(dest / "index.html")


if __name__ == "__main__":
    main()
