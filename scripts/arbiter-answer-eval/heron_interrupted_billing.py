# SPDX-License-Identifier: Apache-2.0
"""Issue or validate the single audited Heron Part 2 disk-stop billing reservation."""

import argparse
import hashlib
import json
from pathlib import Path


SESSION = "servicewire-T1.default-map.r1"
MARKER = "interrupted-billing.json"
DISK = "disk-servicewire-T1-r1-20261129T0634246104288Z.json"
SERIES = "Heron-part2-r4-product"
SOURCE = {
    "commit": "02c114a3cc6d05aaaea1deac78ae706dc8a92457",
    "run_heron_pair.ps1": "e64db0e3b94d1654271344d4ef8e49d8ca433adb",
    "study_series.py": "3222abc7091f1bb26f3440d532743026b05d87a6",
    "agent_cost_run.py": "de97a77878b4c85830a40e17941e0c950d5e5690",
}
EVIDENCE = {
    "budget-scope.json": "26cb74c45055fe0f64487ce6683c79097411efc86eb433128b6d8952194b28dd",
    DISK: "ce8523a0354bdd4fcf93d01a9eb26c2e1db05549b2aa6c4e82cb03e540103ab3",
    f"{SESSION}/stream.jsonl": "ceab455857d71ce4753b30fb8005d38dc131c3d46f64728446fdf1d9c7158b40",
}


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def evidence(root):
    if root.name != SERIES or not (root / "stop-after-pair").is_file():
        raise ValueError("interruption requires the original closed series")
    session = root / SESSION
    if any((session / name).exists() for name in ("session.json", "result.json", "grade/grade.json")):
        raise ValueError("interrupted run already has billing, result or grading evidence")
    inputs = {name: (root / name).read_bytes() for name in EVIDENCE}
    if {name: sha(raw) for name, raw in inputs.items()} != EVIDENCE:
        raise ValueError("original interrupted billing evidence changed")
    scope = json.loads(inputs["budget-scope.json"])
    disk = json.loads(inputs[DISK])
    stream = [json.loads(line) for line in inputs[f"{SESSION}/stream.jsonl"].splitlines()]
    if (scope.get("phase") != 2 or scope.get("ceiling_usd") != "20" or scope.get("predecessors") != []
            or disk.get("task") != "servicewire-T1" or disk.get("part") != 2 or disk.get("repeat") != 1
            or disk.get("exit_code") != -1 or disk.get("limit_hit") is not True
            or disk["source_start"] - disk["source_min"] <= disk["source_reservation"]
            or not any(event.get("type") == "assistant" for event in stream)
            or any(event.get("type") == "result" for event in stream)):
        raise ValueError("disk stop, original scope or partial actor stream not confirmed")
    return {"schema": "airk.private.heron-interrupted-billing/1", "series": str(root), "session": SESSION,
            "phase": 2, "ceiling_usd": "20", "reason": "wrapper_disk_stop", "actual_usd": None,
            "reserved_usd": "1", "admitted_max_usd": "1", "cap_source_git": SOURCE,
            "evidence_sha256": EVIDENCE, "closure_sha256": sha((root / "stop-after-pair").read_bytes())}


def validate(root, pin):
    raw = (root / MARKER).read_bytes()
    if sha(raw) != pin or json.loads(raw) != evidence(root):
        raise ValueError("interrupted billing marker disagrees with pin or evidence")
    return {"session": SESSION, "marker_sha256": pin, "reserved_usd": "1", "actual_usd": None}


def main():
    from study_series import guard_receipt

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--series", type=Path, required=True)
    parser.add_argument("--issue", action="store_true", required=True)
    args = parser.parse_args()
    root = args.series.resolve(strict=True)
    guard_receipt(root, after=True)
    marker = root / MARKER
    raw = (json.dumps(evidence(root), sort_keys=True, indent=2) + "\n").encode()
    guard_receipt(marker)
    if marker.exists():
        if marker.read_bytes() != raw:
            raise ValueError("existing marker differs from audited evidence")
    else:
        with marker.open("xb") as output:
            output.write(raw)
    guard_receipt(marker, after=True)
    print(json.dumps(validate(root, sha(raw))))


if __name__ == "__main__":
    main()
