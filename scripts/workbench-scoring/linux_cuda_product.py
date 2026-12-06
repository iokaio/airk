# SPDX-License-Identifier: Apache-2.0
"""Produce the decision 76 Linux CUDA product projection from a finished provision_linux.py output.

Inputs are the static core and sealed provider pair from one CUDA graph, the
authenticated NVIDIA archives and the CUDA/cuDNN files staged for the build.
The Rust example `linux_cuda_provenance --product` inspects the actual ELF
images and emits the descriptor and public provenance. This script stages the
shipped files (the two AIRK provider images, descriptor, provenance and
original notices) and writes the projection and execution receipt that
`scripts/cuda-linux-package.py` verifies. No NVIDIA library is staged.
"""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess
import tarfile
import zipfile

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
TARGET = "x86_64-unknown-linux-gnu"
SHARED = "libonnxruntime_providers_shared.so"
PROVIDER = "libonnxruntime_providers_cuda.so"
DESCRIPTOR = "airk-cuda-runtime.json"
PROVENANCE = "airk-linux-cuda-build-provenance.json"
SYMBOLS = ["OrtGetApiBase", "airk_ort_bootstrap_linux_cuda_v1", "airk_ort_collect_final_graph_metadata_v1",
           "airk_ort_collect_final_placement_v1"]
# NVIDIA images the descriptor pins. They stay machine prerequisites.
VENDOR = ("libcudart.so.12", "libcublas.so.12", "libcublasLt.so.12", "libcufft.so.11", "libcurand.so.10",
          "libnvJitLink.so.12", "libnvrtc.so.12", "libnvrtc-builtins.so.12.8", "libcudnn.so.9",
          "libcudnn_adv.so.9", "libcudnn_cnn.so.9", "libcudnn_engines_precompiled.so.9",
          "libcudnn_engines_runtime_compiled.so.9", "libcudnn_graph.so.9", "libcudnn_heuristic.so.9",
          "libcudnn_ops.so.9")
LEGAL = re.compile(r"(?i)(?:(?:licen[cs]e|copying|notice|acknowledg(?:e)?ments?|licensing)(?:[._-].*)?"
                   r"|third[_ -]?party[_ -]?(?:notices|licenses)(?:[._-].*)?)")


def load(path, name):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def check(condition, reason):
    if not condition:
        raise ValueError(reason)


def owned_file(path):
    meta = path.lstat()
    check(path.is_file() and not path.is_symlink() and meta.st_uid == os.getuid() and not meta.st_mode & 0o022,
          f"unexpected owner, link or mode: {path}")
    return path


def verify_core(output):
    receipt = output / "static-core.json"
    core = json.loads(receipt.read_bytes())
    library = core["library"]
    check(core["target"] == TARGET and core["symbols"] == SYMBOLS
          and core["build"]["exit_code"] == 0 and core["aggregate"]["exit_code"] == 0
          and digest(owned_file(output / library["path"])) == library["sha256"],
          "static core receipt, exports or aggregate differ")
    sealed = json.loads((output / "sealed-providers.json").read_bytes())
    providers = {row["file"]: row for row in sealed["outputs"]}
    check(set(providers) == {SHARED, PROVIDER}, "sealed provider roster differs")
    for name, row in providers.items():
        path = owned_file(output / "provider-pair" / name)
        check(path.stat().st_size == row["bytes"] and digest(path) == row["sha256"],
              "sealed provider bytes differ: " + name)
    frozen = json.loads((output / "frozen.json").read_bytes())
    check(frozen["recipe"]["CMAKE_CUDA_ARCHITECTURES"] == "86-real;86-virtual"
          and core["ninja_sha256"] == frozen["ninja"], "providers and core are not from one widened graph")
    return receipt, core, providers, frozen


def vendor_files(output):
    roots = [output / "vendor/cuda", output / "vendor/cudnn"]
    found = {}
    for root in roots:
        for path in root.rglob("*.so*"):
            if path.name in VENDOR:
                real = path.resolve(strict=True)
                check(real.is_relative_to(root), "vendor link escapes its tree")
                check(found.setdefault(path.name, real) == real, "ambiguous vendor library " + path.name)
    check(set(found) == set(VENDOR), "missing staged NVIDIA libraries: " + repr(sorted(set(VENDOR) - set(found))))
    return found


def components(core_owner, lock):
    pins = {"onnxruntime": core_owner.LOCK["source"]["sha256"]}
    for dependency in core_owner.selected_dependencies(TARGET):
        pins[dependency["name"]] = dependency["sha256"]
    for dependency in lock["dependencies"]:
        pins[dependency["name"]] = dependency["sha256"]
    for archive in lock["cuda"]["archives"]:
        name = archive["file"].split("-linux-x86_64-", 1)[0]
        check(name not in pins, "duplicate component " + name)
        pins[name] = archive["sha256"]
    return pins


def notices(core_owner, lock, output, archives, baseline, pins):
    source = output / "source"
    original = []
    # The baseline's downloads hold the pinned additional licence texts (Boost for mp11).
    for row, content in core_owner.notice_items(baseline / "downloads", TARGET, source, source / "mirror"):
        name = row.get("archive", "onnxruntime")
        original.append((name, row["path"], content))
    for dependency in lock["dependencies"]:
        path = source / "mirror" / core_owner.mirror_relative(dependency)
        core_owner.verify_file(path, dependency)
        with zipfile.ZipFile(path) as zipped:
            for item in zipped.infolist():
                relative = PurePosixPath(item.filename)
                if item.is_dir() or not LEGAL.fullmatch(relative.name):
                    continue
                check(not relative.is_absolute() and ".." not in relative.parts and item.file_size <= 2 << 20,
                      "invalid source notice")
                content, _ = core_owner.zip_notice_content(zipped, item)
                original.append((dependency["name"], relative.as_posix(), content))
    for archive in lock["cuda"]["archives"]:
        path = archives / archive["file"]
        check(path.stat().st_size == archive["bytes"] and digest(path) == archive["sha256"],
              "NVIDIA archive differs from the lock: " + archive["file"])
        name = archive["file"].split("-linux-x86_64-", 1)[0]
        top = archive["file"].removesuffix(".tar.xz")
        matched = 0
        with tarfile.open(path, "r:xz") as tar:
            for member in tar:
                relative = PurePosixPath(member.name)
                if len(relative.parts) != 2 or relative.parts[0] != top or not LEGAL.fullmatch(relative.name):
                    continue
                check(member.isfile() and 0 < member.size <= 2 << 20, "invalid NVIDIA notice member")
                content = tar.extractfile(member).read()
                original.append((name, relative.as_posix(), content))
                matched += 1
        check(matched > 0, "NVIDIA archive has no notice: " + archive["file"])
    check({name for name, _, _ in original} == set(pins), "notice coverage differs from components")
    records, staged = [], {}
    for component, origin, data in sorted(original):
        slug = hashlib.sha256((component + "/" + origin).encode()).hexdigest()[:16]
        leaf = re.sub(r"[^a-z0-9_.-]", "-", PurePosixPath(origin).name.lower())[:50].strip(".")
        extension = "" if leaf.endswith((".txt", ".html", ".md")) else ".txt"
        name = f"airk-linux-cuda-notice-{component}-{slug}-{leaf}{extension}"
        check(name not in staged, "duplicate staged notice " + name)
        staged[name] = data
        records.append({"component": component, "archive_sha256": pins[component], "original_path": origin,
                        "staged_name": name, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()})
    return records, staged


def write_new(path, data):
    with path.open("xb") as stream:
        stream.write(data)
    return {"name": path.name, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--core", type=Path, required=True, help="finished provision_linux.py output")
    parser.add_argument("--archives", type=Path, required=True, help="authenticated NVIDIA archive directory")
    parser.add_argument("--baseline", type=Path, required=True, help="verified static ORT input root (provision_linux --baseline)")
    parser.add_argument("--producer", type=Path, required=True, help="built linux_cuda_provenance example")
    parser.add_argument("--output", type=Path, required=True, help="fresh output directory")
    args = parser.parse_args()
    check(os.getuid() != 0 and os.getuid() == os.geteuid(), "same non-root build owner required")
    os.umask(0o077)
    core_owner = load(SCRIPTS / "provision-static-onnx-runtime.py", "airk_static_ort")
    lock = json.loads((HERE / "linux-provider-lock.json").read_bytes())
    core_path, core, providers, frozen = verify_core(args.core)
    pins = components(core_owner, lock)
    records, staged = notices(core_owner, lock, args.core, args.archives, args.baseline, pins)
    projection_map = {"source/" + name: value
                      for name, value in json.loads((args.core / "core-projection.json").read_bytes())["projected"].items()}
    projection_map.update({"source/" + name: value for name, value in
                           json.loads((args.core / "provider-projection.json").read_bytes()).items()})
    vendor = vendor_files(args.core)
    payload = {name: str(path) for name, path in vendor.items()}
    payload[SHARED] = str(args.core / "provider-pair" / SHARED)
    payload[PROVIDER] = str(args.core / "provider-pair" / PROVIDER)

    args.output.mkdir()
    runtime = args.output / "runtime"
    runtime.mkdir()
    request = {
        "schema": "airk.native.linux-cuda-product-input/1",
        "static_core_receipt_sha256": digest(core_path),
        "aggregate_static_sha256": core["library"]["sha256"],
        "architectures": frozen["recipe"]["CMAKE_CUDA_ARCHITECTURES"],
        "source_archive_sha256": pins["onnxruntime"],
        "source_projection": projection_map,
        "components": pins,
        "notices": records,
        "payload": payload,
    }
    request_path = args.output / "product-request.json"
    request_path.write_bytes(json.dumps(request, sort_keys=True, indent=1).encode())
    command = [str(args.producer), "--product", str(request_path), str(runtime)]
    result = subprocess.run(command, check=True, capture_output=True, text=True, timeout=900,
                            env={"PATH": "/usr/bin:/bin", "HOME": os.environ.get("HOME", "/")})
    emitted = json.loads(result.stdout)
    files = []
    for name in (DESCRIPTOR, PROVENANCE):
        files.append({"name": name, "bytes": emitted[name]["bytes"], "sha256": emitted[name]["sha256"]})
    for name in (SHARED, PROVIDER):
        shutil.copyfile(args.core / "provider-pair" / name, runtime / name)
        files.append({"name": name, "bytes": providers[name]["bytes"], "sha256": digest(runtime / name)})
        check(files[-1]["sha256"] == providers[name]["sha256"], "copied provider differs")
    for name, data in staged.items():
        files.append(write_new(runtime / name, data))
    for row in files:
        path = owned_file(runtime / row["name"])
        check(path.stat().st_size == row["bytes"] and digest(path) == row["sha256"], "staged file differs")
    descriptor = json.loads((runtime / DESCRIPTOR).read_bytes())
    vendor_rows = {row["name"]: row["sha256"] for row in descriptor["closure"]["files"] if row["name"] in VENDOR}
    check(set(vendor_rows) == set(VENDOR), "descriptor NVIDIA roster differs")
    projection = {
        "schema": "airk.native.cuda-package-projection/1", "activation": False, "qualification": False,
        "target": TARGET, "static_core_build": digest(core_path),
        "descriptor": {"name": DESCRIPTOR, "sha256": emitted[DESCRIPTOR]["sha256"]},
        "files": sorted(files, key=lambda row: row["name"]),
        "external_prerequisites": [{"name": name, "sha256": vendor_rows[name]} for name in sorted(vendor_rows)],
    }
    projection_path = args.output / "projection.json"
    projection_path.write_bytes(json.dumps(projection, sort_keys=True, indent=1).encode())
    execution = {
        "schema": "airk.native.linux-cuda-product-execution/1", "runtime_root": str(runtime),
        "projection": {"path": str(projection_path), "sha256": digest(projection_path)},
        "descriptor": projection["descriptor"],
        "files": {row["name"]: row["sha256"] for row in files},
        "request": {"path": str(request_path), "sha256": digest(request_path)},
        "producer": {"path": str(args.producer), "sha256": digest(args.producer)},
        "static_core": {"path": str(core_path), "sha256": digest(core_path)},
        "command": command,
    }
    execution_path = args.output / "execution.json"
    execution_path.write_bytes(json.dumps(execution, sort_keys=True, indent=1).encode())
    print(json.dumps({"projection": execution["projection"],
                      "execution": {"path": str(execution_path), "sha256": digest(execution_path)},
                      "static_core": execution["static_core"], "descriptor": projection["descriptor"]},
                     indent=1))


if __name__ == "__main__":
    main()
