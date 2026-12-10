# SPDX-License-Identifier: Apache-2.0
"""Run the native service's embedded CPU scorer timing probe."""
import argparse
from pathlib import Path
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--service", type=Path, required=True)
    args = parser.parse_args()
    subprocess.run([str(args.service.resolve(strict=True)), "--verify-workbench-scoring-runtime", "--timing"], check=True)


if __name__ == "__main__":
    main()
