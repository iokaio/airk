# SPDX-License-Identifier: Apache-2.0
"""Generate a synthetic Windows pair qualification for the offline admission tests."""

import argparse
import hashlib
import json
from pathlib import Path

import generate as sigstore
from cryptography.hazmat.primitives import serialization


ROOT = Path(__file__).resolve().parents[5]
RELEASE = "v1.9.0"
TARGET = "x86_64-pc-windows-msvc"
TAG_URL = f"{sigstore.REPO}/releases/download/{RELEASE}/"
FIT = {
    "class": "nvidia-discrete", "vendor": "nvidia",
    "device_id": "10de-2230-145a10de-a1", "driver": "32.0.15.5763", "unified": False,
}


def compact(value):
    return json.dumps(value, separators=(",", ":")).encode()


def pin(data):
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def profile_fixture():
    source = json.loads(
        (ROOT / "scripts/workbench-scoring/qwen-06b-source-lock.json").read_bytes())
    pins = {
        row["file"]: {"bytes": row["bytes"], "sha256": row["sha256"]}
        for row in source["files"]
    }
    compiler = pin(b"test compiler descriptor")
    assets = [
        ("LICENSE", "notice", pins["LICENSE"]),
        ("QWEN-ATTRIBUTION.txt", "notice", pin(b"synthetic attribution")),
        ("compiler.json", "compiler", compiler),
        ("model.onnx", "model", pin(b"synthetic graph")),
        ("tokenizer.json", "tokenizer", pins["tokenizer.json"]),
        ("weights.bin", "external_weights", pin(b"synthetic weights")),
    ]
    return {
        "profile_id": f"workbench-qwen3-reranker-0.6b-cuda-w8-fp16-{TARGET}-v1",
        "publisher": source["publisher"],
        "source_revision": source["revision"],
        "source": [{"name": name, "pin": pins[name]} for name in sorted(pins)],
        "exporter_sha256": "31" * 32,
        "tokenizer_sha256": pins["tokenizer.json"]["sha256"],
        "compiler_sha256": compiler["sha256"],
        "target": TARGET,
        "fit": FIT,
        "runtime": {"backend": "cuda", "runtime_build_sha256": "32" * 32,
                    "provider_build_sha256": "33" * 32, "abi_sha256": "34" * 32},
        "task": "airk.workbench.passage-relevance/1",
        "readout": "qwen_no_yes_logits/1",
        "policy_sha256": "35" * 32,
        "limits": {"max_candidates": 8, "max_pair_tokens": 1024, "max_total_tokens": 8192,
                   "warm_ms": 2000, "cold_ms": 10000,
                   "min_free_device_bytes": 16 << 30, "min_free_host_bytes": 8 << 30,
                   "max_peak_device_bytes": 12 << 30, "max_peak_host_bytes": 6 << 30,
                   "peak_disk_bytes": 16 << 30},
        "assets": [{"asset": {"name": name, "role": role, **identity},
                    "parts": [{"url": TAG_URL + name, **identity}]}
                   for name, role, identity in assets],
        "notices": [{"name": name, "pin": identity} for name, role, identity in assets if role == "notice"],
    }


def generate(output):
    profile = profile_fixture()
    catalog = compact({
        "schema": "airk.workbench.scoring-catalog/1", "release_tag": RELEASE,
        "target": TARGET, "profiles": [profile], "unverified_radeon": True, "unverified_shared_memory": True,
    })
    fields = [b"airk.workbench.scoring-profile/1", compact(profile)]
    profile_digest = hashlib.sha256(
        b"AIRK-DIGEST-1\0" + b"".join(len(field).to_bytes(8, "big") + field for field in fields)
    ).hexdigest()
    proof = compact({
        "schema": "airk.workbench.scoring-qualification/1",
        "binding": {"release_tag": RELEASE, "source_commit": sigstore.COMMIT,
                    "source_tree": sigstore.TREE, "run_id": 1234, "run_attempt": 2,
                    "target": TARGET, "service": pin(b"synthetic signed service"),
                    "client": pin(b"synthetic signed client"),
                    "build_sha256": pin(b"synthetic build receipt")["sha256"],
                    "catalog_sha256": pin(catalog)["sha256"]},
        "rows": [{"profile_id": profile["profile_id"], "profile_sha256": profile_digest,
                  "target": TARGET, "backend": "cuda", "memory_class": "discrete", "disposition": "qualified",
                  "evidence": [{"name": "review.json", "pin": pin(b"synthetic review")}]}],
    })
    payload = compact({
        "_type": "https://in-toto.io/Statement/v1",
        "subject": [{"name": "scoring-qualification.json",
                     "digest": {"sha256": pin(proof)["sha256"]}}],
        "predicateType": f"{sigstore.REPO}/attestations/scoring-qualification/v1",
        "predicate": {"releaseTag": RELEASE, "target": TARGET, "sourceCommit": sigstore.COMMIT,
                      "sourceTree": sigstore.TREE, "invocationId": sigstore.INVOCATION},
    })
    ca_key, ct_key, rekor_key, leaf_key = (sigstore.key() for _ in range(4))
    ca = sigstore.make_ca(ca_key)
    root = {
        "mediaType": "application/vnd.dev.sigstore.trustedroot+json;version=0.1",
        "certificateAuthorities": [{
            "uri": "https://fulcio.scoring-fixture.invalid",
            "certChain": {"certificates": [{"rawBytes": sigstore.b64(
                ca.public_bytes(serialization.Encoding.DER))}]},
            "validFor": {"start": "2025-01-01T00:00:00Z"},
        }],
        "tlogs": [sigstore.log_row(sigstore.LOG, rekor_key)],
        "ctlogs": [sigstore.log_row("ct.scoring-fixture.invalid", ct_key)],
    }
    envelope, signature = sigstore.dsse(leaf_key, payload)
    set_data = {"catalog": json.loads(catalog), "proof": json.loads(proof), "root": root}
    for ref in ("main", "staging"):
        workflow = f"{sigstore.REPO}/.github/workflows/github-release.yml@refs/heads/{ref}"
        leaf = sigstore.make_leaf(ca, ca_key, ct_key, leaf_key, workflow, "1418150478")
        set_data[ref] = {
            "mediaType": "application/vnd.dev.sigstore.bundle.v0.3+json",
            "dsseEnvelope": envelope,
            "verificationMaterial": {
                "certificate": {"rawBytes": sigstore.b64(
                    leaf.public_bytes(serialization.Encoding.DER))},
                "tlogEntries": [sigstore.transparency(rekor_key, leaf, envelope, signature, payload)],
            },
        }
    output.write_bytes(compact(set_data) + b"\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    generate(parser.parse_args().output)
