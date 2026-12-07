# SPDX-License-Identifier: Apache-2.0
"""Provision build inputs and verify the Decision 74 Workbench model payload."""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import re
import shutil
import stat
import subprocess
from tempfile import NamedTemporaryFile, TemporaryDirectory
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[1]
SOURCES = ROOT / "scripts/workbench-scoring"
CATALOG = SOURCES / "gte-catalog.json"
# macOS ships the Core ML placement rewrite of the FP16 graph in the same
# model_fp16.onnx slot, under its own pinned digest (user decision, 6 December
# 2026). The packager derives it from the pinned publisher graph.
MACOS_CATALOG = SOURCES / "gte-catalog-macos.json"
COREML_GRAPH_SCRIPT = SOURCES / "gte-mac/coreml_graph.py"
COREML_CACHE_NAME = "model_fp16_coreml.onnx"
MODEL = "Alibaba-NLP/gte-reranker-modernbert-base"
REVISION = "f7481e6055501a30fb19d090657df9ec1f79ab2c"
DIRECTORY = "models/workbench-scoring/gte-reranker-modernbert-base"
PUBLISHER_FILES = {
    "model_int8.onnx": "onnx/model_int8.onnx",
    "model_fp16.onnx": "onnx/model_fp16.onnx",
    "tokenizer.json": "tokenizer.json",
    "config.json": "config.json",
}
NOTICES = {"LICENSE-Apache-2.0.txt", "NOTICE.md"}
FILES = set(PUBLISHER_FILES) | NOTICES


def required(version):
    return tuple(map(int, version.split("."))) >= (1, 8, 213)


def payload_directory(os_name):
    if os_name == "macos":
        return f"AIRK.app/Contents/Resources/{DIRECTORY}"
    return DIRECTORY


def catalog_path(os_name=None):
    return MACOS_CATALOG if os_name == "macos" else CATALOG


def read_catalog(path=None, *, os_name=None):
    """Consume the scorer's canonical file roster for the target OS."""
    path = catalog_path(os_name) if path is None else path
    with path.open("rb") as source:
        raw = source.read((64 << 10) + 1)
    if len(raw) > (64 << 10):
        raise ValueError("Workbench model catalog exceeds its byte limit")
    document = json.loads(raw)
    if not isinstance(document, dict) or not isinstance(document.get("files"), list):
        raise ValueError("Invalid Workbench model catalog")
    identity = {key: value for key, value in document.items() if key != "files"}
    if identity != {"schema": "airk.workbench.gte-catalog/1", "model": MODEL,
                    "revision": REVISION, "install_relative_dir": DIRECTORY}:
        raise ValueError("Unexpected Workbench model catalog identity")
    rows = document["files"]
    pins = {}
    for row in rows:
        if not isinstance(row, dict) or set(row) != {"path", "bytes", "sha256"}:
            raise ValueError("Invalid Workbench model file entry")
        name, size, digest = row["path"], row["bytes"], row["sha256"]
        if (not isinstance(name, str) or name not in FILES or name in pins
                or type(size) is not int or not 0 < size <= (512 << 20)
                or not isinstance(digest, str) or not re.fullmatch(r"[0-9a-f]{64}", digest)):
            raise ValueError("Invalid Workbench model file pin: " + str(name))
        pins[name] = size, digest
    if pins.keys() != FILES:
        raise ValueError("Workbench model catalog lacks a pinned graph, config, tokenizer or notice")
    return pins


def cache_directory():
    return Path(os.environ.get("AIRK_GTE_MODEL_CACHE", ROOT / "temp/gte-embedded"))


def file_size(path):
    facts = path.lstat()
    if (not stat.S_ISREG(facts.st_mode) or facts.st_nlink != 1
            or getattr(facts, "st_file_attributes", 0) & 0x400):
        raise ValueError(f"Workbench model file is linked or special: {path}")
    return facts.st_size


def copy_verified(source, name, pin, destination=None):
    expected_size, expected_digest = pin
    digest = hashlib.sha256()
    remaining = expected_size
    while remaining:
        block = source.read(min(remaining, 1 << 20))
        if not block:
            raise ValueError("Workbench model length differs: " + name)
        remaining -= len(block)
        digest.update(block)
        if destination is not None:
            destination.write(block)
    if source.read(1):
        raise ValueError("Workbench model length differs: " + name)
    if digest.hexdigest() != expected_digest:
        raise ValueError("Workbench model SHA-256 differs: " + name)


def verify_file(path, pin):
    if file_size(path) != pin[0]:
        raise ValueError("Workbench model length differs: " + path.name)
    with path.open("rb") as source:
        copy_verified(source, path.name, pin)


def verify_inventory(os_name, inventory, size, *, pins=None):
    """Require the exact pinned roster and lengths in an already hashed payload."""
    pins = read_catalog(os_name=os_name) if pins is None else pins
    directory = payload_directory(os_name)
    expected = {f"{directory}/{name}": pin for name, pin in pins.items()}
    model_roots = (DIRECTORY + "/", payload_directory("macos") + "/")
    unexpected = sorted(name for name in inventory if name.startswith(model_roots) and name not in expected)
    if unexpected:
        raise ValueError("Unexpected Workbench model payload file: " + unexpected[0])
    for name, (length, digest) in expected.items():
        if name not in inventory:
            raise ValueError("Missing built-in Workbench model file: " + name)
        if inventory[name] != digest:
            raise ValueError("Built-in Workbench model SHA-256 differs: " + name)
        if size(name) != length:
            raise ValueError("Built-in Workbench model length differs: " + name)
    return set(expected)


def checked_model_directory(root, os_name, *, create=False):
    """Reject every redirected directory before probing or creating its child."""
    def check(path):
        facts = path.lstat()
        if not stat.S_ISDIR(facts.st_mode) or getattr(facts, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT:
            raise ValueError(f"Redirected or invalid Workbench model directory: {path}")

    check(root)
    root = root.resolve(strict=True)
    relative = Path(payload_directory(os_name))
    current = root
    for part in relative.parts:
        current = current / part
        try:
            check(current)
        except FileNotFoundError:
            if not create:
                return root / relative
            current.mkdir()
            check(current)
        resolved = current.resolve(strict=True)
        if not resolved.is_relative_to(root) or resolved != current:
            raise ValueError(f"Workbench model directory escapes the payload root: {current}")
    return current


def verify_payload(root, os_name, *, pins=None):
    pins = read_catalog(os_name=os_name) if pins is None else pins
    directory = checked_model_directory(root, os_name)
    if not directory.is_dir() or {path.name for path in directory.iterdir()} != pins.keys():
        raise ValueError("Workbench model directory differs from the catalog")
    for name, pin in pins.items():
        verify_file(directory / name, pin)


def coreml_graph(cache, *, python=None, run=subprocess.run):
    """Derive the macOS FP16 slot from the pinned publisher graph, or refuse.

    The rewrite is deterministic; the output must match the macOS catalog pin.
    The interpreter needs onnx and numpy, so it is named explicitly.
    """
    source = cache / "model_fp16.onnx"
    verify_file(source, read_catalog()["model_fp16.onnx"])
    pin = read_catalog(os_name="macos")["model_fp16.onnx"]
    output = cache / COREML_CACHE_NAME
    if output.exists() or output.is_symlink():
        verify_file(output, pin)
        return output
    python = python or os.environ.get("AIRK_GTE_COREML_PYTHON")
    if not python:
        raise ValueError("Set AIRK_GTE_COREML_PYTHON to a Python with onnx and numpy "
                         "to derive the macOS Core ML graph")
    with TemporaryDirectory(prefix=".airk-gte-coreml-", dir=cache) as temporary:
        candidate = Path(temporary) / COREML_CACHE_NAME
        run([str(python), "-I", "-B", str(COREML_GRAPH_SCRIPT), "rewrite", str(source), str(candidate)],
            check=True, stdout=subprocess.DEVNULL, timeout=1800)
        try:
            verify_file(candidate, pin)
        except ValueError as error:
            raise ValueError("Derived macOS Core ML graph differs from its pinned SHA-256") from error
        try:
            os.link(candidate, output)
        except FileExistsError:
            pass
    verify_file(output, pin)
    return output


def stage(root, os_name, *, cache=None):
    """Stage the model with the runtime, before sealing or signing the app."""
    pins = read_catalog(os_name=os_name)
    directory = checked_model_directory(root, os_name)
    if directory.exists():
        verify_payload(root, os_name, pins=pins)
        return
    cache = cache_directory() if cache is None else cache
    inputs = {name: (cache if name in PUBLISHER_FILES else SOURCES) / name for name in pins}
    if os_name == "macos":
        inputs["model_fp16.onnx"] = coreml_graph(cache)
    for name, source in inputs.items():
        try:
            verify_file(source, pins[name])
        except FileNotFoundError as error:
            raise ValueError(f"Missing build input {source}. Run scripts/package-workbench-model.py first.") from error
    directory = checked_model_directory(root, os_name, create=True)
    for name, source in inputs.items():
        with source.open("rb") as original, (directory / name).open("xb") as output:
            copy_verified(original, name, pins[name], output)


def provision(cache):
    """Fetch only immutable publisher assets during build provisioning."""
    pins = read_catalog()
    cache.mkdir(parents=True, exist_ok=True)
    for name, upstream in PUBLISHER_FILES.items():
        output = cache / name
        if output.exists() or output.is_symlink():
            verify_file(output, pins[name])
            continue
        url = f"https://huggingface.co/{MODEL}/resolve/{REVISION}/{upstream}"
        with urlopen(url, timeout=120) as source:
            if not source.geturl().startswith("https://"):
                raise ValueError("Workbench model download requires HTTPS")
            with NamedTemporaryFile(dir=cache, prefix=f".{name}.", delete=False) as temporary:
                downloaded = Path(temporary.name)
                try:
                    copy_verified(source, name, pins[name], temporary)
                    temporary.close()
                    # Publish only a complete, verified file. A concurrent
                    # producer either wins or verifies the existing file.
                    try:
                        os.link(downloaded, output)
                    except FileExistsError:
                        pass
                finally:
                    temporary.close()
                    downloaded.unlink()
        verify_file(output, pins[name])
    for name in NOTICES:
        verify_file(SOURCES / name, pins[name])


def verify_runtime(root, os_name, *, portable=False):
    model_root = root / "runtime" if os_name == "macos" and portable else root
    verify_payload(model_root, os_name)
    executable = (model_root / "AIRK.app/Contents/MacOS/airksvc" if os_name == "macos"
                  else root / ("runtime" if portable else "service")
                  / ("airksvc.exe" if os_name == "windows" else "airksvc"))
    file_size(executable)
    reply = subprocess.run(
        [str(executable), "--verify-workbench-scoring-runtime"],
        cwd=root,
        stdout=subprocess.PIPE,
        check=True,
        timeout=120,
    )
    if len(reply.stdout) > 16 << 10:
        raise ValueError("Workbench scoring verification reply exceeds its byte limit")
    report = json.loads(reply.stdout)
    identity = {
        "catalog_sha256": hashlib.sha256(catalog_path(os_name).read_bytes()).hexdigest(),
        "model": MODEL,
        "revision": REVISION,
    }
    if not isinstance(report, dict) or any(report.get(key) != value for key, value in identity.items()):
        raise ValueError("Packaged service Workbench model identity differs")
    if report.get("backend") != "cpu" or report.get("tolerance_passed") is not True:
        raise ValueError("Packaged service did not pass the gte CPU tolerance check")
    logit = report.get("logit")
    peak = report.get("peak_resident_bytes")
    if type(logit) not in (float, int) or not math.isfinite(logit) or type(peak) is not int or peak <= 0:
        raise ValueError("Packaged service gte measurements are invalid")
    return report


def verify_portable_runtime(root, os_name):
    report = verify_runtime(root, os_name, portable=True)
    if os_name == "macos":
        # The complete app has the identical internal topology in the DMG and ZIP.
        return {"portable": report, "installer": verify_runtime(root / "runtime", os_name)}
    service = "airksvc.exe" if os_name == "windows" else "airksvc"
    with TemporaryDirectory(prefix=".airk-gte-installer-layout-", dir=root.parent) as temporary:
        installer = Path(temporary)
        (installer / "service").mkdir()
        shutil.copy2(root / "runtime" / service, installer / "service" / service)
        relative = Path(payload_directory(os_name))
        shutil.copytree(root / relative, installer / relative)
        return {"portable": report, "installer": verify_runtime(installer, os_name)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--cache", type=Path, default=cache_directory())
    mode.add_argument("--verify-runtime", type=Path, help="Verify the extracted service installer payload")
    mode.add_argument("--verify-portable-runtime", type=Path, help="Verify the extracted portable root and an installer-layout copy")
    args = parser.parse_args()
    if args.verify_runtime is not None or args.verify_portable_runtime is not None:
        platforms = {"Windows": "windows", "Linux": "linux", "Darwin": "macos"}
        os_name = platforms.get(platform.system())
        if os_name is None:
            parser.error("Unsupported Workbench scoring verification platform")
        report = (verify_runtime(args.verify_runtime.absolute(), os_name) if args.verify_runtime is not None
                  else verify_portable_runtime(args.verify_portable_runtime.absolute(), os_name))
        print(json.dumps(report, sort_keys=True))
        return
    provision(args.cache)
    print(f"Verified Workbench model build inputs at {args.cache}")


if __name__ == "__main__":
    main()
