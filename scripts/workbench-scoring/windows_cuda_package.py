# SPDX-License-Identifier: Apache-2.0
"""Produce the Decision 76 Windows CUDA payload for the service runtime builder.

Inputs are a completed provision_windows.py CUDA build (with prepare-source
patches and a seal_windows.py static archive), the two provider DLLs signed by
the C10 local signing adapter, the installed CUDA 12.8 toolkit and the
NVIDIA-checksummed cuDNN 9.10.2 archive extraction. The Rust producer example
(airk-retrieval `windows_cuda_descriptor`) reads the exact images with the
loader's PE parser and emits the descriptor and public provenance.

The output directory holds the staged roster (descriptor, provenance, notices
and signed providers) and `decision76-receipt.json`. build-service-runtime.py
consumes that receipt through `--cuda-decision76`. NVIDIA images are hashed
for the descriptor but never copied into the output.

    python -B scripts/workbench-scoring/windows_cuda_package.py produce \
        --ort-build target/gpu-cuda/ort --signed-providers <dir> \
        --cuda-root "C:/Program Files/NVIDIA GPU Computing Toolkit/CUDA/v12.8" \
        --cudnn-archive <cudnn-windows-x86_64-9.10.2.21_cuda12-archive.zip> \
        --cudnn-root <extracted archive> --frontend <cudnn frontend> --output <empty dir>
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
SCHEMA = "airk.workbench.windows-cuda-decision76/1"
PROVIDERS = ("onnxruntime_providers_shared.dll", "onnxruntime_providers_cuda.dll")
TOOLKIT = ("cublasLt64_12.dll", "cublas64_12.dll", "cudart64_12.dll", "cufft64_11.dll",
           "curand64_10.dll", "nvrtc-builtins64_128.dll", "nvrtc64_120_0.dll")
CUDNN = ("cudnn64_9.dll", "cudnn_graph64_9.dll", "cudnn_ops64_9.dll", "cudnn_adv64_9.dll",
         "cudnn_cnn64_9.dll", "cudnn_engines_precompiled64_9.dll",
         "cudnn_engines_runtime_compiled64_9.dll", "cudnn_heuristic64_9.dll")
CUDNN_ARCHIVE_SHA256 = "c1a4567d822ebda7373fa1f19255dff4942302de741f830160b6c7d1fb31af23"
CUDNN_ARCHIVE_URL = ("https://developer.download.nvidia.com/compute/cudnn/redist/cudnn/windows-x86_64/"
                     "cudnn-windows-x86_64-9.10.2.21_cuda12-archive.zip")
ORT_COMMIT = "f2c39fe2f838cf35ce7da92824f5a5e3ee6e88a7"
ORT_URL = "https://codeload.github.com/microsoft/onnxruntime/tar.gz/" + ORT_COMMIT
OPTIONS = ("onnxruntime_USE_CUDA", "onnxruntime_BUILD_SHARED_LIB", "onnxruntime_BUILD_CUDA_EP_AS_PLUGIN",
           "CMAKE_CUDA_ARCHITECTURES", "onnxruntime_USE_MEMORY_EFFICIENT_ATTENTION",
           "onnxruntime_USE_FLASH_ATTENTION", "CMAKE_BUILD_TYPE")
STATIC_KEYS = {"LIBONNXRUNTIME_NO_PKG_CONFIG", "ORT_SKIP_DOWNLOAD", "ORT_PREFER_DYNAMIC_LINK",
               "ORT_LIB_LOCATION", "ORT_LIB_PROFILE"}


def digest(path):
    hasher = hashlib.sha256()
    with open(path, "rb") as source:
        for block in iter(lambda: source.read(1 << 20), b""):
            hasher.update(block)
    return hasher.hexdigest()


def compact(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")


def read_json(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))


def regular(path):
    path = Path(path)
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"Expected a regular file: {path}")
    return path


def file_row(path):
    path = regular(path)
    return {"name": path.name.lower(), "bytes": path.stat().st_size, "sha256": digest(path)}


def inventory(root, names=None):
    """Sorted relative path, length and SHA-256 rows for a directory or a fixed name list."""
    root = Path(root)
    paths = [root / name for name in names] if names else sorted(p for p in root.rglob("*") if p.is_file())
    rows = [[p.relative_to(root).as_posix(), regular(p).stat().st_size, digest(p)] for p in paths]
    return sorted(rows), hashlib.sha256(compact(sorted(rows))).hexdigest()


def cmake_options(cache):
    values = {}
    for line in Path(cache).read_text(encoding="utf-8", errors="replace").splitlines():
        match = re.match(r"^([A-Za-z0-9_]+):[A-Z]+=(.*)$", line)
        if match and match[1] in OPTIONS:
            values[match[1]] = match[2]
    missing = set(OPTIONS) - set(values)
    if missing:
        raise ValueError("CMake cache lacks options: " + ", ".join(sorted(missing)))
    return [{"name": name, "value": values[name]} for name in OPTIONS]


def tool(name, record, version=None, kind=None):
    path = regular(record["path"])
    if digest(path) != record["sha256"]:
        raise ValueError(f"Build tool changed since the build: {name}")
    row = {"name": name, "version": version, "version_kind": kind,
           "bytes": path.stat().st_size, "sha256": record["sha256"]}
    return row


def produce(args):
    build = Path(args.ort_build).resolve()
    output = Path(args.output).resolve()
    if not output.is_dir() or any(output.iterdir()):
        raise ValueError("Create and audit an empty output directory first.")
    if Path(args.build_receipt).name != args.build_receipt:
        raise ValueError("Build receipt must be a filename inside the provider build")
    proof_path = regular(build / args.build_receipt)
    proof = read_json(proof_path)
    sealed_path = regular(build / "sealed-provider.json")
    sealed = read_json(sealed_path)
    patches_path = regular(build / "source-patches.json")
    patches = read_json(patches_path)
    configure_path = regular(build / "configure.json")
    configure = read_json(configure_path)
    if proof["backend"] != "cuda" or proof["stage"] != "build" or sealed["backend"] != "cuda":
        raise ValueError("Expected a sealed CUDA provider build")
    if (sealed["provider_build_sha256"] != digest(proof_path)
            or sealed["provider_build_file"] != args.build_receipt):
        raise ValueError("Seal receipt does not bind this build receipt")
    if set(sealed["environment"]) != STATIC_KEYS:
        raise ValueError("Sealed static environment keys differ")
    archive = regular(Path(sealed["environment"]["ORT_LIB_LOCATION"]) / "onnxruntime.lib")
    archive_row = file_row(archive)
    archive_row["name"] = "onnxruntime.lib"
    if archive_row["sha256"] != sealed["archive"]["sha256"]:
        raise ValueError("Static archive differs from its seal receipt")
    built = {row["file"].rsplit("/", 1)[-1]: row for row in proof["native_outputs"]}

    signed = Path(args.signed_providers).resolve()
    images, provider_rows = [], {}
    for name in PROVIDERS:
        path = regular(signed / name)
        row = file_row(path)
        if row["sha256"] == built[name]["sha256"]:
            raise ValueError(f"Provider is not a signed copy: {name}")
        provider_rows[name] = row
        images.append({"name": name, "path": str(path)})
    cuda_bin = Path(args.cuda_root) / "bin"
    for name in TOOLKIT:
        images.append({"name": name.lower(), "path": str(regular(cuda_bin / name))})
    if digest(regular(args.cudnn_archive)) != CUDNN_ARCHIVE_SHA256:
        raise ValueError("cuDNN archive differs from NVIDIA's published SHA-256")
    cudnn_bin = Path(args.cudnn_root) / "bin"
    for name in CUDNN:
        images.append({"name": name, "path": str(regular(cudnn_bin / name))})

    cuda_rows, cuda_inventory = inventory(Path(args.cuda_root), ["version.json"] + [f"bin/{n}" for n in TOOLKIT])
    frontend_rows, frontend_inventory = inventory(args.frontend)
    version = read_json(Path(args.cuda_root) / "version.json")["cuda"]["version"]
    if version != "12.8.1":
        raise ValueError("Pinned CUDA toolkit is 12.8.1")
    source_archive = regular(Path(sealed["environment"]["ORT_LIB_LOCATION"]).parent / "downloads/source.tar.gz") \
        if (Path(sealed["environment"]["ORT_LIB_LOCATION"]).parent / "downloads/source.tar.gz").exists() \
        else regular(Path(patches["base_source"]).parent / "downloads/source.tar.gz")
    ort_source = digest(source_archive)

    # Notices are AIRK-shipped text only; component sources stay outside the package.
    notices, legal = [], []

    def notice(component, original, source_path):
        source_path = regular(source_path)
        leaf = source_path.name.lower()
        name = f"airk-cuda-notice-{component}-{leaf}"
        if not name.endswith((".txt", ".md", ".html")):
            name += ".txt"
        shutil.copyfile(source_path, output / name)
        legal.append({"component": component, "file": file_row(output / name) | {"name": name},
                      "original_source_sha256": original})
        notices.append(name)

    base_source = Path(patches["base_source"])
    notice("onnxruntime", ort_source, base_source / "LICENSE")
    notice("onnxruntime", ort_source, base_source / "ThirdPartyNotices.txt")
    notice("cuda", cuda_inventory, Path(args.cuda_root) / "EULA.txt")
    notice("cudnn", CUDNN_ARCHIVE_SHA256, Path(args.cudnn_root) / "LICENSE")
    notice("cudnn_frontend", frontend_inventory, Path(args.frontend) / "LICENSE.txt")

    toolchain = proof["toolchain"]
    nvcc = cuda_bin / "nvcc.exe"
    provenance = {
        "schema": "airk.native.cuda-runtime-provenance/1",
        "target": "x86_64-pc-windows-msvc",
        "ort_version": "1.30.0",
        "static_core_build": digest(sealed_path),
        "producer_script_sha256": proof["producer_sha256"],
        "producer_lock_sha256": proof["provider_lock_sha256"],
        "verifier_sha256": digest(ROOT / "scripts/workbench-scoring/seal_windows.py"),
        "build_proof_sha256": digest(proof_path),
        "configure_argv_sha256": hashlib.sha256(compact(configure["command"])).hexdigest(),
        "legal_inventory_sha256": hashlib.sha256(compact(sorted(legal, key=lambda r: r["file"]["name"]))).hexdigest(),
        "legal_owner_sha256": digest(Path(__file__)),
        "historical_failed_parent": None,
        "aggregate": {"file": archive_row, "proof_sha256": digest(proof_path),
                      "receipt_sha256": digest(sealed_path), "plan_sha256": digest(patches_path)},
        "components": [
            {"name": "onnxruntime", "version": "1.30.0", "upstream_sha1": ORT_COMMIT,
             "source_revision": ORT_COMMIT, "original_url": ORT_URL, "source_kind": "archive",
             "source_sha256": ort_source, "inventory_sha256": None,
             "source_changes": [row["sha256"] for row in patches["patches"]]},
            {"name": "cuda", "version": version, "upstream_sha1": None, "source_revision": None,
             "original_url": None, "source_kind": "installed_toolkit_inventory",
             "source_sha256": cuda_inventory, "inventory_sha256": cuda_inventory, "source_changes": []},
            {"name": "cudnn", "version": "9.10.2.21", "upstream_sha1": None, "source_revision": None,
             "original_url": CUDNN_ARCHIVE_URL, "source_kind": "archive",
             "source_sha256": CUDNN_ARCHIVE_SHA256, "inventory_sha256": None, "source_changes": []},
            {"name": "cudnn_frontend", "version": None, "upstream_sha1": None, "source_revision": None,
             "original_url": None, "source_kind": "installed_toolkit_inventory",
             "source_sha256": frontend_inventory, "inventory_sha256": frontend_inventory,
             "source_changes": []},
        ],
        "tools": [
            tool("compiler", toolchain["compiler"], toolchain["msvc_toolset"], "msvc-toolset"),
            tool("cmake", toolchain["cmake"], toolchain["cmake"]["version"], "reported-tool-version"),
            tool("ninja", toolchain["ninja"], toolchain["ninja"]["version"], "reported-tool-version"),
            tool("nvcc", {"path": str(nvcc), "sha256": digest(nvcc)}, "12.8.93", "reported-tool-version"),
            tool("archiver", sealed["tool"]) if "path" in sealed.get("tool", {}) else None,
        ],
        "options": cmake_options(build / "b/Release/CMakeCache.txt"),
        "legal": sorted(legal, key=lambda r: r["file"]["name"]),
    }
    provenance["tools"] = [row for row in provenance["tools"] if row]
    request = {"static_core_build": provenance["static_core_build"], "provenance": provenance,
               "images": images}
    request_path = output.parent / (output.name + "-request.json")
    request_path.write_text(json.dumps(request, indent=2), encoding="utf-8")

    command = [str(Path(args.producer).resolve()), str(request_path), str(output)]
    result = subprocess.run(command, check=True, capture_output=True, text=True)
    descriptor_sha256 = result.stdout.strip()
    if digest(output / "airk-cuda-runtime.json") != descriptor_sha256:
        raise ValueError("Producer descriptor digest differs from its output")
    for name in PROVIDERS:
        shutil.copyfile(signed / name, output / name)
        if digest(output / name) != provider_rows[name]["sha256"]:
            raise ValueError(f"Staged provider differs: {name}")
    files = {path.name: digest(path) for path in sorted(output.iterdir())}
    vendor = [name for name in files if name.lower() in {n.lower() for n in TOOLKIT + CUDNN}]
    if vendor:
        raise ValueError("NVIDIA images must never be staged: " + ", ".join(vendor))
    receipt = {
        "schema": SCHEMA,
        "descriptor": {"name": "airk-cuda-runtime.json", "sha256": descriptor_sha256},
        "static_core_build": provenance["static_core_build"],
        "environment": sealed["environment"],
        "static_archive": archive_row,
        "files": files,
        "request_sha256": digest(request_path),
        "producer": {"path": str(Path(args.producer).resolve()), "sha256": digest(args.producer)},
        "cuda_inventory": cuda_rows, "cudnn_archive_sha256": CUDNN_ARCHIVE_SHA256,
        "frontend_inventory_sha256": frontend_inventory,
        "activation": False, "qualification": False,
    }
    receipt_path = output.parent / (output.name + "-receipt.json")
    receipt_path.write_text(json.dumps(receipt, indent=2, sort_keys=True), encoding="utf-8")
    print(json.dumps({"receipt": str(receipt_path), "receipt_sha256": digest(receipt_path),
                      "descriptor_sha256": descriptor_sha256,
                      "static_core_build": provenance["static_core_build"]}))


def verify_receipt(path, expected_sha256):
    """Reopen a producer receipt and its staged roster for the runtime builder."""
    path = regular(path)
    if digest(path) != expected_sha256:
        raise RuntimeError("Decision 76 receipt differs from its pinned SHA-256")
    receipt = read_json(path)
    if receipt.get("schema") != SCHEMA or receipt["activation"] is not False:
        raise RuntimeError("Unknown Decision 76 receipt")
    if set(receipt["environment"]) != STATIC_KEYS:
        raise RuntimeError("Decision 76 static environment keys differ")
    archive = Path(receipt["environment"]["ORT_LIB_LOCATION"]) / "onnxruntime.lib"
    if digest(regular(archive)) != receipt["static_archive"]["sha256"]:
        raise RuntimeError("Decision 76 static archive changed")
    roster = path.parent / path.name[: -len("-receipt.json")]
    observed = {item.name: digest(item) for item in sorted(roster.iterdir())}
    if observed != receipt["files"] or receipt["files"].get("airk-cuda-runtime.json") != receipt["descriptor"]["sha256"]:
        raise RuntimeError("Decision 76 staged roster changed")
    receipt["roster"] = str(roster)
    return receipt


def stage(receipt, staging):
    staging = Path(staging)
    roster = Path(receipt["roster"])
    for name, expected in receipt["files"].items():
        target = staging / name
        if target.exists():
            raise RuntimeError("Decision 76 staging collision: " + name)
        shutil.copyfile(regular(roster / name), target)
        if digest(target) != expected:
            raise RuntimeError("Decision 76 staged bytes changed: " + name)
    return dict(receipt["files"])


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    make = sub.add_parser("produce")
    make.add_argument("--build-receipt", default="build.json")
    for name in ("--ort-build", "--signed-providers", "--cuda-root", "--cudnn-archive", "--cudnn-root",
                 "--frontend", "--producer", "--output"):
        make.add_argument(name, required=True)
    args = parser.parse_args()
    produce(args)
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (KeyError, OSError, ValueError, subprocess.CalledProcessError) as error:
        detail = getattr(error, "stderr", "") or ""
        print(f"Decision 76 production refused: {error} {detail}", file=sys.stderr)
        raise SystemExit(1)
