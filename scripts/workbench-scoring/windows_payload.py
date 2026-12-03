# SPDX-License-Identifier: Apache-2.0
"""Check the independently approved staging-only Windows provider payload."""

import hashlib
import json
import os
from pathlib import Path
import re
import stat


TARGET = "x86_64-pc-windows-msvc"
WORKFLOW = "iokaio/airk/.github/workflows/github-release.yml@refs/heads/staging"
MANIFEST = "scoring-runtime.json"
NATIVE_BUNDLE = (
    "onnxruntime_providers_shared.dll", "onnxruntime_providers_cuda.dll", "dxcompiler.dll", "dxil.dll",
    "cublas64_12.dll", "cublasLt64_12.dll", "cudart64_12.dll", "cufft64_11.dll", "curand64_10.dll",
    "nvrtc64_120_0.dll", "nvrtc-builtins64_128.dll",
    "cudnn64_9.dll", "cudnn_adv64_9.dll", "cudnn_cnn64_9.dll", "cudnn_engines_precompiled64_9.dll",
    "cudnn_engines_runtime_compiled64_9.dll", "cudnn_graph64_9.dll", "cudnn_heuristic64_9.dll",
    "cudnn_ops64_9.dll",
)
NOTICES = tuple(f"notices/workbench-scoring/{name}.txt"
                for name in ("onnxruntime", "dawn", "dxcompiler", "cuda", "cudnn"))


def staging_context(runner):
    expected = {
        "GITHUB_ACTIONS": "true", "GITHUB_REPOSITORY": "iokaio/airk",
        "GITHUB_REPOSITORY_ID": "1418150478", "GITHUB_REPOSITORY_OWNER_ID": "152147161",
        "GITHUB_EVENT_NAME": "workflow_dispatch", "GITHUB_REF": "refs/heads/staging",
        "GITHUB_WORKFLOW_REF": WORKFLOW, "RUNNER_ENVIRONMENT": runner,
    }
    if (any(os.environ.get(key) != value for key, value in expected.items())
            or os.environ.get("GITHUB_WORKFLOW_SHA") != os.environ.get("GITHUB_SHA")
            or not re.fullmatch(r"[0-9a-f]{40}", os.environ.get("GITHUB_SHA", ""))
            or any(not re.fullmatch(r"[1-9][0-9]*", os.environ.get("GITHUB_" + name, ""))
                   for name in ("RUN_ID", "RUN_ATTEMPT"))):
        raise ValueError("Windows scoring candidate requires the approved staging workflow attempt")


def checked(path, is_file=True):
    path = Path(os.path.abspath(path))
    for part in (path, *path.parents):
        info = part.lstat()
        if stat.S_ISLNK(info.st_mode) or getattr(info, "st_file_attributes", 0) & 0x400:
            raise ValueError(f"Linked scoring path: {part}")
    if is_file and (not stat.S_ISREG(path.lstat().st_mode) or path.stat().st_nlink != 1):
        raise ValueError(f"Expected a regular single-link scoring file: {path}")
    if not is_file and not path.is_dir():
        raise ValueError(f"Expected a scoring directory: {path}")
    return path


def sha(value):
    if not isinstance(value, str) or not re.fullmatch(r"[0-9a-f]{64}", value):
        raise ValueError("Expected a lowercase SHA-256 scoring pin")
    return value


def setting(name):
    return sha(os.environ.get(name))


def read_pin(path, expected=None, limit=2 << 20):
    path = checked(path)
    with path.open("rb") as source:
        data = source.read(limit + 1)
    if not data or len(data) > limit:
        raise ValueError(f"Scoring receipt exceeds its size bound: {path.name}")
    pin = {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}
    if expected is not None and sha(expected) != pin["sha256"]:
        raise ValueError(f"Scoring receipt differs from its independent pin: {path.name}")
    return data, pin


def file_pin(path, limit):
    path = checked(path)
    with path.open("rb") as source:
        before = os.fstat(source.fileno())
        if not 0 < before.st_size <= limit:
            raise ValueError(f"Scoring input exceeds its size bound: {path.name}")
        digest = hashlib.file_digest(source, "sha256").hexdigest()
        after = os.fstat(source.fileno())
    if (before.st_size, before.st_mtime_ns) != (after.st_size, after.st_mtime_ns):
        raise ValueError(f"Scoring input changed during hashing: {path.name}")
    return {"bytes": before.st_size, "sha256": digest}


def parse(data):
    def unique(pairs):
        result = dict(pairs)
        if len(result) != len(pairs):
            raise ValueError("Duplicate scoring JSON key")
        return result
    return json.loads(data, object_pairs_hook=unique)


def manifest(data):
    row = parse(data)
    if (set(row) != {"schema", "sealed_sha256", "provider_build_sha256", "catalog_sha256", "files"}
            or row["schema"] != "airk.workbench.windows-runtime/1"
            or set(row["files"]) != set(NATIVE_BUNDLE + NOTICES)):
        raise ValueError("Windows scoring provider and notice roster differs")
    for name in ("sealed_sha256", "provider_build_sha256", "catalog_sha256"):
        sha(row[name])
    for name, pin in row["files"].items():
        limit = 2 << 20 if name in NOTICES else 1 << 30
        if (set(pin) != {"bytes", "sha256"} or type(pin["bytes"]) is not int
                or not 0 < pin["bytes"] <= limit):
            raise ValueError(f"Invalid scoring payload pin: {name}")
        sha(pin["sha256"])
    # Leave room for the hosted signing job's transfer, restore and signed copies.
    if sum(pin["bytes"] for pin in row["files"].values()) > 3 << 30:
        raise ValueError("Windows scoring provider payload exceeds the signing transfer budget")
    return row


def verify_payload(runtime, target, build, files):
    runner = os.environ.get("RUNNER_ENVIRONMENT")
    if runner not in {"self-hosted", "github-hosted"} or target != TARGET:
        raise ValueError("Scoring Windows payload requires the staging pipeline")
    staging_context(runner)
    data, pin = read_pin(runtime / MANIFEST, setting("AIRK_SCORING_RUNTIME_SHA256"))
    row = manifest(data)
    if (row["catalog_sha256"] != setting("AIRK_SCORING_CATALOG_SHA256")
            or build["static_ort"] != static_receipt(row, pin["sha256"])):
        raise ValueError("Scoring build and provider runtime identities differ")
    for name, expected in row["files"].items():
        if files.get(name) != expected["sha256"] or checked(runtime / name).stat().st_size != expected["bytes"]:
            raise ValueError(f"Scoring runtime payload differs: {name}")
    return (MANIFEST, *row["files"])


def static_receipt(row, manifest_sha256):
    return {"target": TARGET, "build_receipt_sha256": row["provider_build_sha256"],
            "static_link_closure_sha256": row["sealed_sha256"], "verified_inputs_sha256": manifest_sha256}
