# SPDX-License-Identifier: Apache-2.0
"""Pad the frozen gte probe plans to fixed geometry and compare probe logits."""

import argparse
import hashlib
import json
from math import isfinite
from pathlib import Path
from statistics import mean


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def batch_width(row):
    raw = row["width"]
    width = int(raw)
    if type(raw) not in (int, float) or width != raw:
        raise ValueError("Frozen tensor width must be integral")
    return width


def extend(row, width, pad):
    old_width = batch_width(row)
    pairs = len(row["indices"])
    if not 1 <= old_width <= width <= 512 or not 1 <= pairs <= 8:
        raise ValueError("Invalid frozen batch dimensions")
    ids, masks = row["input_ids"], row["attention_mask"]
    if len(ids) != len(masks) or len(ids) != pairs * old_width:
        raise ValueError("Frozen tensor lengths differ from their dimensions")
    extended = {"indices": row["indices"], "width": width, "input_ids": [], "attention_mask": []}
    for offset in range(0, len(ids), old_width):
        extended["input_ids"].extend(ids[offset:offset + old_width] + [pad] * (width - old_width))
        extended["attention_mask"].extend(masks[offset:offset + old_width] + [0] * (width - old_width))
    return extended


def cpu_quads(batches):
    """Preserve each input row and its width while honoring the four-pair CPU limit."""
    for batch in batches:
        width = batch["width"]
        for offset in range(0, len(batch["indices"]), 4):
            start, end = offset * width, (offset + 4) * width
            yield {"indices": batch["indices"][offset:offset + 4], "width": width,
                   "input_ids": batch["input_ids"][start:end],
                   "attention_mask": batch["attention_mask"][start:end]}


def prepare(source, destination):
    wide = read(source / "padded4wide.json")
    pads = {token for row in wide for token, mask in zip(row["input_ids"], row["attention_mask"], strict=True)
            if mask == 0}
    if len(pads) != 1:
        raise ValueError("Frozen wide plan does not identify one padding token")
    pad = pads.pop()
    plans = {plan: read(source / f"{plan}.json") for plan in ("padded4", "padded8", "serial")}
    natural_width = max(batch_width(row) for plan in plans.values() for row in plan)
    prepared = {f"fixed-{name}": [extend(row, natural_width, pad) for row in rows]
                for name, rows in plans.items()}
    prepared["cpu-padded8"] = list(cpu_quads(prepared["fixed-padded8"]))
    prepared["fixed-padded8wide"] = [extend(row, 512, pad) for row in plans["padded8"]]
    prepared["cpu-padded8wide"] = list(cpu_quads(prepared["fixed-padded8wide"]))
    for name, rows in prepared.items():
        path = destination / f"{name}.json"
        with path.open("x", encoding="utf-8", newline="\n") as output:
            json.dump(rows, output, separators=(",", ":"))
            output.write("\n")
        print(path.name, len(rows), path.stat().st_size, hashlib.sha256(path.read_bytes()).hexdigest())


def scores(receipt):
    for sample in receipt["samples"]:
        for position, logit in zip(sample["indices"], sample["logits"], strict=True):
            if not isfinite(logit):
                raise ValueError("Nonfinite logit")
            yield position, sample["width"], logit


def summarize(rows, ranked_panel):
    if not rows or any(a[:2] != b[:2] for a, b in rows):
        raise ValueError("Probe scores differ in frozen pair identity or padded width")
    errors = [abs(a[2] - b[2]) for a, b in rows]
    result = {"pairs": len(rows), "max_absolute_logit_difference": max(errors),
              "mean_absolute_logit_difference": mean(errors),
              "candidate_distinct_logits": len({b[2] for _, b in rows})}
    if ranked_panel:
        if [a[0] for a, _ in rows] != list(range(30)):
            raise ValueError("Expected the original ten ordered groups of three")
        groups = [rows[base:base + 3] for base in range(0, len(rows), 3)]
        orders = [(sorted((a for a, _ in group), key=lambda row: (-row[2], row[0])),
                   sorted((b for _, b in group), key=lambda row: (-row[2], row[0])))
                  for group in groups]
        result["groups"] = len(groups)
        result["group_order_changes"] = sum([row[0] for row in a] != [row[0] for row in b] for a, b in orders)
        result["top_result_changes"] = sum(a[0][0] != b[0][0] for a, b in orders)
    return result


def compare(cpu_path, gpu_path, ranked_panel):
    cpu, gpu = read(cpu_path), read(gpu_path)
    if cpu.get("route") != "cpu" or gpu.get("route") not in ("webgpu", "coreml") or gpu.get("refused"):
        raise ValueError("Parity needs successful CPU and provider receipts")
    result = summarize(list(zip(scores(cpu), scores(gpu), strict=True)), ranked_panel)
    print(json.dumps(result, indent=2))


def compare_reference(reference_path, candidate_path):
    reference = read(reference_path)["scores_in_panel_order"]
    candidate = read(candidate_path)
    if not all(isfinite(score) for score in reference):
        raise ValueError("Nonfinite FP32 reference")
    rows = [((index, b[1], score), b)
            for index, (score, b) in enumerate(zip(reference, scores(candidate), strict=True))]
    print(json.dumps(summarize(rows, ranked_panel=True), indent=2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    prep = commands.add_parser("prepare")
    prep.add_argument("inputs", type=Path)
    prep.add_argument("output", type=Path)
    parity = commands.add_parser("compare")
    parity.add_argument("cpu", type=Path)
    parity.add_argument("gpu", type=Path)
    parity.add_argument("--ranked-panel", action="store_true")
    reference = commands.add_parser("compare-reference")
    reference.add_argument("fp32", type=Path)
    reference.add_argument("candidate", type=Path)
    args = parser.parse_args()
    if args.command == "prepare":
        prepare(args.inputs, args.output)
    elif args.command == "compare":
        compare(args.cpu, args.gpu, args.ranked_panel)
    else:
        compare_reference(args.fp32, args.candidate)


if __name__ == "__main__":
    main()
