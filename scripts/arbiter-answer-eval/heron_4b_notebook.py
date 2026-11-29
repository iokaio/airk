# SPDX-License-Identifier: Apache-2.0
"""One preregistered, actor-free Notebook diagnostic after four natural no-trigger observations."""
import argparse
from pathlib import Path
import os

from heron_4b_broker import broker, matchable, scoring
from heron_4b_publication import bind_settled_publication
from heron_4b_trial import checked, file_hash, native, replay
from heron_g1_hook_replay import require, tree_hash
from heron_ranking import CASES, NOTEBOOK, PAGE, candidate_id
from heron_second_hint import CRITERION_SHA256, assess_ambiguity
from study_series import guard_receipt, prepare_indexed, publish

PROMPT = "KeepsBookmark succeeds, but after a restore the cursor forgets where it left off. Which regression should we inspect?"
TREE = "8755122a2096b026ebf5efce24b72800bb6c2d2e4d4e56497d029bd395e528bc"
ARM = "study-4b"


def four_no_triggers(summary, seal):
    rows = summary["rows"]
    require(summary["native_seal"] == seal and [r["case"] for r in rows] == ["a17", "b42", "c08", "d63"],
            "natural four-case cohort incomplete or on different candidate")
    for row in rows:
        a = row["assessment"]
        triggered = a["reason"] in ("exact_model_tie", "strict_top_two_reversal")
        require(a["criterion_sha256"] == CRITERION_SHA256 and (triggered or a["reason"] is None)
                and a["repeat_bytes"] == 0 and row["selected_second"] == a["second"]
                and (bool(a["second"]) == triggered) and (a["extra_bytes"] > 0 if triggered else a["extra_bytes"] == 0),
                "unqualified natural ambiguity result")
    return all(r["assessment"]["reason"] is None for r in rows)


def same_candidate(left, right):
    names = {"airk.exe", "airkctl.exe", "agent-hooks-test.exe", "airk-service-fixture.exe"}
    require(names.issubset(left["bins"]) and left["bins"] == right["bins"]
            and all(left.get(k) is not None and left[k] == right.get(k) for k in
                    ("cargo_lock_sha256", "admin_assets_sha256", "features", "ort_inputs", "model")),
            "cross-process synthetic comparison requires identical sealed native images, assets and model setup")


def main(args):
    ready, seal, binary = native(args)
    natural_seal = seal
    if args.natural_fixture:
        previous = args.natural_fixture.resolve(strict=True)
        require(previous != args.fixture.resolve(strict=True) and (args.natural / "ambiguity.json").is_file(),
                "cross-process recovery requires a completed natural cohort on a distinct fixture")
        old_path, new_path = previous.parent / "native-receipt.json", args.fixture.parent / "native-receipt.json"
        old, new = checked(old_path), checked(new_path)
        require(checked(previous / "ready.json")["pid"] == old["pid"], "natural coordinator seal differs")
        same_candidate(old, new)
        natural_seal = file_hash(old_path)
    summary_path = args.natural / "ambiguity.json"
    if not summary_path.exists():
        from heron_4b_controls import complete_natural
        require(os.environ.get("AIRK_STUDY_4B_SECOND_HINT") != "1", "start conditional coordinator with default switch")
        args.heron = args.natural.resolve(strict=True).parent
        previous = os.environ.get("AIRK_STUDY_4B_SECOND_HINT")
        os.environ["AIRK_STUDY_4B_SECOND_HINT"] = "1"
        try:
            complete_natural(args)
        finally:
            if previous is None:
                os.environ.pop("AIRK_STUDY_4B_SECOND_HINT", None)
            else:
                os.environ["AIRK_STUDY_4B_SECOND_HINT"] = previous
    summary = checked(summary_path)
    comparison_path = args.natural / "comparison.json"
    require(summary["comparison_sha256"] == file_hash(comparison_path), "natural comparison digest changed")
    comparisons = {r["case"]: r for r in checked(comparison_path)["rows"]}
    for row in summary["rows"]:
        require(row["case"] in ("a17", "b42", "c08", "d63"), "unexpected natural case")
        p = args.natural / (row["case"] + "-ambiguity.json")
        observed = checked(p)
        baseline_path = args.natural / (row["case"] + "-baseline.json")
        require(file_hash(p) == row["receipt_sha256"] and observed["assessment"] == row["assessment"]
                and observed["baseline_sha256"] == file_hash(baseline_path), "unbound natural native observation")
        actual = observed["observed"]
        if row["assessment"].get("abstention") == "no_clues":
            c = comparisons[row["case"]]
            captured = checked(args.natural / (row["case"] + "-capture.json"))
            require(c.get("abstention") == actual["reason"] == "no_clues" and actual["source"] == "literal"
                    and actual["model"] is None and captured.get("request") is None
                    and c["score_sha256"] is None and c["native_clues"] is None and c["model_order"] is None
                    and len(actual["candidates"]) == 6 and actual["ordered"] == c["literal_order"]
                    and not (args.natural / (row["case"] + "-scores.json")).exists(),
                    "empty-clue control carries model scores or an unbound decision")
        else:
            require(actual["source"] == ARM and actual["reason"] == "applied", "missing real natural 4B inference")
    if not four_no_triggers(summary, natural_seal):
        print("A natural case triggered the second hint. The contingent Notebook case was skipped.")
        return
    require(tree_hash(NOTEBOOK / "tree") == TREE, "Notebook freeze differs")
    require(os.environ.get("AIRK_STUDY_4B_SECOND_HINT") != "1", "start bounded Notebook comparison without second hint")
    out = args.output.resolve()
    require(not out.exists(), "fresh private diagnostic path required; no automatic rescoring")
    guard_receipt(out)
    args.series, args.heron_fixture = out.parent, args.fixture
    registration = prepare_indexed(args, NOTEBOOK, out, out.name, ARM)
    tree = Path(registration["root"])
    require(tree_hash(tree) == TREE, "published diagnostic source changed")
    target_hash = file_hash(tree / PAGE)
    serving = bind_settled_publication(args.airkctl, ready["control"], registration, out.name, PAGE, target_hash,
                                      wait_seconds=90)
    witnesses = {}
    for path, line, test, symbol in CASES[1][4]:
        source = tree / path
        require("PageCursor.AdvancePage()" in source.read_text(encoding="utf-8").splitlines()[line - 1],
                "frozen independent witness changed")
        witnesses[candidate_id(PAGE, path, test)] = {"path": path, "line": line, "test": test, "symbol": symbol,
                                                    "source_sha256": file_hash(source)}
    case = {"prepared": {ARM: serving}, "target": PAGE, "target_hash": target_hash, "offset": 4, "limit": 1,
            "returned": [4], "tree_sha256": TREE, "witnesses": witnesses, "actor_stdin": PROMPT}
    publish(out / "freeze.json", {"case": case, "registration": registration, "native_seal": seal, "binary": binary,
                                  "four_case_sha256": file_hash(summary_path), "natural_native_seal": natural_seal}, True)
    with broker(case) as cache:
        literal = replay(args, ready, case, ARM)
        req, = cache.observed(1)
    require(literal["binding"] == req["binding"] and literal["source"] == "literal"
            and literal["reason"] == "study_cache_miss" and set(literal["candidates"]) == set(witnesses)
            and req["input"]["session"]["session"] == literal["session"] and all(
                r["test_hash"] == witnesses[r["id"]]["source_sha256"] for r in req["input"]["candidates"]),
            "Notebook lacks its three live witnessed candidates")
    publish(out / "capture.json", {"observation": literal, "request": req}, True)
    result = scoring(req, args.scorer)
    publish(out / "scores.json", result, True)
    score_digest = file_hash(out / "scores.json")
    require(serving["index"] == req["input"]["index"], "native Notebook index differs from signed current selection")

    def observed(ambiguity):
        with broker(case, result, score_digest) as cache:
            output = replay(args, ready, case, ARM, ambiguity=ambiguity)
            event, = (r for r in cache.requests if r["binding"] == output["binding"])
            require(output["source"] == ARM and output["model"]["receipt_sha256"] == score_digest
                    and event["input"]["session"]["session"] == output["session"]
                    and matchable(event["input"]) == result["evidence"], "Notebook order or model input lost provenance")
            return output

    baseline = observed(False)
    publish(out / "baseline.json", baseline, True)
    # This process only runs the contingent private broker; hook subprocess environments drop this variable.
    prior = os.environ.get("AIRK_STUDY_4B_SECOND_HINT")
    os.environ["AIRK_STUDY_4B_SECOND_HINT"] = "1"
    try:
        optional = observed(True)
    finally:
        if prior is None:
            os.environ.pop("AIRK_STUDY_4B_SECOND_HINT", None)
        else:
            os.environ["AIRK_STUDY_4B_SECOND_HINT"] = prior
    result = assess_ambiguity(baseline, optional, result, witnesses)
    publish(out / "ambiguity.json", {"schema": "airk.private.heron-notebook-second-hint/1",
            "scope": "one preregistered synthetic source case", "freeze_sha256": file_hash(out / "freeze.json"),
            "four_case_sha256": file_hash(summary_path), "natural_native_seal": natural_seal,
            "synthetic_native_seal": seal, "score_sha256": score_digest,
            "baseline_sha256": file_hash(out / "baseline.json"), "observation": optional, "assessment": result}, True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--natural-fixture", type=Path, help="original sealed natural fixture for same-image process recovery")
    for option in ("fixture", "airkctl", "natural", "output", "scorer"):
        parser.add_argument("--" + option, type=Path, required=True)
    main(parser.parse_args())
