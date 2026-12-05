# SPDX-License-Identifier: Apache-2.0
"""Verify the source and image binding of a retained Windows runtime observation."""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CAMPAIGN = ROOT / "artifacts/v190/final-plan/exec-20261116T052942Z"
ASSEMBLY = "74fb838eca96803b489e7462c9aa87241c88bb610bb0d7c53948987c8032f8ef"
PRODUCT_SOURCE = "31dc8ddd6bbe01895d3ceddc1405810738c4c205a22ef24c07b50bcae57dffae"
SELECTOR = ("inference_engine::pool::arbiter::qualification::software_v2::cuda_qualification::"
            "emit_nonactivating_windows_product_runtime")
RETRIEVAL = "crates/airk-retrieval/src/arbiter/runtime/"
SOURCES = ("crates/airk-inference/src/inference_engine/pool/arbiter/qualification/software_v2/cuda_qualification.rs",
           RETRIEVAL+"cuda.rs", RETRIEVAL+"cuda/windows.rs", RETRIEVAL+"cuda/provenance/projection.rs",
           RETRIEVAL+"cuda/provenance/projection/product_fresh.rs")


def require(value, reason):
    if not value:
        raise ValueError(reason)


def checked_image(base, build, image, audit):
    record = base.read(build["path"], 32 << 20)
    command = record["command"]
    require(record["schema"] == "airk-readiness-command/1" and record["passed"] is True
            and record["inputs_unchanged"] is True and record["exit_code"] == 0
            and all(item in command for item in ["test", "airk-inference", "--no-run",
                                                "--all-features", "--message-format=json"]),
            "current stable all-feature Inference test build required")
    relative = record["log"]
    require(relative and relative == Path(relative).name, "build log sibling required")
    log = Path(build["path"]).with_name(relative)
    audit([log, *[ROOT / name for name in SOURCES]])
    native = record["groups"]["native"]["files"]
    for name in SOURCES:
        require(base.digest(ROOT / name) == native[name], "current native product emitter differs")
    require(0 < log.stat().st_size <= 32 << 20, "bounded Cargo JSON log required")
    with log.open(encoding="utf-8") as stream:
        events = (json.loads(line) for line in stream if line.startswith("{"))
        paths = [Path(event["executable"]) for event in events if event.get("reason") == "compiler-artifact"
                 and event["target"]["name"] == "airk_inference" and event["profile"]["test"] is True
                 and event.get("executable")]
    require(len(paths) == 1, "unique linked Inference image required")
    audit(paths)
    linked = base.pin(paths[0])
    require(all(linked[k] == image[k] for k in ("sha256", "bytes")), "linked native image drift")
    return {"log": base.pin(log), "artifact": linked, "native_group": record["groups"]["native"]["sha256"],
            "sources": {name: native[name] for name in SOURCES}}


if __name__ == "__main__":
    raise SystemExit("No current optional CUDA provider receipt producer. Existing receipt verification remains separate.")
