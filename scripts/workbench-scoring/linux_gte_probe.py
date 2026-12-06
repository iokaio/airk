# SPDX-License-Identifier: Apache-2.0
"""Measure frozen gte tensors through the Microsoft Linux ORT distribution."""

import argparse
import csv
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import threading
import time

CUDA_HELPERS = {"Concat", "Equal", "Gather", "Unsqueeze", "Where"}
NVIDIA_SMI = "/usr/lib/wsl/lib/nvidia-smi"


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


def stress_plan(serial):
    width = 512
    ids = []
    for row in serial[:8]:
        valid = [token for token, keep in zip(row["input_ids"], row["attention_mask"], strict=True) if keep]
        ids.extend((valid * math.ceil(width / len(valid)))[:width])
    return [{"indices": list(range(8)), "width": width, "input_ids": ids, "attention_mask": [1] * len(ids)}]


def owned_file(path):
    if path.is_symlink() or not path.is_file() or path.stat().st_uid != os.getuid():
        raise ValueError(f"unowned or unexpected receipt file: {path}")
    return path


def device_sample():
    used, free = subprocess.check_output(
        [NVIDIA_SMI, "--id=0", "--query-gpu=memory.used,memory.free", "--format=csv,noheader,nounits"],
        text=True,
        timeout=4,
    ).strip().split(",")
    return {"monotonic_seconds": time.monotonic(), "used_mib": int(used), "free_mib": int(free)}


def watch_device(stop, samples, errors):
    try:
        while not stop.wait(0.05):
            samples.append(device_sample())
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        errors.append(str(error))


def profile_placement(profile):
    counts = {}
    for event in json.loads(owned_file(profile).read_text()):
        if event.get("cat") != "Node":
            continue
        args = event.get("args", {})
        if not args.get("provider"):
            continue
        provider, operation = args["provider"], args["op_name"]
        counts.setdefault(provider, {})[args["node_index"]] = operation
    cpu = counts.get("CPUExecutionProvider", {})
    gpu = counts.get("CUDAExecutionProvider", {})
    if not gpu or len(cpu) > 9 or set(cpu.values()) - CUDA_HELPERS or set(counts) - {"CUDAExecutionProvider", "CPUExecutionProvider"}:
        raise ValueError(f"CUDA placement refused: {len(gpu)} GPU nodes, CPU op list {list(cpu.values())}")
    return {"cuda_nodes": len(gpu), "cpu_nodes": len(cpu), "cpu_operations": sorted(cpu.values())}


def summarize_output(stdout, plan, repetitions):
    samples = []
    scores = {}
    profile = None
    initialization = None
    for line in stdout.splitlines():
        kind, *fields = line.split()
        if kind == "init":
            initialization = float(fields[0])
        elif kind == "profile":
            profile = Path(line.removeprefix("profile "))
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
    if profile is not None:
        result["placement"] = profile_placement(profile)
    return result


def run(args, route, name, plan, repetitions, trace=False, memory=False):
    model = {"cpu": "model_int8.onnx", "cuda": "model_fp16.onnx"}[route]
    prefix = str(args.output / f"{name}-trace") if trace else "-"
    libraries = [args.ort_dir]
    if route == "cuda":
        libraries.extend((args.cuda_dir, "/usr/lib/wsl/lib"))
    environment = os.environ | {"ORT_DISABLE_TELEMETRY": "1", "LD_LIBRARY_PATH": ":".join(map(str, libraries))}
    samples = [device_sample()] if route == "cuda" else []
    errors = []
    stop = threading.Event()
    observer = threading.Thread(target=watch_device, args=(stop, samples, errors))
    if samples and samples[0]["free_mib"] < 2048:
        raise ValueError("less than 2 GiB device memory is free before the CUDA probe")
    if memory:
        observer.start()
    command = [str(args.binary), str(args.inputs / "models" / model), route, prefix]
    try:
        result = subprocess.run(command, input=encode(plan, repetitions),
                                capture_output=True, text=True, env=environment, timeout=180, check=False)
    finally:
        stop.set()
        if memory:
            observer.join()
    with (args.output / f"{name}.stdout").open("x") as output:
        output.write(result.stdout)
    with (args.output / f"{name}.stderr").open("x") as output:
        output.write(result.stderr)
    result.check_returncode()
    summary = summarize_output(result.stdout, plan, repetitions)
    summary |= {"command": command, "model": model, "route": route,
                "batch_shapes": [[len(row["indices"]), row["width"]] for row in plan]}
    if memory:
        if errors or len(samples) < 2:
            raise ValueError(f"device sampling incomplete: {errors}")
        summary |= {
            "device_samples": samples,
            "device_peak_delta_mib": max(row["used_mib"] for row in samples) - samples[0]["used_mib"],
        }
    with (args.output / f"{name}.json").open("x") as output:
        json.dump(summary, output, indent=2, allow_nan=False)
        output.write("\n")


def compare(args):
    cpu = json.loads(owned_file(args.output / "cpu-serial.json").read_text())["scores_in_panel_order"]
    gpu = json.loads(owned_file(args.output / "cuda-serial.json").read_text())["scores_in_panel_order"]
    with (args.inputs / "panel.tsv").open(newline="") as source:
        panel = list(csv.reader((line for line in source if not line.startswith("#")), delimiter="\t"))
    if len(panel) != len(cpu) or len(panel) != len(gpu):
        raise ValueError("panel score count differs")
    groups = {}
    for index, row in enumerate(panel):
        groups.setdefault(row[0], []).append(index)
    deltas = [abs(left - right) for left, right in zip(cpu, gpu, strict=True)]
    cpu_order = [sorted(indices, key=cpu.__getitem__, reverse=True) for indices in groups.values()]
    gpu_order = [sorted(indices, key=gpu.__getitem__, reverse=True) for indices in groups.values()]
    orders = list(zip(cpu_order, gpu_order, strict=True))
    with (args.output / "parity.json").open("x") as output:
        json.dump({
            "pairs": len(panel), "groups": len(groups),
            "mean_absolute_logit_delta": statistics.mean(deltas),
            "max_absolute_logit_delta": max(deltas),
            "full_order_changes": sum(left != right for left, right in orders),
            "top_1_changes": sum(left[0] != right[0] for left, right in orders),
        }, output, indent=2, allow_nan=False)
        output.write("\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("case", choices=("cpu", "cuda", "compare"))
    for name in ("binary", "inputs", "output", "ort-dir", "cuda-dir"):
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
    if args.case == "cpu":
        run(args, "cpu", "cpu-natural", load_plan(args.inputs, "padded4"), 22)
        run(args, "cpu", "cpu-serial", serial, 1)
    elif args.case == "cuda":
        natural = load_plan(args.inputs, "padded8")
        stress = stress_plan(serial)
        run(args, "cuda", "cuda-placement", stress, 1, trace=True)
        run(args, "cuda", "cuda-natural", natural, 22, memory=True)
        run(args, "cuda", "cuda-8x512", stress, 22, memory=True)
        run(args, "cuda", "cuda-serial", serial, 1)
    else:
        compare(args)


if __name__ == "__main__":
    main()
