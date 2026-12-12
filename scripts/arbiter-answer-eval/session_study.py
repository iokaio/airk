# SPDX-License-Identifier: Apache-2.0
"""Code agent cost sessions turn by turn: where the turns and the money went.

Evaluation tooling for the study in ``docs/history/campaigns/arbiter/back-to-rust.md``
(section 5.1, user direction of 28 November 2026). It reads each session
folder's ``stream.jsonl`` and judges nothing about correctness. For every
session it reports:

- the round trips, each classed by the tools it used (search, read, edit,
  test, other tool, text only) and priced at one price from its own token
  usage;
- three phases and their cost: *discovery* (before the first edit, or the
  whole session when nothing is edited, less the final answer), *writing*
  (from the first edit to the first test run) and *verification* (from the
  first test run on);
- search-only round trips before the first read;
- read waves before the first edit: the round trips that read files, and how
  many files each read. More than one wave means discovery was sequential;
- late reads: files first read in a later wave. Each is marked ``found``
  when its path first appeared in a tool result after the previous wave (a
  new discovery), or ``deferred`` when the agent had already been shown it;
- repeated reads of a file, and whether the agent had edited it in between;
- files read for the first time after editing began.

Input: session folders, or folders that hold them. Output: one summary line
a session, totals, and with ``--json`` a file of the full records.

    python -B session_study.py <folder> [<folder> ...] [--json <file>] [--detail]
"""

from __future__ import annotations

import argparse
import json
import pathlib
import statistics
import sys

# One price, USD per million tokens, as used for series E2E-single-r1.
PRICE = {"input": 2.0, "output": 10.0, "cache_read": 0.1, "cache_write": 4.0}
SEARCH, READ, EDIT = {"Grep", "Glob"}, {"Read"}, {"Edit", "Write", "MultiEdit"}
TEST_MARKS = ("run_tests", "Bash", "PowerShell")


def kind(tool: str) -> str:
    if tool in SEARCH:
        return "search"
    if tool in READ:
        return "read"
    if tool in EDIT:
        return "edit"
    if any(mark in tool for mark in TEST_MARKS):
        return "test"
    return "tool"


def normal(path: str) -> str:
    return str(path).replace("\\", "/").lower()


def rounds_of(folder: pathlib.Path) -> list[dict]:
    """One row a round trip: its calls, each with its result text, and its token usage."""
    rounds, by_message, pending = [], {}, {}
    for line in (folder / "stream.jsonl").read_text(encoding="utf-8", errors="replace").splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue
        message = event.get("message") or {}
        if event.get("type") == "assistant":
            row = by_message.get(message.get("id"))
            if row is None:
                row = by_message[message.get("id")] = {"calls": [], "usage": {}}
                rounds.append(row)
            usage = message.get("usage") or {}
            if usage.get("output_tokens", 0) >= row["usage"].get("output_tokens", -1):
                row["usage"] = usage
            for block in message.get("content") or []:
                if block.get("type") == "tool_use" and block.get("id") not in pending:
                    arguments = block.get("input") or {}
                    call = {"tool": block.get("name", ""), "kind": kind(block.get("name", "")),
                            "path": normal(arguments.get("file_path") or ""),
                            "pattern": str(arguments.get("pattern") or arguments.get("task") or "")[:120],
                            "offset": arguments.get("offset"), "limit": arguments.get("limit"),
                            "selectors": arguments.get("selectors"), "result": ""}
                    row["calls"].append(call)
                    pending[block["id"]] = call
        elif event.get("type") == "user":
            for block in message.get("content") or []:
                if isinstance(block, dict) and block.get("type") == "tool_result" and block.get("tool_use_id") in pending:
                    content = block.get("content")
                    pending[block["tool_use_id"]]["result"] = content if isinstance(content, str) else "".join(
                        part.get("text", "") for part in content or [] if isinstance(part, dict))
    return rounds


def price(usage: dict) -> float:
    return (usage.get("input_tokens", 0) * PRICE["input"] + usage.get("output_tokens", 0) * PRICE["output"]
            + usage.get("cache_read_input_tokens", 0) * PRICE["cache_read"]
            + usage.get("cache_creation_input_tokens", 0) * PRICE["cache_write"]) / 1_000_000


def study(folder: pathlib.Path) -> dict:
    rounds = rounds_of(folder)
    kinds = [sorted({call["kind"] for call in row["calls"]}) for row in rounds]
    costs = [price(row["usage"]) for row in rounds]
    first = {name: next((number for number, found in enumerate(kinds) if name in found), None)
             for name in ("read", "edit", "test")}
    last_tool = max((number for number, found in enumerate(kinds) if found), default=-1)
    phases = {"discovery": 0.0, "writing": 0.0, "verification": 0.0, "answer": 0.0}
    for number, cost in enumerate(costs):
        if first["test"] is not None and number >= first["test"]:
            phases["verification"] += cost
        elif first["edit"] is not None and number >= first["edit"]:
            phases["writing"] += cost
        elif first["edit"] is None and number > last_tool:
            phases["answer"] += cost
        else:
            phases["discovery"] += cost
    limit = first["edit"] if first["edit"] is not None else len(rounds)
    search_only = sum(1 for number in range(first["read"] if first["read"] is not None else limit)
                      if kinds[number] == ["search"])
    shown: dict[str, int] = {}          # file name -> first round a tool result mentioned it
    read_at: dict[str, list[int]] = {}  # path -> rounds it was read in
    edited_at: dict[str, list[int]] = {}
    waves, late, repeats, after_edit = [], [], [], []
    names_read: set[str] = set()
    for number, row in enumerate(rounds):
        reads = [call for call in row["calls"] if call["kind"] == "read" and call["path"]]
        new = [call["path"] for call in reads if call["path"] not in read_at]
        if reads and number < limit:
            if waves and new:
                for path in sorted(set(new)):
                    name = path.rsplit("/", 1)[-1]
                    seen = shown.get(name)
                    late.append({"path": path, "round": number + 1,
                                 "how": "deferred" if seen is not None and seen <= waves[-1]["round"] - 1 else "found",
                                 "after_search": [call["pattern"] for call in rounds[number - 1]["calls"]
                                                  if call["kind"] == "search"][:3] if number else []})
            waves.append({"round": number + 1, "files": len({call["path"] for call in reads}), "new": len(set(new))})
        if number >= limit and new:
            after_edit += sorted(set(new))
        for call in reads:
            if call["path"] in read_at:
                edited = any(at > read_at[call["path"]][-1] for at in edited_at.get(call["path"], []))
                repeats.append({"path": call["path"], "round": number + 1, "after_own_edit": edited})
            read_at.setdefault(call["path"], []).append(number)
            names_read.add(call["path"].rsplit("/", 1)[-1])
        for call in row["calls"]:
            if call["kind"] == "edit" and call["path"]:
                edited_at.setdefault(call["path"], []).append(number)
        # What this round's results showed the agent, for the next rounds.
        for call in row["calls"]:
            if call["kind"] in ("search", "tool"):
                for token in set(call["result"].replace("\\", "/").split()):
                    name = token.strip("\"',:;()[]").rsplit("/", 1)[-1].split(":")[0].lower()
                    if "." in name and len(name) < 120:
                        shown.setdefault(name, number)
    record = json.loads((folder / "session.json").read_text(encoding="utf-8")) if (folder / "session.json").is_file() else {}
    total = sum(costs)
    return {"session": folder.name, "task": folder.name.split(".")[0], "arm": record.get("arm"),
            "rounds": len(rounds), "cost": round(total, 4),
            "phases": {name: round(value, 4) for name, value in phases.items()},
            "first_round": {name: (value + 1 if value is not None else None) for name, value in first.items()},
            "search_only_before_read": search_only, "waves": waves, "late": late,
            "repeats": repeats, "read_after_edit_began": after_edit,
            "files_read": len(read_at), "files_edited": len(edited_at),
            "edits": sum(len(value) for value in edited_at.values()),
            "tests": sum(1 for found in kinds if "test" in found),
            "kinds": ["+".join(found) or "text" for found in kinds]}


def sessions_in(paths: list[pathlib.Path]) -> list[pathlib.Path]:
    found = []
    for path in paths:
        found += [path] if (path / "stream.jsonl").is_file() else sorted(
            item.parent for item in path.rglob("stream.jsonl"))
    return found


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("folders", nargs="+", type=pathlib.Path)
    parser.add_argument("--json", type=pathlib.Path, help="write the full records here")
    parser.add_argument("--detail", action="store_true", help="print late reads and repeats")
    args = parser.parse_args(argv)
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    records = [study(folder) for folder in sessions_in(args.folders)]
    if not records:
        print("no sessions found", file=sys.stderr)
        return 1
    for record in records:
        phases = record["phases"]
        print(f"{record['session']:<34} {record['rounds']:>2} rt ${record['cost']:.3f} "
              f"disc {phases['discovery']:.3f} write {phases['writing']:.3f} verify {phases['verification']:.3f} "
              f"ans {phases['answer']:.3f} | search-only {record['search_only_before_read']} "
              f"waves {'/'.join(str(wave['files']) for wave in record['waves']) or '-'} "
              f"late {sum(1 for item in record['late'] if item['how'] == 'found')}f+"
              f"{sum(1 for item in record['late'] if item['how'] == 'deferred')}d "
              f"repeats {len(record['repeats'])} after-edit {len(record['read_after_edit_began'])}")
        if args.detail:
            for item in record["late"]:
                print(f"      late r{item['round']} {item['how']:<8} {item['path'][-70:]}  after {item['after_search']}")
    cost = sum(record["cost"] for record in records) or 1.0
    share = {name: sum(record["phases"][name] for record in records) / cost for name in ("discovery", "writing", "verification", "answer")}
    print(json.dumps({
        "sessions": len(records), "cost": round(cost, 3),
        "phase_share": {name: round(value, 3) for name, value in share.items()},
        "median_rounds": statistics.median(record["rounds"] for record in records),
        "median_waves": statistics.median(len(record["waves"]) for record in records),
        "sessions_with_two_or_more_search_only_rounds": sum(record["search_only_before_read"] >= 2 for record in records),
        "late_found": sum(1 for record in records for item in record["late"] if item["how"] == "found"),
        "late_deferred": sum(1 for record in records for item in record["late"] if item["how"] == "deferred"),
        "repeat_reads": sum(len(record["repeats"]) for record in records),
        "repeat_reads_after_own_edit": sum(1 for record in records for item in record["repeats"] if item["after_own_edit"]),
        "files_first_read_after_edit_began": sum(len(record["read_after_edit_began"]) for record in records)}))
    if args.json:
        args.json.write_text(json.dumps(records, indent=1) + "\n", encoding="utf-8", newline="\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
