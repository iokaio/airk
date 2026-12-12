# SPDX-License-Identifier: Apache-2.0
"""Compare the historical eager FP32 receipt with the original frozen vectors."""
import argparse
import math
from pathlib import Path

from verify_encoder_inputs import checked_file, verify_inputs


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--oracle", type=Path, required=True)
    parser.add_argument("--oracle-sha256", required=True)
    parser.add_argument("--eager", type=Path, required=True)
    parser.add_argument("--eager-sha256", required=True)
    args = parser.parse_args()
    oracle = checked_file(args.oracle, args.oracle_sha256)
    eager = checked_file(args.eager, args.eager_sha256)
    verify_inputs(oracle)
    if args.oracle_sha256 not in eager["input_seals"].values():
        parser.error("Eager receipt does not bind the frozen oracle")
    maximum = 0.0
    for case, recorded in zip(oracle["cases"], eager["cases"], strict=True):
        if case["name"] != recorded["name"] or case["bucket"] != recorded["bucket"]:
            parser.error("Eager case identity differs")
        errors = [abs(a-b) for a, b in zip(case["reference_vector"], recorded["eager_vector"], strict=True)]
        if any(not math.isfinite(error) or error > 1e-5 for error in errors):
            parser.error("Eager vector differs for " + case["name"])
        maximum = max(maximum, max(errors))
    print(f"Verified {len(oracle['cases'])} eager comparisons, maximum component error {maximum:.9g}")


if __name__ == "__main__":
    main()
