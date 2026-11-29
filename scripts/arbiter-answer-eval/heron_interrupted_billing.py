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


PROVIDER_SERIES = "Heron-part2-r4-product-b"
PROVIDER_SESSION = "munarium-G4.small-map.r2"
PROVIDER_TASK = "ac8655da82f5017c3b1b5e41920989d5e371aa868dc5dde1c106a5bd6a8f17d9"
PROVIDER_INPUTS = {
    "budget-scope.json": "2bea7523c1906b6816cfb7f826441c12325aadce1dc2d2ee100af62c0623df5d",
    "series.jsonl": "ee6c75c22cab5c0bad20b56687928533495db4b543c5d9a26b0a9eb23130f24e",
    f"{PROVIDER_SESSION}/session.json": "9b9f010575c973fa8a93a3e0c95c4816158f20f699db378b59e1114850ca7a75",
    f"{PROVIDER_SESSION}/stream.jsonl": "3f7923400743d614d0f4435fecc62666748d07e68f7325c9cebfe28e2ee465a0",
    "disk-munarium-G4-r2-20261129T0921380356513Z.json": "87c5dbb193f16c51af9d8258f34d8ed3142b075790fca9a3d63aae8fd5fda272",
}


def provider_refusal(root, fixture, native_hash):
    """Authenticate the billed terminal refusal before a successor reuses the same task/repeat."""
    if root.name != PROVIDER_SERIES:
        return None
    inputs = {name: (root / name).read_bytes() for name in PROVIDER_INPUTS}
    if {name: sha(data) for name, data in inputs.items()} != PROVIDER_INPUTS:
        raise ValueError("provider refusal evidence changed")
    scope = json.loads(inputs["budget-scope.json"])
    if (scope["phase"] != 2 or scope["ceiling_usd"] != "20" or scope["fixture"] != str(fixture)
            or scope["native_receipt_sha256"] != native_hash
            or (root / PROVIDER_SESSION / "grade/grade.json").exists()):
        raise ValueError("provider refusal has a different fixture, phase or subsequent grade")
    # These exact receipts jointly bind model exit 1, the upstream monthly-spend refusal,
    # observed rejected quota, the final billed amount and a wrapper with no disk-stop.
    return {"session": PROVIDER_SESSION, "reason": "provider_monthly_spend_limit",
            "settled_usd": "0.21175", "graded": False, "weekly_reset_utc": "2026-11-29T14:00:00Z",
            "model": "claude-sonnet-5-5", "task_sha256": PROVIDER_TASK, "evidence_sha256": PROVIDER_INPUTS}


def recovered_rows(args):
    """Reuse journaled rows from closed ancestors; never synthesize entries for failed attempts."""
    roots = sorted(set(getattr(args, "frozen_predecessor", ())))
    if not any(root.name == PROVIDER_SERIES for root in roots):
        return {}
    result = {}
    for root in roots:
        rows = [json.loads(line) for line in (root / "series.jsonl").read_bytes().splitlines()]
        if len({row["session"] for row in rows}) != len(rows):
            raise ValueError("duplicate predecessor row in recovery")
        result.update({row["session"]: (root, row) for row in rows})
    return result


def check_provider_pair(args, task, repeat, digest):
    if task == "munarium-G4" and repeat == 2 and (
            digest != PROVIDER_TASK or args.model != "claude-sonnet-5-5" or args.heron_part != 2
            or tuple(args.arms) != ("small-map", "default-map")):
        raise ValueError("provider-refused attempt requires the original task, model, repeat and matched arms")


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
