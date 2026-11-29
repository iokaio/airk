# SPDX-License-Identifier: Apache-2.0
"""Replay four frozen ServiceWire prompts through the native literal hook and score its exact inputs locally."""
import argparse
from pathlib import Path
import re

from heron_4b_broker import ARMS, broker, matchable, scoring
from heron_4b_publication import bind_publication, bind_settled_publication
from heron_4b_trial import PROMPTS, STIMULI, checked, file_hash, native, replay
from heron_g1_hook_replay import require, tree_hash
from heron_ranking import candidate_id
from study_series import prepare_indexed, publish

CASES = ("a17", "b42", "c08", "d63")
ARM = ARMS[0]


def pins(args):
    roster = args.freeze / "actor" / "prompts.json"
    stimuli = args.freeze / "scorer" / "score-inputs.json"
    require(file_hash(roster) == PROMPTS and file_hash(stimuli) == STIMULI, "frozen source changed")
    actors = {row["id"]: row for row in checked(roster)["cases"]}
    proof = {row["id"]: row for row in checked(stimuli)["cases"]}
    for key in CASES:
        require(all(actors[key][k] == proof[key][k] for k in ("source_path", "initial_read", "prompt")),
                "independent frozen read or prompt differs")
    return actors, proof


def prepare(args):
    actors, proofs = pins(args)
    ready, seal, binary = native(args)
    task = "servicewire-rank-a17"
    snapshot = args.heron / "inputs-4b-r1" / "snapshots" / task
    tree = tree_hash(snapshot / "tree")
    root = args.output
    require(not (root / "admission.json").exists(), "admission already sealed")
    pub = prepare_indexed(args, snapshot, root, root.name, ARM)
    require(tree_hash(Path(pub["root"])) == tree, "separate model-free working tree changed")
    first = proofs[CASES[0]]
    serving = bind_publication(args.airkctl, ready["control"], pub, root.name, first["source_path"], first["source_sha256"])
    publish(root / "current-publication.json", serving, True)
    cases = {}
    for key in CASES:
        case, proof = actors[key], proofs[key]
        target = case["source_path"]
        work = Path(pub["root"])
        source = work / target
        require(file_hash(source) == proof["source_sha256"], "source digest changed")
        witnesses = {w["id"]: w for w in proof["candidates"]}
        require(len(witnesses) == len(proof["candidates"]) == 6
                and all(file_hash(work / w["path"]) == w["source_sha256"] for w in witnesses.values()),
                "indexed witness set or source bytes changed")
        lines = source.read_text(encoding="utf-8-sig").splitlines()
        start, count = (case["initial_read"][k] for k in ("offset", "limit"))
        actual = {candidate_id(target, link["path"], ref["test"]) for link in serving["publication_observation"]["links"]
                  for ref in link["references"] if start <= ref["source_end"] and ref["source_start"] < start + count}
        require(actual == set(witnesses), f"{key}: canonical native proof differs from six frozen candidates: {sorted(actual)}")
        cases[key] = {"target": target, "target_hash": proof["source_sha256"], "actor_stdin": case["prompt"],
                      "witnesses": witnesses, "offset": start, "limit": count, "tree_sha256": tree,
                      "returned": [n for n in range(start, start + count) if lines[n-1].strip()],
                      "prepared": {ARM: serving}, "registration": pub}
    publish(root / "admission.json", {"schema": "airk.private.four-case-control/1", "native_seal": seal,
                                      "binary": binary, "cases": cases}, True)


def capture_scope(args, ready, admission, admission_path):
    path = args.output / "capture-publication.json"
    if not path.exists():
        case = admission["cases"][CASES[0]]
        prior = case["prepared"][ARM]
        second = bind_settled_publication(args.airkctl, ready["control"], case["registration"],
                                          args.output.name, case["target"], case["target_hash"])
        require(second["publication_observation"]["links"] == prior["publication_observation"]["links"]
                and tree_hash(Path(second["root"])) == case["tree_sha256"],
                "capture scope is not stable or no longer has the admitted source evidence")
        publish(path, {"admission_sha256": file_hash(admission_path), "serving": second,
                       "prior_publication": prior["publication"]}, True)
    scope = checked(path)
    require(scope["admission_sha256"] == file_hash(admission_path), "foreign capture publication")
    return scope["serving"]


def capture(args):
    ready, seal, binary = native(args)
    admission_path = args.output / "admission.json"
    admission = checked(admission_path)
    require(admission["native_seal"] == seal and admission["binary"] == binary, "native seal changed")
    serving = capture_scope(args, ready, admission, admission_path)
    for key in CASES:
        dest = args.output / f"{key}-capture.json"
        if dest.exists():
            require(checked(dest)["admission_sha256"] == file_hash(admission_path), "foreign capture")
            continue
        case = {**admission["cases"][key], "prepared": {ARM: serving}}
        with broker(case) as cache:
            literal = replay(args, ready, case, ARM, allow_no_clues=True)
            if literal["reason"] == "no_clues":
                require(not cache.observed(0) and not cache.rejections and literal["model"] is None
                        and literal["ordered"] == literal["candidates"] and set(literal["candidates"]) == set(case["witnesses"]),
                        "invalid natural abstention")
                publish(dest, {"case": key, "admission_sha256": file_hash(admission_path), "request": None,
                               "literal": literal, "abstention": "no_clues"}, True)
                continue
            request, = cache.observed(1)
        data = request["input"]
        require(request["arm"] == ARM and request["binding"] == literal["binding"]
                and data["session"]["session"] == literal["session"] and literal["source"] == "literal"
                and literal["model"] is None and data["clues"] != case["actor_stdin"]
                and literal["candidates"] == [r["id"] for r in data["candidates"]]
                and set(literal["candidates"]) == set(case["witnesses"])
                and all(r["test_hash"] == case["witnesses"][r["id"]]["source_sha256"] for r in data["candidates"]),
                "control lacks an authentic source-matched native clue/candidate receipt")
        publish(dest, {"case": key, "admission_sha256": file_hash(admission_path), "request": request,
                       "literal": literal}, True)


def score(args):
    admission_path = args.output / "admission.json"
    admission = checked(admission_path)
    results = []
    for key in CASES:
        captured = args.output / f"{key}-capture.json"
        item = checked(captured)
        require(item["case"] == key and item["admission_sha256"] == file_hash(admission_path), "capture changed")
        dest = args.output / f"{key}-scores.json"
        if item.get("abstention") == "no_clues":
            require(item["request"] is None and item["literal"]["reason"] == "no_clues" and not dest.exists(),
                    "abstention has a model input or score")
            results.append({"case": key, "abstention": "no_clues", "native_clues": None,
                            "candidates": item["literal"]["candidates"], "literal_order": item["literal"]["ordered"],
                            "model_order": None, "score_sha256": None, "capture_sha256": file_hash(captured)})
            continue
        if not dest.exists():
            result = scoring(item["request"], args.scorer)
            publish(dest, {**result, "capture_sha256": file_hash(captured)}, True)
        scored = checked(dest)
        require(scored["capture_sha256"] == file_hash(captured)
                and scored["original"] == item["literal"]["candidates"]
                and scored["query"] == item["request"]["input"]["clues"]
                and scored["query"] != admission["cases"][key]["actor_stdin"]
                and len(scored["ordered"]) == len(set(scored["ordered"])) == 6,
                "scoring input differed from the model-free native hook")
        results.append({"case": key, "native_clues": scored["query"], "candidates": scored["original"],
                        "literal_order": item["literal"]["ordered"], "model_order": scored["ordered"],
                        "model_sha256": scored["model_sha256"], "scoring_us": scored["scoring_us"],
                        "capture_sha256": file_hash(captured), "score_sha256": file_hash(dest)})
    publish(args.output / "comparison.json", {"schema": "airk.private.four-case-orders/1",
            "native_seal": admission["native_seal"], "rows": results}, True)


def model_replay(args):
    """Reuse the four already sealed model scores; the broker makes no inference calls."""
    import os
    from heron_second_hint import assess_ambiguity

    optional = args.action == "ambiguity"
    require((os.environ.get("AIRK_STUDY_4B_SECOND_HINT") == "1") == optional,
            "broker switch differs from requested condition")
    ready, seal, binary = native(args)
    admission = checked(args.output / "admission.json")
    comparison_path = args.output / "comparison.json"
    if not comparison_path.exists() and not optional:
        # A credentialed coordinator may have consumed the earlier capture action before the index settled.
        # Capture against the signed complete generation, then let the exclusive scorer publish its own receipt.
        import time
        capture(args)
        deadline = time.monotonic() + 900
        while not comparison_path.exists():
            require(time.monotonic() < deadline, "exclusive scorer did not seal four-case comparison in time")
            time.sleep(0.25)
    comparison = checked(comparison_path)
    require(seal == admission["native_seal"] == comparison["native_seal"] and binary == admission["binary"],
            "current native host differs from scored input")
    scored_arm = ARMS[1]
    results = []
    for row in comparison["rows"]:
        key = row["case"]
        score_path = args.output / f"{key}-scores.json"
        capture_path = args.output / f"{key}-capture.json"
        abstained = row.get("abstention") == "no_clues"
        require((not score_path.exists() if abstained else file_hash(score_path) == row["score_sha256"])
                and file_hash(capture_path) == row["capture_sha256"],
                "four-case frozen score or capture changed")
        path = args.output / f"{key}-{args.action}.json"
        if path.exists():
            saved = checked(path)
            require(saved["case"] == key and saved["score_sha256"] == row["score_sha256"]
                    and saved["comparison_sha256"] == file_hash(comparison_path)
                    and (not optional or saved["baseline_sha256"] == file_hash(args.output / f"{key}-baseline.json")),
                    "earlier case receipt differs from current comparison")
            results.append(summary(key, path, saved))
            continue
        captured_case = checked(capture_path)
        scored = None if abstained else checked(score_path)
        case = dict(admission["cases"][key])
        frozen_scope = checked(args.output / "capture-publication.json")
        require(frozen_scope["admission_sha256"] == file_hash(args.output / "admission.json")
                and (abstained or (frozen_scope["serving"]["publication"] == captured_case["request"]["input"]["publication"]
                     and frozen_scope["serving"]["index"] == captured_case["request"]["input"]["index"])),
                "capture and scored scope disagree")
        serving = {**frozen_scope["serving"], "profile": scored_arm,
                   "settings_digest": ready["profiles"][scored_arm]["settings_digest"]}
        case["prepared"] = {scored_arm: serving}
        with broker(case, scored, row["score_sha256"]) as cache:
            actual = replay(args, ready, case, scored_arm, ambiguity=optional, allow_no_clues=abstained)
            if abstained:
                require(not cache.observed(0) and not cache.rejections and actual["reason"] == "no_clues"
                        and actual["model"] is None and actual["ordered"] == row["literal_order"]
                        and actual["addition"] == captured_case["literal"]["addition"], "native abstention changed")
            else:
                native_request, = [r for r in cache.requests if r["binding"] == actual["binding"]]
                require(actual["source"] == scored_arm and actual["reason"] == "applied"
                        and actual["model"]["receipt_sha256"] == row["score_sha256"] and actual["ordered"] == scored["ordered"]
                        and actual["candidates"] == scored["original"] and actual["model"]["binding"] == native_request["binding"]
                        and matchable(native_request["input"]) == scored["evidence"], "missing genuine scoped model delivery")
                actual["clues"] = native_request["input"]["clues"]
        receipt = {"case": key, "score_sha256": row["score_sha256"],
                   "comparison_sha256": file_hash(comparison_path), "observed": actual}
        if optional:
            default_path = args.output / f"{key}-baseline.json"
            default = checked(default_path)
            require(default["score_sha256"] == row["score_sha256"] and default["observed"]["session"] != actual["session"],
                    "default comparison missing or reused a session")
            if abstained:
                from heron_second_hint import CRITERION_SHA256
                require(default["observed"]["addition"] == actual["addition"] and not actual.get("selected_second")
                        and all(o["bytes"] == 0 for o in actual["repeat_read"]["outputs"]), "abstention added an extra hint")
                receipt["assessment"] = {"criterion_sha256": CRITERION_SHA256, "abstention": "no_clues",
                                         "reason": None, "first": actual["selected"], "second": None,
                                         "extra_bytes": 0, "repeat_bytes": 0}
            else:
                receipt["assessment"] = assess_ambiguity(default["observed"], actual, scored, case["witnesses"])
            receipt["baseline_sha256"] = file_hash(default_path)
        publish(path, receipt, True)
        results.append(summary(key, path, receipt))
    require([r["case"] for r in results] == list(CASES), "incorrect natural case denominator")
    publish(args.output / (args.action + ".json"), {"comparison_sha256": file_hash(comparison_path),
            "rows": results, "native_seal": seal}, True)


def complete_natural(args):
    """Finish the admitted natural sessions before a separate conditional Notebook diagnostic."""
    import os
    output = Path(args.natural).resolve(strict=True)
    heron = Path(args.heron).resolve(strict=True)
    require(output.parent == heron and output.name == "four-case-literal-r2", "unexpected admitted natural study root")
    require(os.environ.get("AIRK_STUDY_4B_SECOND_HINT") == "1", "conditional coordinator must request optional replay")
    work = argparse.Namespace(**{**vars(args), "output": output, "heron": heron,
                                  "fixture": Path(args.fixture).resolve(strict=True), "action": "ambiguity"})
    if not (output / "comparison.json").exists():
        switch = os.environ.pop("AIRK_STUDY_4B_SECOND_HINT")
        try:
            capture(work)
            score(work)
        finally:
            os.environ["AIRK_STUDY_4B_SECOND_HINT"] = switch
    run_model_conditions(work)


def run_model_conditions(args):
    # The credential belongs to the single private launcher. Each replay opens and closes its own broker.
    import os
    if args.action == "ambiguity" and not (args.output / "baseline.json").exists():
        require(os.environ.get("AIRK_STUDY_4B_SECOND_HINT") == "1", "missing optional condition switch")
        switch = os.environ.pop("AIRK_STUDY_4B_SECOND_HINT")
        try:
            model_replay(argparse.Namespace(**{**vars(args), "action": "baseline"}))
        finally:
            os.environ["AIRK_STUDY_4B_SECOND_HINT"] = switch
    model_replay(args)


def summary(key, path, receipt):
    observed = receipt["observed"]
    return {"case": key, "receipt_sha256": file_hash(path), "selected": observed["selected"],
            "selected_second": observed.get("selected_second"), "bytes": observed["bytes"],
            "assessment": receipt.get("assessment")}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("prepare", "capture", "score", "baseline", "ambiguity"))
    parser.add_argument("--heron", required=True, type=Path)
    parser.add_argument("--fixture", required=True, type=Path)
    parser.add_argument("--airkctl", required=True, type=Path)
    parser.add_argument("--scorer", type=Path)
    parser.add_argument("--run", default="r1", help="Fresh private run identifier, for example r2")
    args = parser.parse_args()
    args.heron = args.heron.resolve(strict=True)
    args.fixture = args.fixture.resolve(strict=True)
    if not re.fullmatch(r"r[1-9][0-9]*", args.run):
        parser.error("--run must be r followed by a positive integer")
    args.output = args.heron / f"four-case-literal-{args.run}"
    args.heron_fixture, args.series = args.fixture, args.heron
    args.freeze = args.heron / "ranking-4b-freeze-r1"
    if args.action == "score" and not args.scorer:
        parser.error("score requires --scorer")
    {"prepare": prepare, "capture": capture, "score": score,
     "baseline": run_model_conditions, "ambiguity": run_model_conditions}[args.action](args)


if __name__ == "__main__":
    main()
