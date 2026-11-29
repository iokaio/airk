# SPDX-License-Identifier: Apache-2.0
"""Compare actual SessionStart additions on sealed product builds and the original paid streams."""
import argparse
import json
import uuid
from pathlib import Path

from heron_g1_hook_replay import hook, load, require, sha, trace, tree_hash
from study_series import guard_receipt, prepare_indexed, publish


def main(args):
    prior = load(args.reference)
    seal_path = args.heron_fixture.parent / "native-receipt.json"
    seal, ready = load(seal_path), load(args.heron_fixture / "ready.json")
    require((Path(seal["matched"]) / args.airkctl.name).samefile(args.airkctl), "unmatched CLI")
    cli_hash = sha(args.airkctl.read_bytes())
    require(cli_hash == seal["bins"]["airkctl.exe"], "unsealed CLI")
    rows = {(row["task"], row["arm"]): row for row in prior["cases"]}
    arms = {"small-map": 0.5, "default-map": 1.0}
    tasks = ("servicewire-G1", "munarium-T1")
    require(len(prior["cases"]) == 4 and set(rows) == {(t, a) for t in tasks for a in arms}, "unexpected reference roster")
    args.series = args.output.resolve()
    guard_receipt(args.series)
    args.series.mkdir()
    guard_receipt(args.series, after=True)
    cases = []
    for task in tasks:
        home = args.snapshots / task
        source = tree_hash(home / "tree")
        scope = args.series / task
        for arm in arms:
            require(source == rows[task, arm]["source_tree_sha256"], "source snapshot changed")
        pub = prepare_indexed(args, home, scope, seal["git_head"][:8] + "-" + task, "small-map")
        root = (scope / "work").resolve(strict=True)
        require(tree_hash(root) == source, "scope copy differs from frozen source")
        for arm, scale in arms.items():
            old = rows[task, arm]
            profile = ready["profiles"][arm]
            require(profile["map_enabled"] and profile["map_budget_scale"] == scale
                    and profile["covering_enabled"] and not profile["related_enabled"], "profile treatments differ")
            stream = Path(old["paid_stream"]).read_bytes()
            require(sha(stream) == old["paid_stream_sha256"], "original paid stream changed")
            event = json.loads(stream.splitlines()[old["paid_line"] - 1])
            paid = json.loads(event["stdout"])["hookSpecificOutput"]["additionalContext"].encode("utf-8")
            previous = old["current_addition"].encode("utf-8")
            require(old["exact_match"] and paid == previous and sha(paid) == old["paid_sha256"]
                    and sha(previous) == old["current_sha256"], "earlier qualification drift")
            session = str(uuid.uuid4())
            payload = {"hook_event_name":"SessionStart", "source":"startup", "session_id":session, "cwd":str(root)}
            actual = hook(args, ready["control"], arm, payload)
            observed = actual["addition"].encode("utf-8")
            evidence, = trace(ready["control"], session, profile["settings_digest"], [("session_start",len(observed))])
            cases.append({"task":task,"arm":arm,"scale":scale,"source_tree_sha256":source,
                          "publication":pub,"profile":profile,"session":session,"input":payload,"trace":evidence,
                          "current_addition":actual["addition"],"current_sha256":sha(observed),"current_bytes":len(observed),
                          "prior_sha256":sha(previous),"paid_stream":old["paid_stream"],"paid_line":old["paid_line"],
                          "paid_stream_sha256":sha(stream),"paid_sha256":sha(paid),"exact_match":observed==paid==previous})
        require(tree_hash(root) == source and tree_hash(home / "tree") == source, "source changed during replay")
    report = {"schema":"airk.private.heron-product-map-parity/2", "git":seal["git_head"], "cli_sha256":cli_hash,
              "native_seal_sha256":sha(seal_path.read_bytes()), "prior_git":prior["new_commit"],
              "prior_receipt_sha256":sha(args.reference.read_bytes()), "cases":cases}
    publish(args.series / "parity.json", report, True)
    require(all(c["exact_match"] for c in cases), "startup map differs; inspect private parity.json")
    for c in cases:
        print(c["task"], c["arm"], c["current_bytes"], c["current_sha256"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("snapshots", "reference", "heron-fixture", "airkctl", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    main(parser.parse_args())
