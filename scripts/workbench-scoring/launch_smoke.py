# SPDX-License-Identifier: Apache-2.0
"""Link and exercise one private Windows service image with a sealed provider."""

import argparse
import json
import os
from pathlib import Path
import shutil
import sys
import time

from provision_windows import ROOT, TARGET, load_script


TEST = "service_runtime::workbench_scoring::smoke::score_frozen_pairs_in_service"


def check_file(owner, path, sha256, size=None):
    path = owner.plain(path, regular=True)
    if (size is not None and path.stat().st_size != size) or owner.digest(path) != sha256:
        raise ValueError(f"Smoke input differs: {path}")
    return path


def copy_asset(owner, path, directory):
    destination = directory / path.name
    sha256 = owner.digest(path)
    with path.open("rb") as source, destination.open("xb") as output:
        shutil.copyfileobj(source, output)
    check_file(owner, destination, sha256, path.stat().st_size)
    return {"file": destination.name, "bytes": destination.stat().st_size, "sha256": sha256}


def service_image(owner, log):
    matches = []
    with log.open(encoding="utf-8", errors="replace") as lines:
        for line in lines:
            if not line.startswith("{"):
                continue
            event = json.loads(line)
            if (event.get("reason") == "compiler-artifact"
                    and event["target"]["name"] == "airk_service"
                    and event["profile"]["test"] and event.get("executable")):
                matches.append(Path(event["executable"]))
    if len(matches) != 1:
        raise ValueError("Cargo did not emit exactly one private service test image")
    return owner.plain(matches[0], regular=True)


def require_smoke_selection(owner, executable, directory, environment):
    log = directory / "service-selection.log"
    result = owner.run_owned(
        [executable, "--exact", TEST, "--ignored", "--list"], directory, log, 30, environment,
    )
    if not owner.successful(result):
        raise ValueError("Could not list the pinned Windows scoring smoke test")
    with owner.plain(log, regular=True).open("rb") as source:
        output = source.read(8193)
    selected = [line for line in output.splitlines() if line.endswith(b": test")]
    if len(output) > 8192 or selected != [f"{TEST}: test".encode("ascii")]:
        raise ValueError(f"Expected exactly one ignored Windows scoring smoke test: {TEST}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-env", type=Path, required=True)
    parser.add_argument("--sealed", type=Path, required=True)
    parser.add_argument("--sealed-sha256", required=True)
    parser.add_argument("--export", type=Path, required=True)
    parser.add_argument("--export-sha256", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--cargo-target", type=Path, required=True)
    parser.add_argument("--embedding-root", type=Path, required=True)
    parser.add_argument("--cuda-dll-pins", type=Path)
    parser.add_argument("--cuda-dll-pins-sha256")
    args = parser.parse_args()
    owner = load_script("provision-static-onnx-runtime")
    transfer = load_script("static-runtime-environment")
    base = transfer.load_environment_file(args.base_env, target=TARGET)
    proof = owner.read_json(check_file(owner, args.sealed, args.sealed_sha256))
    directory = args.sealed.parent
    if (proof["schema"] != "airk.private-workbench-windows-static-ort/1"
            or proof["baseline_sha256"] != owner.digest(args.base_env)
            or proof["release_qualification"] is not False):
        raise ValueError("Static provider handoff differs from the local smoke contract")
    archive = proof["archive"]
    archive_path = check_file(owner, owner.child(directory, archive["path"]), archive["sha256"], archive["bytes"])
    environment = {**base, "ORT_LIB_LOCATION": str(archive_path.parent)}
    if proof["environment"] != environment:
        raise ValueError("Static provider environment differs from the verified archive")
    check_file(owner, owner.child(directory, proof["provider_build_file"]), proof["provider_build_sha256"])
    model = owner.read_json(check_file(owner, args.export / "export-receipt.json", args.export_sha256))
    if model["backend"] != proof["backend"]:
        raise ValueError("Export and provider belong to different smoke arms")
    assets = [
        check_file(owner, owner.child(directory / "b/Release", row["file"]), row["sha256"], row["bytes"])
        for row in proof["provider_assets"] if row["file"].endswith(".dll")
    ]
    if proof["backend"] == "cuda":
        if not args.cuda_dll_pins or not args.cuda_dll_pins_sha256:
            parser.error("CUDA requires the explicitly pinned local CUDA and cuDNN DLL roster.")
        roster = owner.read_json(check_file(owner, args.cuda_dll_pins, args.cuda_dll_pins_sha256))
        assets.extend(check_file(owner, Path(row["path"]), row["sha256"], row["bytes"]) for row in roster)
    if len(assets) > 32 or len({path.name.casefold() for path in assets}) != len(assets):
        raise ValueError("Duplicated or oversized runtime DLL roster")

    output = owner.plain(args.output)
    traces = owner.plain(output / "traces")
    temporary = owner.plain(output / "tmp")
    if not output.is_dir() or {path.name for path in output.iterdir()} != {"tmp", "traces"}:
        raise ValueError("Create and audit a fresh output with tmp and traces first.")
    if any(traces.iterdir()) or any(temporary.iterdir()):
        raise ValueError("Smoke child output folders must be empty.")

    env = {**os.environ, **environment, "TEMP": str(temporary), "TMP": str(temporary),
           "PYTHONDONTWRITEBYTECODE": "1", "CARGO_INCREMENTAL": "1",
           "AIRK_BUNDLED_MODEL_DIR": str(args.embedding_root)}
    cargo = shutil.which("cargo.exe")
    if cargo is None:
        raise ValueError("Pinned workspace Cargo is unavailable")
    build = [cargo, "test", "--no-run", "--locked", "--offline", "--timings", "-j", "4",
             "-p", "airk-service", "--lib", "--features", "workbench-scoring-smoke",
             "--target-dir", str(args.cargo_target), "--message-format", "json-render-diagnostics"]
    started = time.monotonic()
    build_log = output / "cargo.log"
    build_result = owner.run_owned(build, ROOT, build_log, 3600, env)
    receipt = {"backend": proof["backend"], "provider_sha256": args.sealed_sha256,
               "export_sha256": args.export_sha256, "build": build_result,
               "cargo_target": str(args.cargo_target), "cargo_incremental": 1,
               "cargo_log_sha256": owner.digest(build_log), "release_qualification": False}
    if owner.successful(build_result):
        image = service_image(owner, build_log)
        image_record = copy_asset(owner, image, output)
        receipt["service_image"] = image_record
        receipt["runtime_dlls"] = [copy_asset(owner, path, output) for path in assets]
        executable = output / image_record["file"]
        require_smoke_selection(owner, executable, output, env)
        receipt["run"] = owner.run_owned(
            [executable, "--exact", TEST, "--ignored", "--nocapture"],
            output, output / "service.log", 600,
            {**env, "ORT_LOG": "verbose", "AIRK_WB_SMOKE_EXPORT": str(args.export),
             "AIRK_WB_SMOKE_EXPORT_SHA256": args.export_sha256,
             "AIRK_WB_SMOKE_PYTHON": sys.executable,
             "CUDA_CACHE_PATH": str(temporary / "cuda"),
             "AIRK_WB_SMOKE_RECEIPTS": str(traces)},
        )
        receipt["service_log_sha256"] = owner.digest(output / "service.log")
    receipt["elapsed_seconds"] = time.monotonic() - started
    owner.write_json(output / "smoke-run.json", receipt)
    return 0 if "run" in receipt and owner.successful(receipt["run"]) else 1


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (KeyError, OSError, ValueError) as error:
        raise SystemExit(f"Service smoke refused: {error}")
