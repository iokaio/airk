# SPDX-License-Identifier: Apache-2.0
"""Prepare isolated publications or replay current covering rankings on a sealed native fixture."""
import argparse
from pathlib import Path
import re
import uuid

from heron_g1_hook_replay import PIN, hook, load, require, sha, trace, tree_hash
from heron_g1_preedit_replay import METHOD, TARGET, TEST
from heron_4b_publication import bind_settled_publication
from study_series import guard_receipt, prepare_indexed, publish

MODES = ("off", "literal", "qwen")
NOTEBOOK = Path(__file__).parent / "fixtures" / "cover-ranking"
PAGE = "src/Notebook/PageCursor.cs"
BOOKMARK = "tests/Notebook.Tests/BookmarkTests.cs"
MARGIN = "tests/Notebook.Tests/MarginTests.cs"
CASES = (
    ("g1", "Review TcpChannel.CreateSocket and socket disposal.", TARGET, 56,
     ((TEST, 123, METHOD, "CreateSocket"),), METHOD),
    ("restore", "Inspect RestoresPlace.", PAGE, 4,
     ((BOOKMARK, 9, "KeepsBookmark", "AdvancePage"), (BOOKMARK, 14, "RestoresPlace", "AdvancePage"),
      (MARGIN, 9, "FindsMargin", "AdvancePage")), "RestoresPlace"),
    ("margin", "Inspect FindsMargin.", PAGE, 4,
     ((BOOKMARK, 9, "KeepsBookmark", "AdvancePage"), (BOOKMARK, 14, "RestoresPlace", "AdvancePage"),
      (MARGIN, 9, "FindsMargin", "AdvancePage")), "FindsMargin"),
)


def candidate_id(target, path, test):
    """Independent reproduction of the published framed digest for source-grounded test labels."""
    fields = (b"cover-candidate", target.encode(), path.encode(), test.encode())
    framed = b"AIRK-DIGEST-1\0" + b"".join(len(f).to_bytes(8, "big") + f for f in fields)
    return "cover-candidate:" + sha(framed)


def checked_profiles(ready):
    controls = {}
    profiles = {}
    for mode in MODES:
        name = "ranking-" + mode
        p = ready["profiles"][name]
        require(p["profile"] == name and p["prompt_ranking"] == mode and p["prompt_use_names"] is False
                and p["model_hook"] is True and p["model_hooks_on_cpu"] is True and p["covering_on_read"] is True
                and p["covering_enabled"] is True and p["map_enabled"] is False and p["related_enabled"] is False
                and p["trace_level"] == "summary" and p["settings_digest"], "invalid ranking profile " + name)
        common = {k: v for k, v in p.items() if k not in ("profile", "prompt_ranking", "settings_digest")}
        require(not controls or common == controls, "ranking treatments differ outside mode")
        controls, profiles[mode] = common, p
    require(len({p["settings_digest"] for p in profiles.values()}) == 3, "rank treatments lack distinct digests")
    return profiles


def prepare(args, ready):
    require(tree_hash(args.snapshot / "tree") == PIN["tree"], "wrong G1 snapshot")
    require(not args.output.exists(), "preparation requires a new private directory")
    guard_receipt(args.output)
    args.output.mkdir()
    guard_receipt(args.output, after=True)
    args.series = args.output
    args.heron_fixture = args.fixture
    projects = {}
    for name, home in (("g1", args.snapshot), ("notebook", NOTEBOOK)):
        # Index once per corpus with the original checked fixture adapter. Fresh sessions use the three ranking profiles.
        root = args.output / name
        publication = prepare_indexed(args, home, root, name + "-" + args.output.name, "cover-only")
        digest = tree_hash(root / "work")
        require(digest == tree_hash(home / "tree"), "copy changed during publication")
        projects[name] = {"root": str((root / "work").resolve()), "tree_sha256": digest, "publication": publication}
    seal = args.fixture.parent / "native-receipt.json"
    guard_receipt(seal, after=True)
    require(load(seal)["pid"] == ready["pid"], "stale service seal")
    return {"fixture": str(args.fixture), "seal_sha256": sha(seal.read_bytes()), "profiles": checked_profiles(ready),
            "projects": projects}


def observed_case(args, ready, case, project, profile):
    label, prompt, target, line, refs, _ = case
    root = Path(project["root"])
    lines = (root / target).read_text(encoding="utf-8-sig").splitlines()
    session = str(uuid.uuid4())
    base = {"cwd": str(root), "session_id": session}
    name = profile["profile"]
    expected = []
    inputs = (
        ("session_start", dict(hook_event_name="SessionStart", source="startup")),
        ("user_prompt_submit", dict(hook_event_name="UserPromptSubmit", prompt=prompt)),
        ("pre_tool_use", dict(hook_event_name="PreToolUse", tool_use_id=session + "-read", tool_name="Read",
                              tool_input={"file_path": str(root / target), "offset": line, "limit": 1})),
        ("post_tool_use", dict(hook_event_name="PostToolUse", tool_use_id=session + "-read", tool_name="Read",
                               tool_input={"file_path": str(root / target), "offset": line, "limit": 1},
                               tool_response={"type": "text", "file": {"filePath": str(root / target), "startLine": line,
                                              "numLines": 1, "totalLines": len(lines), "content": lines[line - 1]}})),
    )
    output = []
    for event, envelope in inputs:
        result = hook(args, ready["control"], name, dict(base, **envelope))
        output.append(result)
        expected.append((event, result["bytes"]))
    rows = trace(ready["control"], session, profile["settings_digest"], expected)
    require(all(r["profile"] == name for r in rows), "wrong native ranking profile")
    text = output[-1]["addition"]
    rendered = {f"- {path}:{n}: {test} uses {symbol}": test for path, n, test, symbol in refs}
    require(len(text.splitlines()) == 2 and text.splitlines()[0] == f"Representative test for {target} (AIRK index):"
            and text.splitlines()[1] in rendered, f"unexpected or unverified representative on {label}")
    require(not any(r["bytes"] for r in output[:-1]), "unexpected startup, prompt, or pre-read addition")
    return {"session": session, "events": output, "trace": rows, "test": rendered[text.splitlines()[1]]}


def assessment(case, project, arms):
    label, _, target, _, refs, expected = case
    ids = {test: candidate_id(target, path, test) for path, _, test, _ in refs}
    baseline = None
    scores = {}
    for mode in MODES:
        arm = arms[mode]
        audits = arm["trace"][-1].get("ranking", [])
        if len(refs) == 1:
            require(not audits and arm["test"] == expected, "singleton must return its verified test without ranking")
            scores[mode] = {"candidate_count": 1, "top1": True, "competitive": False}
            continue
        require(len(audits) == 1, "missing or duplicate ranking decision")
        audit = audits[0]
        roster, order = audit["candidates"], audit["ordered"]
        require(len(roster) == len(ids) and set(roster) == set(ids.values())
                and len(order) == len(roster) and set(order) == set(roster), "native candidate set differs from witnesses")
        require((baseline is None or roster == baseline) and audit["mode"] == mode
                and audit["selected"] == order[0] == ids[arm["test"]], "input order or rendered candidate drift")
        baseline = roster
        model = audit["model"]
        applied = audit["source"] == "qwen"
        if applied:
            hex64 = lambda value: isinstance(value, str) and re.fullmatch("[a-fA-F0-9]{64}", value)
            require(mode == "qwen" and audit["reason"] == "applied" and isinstance(model, dict)
                    and model["publication"] == project["serving"]["publication"] and model["inference_us"] > 0
                    and hex64(model["input_digest"]) and len(model["native_original_order"]) == len(roster)
                    and len(model["native_ranked_order"]) == len(roster)
                    and set(model["native_original_order"]) == set(model["native_ranked_order"])
                    and len(set(model["native_original_order"])) == len(roster)
                    and all(map(hex64, model["native_original_order"]))
                    and model["identity"]["runtime"] and all(hex64(model["identity"][k]) for k in
                    ("profile", "compiler", "calibration", "task_policy")), "missing actual sealed native inference")
        else:
            require(model is None and audit["source"] == ("off" if mode == "off" else "literal"),
                    "unbound rank source")
        if mode == "off":
            require(order == roster, "off mode reordered candidates")
        rank = order.index(ids[expected]) + 1
        scores[mode] = {"candidate_count": len(roster), "competitive": True, "top1": rank == 1,
                        "expected_rank": rank, "reciprocal_rank": 1 / rank, "source": audit["source"],
                        "reason": audit["reason"], "actual_native_inference": applied}
    return scores


def main(args):
    args.fixture = args.fixture.resolve(strict=True)
    ready_path = args.fixture / "ready.json"
    guard_receipt(ready_path, after=True)
    ready = load(ready_path)
    args.output = args.output.resolve()
    prep_path = args.output / "publications.json"
    if args.prepare:
        require(args.snapshot is not None, "--prepare requires --snapshot")
        publish(prep_path, prepare(args, ready), True)
        return
    guard_receipt(prep_path, after=True)
    guard_receipt(args.airkctl, after=True)
    seal_path = args.fixture.parent / "native-receipt.json"
    guard_receipt(seal_path, after=True)
    prep, seal = load(prep_path), load(seal_path)
    profiles = checked_profiles(ready)
    require(prep["fixture"] == str(args.fixture) and prep["seal_sha256"] == sha(seal_path.read_bytes())
            and ready["pid"] == seal["pid"] and prep["profiles"] == profiles
            and sha(args.airkctl.read_bytes()) == seal["bins"]["airkctl.exe"].lower(), "native seal changed")
    dest = args.output / "comparison.json"
    guard_receipt(dest)
    require(not dest.exists(), "choose a fresh comparison directory")
    current = {}
    for name, target in (("g1", TARGET), ("notebook", PAGE)):
        project = prep["projects"][name]
        live = bind_settled_publication(args.airkctl, ready["control"], project["publication"], name + "-" + args.output.name,
                                target, sha((Path(project["root"]) / target).read_bytes()))
        current[name] = {**project, "serving": live}
    cases = {}
    for case in CASES:
        label = case[0]
        project = current["g1" if label == "g1" else "notebook"]
        require(tree_hash(Path(project["root"])) == project["tree_sha256"], "published source drift")
        arms = {mode: observed_case(args, ready, case, project, profiles[mode]) for mode in MODES}
        cases[label] = {"prompt": case[1], "target": case[2], "read_line": case[3],
                        "expected_test": case[-1], "arms": arms, "scores": assessment(case, project, arms)}
    actual = all(c["scores"]["qwen"]["actual_native_inference"] for c in cases.values()
                 if c["scores"]["qwen"]["competitive"])
    publish(dest, {"schema": "airk.private.heron-focus-comparison/1", "preparation": prep, "serving_scopes": current, "cases": cases,
                   "qwen_qualified": actual}, True)
    require(actual, "Qwen fell back; retained diagnostic comparison")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--prepare", action="store_true")
    for option in ("snapshot", "output", "fixture", "airkctl"):
        parser.add_argument("--" + option, type=Path, required=option in ("output", "fixture"))
    args = parser.parse_args()
    if not args.prepare and args.airkctl is None:
        parser.error("native replay requires --airkctl")
    main(args)
