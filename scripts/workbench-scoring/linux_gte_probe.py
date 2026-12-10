# SPDX-License-Identifier: Apache-2.0
"""Measure frozen gte tensors through the Microsoft Linux ORT distribution."""

import argparse
import json
import math
import os
from pathlib import Path
import statistics
import subprocess

def exact_int(value):
    number = int(value)
    if type(value) not in (float, int) or number != value:
        raise ValueError("tensor element is not an integer")
    return number


def load_plan(inputs, name):
    raw = json.loads((inputs / "tensors-natural" / f"{name}.json").read_text())
    return [
        {
            key: exact_int(row[key]) if key == "width" else list(map(exact_int, row[key]))
            for key in ("width", "indices", "input_ids", "attention_mask")
        }
        for row in raw
    ]


def encode(plan, repetitions):
    lines = [f"{len(plan)} {repetitions}"]
    for row in plan:
        pairs = len(row["indices"])
        size = pairs * row["width"]
        if not size or len(row["input_ids"]) != size or len(row["attention_mask"]) != size:
            raise ValueError("frozen batch has inconsistent dimensions")
        fields = [pairs, row["width"], *row["input_ids"], *row["attention_mask"]]
        lines.append(" ".join(map(str, fields)))
    return "\n".join(lines) + "\n"


def summarize_output(stdout, plan, repetitions):
    samples = []
    scores = {}
    initialization = None
    for line in stdout.splitlines():
        kind, *fields = line.split()
        if kind == "init":
            initialization = float(fields[0])
        elif kind == "batch":
            repetition, index = map(int, fields[:2])
            if (repetition, index) != divmod(len(samples), len(plan)):
                raise ValueError("unexpected batch coordinates")
            samples.append(float(fields[2]))
            if repetition == 0:
                for row, score in zip(plan[index]["indices"], fields[3:], strict=True):
                    if row in scores:
                        raise ValueError("repeated panel index")
                    scores[row] = float(score)
        else:
            raise ValueError(f"unexpected probe output: {line}")
    if initialization is None or len(samples) != repetitions * len(plan):
        raise ValueError("probe output is incomplete")
    warm = sorted(samples[len(plan):])
    result = {
        "initialization_ms": initialization,
        "first_pass_batch_ms": samples[:len(plan)],
        "warm_samples": len(warm),
        "warm_batch_p50_ms": statistics.median(warm) if warm else None,
        "warm_batch_p95_ms": warm[math.ceil(0.95 * len(warm)) - 1] if warm else None,
        "scores_in_panel_order": [scores[index] for index in range(len(scores))],
    }
    return result


def run(args, name, plan, repetitions):
    model = "model_int8.onnx"
    environment = os.environ | {"ORT_DISABLE_TELEMETRY": "1", "LD_LIBRARY_PATH": str(args.ort_dir)}
    command = [str(args.binary), str(args.inputs / "models" / model)]
    result = subprocess.run(command, input=encode(plan, repetitions),
                            capture_output=True, text=True, env=environment, timeout=180, check=False)
    with (args.output / f"{name}.stdout").open("x") as output:
        output.write(result.stdout)
    with (args.output / f"{name}.stderr").open("x") as output:
        output.write(result.stderr)
    result.check_returncode()
    summary = summarize_output(result.stdout, plan, repetitions)
    summary |= {"command": command, "model": model, "route": "cpu",
                "batch_shapes": [[len(row["indices"]), row["width"]] for row in plan]}
    with (args.output / f"{name}.json").open("x") as output:
        json.dump(summary, output, indent=2, allow_nan=False)
        output.write("\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("case", choices=("cpu",))
    for name in ("binary", "inputs", "output", "ort-dir"):
        parser.add_argument(f"--{name}", type=Path, required=True)
    args = parser.parse_args()
    os.umask(0o077)
    if os.getuid() == 0 or os.getuid() != os.geteuid():
        raise ValueError("same non-root owner required")
    if args.output != args.output.resolve(strict=True) or args.output.stat().st_uid != os.getuid():
        raise ValueError("output must be an existing canonical directory owned by this user")
    if args.output.stat().st_mode & 0o022:
        raise ValueError("output is writable by another account")
    serial = load_plan(args.inputs, "serial")
    run(args, "cpu-natural", load_plan(args.inputs, "padded4"), 22)
    run(args, "cpu-serial", serial, 1)


if __name__ == "__main__":
    main()
