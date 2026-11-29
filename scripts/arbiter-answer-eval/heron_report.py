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
from session_verify import unresolved_calls
from heron_4b_broker import ARMS as STUDY_ARMS, encoded
from heron_hook_text import extract, hook_owners, sha
from study_series import checked_serving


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


def checked_json(path, digest):
    raw = path.read_bytes()
    if sha(raw) != digest:
        raise ValueError(f"changed 4B receipt: {path}")
    return json.loads(raw)


def actor_intervention(arm, decisions, additions, qualification, binding, proof):
    """Require the paid actor's native order and actual Read stdout to agree with the frozen contrast."""
    expected = qualification["addition"]
    if sha(expected.encode()) != qualification["addition_sha256"]:
        raise ValueError("qualified 4B addition changed")
    matches = []
    for decision in decisions:
        model = decision.get("model")
        if (decision.get("mode") != arm or decision.get("binding") != binding
                or any(decision.get(k) != qualification[k] for k in
                       ("source", "reason", "ordered", "selected", "candidates"))):
            continue
        if arm == "study-4b":
            if (not model or model.get("binding") != binding or model.get("model") != "Qwen3-Reranker-4B"
                    or model.get("model_sha256") != proof["model_sha256"]
                    or model.get("receipt_sha256") != proof["score_receipt_sha256"]
                    or decision["source"] != arm or decision["reason"] != "applied"):
                continue
        elif model or decision["source"] != "literal" or decision["reason"] != "study_control":
            continue
        matches.append(decision)
    delivered = [a for a in additions if a["name"] == "PostToolUse:Read" and a["text"] == expected]
    return {"verified": len(matches) == len(delivered) == 1, "native_matches": len(matches),
            "stdout_matches": len(delivered), "expected_binding": binding,
            "native_decisions": decisions, "additions": additions}


def paid_study(folder, arm, reference, receipt, task):
    proof_path = Path(reference["path"])
    proof = checked_json(proof_path, reference["sha256"])
    admission = checked_json(proof_path.with_name("admission.json"), proof["admission_sha256"])
    score = checked_json(proof_path.with_name("scores.json"), proof["score_receipt_sha256"])
    capture = checked_json(proof_path.with_name("capture.json"), score["capture_sha256"])
    current = checked_json(proof_path.with_name("serving.json"), proof["serving_sha256"])
    if (capture["serving_sha256"] != proof["serving_sha256"]
            or current["admission_sha256"] != proof["admission_sha256"] or current["serving"] != proof["serving"]):
        raise ValueError("paid 4B serving sidecar differs from the captured publication")
    native = receipt["hook_delivery"]
    product = receipt["product_hooks"]
    if (proof["schema"] != "airk.private.heron-4b-proof/1" or not proof["qualified"] or proof["task_id"] != task
            or product["fixture_publication"] != proof["prepared"][arm] or product["profile"] != arm
            or native["profile"] != arm or not native["valid"] or native["settings_digest"] != proof["arms"][arm]["settings_digest"]
            or score["admission_sha256"] != proof["admission_sha256"] or capture["admission_sha256"] != proof["admission_sha256"]):
        raise ValueError("paid 4B task or treatment differs from frozen receipts")
    raw = (folder / "stream.jsonl").read_bytes()
    session, rows, _ = extract(raw, hook_owners(receipt, folder))
    if session != native["session_id"] or session == proof["arms"][arm]["session"]:
        raise ValueError("paid session identity does not match its own native trace")
    # All native bound input fields must match the captured actor workspace.
    # Only substitute the live actor session ID for the separate preflight session.
    captured = capture["requests"][arm]["input"]
    serving = proof["serving"][arm]
    checked_serving(proof["prepared"][arm], serving, captured, folder.name, admission["target"], admission["target_hash"])
    qualified = proof["arms"][arm]
    witness = admission["witnesses"][qualified["selected"]]
    expected = [f"Representative test for {admission['target']} (AIRK index):",
                f"- {witness['path']}:{witness['line']}: {witness['test']} uses {witness['symbol']}"]
    if qualified["addition"].splitlines() != expected:
        raise ValueError("qualified text disagrees with the authenticated source witness")
    actor_input = {**captured, "session": {**captured["session"], "session": session}}
    binding = sha(encoded(actor_input))
    additions = [{"name": row["name"], "event": row["event"], "response_line": row["hook_response"],
                  "text": row["text"], "sha256": sha(row["text"].encode()), "bytes": len(row["text"].encode()),
                  "next_decision": row["next_decision"]} for row in rows]
    outcome = actor_intervention(arm, native.get("rank_decisions", []), additions, proof["arms"][arm], binding, proof)
    return {**outcome, "proof_sha256": reference["sha256"], "stream_sha256": sha(raw),
            "actor_session_id": session, "registration_publication": serving["registration_publication"],
            "serving_publication": serving["publication"], "serving_index": captured["index"],
            "target": captured["target"], "target_sha256": captured["target_hash"], "stream": str(folder / "stream.jsonl")}


def sessions(series, verdicts):
    series = series.resolve(strict=True)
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
        verification = receipt.get("verification") or {}
        incomplete = unresolved_calls(folder, verification)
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
            "g1_timing_reference": row.get("g1_timing_reference"),
            "study_4b": (paid_study(folder, row["arm"], row["study_4b_reference"], receipt, row["task"])
                         if row["arm"] in STUDY_ARMS else None),
            "covering_on_read": (receipt.get("product_hooks") or {}).get("fixture_publication", {}).get("covering_on_read"),
            "settings_digest": (receipt.get("hook_delivery") or {}).get("settings_digest"),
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
            "incomplete_test_calls": len(incomplete),
            "prelaunch_rejections_reconciled": len(verification.get("incomplete_calls", [])) - len(incomplete),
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
    timing = []
    for late in (row for row in rows if row["arm"] == "edit-only"):
        reference = late["g1_timing_reference"] or {}
        root = next(path for path in series_paths if path.name == late["series"])
        expected = late["session"].replace(".edit-only.", ".cover-only.")
        early = next((row for row in rows if row["series"] == late["series"] and row["session"] == expected), None)
        if (late["task"] != "servicewire-G1" or reference.get("early_session") != expected or early is None
                or early["covering_on_read"] is not True or late["covering_on_read"] is not False
                or not early["settings_digest"] or not late["settings_digest"] or early["settings_digest"] == late["settings_digest"]
                or hashlib.sha256((root / expected / "session.json").read_bytes()).hexdigest() != reference["early_receipt_sha256"]
                or hashlib.sha256((root / expected / "grade" / "grade.json").read_bytes()).hexdigest() != reference["early_grade_sha256"]
                or hashlib.sha256(Path(reference["replay"]).read_bytes()).hexdigest() != reference["replay_sha256"]):
            raise ValueError("timing comparison lacks its matched early-session evidence")
        measures = ("session", "arm", "completed", "graded", "passed", "infrastructure_affected", "round_trips",
                    "test_calls", "billed_usd", "common_usd", "returned_case_outcomes", "wall_seconds", "covering_on_read", "settings_digest")
        timing.append({"series": late["series"], "task": late["task"], "reference": reference,
                       "early": {key: early[key] for key in measures}, "late": {key: late[key] for key in measures}})
    primary = [row for row in rows if row["arm"] != "edit-only"]
    for row in primary:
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
        if arms.intersection(STUDY_ARMS):
            if comparisons[series] != set(STUDY_ARMS) or len({r["study_4b"]["proof_sha256"] for r in group}) != 1:
                raise ValueError("4B matched pair requires the two actors from one frozen qualification")
        matched = arms == comparisons[series] and all(
            row["completed"] and row["graded"] and not row["infrastructure_affected"]
            and (row["study_4b"] is None or row["study_4b"]["verified"]) for row in group)
        for row in group:
            row["matched"] = matched
            row["repeat"] = repeat
    for row in primary:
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
            "receipt_dispositions": receipts,
            "study_4b_pairs": [{"series": series, "task": task, "repeat": repeat,
                                "both_interventions_verified": len(group) == 2 and all(r["study_4b"]["verified"] for r in group),
                                "matched_effectiveness": all(r["matched"] for r in group),
                                "arms": {r["arm"]: r["session"] for r in group}}
                               for (series, task, repeat), group in cells.items() if group[0]["arm"] in STUDY_ARMS],
            "sessions": primary, "matched_by_arm_and_kind": totals, "g1_same_binary_timing": timing}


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
