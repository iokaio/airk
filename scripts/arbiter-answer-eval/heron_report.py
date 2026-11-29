# SPDX-License-Identifier: Apache-2.0
"""Summarize settled Heron sessions from their journal, transcripts and verifier receipts."""
from __future__ import annotations

import argparse
import hashlib
import json
import re
from collections import Counter, defaultdict
from pathlib import Path

import session_study


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def tracing_verdicts(directory):
    results = {}
    if directory is None:
        return results
    for file in (directory / "verdicts").glob("*.json"):
        packet_id = file.stem
        packet = directory / "packets" / f"{packet_id}.json"
        mapping = read(directory / "mapping" / f"{packet_id}.json")
        verdict = read(file)
        session = Path(mapping["session"]).resolve(strict=True)
        digest = hashlib.sha256(packet.read_bytes()).hexdigest()
        if (verdict["packet"] != packet_id or verdict["packet_sha256"].lower() != digest
                or mapping["packet_sha256"].lower() != digest or mapping["packet"] != packet_id
                or hashlib.sha256((session / "answer.md").read_bytes()).hexdigest() != mapping["answer_sha256"].lower()
                or type(verdict["passed"]) is not bool or session in results):
            raise ValueError(f"Unmatched or duplicate verdict: {file}")
        results[session] = verdict["passed"]
    return results


def returned_outcomes(text):
    """Counts explicitly printed in the tool reply; omitted/truncated summaries stay unknown."""
    counts = Counter()
    for line in text.splitlines():
        line = line.strip().strip("= ")
        if line.startswith(("Passed!", "Failed!")):
            for name, number in re.findall(r"(Passed|Failed|Skipped):\s*(\d+)", line):
                counts[name.lower()] += int(number)
        elif line.startswith("test result:"):
            for number, name in re.findall(r"(\d+) (passed|failed|ignored)\b", line):
                counts[name] += int(number)
        elif re.match(r"^\d+ (passed|failed|skipped|errors?|xfailed|xpassed|deselected|warnings?)\b", line):
            for number, name in re.findall(r"(\d+) (passed|failed|skipped|errors?|xfailed|xpassed)\b", line):
                counts["error" if name.startswith("error") else name] += int(number)
    return counts


def net48_loader_failure(text):
    return ("could not load dependent assembly 'xunit.runner.utility.net452" in text.lower()
            and ("No test matches" in text or "No test is available" in text))


def sessions(series, verdicts):
    journal = series / "series.jsonl"
    seen = set()
    for line in journal.read_text(encoding="utf-8-sig").splitlines():
        row = json.loads(line)
        name = row["session"]
        if name in seen:
            raise ValueError(f"Duplicate settled session in {journal}: {name}")
        seen.add(name)
        folder = series / name
        receipt = read(folder / "session.json")
        grade = read(folder / "grade" / "grade.json")
        if grade["task"] != row["task"] or receipt["completed"] != row["completed"]:
            raise ValueError(f"Receipt or grade disagrees with journal: {name}")
        rounds = session_study.rounds_of(folder)
        if not rounds or len(rounds) != receipt["round_trips"] or any(not turn["usage"] for turn in rounds):
            raise ValueError(f"Transcript usage or round trips incomplete: {name}")
        runs = (receipt.get("verification") or {}).get("runs", [])
        calls = [call for turn in rounds for call in turn["calls"] if call["tool"].endswith("run_tests")]
        failed_discoveries = sum(net48_loader_failure(call["result"]) for call in calls)
        grade_discovery_failed = net48_loader_failure(grade.get("tail", ""))
        affected = bool(failed_discoveries or grade_discovery_failed)
        summaries = [returned_outcomes(call["result"]) for call in calls]
        test_counts = Counter()
        for summary in summaries:
            test_counts.update(summary)
        judged = folder.resolve() in verdicts
        if judged and (row["kind"] != "research" or grade["graded"]):
            raise ValueError(f"Unexpected independent tracing verdict: {name}")
        yield {
            "series": series.name, "task": row["task"], "arm": row["arm"], "session": name,
            "kind": "tracing" if row["kind"] == "research" else "coding",
            "completed": receipt["completed"], "graded": judged or grade["graded"], "passed": verdicts.get(folder.resolve(), grade.get("passed")),
            "infrastructure_affected": affected,
            "infrastructure_subtype": "net48_xunit_discovery" if affected else None,
            "actor_discovery_failures": failed_discoveries, "grade_discovery_failed": grade_discovery_failed,
            "round_trips": len(rounds), "wall_seconds": receipt["wall_seconds"],
            "billed_usd": receipt["cost_usd"],
            "common_usd": sum(session_study.price(turn["usage"]) for turn in rounds),
            "test_calls": len(calls), "test_results_returned": sum(bool(call["result"]) for call in calls),
            "returned_case_outcomes": dict(test_counts),
            "test_results_with_case_counts": sum(bool(summary) for summary in summaries),
            "test_results_truncated": sum("[... middle of test output omitted ...]" in call["result"] for call in calls),
            "test_runs": len(runs), "all_configured_runs": sum(run["all_configured"] for run in runs),
            "failed_runs": sum(bool(run["exit_code"] or run["timed_out"] or run["output_limit_hit"]) for run in runs),
            "incomplete_test_calls": len((receipt.get("verification") or {}).get("incomplete_calls", [])),
        }


def report(series_paths, comparisons, judging=None):
    verdicts = tracing_verdicts(judging)
    rows = [row for path in series_paths for row in sessions(path, verdicts)]
    settled = {(row["series"], row["session"]) for row in rows}
    receipts, cells = [], defaultdict(list)
    for path in series_paths:
        if path.name not in comparisons:
            raise ValueError(f"Specify the comparison arms for {path.name}")
        for file in sorted(path.glob("*/session.json")):
            receipt = read(file)
            receipts.append({"series": path.name, "session": file.parent.name, "billed_usd": receipt["cost_usd"],
                             "completed": receipt["completed"], "admitted": (path.name, file.parent.name) in settled,
                             "delivery_error": (receipt.get("hook_delivery") or {}).get("error")})
    for row in rows:
        prefix = row["task"] + "." + row["arm"] + ".r"
        repeat = row["session"].removeprefix(prefix)
        if not repeat.isdecimal() or row["arm"] not in comparisons[row["series"]]:
            raise ValueError(f"Unrecognized session or treatment in {row['session']}")
        cells[row["series"], row["task"], int(repeat)].append(row)
    groups = defaultdict(list)
    for (series, task, repeat), group in cells.items():
        arms = {row["arm"] for row in group}
        if len(group) != len(arms):
            raise ValueError(f"Repeated arm: {series}/{task}/r{repeat}")
        matched = arms == comparisons[series] and all(
            row["completed"] and row["graded"] and not row["infrastructure_affected"] for row in group)
        for row in group:
            row["matched"] = matched
            row["repeat"] = repeat
    for row in rows:
        if not row["matched"]:
            continue
        groups[row["series"], row["arm"], row["kind"]].append(row)
    totals = []
    for (series, arm, kind), group in groups.items():
        counts = {key: sum(row[key] for row in group) for key in
                  ("billed_usd", "common_usd", "round_trips", "test_calls", "test_results_returned",
                   "test_runs", "all_configured_runs", "failed_runs", "incomplete_test_calls")}
        outcomes = Counter()
        for row in group:
            outcomes.update(row["returned_case_outcomes"])
        counts["returned_case_outcomes"] = dict(outcomes)
        counts["test_results_with_case_counts"] = sum(row["test_results_with_case_counts"] for row in group)
        counts["test_results_truncated"] = sum(row["test_results_truncated"] for row in group)
        totals.append({"series": series, "arm": arm, "kind": kind, "sessions": len(group),
                       "completed": sum(row["completed"] for row in group),
                       "graded": sum(row["graded"] for row in group),
                       "passed": sum(row["passed"] is True for row in group), **counts})
    return {"price_usd_per_million": session_study.PRICE,
            "billed_usd_all_receipts": sum(row["billed_usd"] for row in receipts),
            "receipt_dispositions": receipts, "sessions": rows, "matched_by_arm_and_kind": totals}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("series", type=Path, nargs="+")
    parser.add_argument("--judging", type=Path, help="private directory with packets, mapping and independent verdicts")
    parser.add_argument("--match", action="append", required=True, metavar="SERIES=ARM,ARM",
                        help="complete arm set required per task and repeat; specify once for each series")
    args = parser.parse_args()
    comparisons = {}
    for spec in args.match:
        series, separator, arms = spec.partition("=")
        required = set(arms.split(","))
        if not separator or not series or "" in required or len(required) < 2 or series in comparisons:
            parser.error(f"Invalid or duplicate comparison: {spec}")
        comparisons[series] = required
    print(json.dumps(report(args.series, comparisons, args.judging), indent=2))
