# SPDX-License-Identifier: Apache-2.0
"""Prepare, capture, score and qualify the two actual actor scopes for the frozen 4B trial."""
import argparse
from pathlib import Path
import os
import uuid

from heron_4b_broker import ARMS, MODEL_SHA, broker, matchable, scoring
from heron_g1_hook_replay import hook, load, require, sha, trace, tree_hash
from heron_4b_publication import bind_publication, bind_settled_publication
from study_series import guard_receipt, prepare_indexed, publish

PROMPTS = "d030fe9e2fb50980f162b823bfe57b647215bb70c545a398b2f7a16aedcbde6b"
STIMULI = "60c59b0fb16230fb497ad3aeab3bbeceb72225404dbeb1e90433956b531ecc86"


def checked(path):
    guard_receipt(path, after=True)
    return load(path)


def file_hash(path):
    return sha(path.read_bytes())


def native(args):
    ready = checked(args.fixture / "ready.json")
    seal = args.fixture.parent / "native-receipt.json"
    require(checked(seal)["pid"] == ready["pid"] and os.path.isfile(args.airkctl), "stale host")
    guard_receipt(args.airkctl, after=True)
    binary = file_hash(args.airkctl)
    require(binary == load(seal)["bins"]["airkctl.exe"].lower(), "unsealed native client")
    shared = None
    for arm in ARMS:
        p = ready["profiles"][arm]
        require(p["profile"] == arm and p["prompt_ranking"] == "literal" and p["covering_on_read"] is True
                and p["covering_enabled"] is True and p["related_enabled"] is False and p["prompt_use_names"] is False
                and p["map_enabled"] is False and p["trace_level"] == "summary", "unexpected trial profile")
        common = {k: v for k, v in p.items() if k not in ("profile", "settings_digest")}
        require(shared is None or common == shared, "differing trial settings")
        shared = common
    return ready, file_hash(seal), binary


def prepare(args):
    ready, seal, binary = native(args)
    roster = checked(args.freeze / "actor" / "prompts.json")
    stimuli = checked(args.freeze / "scorer" / "score-inputs.json")
    require(file_hash(args.freeze / "actor" / "prompts.json") == PROMPTS
            and file_hash(args.freeze / "scorer" / "score-inputs.json") == STIMULI, "blinded input freeze changed")
    case, = (c for c in roster["cases"] if c["id"] == "a17")
    proof, = (c for c in stimuli["cases"] if c["id"] == "a17")
    require(all(case[k] == proof[k] for k in ("prompt", "source_path", "initial_read")), "frozen case mismatch")
    task = checked(args.task)
    require(task["id"] == "servicewire-rank-a17" and args.repeat == 1,
            "the authorized study is the first matched a17 pair")
    home = args.snapshots / task["id"]
    solver = checked(home / "solver.json")
    record = checked(home / "prepared.json")
    intent = case["prompt"]
    require(intent in solver["instruction"] and solver["instruction"] == task["instruction"]
            and record["task_sha256"] == file_hash(args.task), "actor prompt differs from frozen task")
    prompt = solver["instruction"]
    argv = record["runner_arguments"]
    for pos, arg in enumerate(argv):
        if arg == "--guidance-file":
            p = Path(argv[pos + 1])
            require(p.resolve(strict=True).parent == home.resolve(strict=True), "foreign guidance file")
            prompt = "\n".join(["<system-reminder>", f"Contents of {p.name} (project instructions, checked into the codebase):",
                                "", p.read_text(encoding="utf-8-sig").rstrip(), "</system-reminder>", "", prompt])
    target = case["source_path"]
    target_hash = file_hash(home / "tree" / target)
    require(target_hash == proof["source_sha256"], "frozen target changed")
    candidates = {r["id"]: r for r in proof["candidates"]}
    require(len(candidates) == len(proof["candidates"]) >= 2 and all(file_hash(home / "tree" / r["path"]) == r["source_sha256"]
            for r in candidates.values()), "independent candidate witness changed")
    start, count = (case["initial_read"][k] for k in ("offset", "limit"))
    lines = (home / "tree" / target).read_text(encoding="utf-8-sig").splitlines()
    returned = [n for n in range(start, start + count) if lines[n - 1].strip()]
    tree = tree_hash(home / "tree")
    args.heron_fixture = args.fixture
    guard_receipt(args.series)
    if not args.series.exists():
        args.series.mkdir()
    guard_receipt(args.series, after=True)
    require(not (args.series / "stop-after-pair").exists(), "series closed to further actor preparation")
    prepared, serving = {}, {}
    for arm in ARMS:
        name = f"{task['id']}.{arm}.r{args.repeat}"
        out = args.series / name
        require(not (out / "stream.jsonl").exists(), "paid call already admitted for requested scope")
        pub = prepare_indexed(args, home, out, name, arm)
        require(pub["profile"] == arm and pub["settings_digest"] == ready["profiles"][arm]["settings_digest"]
                and tree_hash(out / "work") == tree, "actor publication or starting bytes changed")
        prepared[arm] = pub
        serving[arm] = bind_publication(args.airkctl, ready["control"], pub, name, target, target_hash)
    return {"schema": "airk.private.heron-4b-admission/1", "case_id": "a17", "task_id": task["id"],
            "task_sha256": file_hash(args.task), "solver_sha256": file_hash(home / "solver.json"), "tree_sha256": tree,
            "native_seal_sha256": seal, "binary_sha256": binary, "fixture": str(args.fixture),
            "prepared": prepared, "serving": serving, "intent": intent, "actor_stdin": prompt, "target": target, "target_hash": target_hash,
            "offset": start, "limit": count, "returned": returned, "witnesses": candidates,
            "prompt_roster_sha256": PROMPTS, "blinded_stimuli_sha256": STIMULI}


def replay(args, ready, admission, arm, *, ambiguity=False, allow_no_clues=False):
    session = str(uuid.uuid4())
    pub = admission["prepared"][arm]
    root = Path(pub["root"])
    target = root / admission["target"]
    require(tree_hash(root) == admission["tree_sha256"], "live actor starting tree changed")
    lines = target.read_text(encoding="utf-8-sig").splitlines()
    start, count = admission["offset"], admission["limit"]
    read = {"file_path": str(target), "offset": start, "limit": count}
    metadata = {"tool_use_id": session + "-read", "tool_name": "Read", "tool_input": read}
    envelopes = [
        ("session_start", {"hook_event_name": "SessionStart", "source": "startup"}),
        ("user_prompt_submit", {"hook_event_name": "UserPromptSubmit", "prompt": admission["actor_stdin"]}),
        ("pre_tool_use", {"hook_event_name": "PreToolUse", **metadata}),
        ("post_tool_use", {"hook_event_name": "PostToolUse", **metadata, "tool_response": {"type": "text", "file": {
            "filePath": str(target), "startLine": start, "numLines": count, "totalLines": len(lines),
            "content": "\n".join(lines[start - 1:start - 1 + count])}}}),
    ]
    outputs = [hook(args, ready["control"], arm, dict(e, session_id=session, cwd=str(root))) for _, e in envelopes]
    events = trace(ready["control"], session, pub["settings_digest"], [(e, out["bytes"]) for (e, _), out in zip(envelopes, outputs)])
    require(all(r["profile"] == arm for r in events) and not any(o["bytes"] for o in outputs[:-1]),
            "unexpected startup, prompt, pre-read addition or other treatment")
    audits = events[-1]["ranking"]
    audit, = (a for a in audits if a["mode"] == arm or
              (allow_no_clues and a["mode"] == a["source"] == "literal"
               and a["reason"] == "no_clues" and a["model"] is None))
    require(audit["selected"] and audit["selected"] == audit["ordered"][0], "selected native representative missing")
    witness = admission["witnesses"][audit["selected"]]
    text = outputs[-1]["addition"]
    expected = f"- {witness['path']}:{witness['line']}: {witness['test']} uses {witness['symbol']}"
    expected_lines = [f"Representative test for {admission['target']} (AIRK index):", expected]
    second = audit.get("selected_second")
    followup = None
    if ambiguity:
        if second:
            require(second != audit["selected"], "duplicate second selection")
            w = admission["witnesses"][second]
            expected_lines.append(f"- {w['path']}:{w['line']}: {w['test']} uses {w['symbol']}")
        subsequent = []
        for kind, envelope in envelopes[-2:]:
            repeat = dict(envelope, session_id=session, cwd=str(root), tool_use_id=session + "-repeat-read")
            subsequent.append(hook(args, ready["control"], arm, repeat))
        repeat_trace = trace(ready["control"], session, pub["settings_digest"],
                             [(e, out["bytes"]) for (e, _), out in zip(envelopes, outputs)]
                             + [(e, out["bytes"]) for (e, _), out in zip(envelopes[-2:], subsequent)])
        require(not any(out["bytes"] for out in subsequent), "repeat delivered a previously supplied relationship")
        followup = {"outputs": subsequent, "trace": repeat_trace[-2:]}
    require(text.splitlines() == expected_lines and (ambiguity or not second),
            "rendered text disagrees with independently verified source witnesses")
    return {**audit, "repeat_read": followup, "session": session, "settings_digest": pub["settings_digest"], "target": admission["target"],
            "addition": text, "addition_sha256": sha(text.encode()), "bytes": len(text.encode()),
            "trace": events, "outputs": outputs}


def run(args):
    args.fixture = args.fixture.resolve(strict=True)
    folder = args.output.resolve()
    if args.action == "prepare":
        require(not folder.exists(), "choose a fresh private 4B comparison directory")
        guard_receipt(folder)
        folder.mkdir()
        guard_receipt(folder, after=True)
        publish(folder / "admission.json", prepare(args), True)
        return
    admission_path = folder / "admission.json"
    admission = checked(admission_path)
    ready, seal, binary = native(args)
    require(seal == admission["native_seal_sha256"] and binary == admission["binary_sha256"]
            and str(args.fixture) == admission["fixture"], "private native seal changed")
    capture_path, score_path = folder / "capture.json", folder / "scores.json"
    settled_path = folder / "serving.json"
    if args.action == "settle" or (args.action == "capture" and not settled_path.exists()):
        require(not capture_path.exists() and not score_path.exists(), "cannot rebind after successful capture or scoring")
        scopes = {arm: bind_settled_publication(args.airkctl, ready["control"], pub,
                  Path(pub["root"]).parent.name, admission["target"], admission["target_hash"])
                  for arm, pub in admission["prepared"].items()}
        refusal = None
        if getattr(args, "failed_capture", None):
            import ast
            failed = args.failed_capture.resolve(strict=True)
            require(failed == (args.fixture.parent / "capture.stderr.txt").resolve(strict=True), "foreign prior capture log")
            guard_receipt(failed, after=True)
            msg = failed.read_text(encoding="utf-8-sig").split("authenticated scope mismatches: ")[-1].strip()
            rows = ast.literal_eval(msg)
            require(len(rows) == 2 and {row["arm"] for row in rows} == set(ARMS)
                    and all(row["mismatches"] == {"publication": {"observed": scopes[row["arm"]]["publication"],
                            "expected": admission["serving"][row["arm"]]["publication"]}}
                            and scopes[row["arm"]]["publication"] != admission["serving"][row["arm"]]["publication"] for row in rows),
                    "prior refusal is not a pure registration-to-settled-publication change")
            refusal = {"path": str(failed), "sha256": file_hash(failed)}
        publish(settled_path, {"admission_sha256": file_hash(admission_path), "serving": scopes, "prior_refusal": refusal}, True)
        if args.action == "settle":
            return
    settled = checked(settled_path)
    require(settled["admission_sha256"] == file_hash(admission_path), "serving scopes belong to a different admission")
    admission["serving"] = settled["serving"]
    if args.action == "score" and not capture_path.exists():
        prior = settled.get("prior_refusal")
        require(prior and file_hash(Path(prior["path"])) == prior["sha256"], "cannot score without a verified current capture")
        run(argparse.Namespace(**{**vars(args), "action": "capture"}))
    if args.action == "capture":
        with broker({**admission, "prepared": admission["serving"]}) as cache:
            arms = {arm: replay(args, ready, admission, arm) for arm in ARMS}
            requests = {r["arm"]: r for r in cache.observed(2)}
        require(set(requests) == set(ARMS), "missing capture arm")
        base = requests[ARMS[0]]["input"]
        require(matchable(base) == matchable(requests[ARMS[1]]["input"])
                and set(r["id"] for r in base["candidates"]) == set(admission["witnesses"])
                and all(r["test_hash"] == admission["witnesses"][r["id"]]["source_sha256"] for r in base["candidates"]),
                "live candidate proof or clues differ from independent frozen inputs")
        for arm in ARMS:
            require(arms[arm]["binding"] == requests[arm]["binding"] and requests[arm]["input"]["index"]
                    and arms[arm]["source"] == "literal" and requests[arm]["input"]["session"]["session"] == arms[arm]["session"],
                    "capture request did not originate from this completed native event")
        publish(capture_path, {"requests": requests, "arms": arms, "admission_sha256": file_hash(admission_path),
                               "serving_sha256": file_hash(settled_path)}, True)
        return
    capture = checked(capture_path)
    require(capture["admission_sha256"] == file_hash(admission_path) and capture["serving_sha256"] == file_hash(settled_path),
            "capture belongs to another admission or serving epoch")
    if args.action == "score":
        require(not score_path.exists(), "score receipt already exists")
        result = scoring(capture["requests"][ARMS[0]], args.scorer)
        result.update(capture_sha256=file_hash(capture_path), admission_sha256=file_hash(admission_path))
        publish(score_path, result, True)
        return
    result = checked(score_path)
    require(result["capture_sha256"] == file_hash(capture_path) and result["admission_sha256"] == file_hash(admission_path)
            and result["evidence"] == matchable(capture["requests"][ARMS[0]]["input"]), "scored capture drifted")
    scopes = admission["serving"]
    require(all(p["index"] == capture["requests"][arm]["input"]["index"]
                and p["publication"] == capture["requests"][arm]["input"]["publication"] for arm, p in scopes.items()),
            "captured native index or serving generation differs from scoped readiness")
    with broker({**admission, "prepared": scopes}, result, file_hash(score_path)) as cache:
        if args.action == "ambiguity":
            from heron_second_hint import assess_ambiguity
            require(cache.second_hint, "ambiguity comparison requires AIRK_STUDY_4B_SECOND_HINT=1")
            proof = checked(folder / "proof.json")
            require(proof["qualified"] is True and proof["score_receipt_sha256"] == file_hash(score_path)
                    and proof["admission_sha256"] == file_hash(admission_path), "baseline proof changed")
            observed = replay(args, ready, admission, "study-4b", ambiguity=True)
            req = next(r for r in cache.requests if r["binding"] == observed["binding"])
            require(req["input"]["session"]["session"] == observed["session"]
                    and matchable(req["input"]) == result["evidence"] and observed["model"]["receipt_sha256"] == file_hash(score_path),
                    "unbound second-hint delivery")
            check = assess_ambiguity(proof["arms"]["study-4b"], observed, result, admission["witnesses"])
            publish(folder / "ambiguity.json", {"case_id": "a17", "proof_sha256": file_hash(folder / "proof.json"),
                    "score_receipt_sha256": file_hash(score_path), "observation": observed, "assessment": check}, True)
            return
        require(not cache.second_hint, "baseline and paid broker must omit the opt-in second-hint capability")
        if args.action == "serve":
            proof = checked(folder / "proof.json")
            require(proof["qualified"] is True and proof["score_receipt_sha256"] == file_hash(score_path)
                    and proof["admission_sha256"] == file_hash(admission_path), "no matching positive deterministic proof")
            import threading
            threading.Event().wait()
            return
        arms = {arm: replay(args, ready, admission, arm) for arm in ARMS}
        require({r["arm"] for r in cache.observed(2)} == set(ARMS),
                "missing native qualification request")
        for r in cache.requests:
            a = arms[r["arm"]]
            require(a["binding"] == r["binding"] and a["session"] == r["input"]["session"]["session"]
                    and matchable(r["input"]) == result["evidence"] and r["input"]["index"] == scopes[r["arm"]]["index"],
                    "qualified response disagrees with current native source")
            a["clues"] = r["input"]["clues"]
    control, scored = (arms[k] for k in ARMS)
    require(control["source"] == "literal" and control["reason"] == "study_control" and control["model"] is None
            and scored["source"] == "study-4b" and scored["reason"] == "applied" and scored["ordered"] == result["ordered"]
            and scored["model"]["model_sha256"] == MODEL_SHA and scored["model"]["receipt_sha256"] == file_hash(score_path)
            and scored["model"]["binding"] == scored["binding"]
            and scored["candidates"] == control["candidates"] == result["original"], "4B positive or control failed")
    proof = {k: admission[k] for k in ("case_id", "task_id", "task_sha256", "solver_sha256", "tree_sha256",
                                        "native_seal_sha256", "binary_sha256", "fixture", "prepared", "serving")}
    publish(folder / "proof.json", {**proof, "schema": "airk.private.heron-4b-proof/1", "qualified": True,
            "score_receipt_sha256": file_hash(score_path), "admission_sha256": file_hash(admission_path),
            "serving_sha256": file_hash(settled_path), "model_sha256": MODEL_SHA, "arms": arms}, True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["prepare", "settle", "capture", "score", "qualify", "ambiguity", "serve"])
    parser.add_argument("--repeat", type=int, default=1)
    parser.add_argument("--failed-capture", type=Path, help="previous pure publication-mismatch rejection in this fixture")
    for opt in ("fixture", "airkctl", "output", "series", "snapshots", "task", "freeze", "scorer"):
        parser.add_argument("--" + opt, type=Path, required=opt in ("fixture", "airkctl", "output"))
    args = parser.parse_args()
    extra = {"prepare": ("series", "task", "snapshots", "freeze"), "score": ("scorer",)}.get(args.action, ())
    for opt in extra:
        if getattr(args, opt) is None:
            parser.error(f"{args.action} requires --{opt}")
    run(args)
