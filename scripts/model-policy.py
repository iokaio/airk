# SPDX-License-Identifier: Apache-2.0
"""Consume the native-owned bundled model policy; never invent model pins."""
import hashlib
import importlib.util
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
POLICY_PATH = ROOT / "fixtures/models/model-policy.json"
NATIVE_POLICY = json.loads(POLICY_PATH.read_bytes())
if NATIVE_POLICY.get("schema") != "airk.minilm.native-policy/3":
    raise ValueError("Native model policy capture is unsupported")
REFERENCE = NATIVE_POLICY["catalog"]


def catalog():
    value = json.loads((ROOT / "crates/airk-retrieval/src/model_catalog.json").read_text(encoding="utf-8"))
    validate_catalog(value)
    return value


def validate_catalog(value):
    # The native capture has passed the owning Rust validator's independent
    # refusal cases. Exact parsed equality preserves every native policy field.
    if value != REFERENCE:
        raise ValueError("Model catalog differs from reviewed native trained policy")


def approved_profile(identifier):
    profiles = [profile for profile in catalog()["profiles"] if profile["id"] == identifier]
    if len(profiles) != 1:
        raise ValueError("Unknown native-approved model profile")
    return profiles[0]


def approved_engine(identifier):
    return approved_profile(identifier)["runtime"].split("/", 1)[0]


def verify_model_smoke(report):
    path = Path(__file__).with_name("split_receipts.py")
    spec = importlib.util.spec_from_file_location("airk_split_receipts", path)
    receipts = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(receipts)
    receipts.validate_model_smoke(report)
    profile = approved_profile(report["profile"])
    catalog_bytes = (ROOT / "scripts/workbench-scoring/gte-catalog.json").read_bytes()
    scorer = json.loads(catalog_bytes)
    if (report["engine"] + "/" + report["candle_version"] != profile["runtime"]
            or report["weight_sha256"] != profile["manifest"]["model_sha256"]
            or report["scorer"]["catalog_sha256"] != hashlib.sha256(catalog_bytes).hexdigest()
            or report["scorer"]["model"] != scorer["model"] or report["scorer"]["revision"] != scorer["revision"]):
        raise ValueError("Embedded smoke differs from the reviewed model catalogs")
    return report


def verify_embedded(report):
    expected = catalog()
    if report.get("schema") != 1 or report.get("fp32_included") is not False:
        raise ValueError("Helper did not verify its complete approved model inventory")
    scorer = json.loads((ROOT / "scripts/workbench-scoring/gte-catalog.json").read_bytes())
    expected_scorer = [{"name": row["path"], "bytes": row["bytes"], "sha256": row["sha256"]} for row in scorer["files"]]
    if report.get("scorer_assets") != expected_scorer:
        raise ValueError("Scorer inventory differs from the approved catalog")
    profiles = report.get("profiles", [])
    ids = {p["id"] for p in expected["profiles"]}
    if len(profiles) != len(ids) or {p.get("id") for p in profiles} != ids:
        raise ValueError("Helper contains an unexpected model inventory")
    for profile in profiles:
        reference = next(p for p in expected["profiles"] if p["id"] == profile["id"])
        if (profile.get("manifest") != reference["manifest"] or profile.get("assets") != reference["assets"]
                or profile.get("precision") != reference["precision"]):
            raise ValueError("Embedded model differs from approved manifest")
    return report
