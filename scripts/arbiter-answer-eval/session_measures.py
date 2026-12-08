# SPDX-License-Identifier: Apache-2.0
"""Take the study's six transcript measurements from finished sessions.

Evaluation tooling for the agent study. The rules are written down in
``docs/history/campaigns/arbiter/agent-needs-sessions.md`` (section 12) and were fixed before
the Egret series was read. This script applies them mechanically; nothing
here judges correctness, which comes from each session's grade.

A file is *used* by a session when the session edited it, or its name
appears in the final answer, or a test the session ran named it. Everything
else the session read is *unused*.

1. Late facts by kind. A late fact is a file first read in a second or later
   read wave, or after the first edit or test run. Its kind comes from the
   file: a test file is ``covering test``; a project, build or configuration
   file is ``build or run``; a document is ``intent``; any other source file
   is ``dependency``. Only used files count as facts; an unused late read is
   waste, not a fact.
2. Waste. Bytes returned by reads of unused files, as a share of all bytes
   returned by reads.
3. Finding and understanding. Bytes from reads of used files are
   understanding. Bytes from searches and from reads of unused files are
   finding.
4. Carried context. Each tool result is carried through every later round
   trip. Carried weight is the result's bytes times the round trips after
   it. The measure is the share of carried weight that belongs to unused
   reads and to searches.
5. Repeats. A late fact (the file) or a failed grade seen in two or more
   sessions of the same task, and in two or more tasks of the same
   repository and area.
6. Verification. For sessions that ran tests: the cost from the first test
   run on, split into rounds that ran tests, rounds that edited (repair) and
   other rounds; how many test runs there were; and whether the first run
   passed.

Input: a series folder made by ``study_series.py``. Output: one line a
session, totals by repository and kind, and with ``--json`` the full records.

    python -B session_measures.py --series <series folder> [--json <file>]
"""

from __future__ import annotations

import argparse
import json
import pathlib
import re
import statistics
import sys

import session_study

DOCUMENT = (".md", ".txt", ".rst")
BUILD = (".csproj", ".slnx", ".sln", ".toml", ".json", ".yaml", ".yml", ".props", ".targets", ".ps1", ".sh", ".lock", ".config")
TEST = re.compile(r"(^|/)(tests?|__tests__)(/|$)|(^|/)test_[^/]+\.py$|tests?\.cs$|[._](test|spec)\.[a-z]+$", re.IGNORECASE)
OUTPUT = re.compile(r"(^|/)(bin|obj|target|node_modules|__pycache__|\.pytest_cache)(/|$)")


def kind_of(path: str) -> str:
    if TEST.search(path):
        return "covering test"
    if path.endswith(DOCUMENT):
        return "intent"
    if path.endswith(BUILD):
        return "build or run"
    return "dependency"


def measure(folder: pathlib.Path, row: dict) -> dict:
    rounds = session_study.rounds_of(folder)
    record = json.loads((folder / "session.json").read_text(encoding="utf-8"))
    answer = (folder / "answer.md").read_text(encoding="utf-8", errors="replace").lower() if (folder / "answer.md").is_file() else ""
    work = session_study.normal(str(folder / "work")) + "/"

    def relative(path: str) -> str:
        return path[len(work):] if path.startswith(work) else path

    edited = {relative(session_study.normal(str(folder / "work" / item["path"]))) for item in record.get("changed_files", [])
              if not OUTPUT.search(item["path"])}
    tested = " ".join(" ".join(call.get("selectors") or []) for item in rounds for call in item["calls"]
                      if call["kind"] == "test").lower()
    costs = [session_study.price(item["usage"]) for item in rounds]
    kinds = [{call["kind"] for call in item["calls"]} for item in rounds]
    first = {name: next((number for number, found in enumerate(kinds) if name in found), None) for name in ("edit", "test")}
    boundary = min((value for value in first.values() if value is not None), default=len(rounds))

    def used(path: str) -> bool:
        name = path.rsplit("/", 1)[-1]
        return path in edited or name in answer or name in tested

    reads, seen, waves = [], set(), 0
    read_bytes = unused_bytes = search_bytes = 0
    carried = carried_unused = 0
    late: dict[str, int] = {}
    for number, item in enumerate(rounds):
        later = len(rounds) - number - 1
        new_here = False
        for call in item["calls"]:
            size = len(call["result"].encode("utf-8"))
            carried += size * later
            if call["kind"] == "search":
                search_bytes += size
                carried_unused += size * later
            elif call["kind"] == "read" and call["path"]:
                path = relative(call["path"])
                read_bytes += size
                if not used(path):
                    unused_bytes += size
                    carried_unused += size * later
                if path not in seen:
                    seen.add(path)
                    new_here = True
                    is_late = waves >= 1 or number >= boundary
                    if is_late and used(path):
                        late[kind_of(path)] = late.get(kind_of(path), 0) + 1
                    reads.append({"path": path, "round": number + 1, "late": is_late, "used": used(path)})
        if new_here and number < boundary:
            waves += 1
    test_rounds = [number for number, found in enumerate(kinds) if "test" in found]
    verification = None
    if test_rounds:
        start = test_rounds[0]
        split = {"testing": 0.0, "repair": 0.0, "other": 0.0}
        for number in range(start, len(rounds)):
            split["testing" if "test" in kinds[number] else "repair" if "edit" in kinds[number] else "other"] += costs[number]
        first_result = next(call["result"] for call in rounds[start]["calls"] if call["kind"] == "test")
        verification = {"runs": sum(1 for item in rounds for call in item["calls"] if call["kind"] == "test"),
                        "first_run_passed": first_result.startswith("Test exit 0"),
                        "cost": {name: round(value, 4) for name, value in split.items()}}
    total = sum(costs) or 1.0
    return {"session": folder.name, "task": row["task"], "repository": row["repository"], "kind": row["kind"],
            "width": row["width"], "passed": row.get("passed"), "cost": round(total, 4), "rounds": len(rounds),
            "files_read": len(seen), "used_files_read": sum(1 for item in reads if item["used"]),
            "late_facts": late, "late_unused_reads": sum(1 for item in reads if item["late"] and not item["used"]),
            "late_fact_files": sorted(item["path"] for item in reads if item["late"] and item["used"]),
            "waste_share": round(unused_bytes / read_bytes, 3) if read_bytes else None,
            "finding_share": round((search_bytes + unused_bytes) / (search_bytes + read_bytes), 3) if search_bytes + read_bytes else None,
            "carried_unused_share": round(carried_unused / carried, 3) if carried else None,
            "verification": verification,
            "verification_cost_share": round(sum(verification["cost"].values()) / total, 3) if verification else None}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--series", required=True, type=pathlib.Path)
    parser.add_argument("--json", type=pathlib.Path)
    args = parser.parse_args(argv)
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    rows = [json.loads(line) for line in (args.series / "series.jsonl").read_text(encoding="utf-8").splitlines()]
    records = [measure(args.series / row["session"], row) for row in rows if (args.series / row["session"] / "stream.jsonl").is_file()]
    for record in records:
        late = ", ".join(f"{count} {name}" for name, count in sorted(record["late_facts"].items())) or "none"
        check = record["verification"]
        print(f"{record['session']:<30} ${record['cost']:.3f} {record['rounds']:>2} rt passed={record['passed']} "
              f"waste {record['waste_share']} finding {record['finding_share']} carried-unused {record['carried_unused_share']} "
              f"late facts: {late}; unused late reads {record['late_unused_reads']}"
              + (f"; tests {check['runs']} first-pass {check['first_run_passed']} share {record['verification_cost_share']}" if check else ""))

    def mean(values):
        values = [value for value in values if value is not None]
        return round(statistics.mean(values), 3) if values else None

    groups: dict[str, list[dict]] = {}
    for record in records:
        for key in ("all", "repository " + record["repository"], "kind " + record["kind"], "width " + record["width"]):
            groups.setdefault(key, []).append(record)
    summary = {}
    for key, items in sorted(groups.items()):
        facts: dict[str, int] = {}
        for item in items:
            for name, count in item["late_facts"].items():
                facts[name] = facts.get(name, 0) + count
        graded = [item for item in items if item["passed"] is not None]
        summary[key] = {"sessions": len(items), "cost": round(sum(item["cost"] for item in items), 3),
                        "passed": f"{sum(bool(item['passed']) for item in graded)}/{len(graded)}",
                        "mean_rounds": mean(item["rounds"] for item in items), "late_facts": facts,
                        "waste_share": mean(item["waste_share"] for item in items),
                        "finding_share": mean(item["finding_share"] for item in items),
                        "carried_unused_share": mean(item["carried_unused_share"] for item in items),
                        "verification_cost_share": mean(item["verification_cost_share"] for item in items),
                        "first_test_run_passed": f"{sum(1 for item in items if item['verification'] and item['verification']['first_run_passed'])}/"
                                                 f"{sum(1 for item in items if item['verification'])}"}
    repeated: dict[str, set[str]] = {}
    for record in records:
        for path in record["late_fact_files"]:
            repeated.setdefault(f"{record['repository']}:{path}", set()).add(record["task"])
    summary["late_fact_files_in_two_or_more_sessions"] = {
        key: sorted(tasks) for key, tasks in sorted(repeated.items())
        if sum(1 for record in records if key.split(":", 1)[1] in record["late_fact_files"] and record["repository"] == key.split(":", 1)[0]) >= 2}
    print(json.dumps(summary, indent=1))
    if args.json:
        args.json.write_text(json.dumps({"sessions": records, "summary": summary}, indent=1) + "\n", encoding="utf-8", newline="\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
