# SPDX-License-Identifier: Apache-2.0
"""Freeze independent covered-test ranking cases; join scores only after the gold is sealed."""
import argparse
import hashlib
import json
import math
from pathlib import Path

from study_series import guard_receipt, publish


def digest(data):
    return hashlib.sha256(data).hexdigest()


def identity(target, path, method):
    domain = b"cover-candidate"
    fields = [domain, *(s.encode() for s in (target, path, method))]
    return "cover-candidate:" + digest(b"AIRK-DIGEST-1\0" + b"".join(len(v).to_bytes(8, "big") + v for v in fields))


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def candidate(root, target, spec):
    path, method, symbol, line = spec
    file = root / path
    raw = file.read_bytes()
    evidence = raw.decode("utf-8-sig").splitlines()[line - 1].strip()
    require(symbol in evidence and "(" in evidence, "candidate reference mismatch")
    passage = "\n".join((method, symbol, path, evidence[:640]))[:640]
    return {"id": identity(target, path, method), "path": path, "test": method, "symbol": symbol, "line": line,
            "source_sha256": digest(raw), "passage": passage, "passage_sha256": digest(passage.encode())}


def freeze(args):
    plan = json.loads(args.plan.read_bytes())
    require(plan["schema"] == "airk.private.hook-rank-design/1", "unknown plan")
    score, actor, gold = [], [], []
    groups = {}
    for name, cohort in plan["cohorts"].items():
        root = Path(cohort["root"]).resolve(strict=True)
        target = cohort["source_path"]
        rows = [candidate(root, target, row) for row in cohort["candidates"]]
        require(len({r["id"] for r in rows}) == len(rows), "duplicate candidate")
        groups[name] = (root, target, rows)
    for task in plan["cases"]:
        root, target, rows = groups[task["cohort"]]
        row = {k: task[k] for k in ("id", "cohort", "prompt")}
        question = task["prompt"]
        require(question and len(question.encode()) <= 2048, "missing or oversized question")
        row.update(initial_read=plan["cohorts"][task["cohort"]]["initial_read"], source_path=target, source_sha256=digest((root / target).read_bytes()), candidates=rows)
        score.append(row)
        actor.append({"id": task["id"], "cohort": task["cohort"], "source_path": target, "initial_read": row["initial_read"], "prompt": question})
        expected = [c["id"] for c in rows if c["test"] in task["acceptable_methods"]]
        require(len(expected) == len(task["acceptable_methods"]) and expected, "missing frozen gold method")
        proof = []
        for path, line, text in task["proof"]:
            raw = (root / path).read_bytes()
            actual = raw.decode("utf-8-sig").splitlines()[line-1]
            require(text in actual, "independent grade witness mismatch: " + str((path, line)))
            proof.append({"path": path, "line": line, "line_sha256": digest(actual.encode()), "evidence": actual.strip()})
        gold.append({"id": row["id"], "acceptable_methods": expected, "acceptable_paths": sorted(
            {r["path"] for r in rows if r["id"] in expected}), "answer_criteria": task["answer_criteria"], "proof": proof,
            "opposite": task.get("opposite"), "actor_primary": task.get("actor_primary", False)})
    outputs = [(args.score, {"schema":"airk.private.cover-rank-stimuli/1", "cases":score,
                             "neutral_prompt":"Which existing regression test should be inspected next?"}),
               (args.actor, {"schema":"airk.private.cover-rank-actor-prompts/1","cases":actor}),
               (args.gold, {"schema":"airk.private.cover-rank-gold/1","cases":gold,"analysis":plan["analysis"]})]
    for p, _ in outputs:
        require(not p.exists(), "freeze destination exists")
        guard_receipt(p)
    for p, value in outputs:
        publish(p, value, True)
    print(json.dumps({p.name:digest(p.read_bytes()) for p, _ in outputs}))


def tied_top(scores):
    high = max(scores.values())
    return [key for key, value in scores.items() if value == high]


def grade(args):
    # Input rows are normalized from the actual host receipts. Preserve raw evidence identities.
    design = json.loads(args.gold.read_bytes())
    stimuli = json.loads(args.score.read_bytes())
    receipt = json.loads(args.results.read_bytes())
    require(receipt["stimuli_sha256"] == digest(args.score.read_bytes()), "stimuli changed")
    expected = {r["id"]:r for r in design["cases"]}
    proposals = {r["id"]:r for r in stimuli["cases"]}
    rows = []
    for result in receipt["rows"]:
        case = expected[result["id"]]
        proposed = {v["id"]:v for v in proposals[case["id"]]["candidates"]}
        values = result["scores"]
        actual = {r["id"]: r for r in result.get("candidates", proposals[case["id"]]["candidates"])}
        require(values and set(values) == set(actual), "a retrieved candidate lacks its score or provenance")
        require(all(type(v) in (int,float) and math.isfinite(v) for v in values.values()), "invalid score")
        top = tied_top(values)
        relevant = sum(k in case["acceptable_methods"] for k in top)
        path_hits = sum(actual[k]["path"] in case["acceptable_paths"] for k in top)
        selected = result.get("selected")
        require(selected is None or selected in actual, "selection outside the scored roster")
        rows.append({"id":result["id"], "arm":result["arm"], "top":top, "selected":selected,
                     "selected_method_correct":selected in case["acceptable_methods"] if selected else None,
                     "selected_file_correct":actual[selected]["path"] in case["acceptable_paths"] if selected else None,
                     "top_method_credit":relevant/len(top), "top_file_credit":path_hits/len(top),
                     "tie_count":len(top), "native_candidate_verified":result["native_candidate_verified"],
                     "candidate_ids":list(actual), "absent_from_native":sorted(proposed.keys()-actual.keys()),
                     "additional_native":sorted(actual.keys()-proposed.keys()),
                     "gold_retrievable":bool(set(case["acceptable_methods"]).intersection(actual)),
                     "raw_receipt_sha256":result["raw_receipt_sha256"], "clues":result["clues"],
                     "original_prompt":proposals[case["id"]]["prompt"], "actual_scoring_input":result.get("actual_scoring_input"),
                     "rank_ms":result.get("rank_ms"), "hook_ms":result.get("hook_ms"),
                     "hook_bytes":result.get("hook_bytes")})
    require(len({(r["id"],r["arm"]) for r in rows}) == len(rows), "duplicate score arm")
    primary = set(design["analysis"]["primary"])
    availability = {arm: sorted(primary - {r["id"] for r in rows if r["arm"] == arm})
                    for arm in ("off","literal","4b","4b-opposite","4b-neutral")}
    by_id = {r["id"]:r for r in rows if r["arm"] == "4b"}
    for row in rows:
        opposite = expected[row["id"]]["opposite"]
        row["opposite_clues_equal"] = (row["clues"] == by_id[opposite]["clues"]
                                        if row["arm"] == "4b" and opposite in by_id else None)
    publish(args.output, {"schema":"airk.private.cover-rank-graded/1", "missing_primary":availability, "gold_sha256":digest(args.gold.read_bytes()),
                          "results_sha256":digest(args.results.read_bytes()), "rows":rows}, True)


def offline(args):
    design = json.loads(args.gold.read_bytes())
    stimuli = json.loads(args.score.read_bytes())
    scored = json.loads(args.results.read_bytes())
    require(scored["schema"] == "airk.private.cover-rank-prompt-comparison/1"
            and scored["inputs_sha256"] == digest(args.score.read_bytes()), "unbound scorer receipt")
    by_case = {v["case"]:v for v in scored["rows"]}
    cases = {v["id"]:v for v in stimuli["cases"]}
    require(len(by_case) == len(scored["rows"]) == len(cases) and set(by_case) == set(cases),
            "scorer failed full frozen case census")
    report = []
    for gold in design["cases"]:
        cid = gold["id"]
        case, actual = cases[cid], by_case[cid]
        roster = case["candidates"]
        ids = [c["id"] for c in roster]
        passages = [c["passage_sha256"] for c in roster]
        require(actual["off_order"] == ids and actual["candidate_passage_sha256"] == passages, "changed passages")
        inputs = {"frozen_order": (None, None), "full": (cid, "full"), "neutral": (cid, "neutral")}
        if gold["opposite"]:
            inputs["opposite"] = (gold["opposite"], "full")
        for arm, (source_case, key) in inputs.items():
            if source_case is None:
                values = list(range(len(ids), 0, -1))
                selected = ids[0]
                elapsed = None
                query = None
            else:
                sibling = by_case[source_case]
                require(sibling["off_order"] == ids and sibling["candidate_passage_sha256"] == passages,
                        "ablation uses different candidates")
                score = sibling["arms"][key]
                query = stimuli["neutral_prompt"] if key == "neutral" else cases[source_case]["prompt"]
                require(digest(query.encode()) == score["prompt_sha256"], "unexpected scoring input")
                values = score["scores"]
                require(len(values) == len(ids) and all(math.isfinite(v) for v in values), "invalid probabilities")
                expected_order = sorted(ids,key=lambda i:-values[ids.index(i)])
                require(expected_order == score["order"], "unverified score ordering")
                selected = score["order"][0]
                elapsed = score["elapsed_seconds"]
            top = tied_top(dict(zip(ids, values)))
            credit = sum(i in gold["acceptable_methods"] for i in top)/len(top)
            by_id = {c["id"]:c for c in roster}
            file_credit = sum(by_id[i]["path"] in gold["acceptable_paths"] for i in top)/len(top)
            report.append({"case":cid,"arm":arm,"source_case":source_case,"query":query,"selected":selected,
                           "selected_path":by_id[selected]["path"],"selected_method":by_id[selected]["test"],
                           "scores":dict(zip(ids, values)) if source_case else None, "tied_top":top,
                           "top_method_credit":credit,"top_file_credit":file_credit,
                           "offline_score_seconds":elapsed,"live_bounded_clues":None,"hook_wait_ms":None,
                           "injected_bytes":None,"actor_actions":None})
    primary = design["analysis"]["primary"]
    totals = {}
    for arm in ("frozen_order","full","neutral","opposite"):
        subset = [r for r in report if r["case"] in primary and r["arm"] == arm]
        require(len(subset) == len(primary),"incomplete primary grade")
        totals[arm] = {"n":len(subset),"methods":sum(r["top_method_credit"] for r in subset),
                       "files":sum(r["top_file_credit"] for r in subset),
                       "ties":sum(len(r["tied_top"]) > 1 for r in subset)}
    require(not args.output.exists(),"grade already exists")
    publish(args.output, {"schema":"airk.private.cover-rank-offline-grade/1","model":scored["model"],
                          "instance":scored["instance"],"raw_scores_sha256":digest(args.results.read_bytes()),
                          "gold_sha256":digest(args.gold.read_bytes()),"stimuli_sha256":digest(args.score.read_bytes()),
                          "primary":totals,"rows":report,"scope":"Full-prompt frozen-passage scoring. "
                          "No live retrieval order, clue extraction, native hook latency or actor outcome was observed."},True)
    print(json.dumps(totals))


def actor_observation(args):
    design = json.loads(args.gold.read_bytes())
    case = next(r for r in design["cases"] if r["id"] == args.case)
    stimulus = next(r for r in json.loads(args.score.read_bytes())["cases"] if r["id"] == args.case)
    session = json.loads((args.session / "session.json").read_bytes())
    stream_path = args.session / "stream.jsonl"
    events = [json.loads(line) for line in stream_path.read_bytes().splitlines() if line]
    calls, completions = [], {}
    source = stimulus["source_path"]
    initial = stimulus["initial_read"]
    for n, event in enumerate(events, 1):
        message = event.get("message", {})
        for block in message.get("content", []):
            if not isinstance(block,dict):
                continue
            if block.get("type") == "tool_use":
                data = block["input"]
                path = str(data.get("file_path",data.get("path",""))).replace("\\","/")
                calls.append({"line":n,"message":message.get("id"),"tool":block["name"],"id":block["id"],
                              "path":path,"offset":data.get("offset"),"limit":data.get("limit")})
            if block.get("type") == "tool_result":
                completions[block["tool_use_id"]] = (n,not block.get("is_error",False))
    anchor = next((c for c in calls if c["tool"] == "Read" and
                   (c["path"] == source or c["path"].endswith("/"+source))
                   and c["offset"] == initial["offset"] and c["limit"] == initial["limit"]
                   and completions.get(c["id"], (0, False))[1]), None)
    boundary = completions[anchor["id"]][0] if anchor else None
    # Concurrent calls issued in the anchor's assistant message were already decided.
    later = [c for c in calls if anchor and c["line"] > boundary
             and (not anchor["message"] or c["message"] != anchor["message"])]
    reads = [c for c in later if c["tool"] == "Read" and completions.get(c["id"], (0,False))[1]]
    def relevant(call):
        return any(call["path"] == path or call["path"].endswith("/"+path) for path in case["acceptable_paths"])
    answer = (args.session / "answer.md").read_bytes()
    facts = {k:session.get(k) for k in ("completed","model","tool_uses","tool_use_total","round_trips","tokens","cost_usd",
                                         "elapsed_ms","model_ms","wall_seconds","verification")}
    metrics = {"schema":"airk.private.cover-rank-actor-observation/1", "case":args.case, "anchor":anchor,
               "anchor_result_line":boundary, "decisions_before_anchor_result":[c for c in calls if boundary and c["line"] <= boundary],
               "post_anchor_actions":later, "first_successful_read":reads[0] if reads else None,
               "first_read_relevant":relevant(reads[0]) if reads else None,
               "first_relevant_read_number":next((i for i,c in enumerate(reads,1) if relevant(c)), None),
               "source_session_sha256":digest((args.session/"session.json").read_bytes()), "stream_sha256":digest(stream_path.read_bytes()),
               "answer_sha256":digest(answer), "metrics":facts, "correctness":"requires independent blind grade or retained coding verifier"}
    require(not args.packet.exists() and not args.output.exists(), "actor evidence destination exists")
    publish(args.packet, {"schema":"airk.private.cover-rank-blind-answer/1","case":args.case,
                          "prompt":stimulus["prompt"],"answer":answer.decode("utf-8-sig"),
                          "criteria":case["answer_criteria"],"proof":case["proof"]},True)
    publish(args.output, metrics,True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    subs = p.add_subparsers(dest="mode", required=True)
    for action, arguments in (("freeze", ("plan","score","actor","gold")), ("grade", ("gold","score","results","output")), ("offline", ("gold","score","results","output"))):
        sub = subs.add_parser(action)
        for argument in arguments:
            sub.add_argument("--"+argument, type=Path, required=True)
    actor = subs.add_parser("actor")
    actor.add_argument("--case",required=True)
    for argument in ("gold","score","session","packet","output"):
        actor.add_argument("--"+argument,type=Path,required=True)
    args = p.parse_args()
    {"freeze":freeze, "grade":grade, "offline":offline, "actor":actor_observation}[args.mode](args)
