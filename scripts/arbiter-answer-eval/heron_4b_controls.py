# SPDX-License-Identifier: Apache-2.0
"""Replay four frozen ServiceWire prompts through the native literal hook and score its exact inputs locally."""
import argparse
from pathlib import Path
import re

from heron_4b_broker import ARMS, broker, scoring
from heron_4b_trial import PROMPTS, STIMULI, checked, file_hash, native, replay
from heron_g1_hook_replay import require, tree_hash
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
    _, seal, binary = native(args)
    task = "servicewire-rank-a17"
    snapshot = args.heron / "inputs-4b-r1" / "snapshots" / task
    tree = tree_hash(snapshot / "tree")
    root = args.output
    require(not (root / "admission.json").exists(), "admission already sealed")
    pub = prepare_indexed(args, snapshot, root, root.name, ARM)
    require(tree_hash(Path(pub["root"])) == tree, "separate model-free working tree changed")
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
        cases[key] = {"target": target, "target_hash": proof["source_sha256"], "actor_stdin": case["prompt"],
                      "witnesses": witnesses, "offset": start, "limit": count, "tree_sha256": tree,
                      "returned": [n for n in range(start, start + count) if lines[n-1].strip()],
                      "prepared": {ARM: pub}}
    publish(root / "admission.json", {"schema": "airk.private.four-case-control/1", "native_seal": seal,
                                      "binary": binary, "cases": cases}, True)


def capture(args):
    ready, seal, binary = native(args)
    admission_path = args.output / "admission.json"
    admission = checked(admission_path)
    require(admission["native_seal"] == seal and admission["binary"] == binary, "native seal changed")
    for key in CASES:
        dest = args.output / f"{key}-capture.json"
        if dest.exists():
            require(checked(dest)["admission_sha256"] == file_hash(admission_path), "foreign capture")
            continue
        case = admission["cases"][key]
        with broker(case) as cache:
            literal = replay(args, ready, case, ARM)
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("prepare", "capture", "score"))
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
    {"prepare": prepare, "capture": capture, "score": score}[args.action](args)


if __name__ == "__main__":
    main()
