# SPDX-License-Identifier: Apache-2.0
"""Write a large synthetic folder for timing the size measurement of AIRK."""

import argparse
import random
from pathlib import Path

# (folder, files, average bytes, share of binary files)
FOLDERS = (
    ("testdata", 96_000, 60_000, 0.05),
    ("assets", 6_000, 180_000, 0.95),
    ("src", 6_000, 12_000, 0.0),
    ("docs", 2_000, 20_000, 0.1),
)
LINE = b"The quick brown fox jumps over the lazy dog and reads one more line.\n"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="a folder that does not exist yet")
    parser.add_argument("--scale", type=float, default=1.0, help="share of the files")
    arguments = parser.parse_args()
    arguments.output.mkdir(parents=True)
    choose = random.Random(1103)
    text = LINE * 8000
    binary = bytes([0x89, 0x50, 0, 1]) + choose.randbytes(len(text))
    files = size = 0
    for folder, count, average, share in FOLDERS:
        for index in range(int(count * arguments.scale)):
            parent = arguments.output / folder / f"part-{index // 500:03}"
            if index % 500 == 0:
                parent.mkdir(parents=True)
            length = choose.randint(average // 5, average * 9 // 5)
            is_binary = choose.random() < share
            name = f"{index:06}.{'bin' if is_binary else 'txt'}"
            (parent / name).write_bytes((binary if is_binary else text)[:length])
            files += 1
            size += length
    print(f"{files} files, {size} bytes in {arguments.output}")


if __name__ == "__main__":
    main()
