# SPDX-License-Identifier: Apache-2.0
"""Build the private static ORT archive from a completed native provider build."""

import argparse
import copy
import json
import os
from pathlib import Path
import sys
import time

from provision_windows import TARGET, load_script


EP_FILES = {
    "cuda": ("onnxruntime_providers_shared.dll", "onnxruntime_providers_cuda.dll"),
    "webgpu": ("onnxruntime_providers_webgpu.lib", "dxcompiler.dll", "dxil.dll"),
}
EP_FILES["dual"] = EP_FILES["cuda"] + EP_FILES["webgpu"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-env", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--build-receipt", default="build.json")
    args = parser.parse_args()

    owner = load_script("provision-static-onnx-runtime")
    transfer = load_script("static-runtime-environment")
    aggregate = load_script("static-onnx-aggregate")
    environment = transfer.load_environment_file(args.base_env, target=TARGET)
    checked = owner.read_json(args.base_env)
    destination = owner.plain(args.output)
    if Path(args.build_receipt).name != args.build_receipt:
        parser.error("Build receipt must be a filename inside the provider directory.")
    build_path = owner.child(destination, args.build_receipt)
    proof = owner.read_json(build_path)
    baseline = owner.digest(args.base_env)
    if (proof["stage"] != "build" or proof["baseline_sha256"] != baseline
            or proof["toolchain"] != checked["receipt"]["toolchain"]
            or proof["ort_commit"] != checked["receipt"]["upstream_commit"]
            or not owner.successful(proof["result"])):
        raise ValueError("Completed provider build is absent or differs from the base receipt")
    required = EP_FILES[proof["backend"]]
    build = destination / "b/Release"
    ninja = owner.plain(build / "build.ninja", regular=True)
    if owner.digest(ninja) != proof["build.ninja_sha256"]:
        raise ValueError("Native build graph differs from the completed build")
    webgpu = proof["backend"] in ("webgpu", "dual")
    roots = owner.STATIC_COMPONENTS + (("providers_webgpu",) if webgpu else ())
    paths = aggregate.runtime_closure(ninja.read_text(encoding="utf-8"), roots, True, owner.relative_name)
    records = {row["file"]: row for row in proof["native_outputs"]}

    def verified(name):
        entry = records[name]
        path = owner.plain(owner.child(build, name), regular=True)
        if path.stat().st_size != entry["bytes"] or owner.digest(path) != entry["sha256"]:
            raise ValueError(f"Native build output differs: {name}")
        return path, entry

    libraries = []
    for name in paths:
        path, entry = verified(name)
        with path.open("rb") as source:
            if source.read(8) != b"!<arch>\n":
                raise ValueError(f"Native archive header differs: {name}")
        libraries.append({"path": path.relative_to(destination).as_posix(),
                          "bytes": entry["bytes"], "sha256": entry["sha256"]})
    if sum(row["bytes"] for row in libraries) > aggregate.MAX_ARCHIVE:
        raise ValueError("Native static archive input bound exceeded")
    provider_assets = [verified(name)[1] for name in required]

    # Reuse the canonical static owner's actual MSVC archive invocation.
    invocation = aggregate.invocation(destination, TARGET, checked, {"inputs": libraries}, owner)
    aggregate_dir = destination / "aggregate"
    if not aggregate_dir.is_dir() or any(aggregate_dir.iterdir()):
        raise ValueError("Create and audit an empty aggregate directory before sealing.")
    response = invocation["response"]
    with response.open("x", encoding="utf-8", newline="\n") as output:
        output.write(invocation["text"])
    argv = invocation["argv"]
    env = {**os.environ, **environment, "TEMP": str(destination / "tmp"),
           "TMP": str(destination / "tmp"), "PYTHONDONTWRITEBYTECODE": "1"}
    started = time.monotonic()
    runner = owner.windows_command(argv, checked["receipt"]["toolchain"], destination, "seal")
    result = owner.run_owned(runner, destination, destination / "logs/seal.log", 300, env)
    if not owner.successful(result):
        raise ValueError("The native static archive command failed or descendants were unsettled")
    for name in paths:
        verified(name)
    for name in required:
        verified(name)
    new_environment = copy.deepcopy(environment)
    new_environment["ORT_LIB_LOCATION"] = str(aggregate_dir)
    receipt = {
        "schema": "airk.private-workbench-windows-static-ort/1", "backend": proof["backend"],
        "baseline_sha256": baseline, "provider_build_sha256": owner.digest(build_path),
        "provider_build_file": args.build_receipt,
        "response_sha256": owner.digest(response), "tool": owner.tool_record(invocation["tool"]),
        "command": result, "elapsed_seconds": time.monotonic() - started,
        "inputs": libraries, "provider_assets": provider_assets,
        "archive": aggregate.output_row(destination, TARGET, owner),
        "system_link_libraries": ["dxguid"] if webgpu else [],
        "environment": new_environment, "release_qualification": False,
    }
    owner.write_json(destination / "sealed-provider.json", receipt)
    print(json.dumps({"backend": receipt["backend"], "archive": receipt["archive"]}))


if __name__ == "__main__":
    try:
        main()
    except (KeyError, OSError, ValueError) as error:
        print(f"Static provider archive refused: {error}", file=sys.stderr)
        raise SystemExit(1)
