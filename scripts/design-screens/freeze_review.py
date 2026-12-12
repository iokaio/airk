# SPDX-License-Identifier: Apache-2.0
"""Freeze reviewed input, replacement and publication fingerprints for the generator."""
import argparse
import csv
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from gallery import FIELDS, images, read_master, read_json
from png import optimize, sha


def freeze(args):
    screens, _ = read_master(args.master)
    original = read_json(args.scan)
    selections = read_json(args.decisions)
    replacements = read_json(args.replacements) if args.replacements else {}
    replacement_scans = read_json(args.rescan) if args.rescan else {}
    jobs = list(images(screens))
    keys = {k for k, _, _ in jobs}
    if keys != selections.keys() or keys != original.keys() or replacements.keys() != replacement_scans.keys():
        raise ValueError("Review decisions, scans and publication inputs do not cover the same files")
    if replacements.keys() - keys:
        raise ValueError("Unknown replacement")

    def inspect(job):
        key, path, _ = job
        before = path.read_bytes()
        decision = selections[key]
        action = decision["action"]
        if action not in ("retained", "recaptured", "redacted"):
            raise ValueError("Missing review disposition: " + key)
        if sha(before) != original[key]["sha256"] or sha(before) != decision["original_sha"]:
            raise ValueError("Original input changed: " + key)
        if (action != "retained") != (key in replacements):
            raise ValueError("Replacement and decision disagree: " + key)
        accepted = Path(replacements[key]).read_bytes() if key in replacements else before
        checked = replacement_scans.get(key, original[key])
        if sha(accepted) != checked["sha256"] or sha(accepted) != decision["accepted_sha"]:
            raise ValueError("Selected image is missing its OCR scan or review: " + key)
        if original[key]["size"] != checked["size"]:
            raise ValueError("Replacement dimensions changed: " + key)
        if not decision["reason"].strip() or (key in replacements and not decision["source"]):
            raise ValueError("Missing reason or capture provenance: " + key)
        result = optimize(accepted)
        flags = sorted({tag for r in (original[key], checked) for m in r["matches"] for tag in m["rules"]}
                       | set(decision.get("visual_flags", [])))
        return dict(key=key, original_sha=sha(before), accepted_sha=sha(accepted), output_sha=sha(result),
                    original_bytes=len(before), accepted_bytes=len(accepted), output_bytes=len(result),
                    action=action, flags=",".join(flags), reason=decision["reason"],
                    replacement_source=decision["source"])

    with ThreadPoolExecutor(max_workers=8) as pool:
        records = list(pool.map(inspect, jobs))
    with args.output.open("w", encoding="utf8", newline="") as out:
        writer = csv.DictWriter(out, FIELDS, delimiter="\t", lineterminator="\n")
        writer.writeheader()
        writer.writerows(records)
    print("Reviewed inputs", len(records), "original bytes", sum(r["original_bytes"] for r in records),
          "selected bytes", sum(r["accepted_bytes"] for r in records), "published bytes", sum(r["output_bytes"] for r in records))


if __name__ == "__main__":
    cli = argparse.ArgumentParser(__doc__)
    for name in ("master", "scan", "decisions", "output"):
        cli.add_argument(name, type=Path)
    cli.add_argument("--replacements", type=Path)
    cli.add_argument("--rescan", type=Path)
    freeze(cli.parse_args())
