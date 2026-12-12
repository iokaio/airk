# SPDX-License-Identifier: Apache-2.0
"""Verify the retained development encoder inputs and their source receipt."""
import argparse
import hashlib
import json
import math
from pathlib import Path


def checked_file(path, expected):
    raw = path.read_bytes()
    if hashlib.sha256(raw).hexdigest() != expected:
        raise ValueError(f"Receipt digest differs for {path}")
    return json.loads(raw)


def verify_inputs(oracle):
    cases = oracle["cases"]
    names = [f"fixed-{i}" for i in range(8)] + [
        "mixed-long", "mixed-repeat-short", "independent-bucket-64", "independent-bucket-128",
    ]
    if [row["name"] for row in cases] != names:
        raise ValueError("Frozen case roster differs")
    if {row["bucket"] for row in cases} != {32, 64, 128, 256}:
        raise ValueError("Frozen bucket coverage differs")
    for row in cases:
        width, real = row["bucket"], row["real_tokens"]
        inputs = row["inputs"]
        if set(inputs) != {"input_ids", "attention_mask", "token_type_ids"} or not 0 < real <= width:
            raise ValueError("Unexpected encoder inputs")
        for rows in inputs.values():
            if len(rows) != 1 or len(rows[0]) != width or any(type(x) is not int for x in rows[0]):
                raise ValueError("Wrong encoder input dimensions or dtype")
        if inputs["attention_mask"][0] != [1] * real + [0] * (width-real):
            raise ValueError("Historical mask differs")
        vector = row["reference_vector"]
        if len(vector) != 384 or not math.isclose(math.hypot(*vector), 1.0, abs_tol=1e-5):
            raise ValueError("Historical reference vector differs")
    if cases[0]["inputs"] != cases[9]["inputs"] or cases[0]["reference_vector"] != cases[9]["reference_vector"]:
        raise ValueError("Repeated text changed the historical inputs or vector")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--oracle", type=Path, required=True)
    parser.add_argument("--oracle-sha256", required=True)
    parser.add_argument("--source-receipt", type=Path, required=True)
    args = parser.parse_args()
    oracle = checked_file(args.oracle, args.oracle_sha256)
    checked_file(args.source_receipt, oracle["export_receipt_sha256"])
    verify_inputs(oracle)
    print(f"Verified {len(oracle['cases'])} retained encoder inputs")


if __name__ == "__main__":
    main()
