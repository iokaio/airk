# SPDX-License-Identifier: Apache-2.0
"""Run the native MiniLM fidelity and batching checks against the frozen vectors."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def qualify(cache):
    subprocess.run([sys.executable, "-I", "-B", "scripts/inference-reference/verify.py",
                    "fixtures/inference-reference"], cwd=ROOT, check=True)
    subprocess.run([sys.executable, "-I", "-B", "scripts/provision-local-model.py",
                    "--destination", str(cache)], cwd=ROOT, check=True)
    catalog = json.loads((ROOT / "crates/airk-retrieval/src/model_catalog.json").read_bytes())
    environment = {**os.environ, "AIRK_BUNDLED_MODEL_DIR": str(cache),
                   "AIRK_TEST_MODEL_DIR": str(cache / catalog["default_profile"])}
    subprocess.run([
        "cargo", "nextest", "run", "--profile", "ci", "--locked", "--timings",
        "--build-jobs", os.environ.get("CARGO_BUILD_JOBS", "6"), "-p", "airk-retrieval",
        "--features", "local-inference", "--lib", "--run-ignored", "only", "--no-capture",
        "--no-tests", "fail", "-E", "test(minilm_fidelity_against_all_frozen_windows_vectors)"
        " | test(bundled_minilm_is_normalized_bounded_and_batch_independent)",
    ], cwd=ROOT, env=environment, check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cache", required=True, type=Path, help="Verified two-model build cache")
    qualify(parser.parse_args().cache.resolve(strict=True))
