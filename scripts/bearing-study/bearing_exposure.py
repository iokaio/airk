# SPDX-License-Identifier: Apache-2.0
"""Find the hook additions a study actor saw, classify the Bearing ones, and the first new action after each.

Evaluation tooling for ``docs/history/campaigns/bearing/actor-study-design.md`` (Exposure and secondary measures).
An addition counts as delivered when the client transcript shows it: the hook lifecycle rows of
``stream.jsonl`` decoded by ``heron_hook_text.extract`` for the product's own hook command, as
registered in the session receipt. The first newly issued action is the first block of the next
new assistant message after the hook response (``heron_hook_text.next_decisions``).

Classification uses a frozen class file supplied by the coordinator, never built into this tool:

    {"bearing": [{"case": "N4", "pattern": "^Rollout compatibility"}, ...],
     "ordinary": [{"kind": "map", "pattern": "..."}, ...]}

Each addition's text is matched with ``re.search`` against every pattern; exactly one match
classifies it, none is ``unclassified`` and several is ``ambiguous``. The report keeps hashes, sizes
and classes; addition text appears only with ``--with-text`` (a private diagnostic).

    python -B bearing_exposure.py --session <session folder> --classes <classes.json> --output <exposure.json>
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))  # python -I leaves the script folder off sys.path
import _paths  # noqa: E402,F401
from heron_hook_text import extract, hook_owners

SUMMARY_CHARS = 200


def load_classes(value: dict) -> list[tuple[str, str, re.Pattern]]:
    rules = []
    for item in value.get("bearing", []):
        rules.append(("bearing", item["case"], re.compile(item["pattern"])))
    for item in value.get("ordinary", []):
        rules.append(("ordinary", item["kind"], re.compile(item["pattern"])))
    if not any(kind == "bearing" for kind, _, _ in rules):
        raise ValueError("the class file names no Bearing pattern")
    return rules


def classify(text: str, rules) -> dict:
    hits = [(kind, name) for kind, name, pattern in rules if pattern.search(text)]
    if len(hits) == 1:
        return {"class": hits[0][0], "name": hits[0][1]}
    if not hits:
        return {"class": "unclassified", "name": None}
    return {"class": "ambiguous", "name": sorted(name for _, name in hits)}


def summarize_block(block: dict) -> dict:
    """The first newly issued action, reduced to what a reviewer needs to line it up with the addition."""
    if block["type"] == "text":
        return {"type": "text", "chars": len(block["text"]), "excerpt": block["text"][:SUMMARY_CHARS]}
    args = block.get("input") or {}
    target = next((args[k] for k in ("file_path", "path", "pattern", "command", "query", "url") if isinstance(args.get(k), str)), None)
    return {"type": "tool_use", "tool": block["tool"], "target": None if target is None else target[:SUMMARY_CHARS]}


def first_action(decision: dict) -> dict:
    if decision.get("status") != "observed" or not decision.get("blocks"):
        return {"status": decision.get("status", "missing")}
    return {"status": "observed", "line": decision["blocks"][0]["line"], **summarize_block(decision["blocks"][0])}


def exposure(folder: Path, classes: dict, with_text: bool = False) -> dict:
    receipt = json.loads((folder / "session.json").read_text(encoding="utf-8"))
    if not receipt.get("product_hooks"):
        raise ValueError("the session ran without the product's hooks")
    rules = load_classes(classes)
    owners = hook_owners(receipt, folder)
    session, additions, groups = extract((folder / "stream.jsonl").read_bytes(), owners)
    rows, counts = [], {}
    for item in additions:
        text = item["text"]
        label = classify(text, rules)
        row = {"event": item["event"], "hook": item["name"], "response_line": item["hook_response"],
               "bytes": len(text.encode("utf-8")), "sha256": hashlib.sha256(text.encode("utf-8")).hexdigest(),
               **label, "first_new_action": first_action(item["next_decision"])}
        if with_text:
            row["text"] = text
        rows.append(row)
        key = label["class"] if label["class"] != "bearing" else f"bearing:{label['name']}"
        counts[key] = counts.get(key, 0) + 1
    incomplete = {name: group["incomplete_or_failed_lifecycle"] for name, group in groups.items()
                  if group["incomplete_or_failed_lifecycle"]}
    delivery = receipt.get("hook_delivery") or {}
    reasons = {}
    for bucket in (delivery.get("events") or {}).values():
        for reason, count in bucket.get("reasons", {}).items():
            reasons[reason] = reasons.get(reason, 0) + count
    return {"schema": "airk.bearing.study-exposure/1", "session": session,
            "profile": (receipt["product_hooks"] or {}).get("profile"),
            "delivery_verified": delivery.get("valid") is True,
            "additions": rows, "counts": counts,
            "bearing_delivered": sum(1 for row in rows if row["class"] == "bearing"),
            "unclassified": sum(1 for row in rows if row["class"] in ("unclassified", "ambiguous")),
            "hook_reasons": reasons, "incomplete_hooks": incomplete}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--session", required=True, type=Path)
    parser.add_argument("--classes", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--with-text", action="store_true", help="keep addition text (private diagnostic)")
    args = parser.parse_args(argv)
    report = exposure(args.session, json.loads(args.classes.read_text(encoding="utf-8")), args.with_text)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("x", encoding="utf-8", newline="\n") as file:
        file.write(json.dumps(report, indent=2) + "\n")
    print(f"{report['profile']} bearing={report['bearing_delivered']} unclassified={report['unclassified']} "
          f"additions={len(report['additions'])} verified={report['delivery_verified']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
