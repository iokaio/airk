# SPDX-License-Identifier: Apache-2.0
"""Verify the retained CPU reference fixture without loading either model."""
import argparse
from collections import Counter
from hashlib import sha256
import json
import math
from pathlib import Path
import struct


def read(path):
    return json.loads(path.read_bytes())


def require(value, message):
    if not value:
        raise ValueError(message)


def verify(directory):
    receipt = read(directory / "provenance.json")
    for name, expected in receipt["fixture_sha256"].items():
        require(sha256((directory / name).read_bytes()).hexdigest() == expected, f"changed {name}")
    rows = read(directory / "minilm-inputs.json")
    raw = (directory / "minilm.f32le").read_bytes()
    require(len(rows) == 218 and len(raw) == len(rows) * 384 * 4, "vector panel shape")
    require(len({r["text"] for r in rows}) == len(rows), "duplicate text")
    require([r["id"] for r in rows] == [f"m{i:03}" for i in range(1, len(rows) + 1)], "row IDs")
    for row, vector in zip(rows, struct.iter_unpack("<384f", raw), strict=True):
        norm = math.sqrt(math.fsum(x*x for x in vector))
        require(math.isfinite(norm) and abs(norm - 1) <= 1e-6, row["id"])
    groups = read(directory / "gte-inputs.json")
    results = read(directory / "gte-scores.json")
    controls = read(directory / "gte-precision-controls.json")
    publisher = read(directory / "gte-panel-fp32.json")["scores_in_panel_order"]
    require(publisher == controls["publisher_fp32"], "archived FP32 control differs from publisher oracle")
    require(len(groups) == len(results) == 10, "gte group count")
    for name, values in controls.items():
        require(len(values) == 30 and all(map(math.isfinite, values)), f"control {name}")
    maximum = 0.0
    for i, (group, result) in enumerate(zip(groups, results, strict=True)):
        logits = result["logits"]
        require(len(group["passages"]) == len(group["sources"]) == len(group["labels"]) == len(logits) == 3,
                "gte group width")
        order = [entry["ordinary_rank"] for entry in result["ranked"]]
        for name, values in controls.items():
            expected = values[i * 3:i * 3 + 3]
            require(order == sorted(range(1, 4), key=lambda rank: (-expected[rank - 1], rank)),
                    f"{name} ranking group {i + 1}")
        require(logits == controls["windows_int8"][i * 3:i * 3 + 3], f"Windows logits group {i + 1}")
        for ranked in result["ranked"]:
            j = ranked["ordinary_rank"] - 1
            public = 1 / (1 + math.exp(-logits[j]))
            require(abs(public - ranked["score"]) < 1e-7, "display score")
            maximum = max(maximum, abs(logits[j] - publisher[i * 3 + j]))
    print(f"{len(rows)} unit vectors (384 f32), {dict(Counter(row['kind'] for row in rows))}")
    print(f"30 native logits match the Windows witness exactly, all 10 orders agree; "
          f"maximum INT8 to FP32 logit difference {maximum:.9f}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    verify(parser.parse_args().directory)
