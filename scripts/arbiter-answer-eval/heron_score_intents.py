# SPDX-License-Identifier: Apache-2.0
"""Compare frozen candidate order with a verified local 4B rerank using full and neutral prompts."""

import argparse
import hashlib
import json
import math
import time
from pathlib import Path

from arbiter_judge_service import stats, verified_client
from heron_4b_broker import INSTRUCTION


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def compare(stimuli, score):
    rows = []
    seen_cases = set()
    for case in stimuli["cases"]:
        candidates = case["candidates"]
        ids = [candidate["id"] for candidate in candidates]
        if not ids or len(ids) != len(set(ids)) or case["id"] in seen_cases:
            raise ValueError("Expected unique case and candidate identifiers")
        seen_cases.add(case["id"])
        for candidate in candidates:
            if sha256(candidate["passage"].encode()) != candidate["passage_sha256"]:
                raise ValueError("Frozen candidate passage changed")
        arms = {}
        for arm, prompt in (("full", case["prompt"]), ("neutral", stimuli["neutral_prompt"])):
            start = time.perf_counter()
            values = score(INSTRUCTION, [(prompt, candidate["passage"]) for candidate in candidates])
            if len(values) != len(ids) or not all(math.isfinite(v) and 0 <= v <= 1 for v in values):
                raise ValueError("Scorer returned invalid probabilities")
            order = sorted(range(len(ids)), key=lambda index: -values[index])
            arms[arm] = {"prompt_sha256": sha256(prompt.encode()), "scores": values,
                         "order": [ids[index] for index in order],
                         "elapsed_seconds": time.perf_counter() - start}
        rows.append({"case": case["id"], "cohort": case["cohort"], "off_order": ids,
                     "candidate_passage_sha256": [row["passage_sha256"] for row in candidates],
                     "arms": arms})
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inputs", type=Path, required=True)
    parser.add_argument("--inputs-sha256", required=True)
    parser.add_argument("--state", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    content = args.inputs.read_bytes()
    stimuli = json.loads(content)
    if sha256(content) != args.inputs_sha256.lower() or stimuli["schema"] != "airk.private.cover-rank-stimuli/1":
        raise ValueError("Input digest or schema differs from the frozen study")
    if args.output.exists():
        raise FileExistsError(args.output)
    state = json.loads(args.state.read_bytes())
    score = verified_client(args.state)
    before = stats(state["address"])
    rows = compare(stimuli, score)
    after = stats(state["address"])
    calls = sum(2 * len(row["off_order"]) for row in rows)
    if (not rows or after["judgments"] - before["judgments"] != calls
            or before["instance"] != after["instance"] or state["instance"] != after["instance"]):
        raise ValueError("Scorer identity or judgment census changed")
    receipt = {"schema": "airk.private.cover-rank-prompt-comparison/1",
               "inputs_sha256": sha256(content), "instruction": INSTRUCTION,
               "scope": "Frozen passages with full and neutral prompts, independent of hook delivery",
               "model": state["verified_model"], "instance": state["instance"], "rows": rows,
               "stats_before": before, "stats_after": after}
    with args.output.open("x", encoding="utf-8", newline="\n") as output:
        json.dump(receipt, output, indent=2, allow_nan=False)
        output.write("\n")


if __name__ == "__main__":
    main()
