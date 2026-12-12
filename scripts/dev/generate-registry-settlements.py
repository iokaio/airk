# SPDX-License-Identifier: Apache-2.0
"""Generate the Python fixture settlement table from the exhaustive Rust match."""
import argparse
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[2]
RUST_FIXTURE = ROOT / "crates/airk-cli/tests/common/registry.rs"
OUTPUT = ROOT / "scripts/registry-settlements.json"


def settlements(source):
    """Read the fixture match, whose arms group simple ControlMethod patterns."""
    match = re.search(r"(?ms)^fn settlement\(method: &Method\) -> Settlement \{\n"
                      r"    match method \{\n(.*?)^    }\n}", source)
    if match is None:
        raise ValueError("The Rust registry fixture no longer contains the settlement match")
    clauses = re.split(r"\s*=>\s*Settlement::([A-Za-z]+),", match[1])
    if clauses[-1].strip():
        raise ValueError("Unparsed Rust registry settlement arm")
    classes = {}
    for patterns, rule in zip(clauses[::2], clauses[1::2]):
        for pattern in patterns.split("|"):
            variant = re.fullmatch(r"Method::([A-Za-z0-9]+)(?: \{ *(?:\.\.)? *\}|\(_\))?",
                                   pattern.strip())
            if variant is None:
                raise ValueError(f"Unparsed Rust registry settlement pattern {pattern.strip()}")
            name = re.sub(r"(?<!^)(?=[A-Z])", "_", variant[1]).lower()
            if name in classes:
                raise ValueError(f"Duplicate registry settlement for {name}")
            classes[name] = rule
    if not classes:
        raise ValueError("No Rust registry fixture settlement classes loaded")
    return classes


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true", help="Regenerate the checked fixture")
    args = parser.parse_args()
    generated = json.dumps(settlements(RUST_FIXTURE.read_text(encoding="utf-8")),
                           indent=2, sort_keys=True) + "\n"
    if args.write:
        OUTPUT.write_text(generated, encoding="utf-8", newline="\n")
    elif not OUTPUT.is_file() or OUTPUT.read_text(encoding="utf-8") != generated:
        parser.exit(1, "Registry settlements differ from Rust. Run the generator with --write.\n")


if __name__ == "__main__":
    main()
