# SPDX-License-Identifier: Apache-2.0
"""Build and qualify the exact staged Windows scoring candidate."""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib

from windows_payload import (
    MANIFEST, NOTICES, PROVIDER_BUILD_OUTPUTS, TARGET, checked, file_pin, manifest, parse, read_pin,
    setting, sha, staging_context, static_receipt, verify_ort_notices,
)


ROOT = Path(__file__).resolve().parents[2]
CATALOG = "catalog.json"
LOCK = "release-lock.json"
BUILD = "runtime/airk-build.json"
INSTALL = "runtime/airk-install.json"
SIGNING = "signing.json"
EVIDENCE = "windows-evidence.json"
EXPORTS = ("export-cuda.json", "export-d3d12.json")


def script(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), ROOT / "scripts" / (name + ".py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def checkout(job):
    staging_context("self-hosted")
    if os.environ.get("GITHUB_JOB") != job:
        raise ValueError("Windows candidate entry received the wrong staging job")
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    tree = subprocess.check_output(["git", "rev-parse", "HEAD^{tree}"], cwd=ROOT, text=True).strip()
    if commit != os.environ["GITHUB_SHA"] or subprocess.check_output(
            ["git", "status", "--porcelain", "--untracked-files=normal"], cwd=ROOT):
        raise ValueError("Windows candidate requires a clean exact staging checkout")
    return commit, tree


def approved_inputs():
    session = checked(os.environ["AIRK_SCORING_RUNNER_SESSION"], is_file=False)
    inputs = checked(session / "control/inputs", is_file=False)
    catalog, catalog_pin = read_pin(inputs / CATALOG, setting("AIRK_SCORING_CATALOG_SHA256"))
    lock, _ = read_pin(inputs / LOCK, setting("AIRK_SCORING_RELEASE_LOCK_SHA256"))
    return inputs, catalog, catalog_pin, parse(lock)


class ProviderInputs:
    def __init__(self, inputs, catalog_pin, native):
        self.inputs = inputs
        self.native = native
        self.manifest_bytes, pin = read_pin(inputs / MANIFEST, setting("AIRK_SCORING_RUNTIME_SHA256"))
        self.row = manifest(self.manifest_bytes)
        if self.row["catalog_sha256"] != catalog_pin["sha256"]:
            raise ValueError("Embedded catalog and provider payload pins differ")
        self.receipt = static_receipt(self.row, pin["sha256"])
        setup, _ = read_pin(inputs / "product-build.json")
        paths = parse(setup)
        if set(paths) != {"baseline", "sealed_provider_dir", "bundled_model_dir"}:
            raise ValueError("Windows build paths are incomplete")
        if any(not Path(value).is_absolute() for value in paths.values()):
            raise ValueError("Windows build paths must be absolute checked local inputs")
        self.baseline_path = checked(paths["baseline"])
        self.sealed_dir = checked(paths["sealed_provider_dir"], is_file=False)
        self.bundled_model_dir = checked(paths["bundled_model_dir"], is_file=False)
        self.baseline_environment = script("static-runtime-environment").load_environment_file(
            self.baseline_path, target=TARGET)
        location = Path(self.baseline_environment["ORT_LIB_LOCATION"])
        baseline_receipt, baseline_pin = read_pin(location.parent / "build-receipt.json", limit=4 << 20)
        verify_ort_notices(parse(baseline_receipt)["notices"])
        self.baseline = {"target": TARGET, "build_receipt_sha256": baseline_pin["sha256"]}
        self.verify()

    def verify(self):
        data, _ = read_pin(self.sealed_dir / "sealed-provider.json", self.row["sealed_sha256"])
        sealed = parse(data)
        if (sealed["schema"] != "airk.private-workbench-windows-static-ort/1" or sealed["backend"] != "dual"
                or sealed["provider_build_sha256"] != self.row["provider_build_sha256"]
                or sealed["baseline_sha256"] != file_pin(self.baseline_path, 32 << 20)["sha256"]
                or sealed["system_link_libraries"] != ["dxguid"]):
            raise ValueError("Expected one sealed combined CUDA and Dawn D3D12 build")
        build_name = sealed["provider_build_file"]
        if Path(build_name).name != build_name or "/" in build_name or "\\" in build_name:
            raise ValueError("Provider build receipt must be a local filename")
        data, _ = read_pin(self.sealed_dir / build_name, self.row["provider_build_sha256"])
        built = parse(data)
        owner = self.native.load_script("provision-static-onnx-runtime")
        provider_lock = Path(__file__).with_name("windows-provider-lock.json")
        if (built["backend"] != "dual" or built["stage"] != "build" or not owner.successful(built["result"])
                or built["provider_lock_sha256"] != self.native.digest(provider_lock)
                or built["ort_commit"] != parse(provider_lock.read_bytes())["ort_commit"]):
            raise ValueError("Combined provider build does not use the reviewed lock")
        archive = self.sealed_dir / "aggregate/onnxruntime.lib"
        ort_environment = {**self.baseline_environment, "ORT_LIB_LOCATION": str(archive.parent)}
        if sealed["environment"] != ort_environment:
            raise ValueError("Combined archive differs from the approved child environment")
        if file_pin(archive, 2 << 30) != {name: sealed["archive"][name] for name in ("bytes", "sha256")}:
            raise ValueError("Combined ORT archive differs from the reviewed seal")
        assets = {item["file"]: {"bytes": item["bytes"], "sha256": item["sha256"]}
                  for item in sealed["provider_assets"]}
        for name in PROVIDER_BUILD_OUTPUTS:
            if assets.get(name) != self.row["files"][name]:
                raise ValueError(f"Runtime file was not built with the combined ORT core: {name}")
        for profile in self.native.load_script("int8-policy").catalog()["profiles"]:
            directory = self.bundled_model_dir / profile["id"]
            model, _ = read_pin(directory / "model.json")
            if parse(model) != profile["manifest"]:
                raise ValueError("Bundled embedding model manifest differs")
            for asset in profile["assets"]:
                pin = file_pin(directory / asset["name"], 128 << 20)
                if pin != {key: asset[key] for key in ("bytes", "sha256")}:
                    raise ValueError("Bundled embedding model asset differs")
        self.environment = {**ort_environment, "AIRK_BUNDLED_MODEL_DIR": str(self.bundled_model_dir)}
        return self.receipt

    def stage(self, directory):
        (directory / MANIFEST).write_bytes(self.manifest_bytes)
        for name, expected in self.row["files"].items():
            origin = (self.sealed_dir / "b/Release" if name in PROVIDER_BUILD_OUTPUTS
                      else self.inputs / "provider-payload") / name
            limit = 2 << 20 if name in NOTICES else 1 << 30
            if file_pin(origin, limit) != expected:
                raise ValueError(f"Reviewed native payload input differs: {name}")
            output = directory / name
            output.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(origin, output)
            if file_pin(output, limit) != expected:
                raise ValueError(f"Staged native payload differs: {name}")


def build(destination):
    commit, tree = checkout("scoring-windows-build")
    inputs, catalog, catalog_pin, release = approved_inputs()
    native = script("build-service-runtime")
    provider = ProviderInputs(inputs, catalog_pin, native)
    source = native.source_identity()
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    if (not native.split_pair_version(version) or release["schema"] != "airk.workbench.scoring-release-lock/1"
            or release["release_tag"] != "v" + version
            or release["source_commit"] != commit or release["source_tree"] != tree
            or release["target"] != TARGET or release["release_qualification"] is not True
            or release["catalog_sha256"] != catalog_pin["sha256"]
            or release["source_inputs_sha256"] != source["sha256"]
            or release["static_ort_lock_sha256"] != native.digest(ROOT / "scripts/static-onnx-runtime-lock.json")
            or release["static_ort_receipt_sha256"] != provider.receipt["build_receipt_sha256"]):
        raise ValueError("Release lock does not approve the exact native build inputs")
    if destination.exists():
        raise ValueError("Windows scoring runtime destination must be fresh")
    destination.parent.mkdir(parents=True, exist_ok=True)
    checked(destination.parent, is_file=False)

    admin = native.load_script("build-admin-assets")
    with tempfile.TemporaryDirectory(prefix="scoring-build-", dir=os.environ["RUNNER_TEMP"]) as temporary:
        temporary = Path(temporary)
        embedded = temporary / CATALOG
        embedded.write_bytes(catalog)
        inventory = admin.check(temporary / "admin-assets.json")
        admin_block = admin.block_from_inventory(inventory)
        child = {**os.environ, **provider.environment, "AIRK_SCORING_CATALOG_FILE": str(embedded)}
        features = "airk-cli/workbench-scoring-windows"
        native.check_lightweight_dependencies(unified=True, features=features, environment=child)
        service, client = native.cargo_pair("release", features=features, environment=child)
        read_pin(embedded, catalog_pin["sha256"])
        with native.runtime_staging(destination) as staging:
            for image in (service, client):
                shutil.copy2(image, staging / image.name)
            native.qualify_staged_runtime(staging, version, "windows", "x86_64", "release", source,
                                          provider.receipt, inventory, admin_block, scoring=provider)
            observe_catalog(staging / service.name, catalog_pin["sha256"])
            native.publish_staging(staging, destination)


def observe_catalog(service, catalog_sha256):
    output = subprocess.check_output([str(service), "--verify-workbench-scoring-runtime"],
                                     cwd=service.parent, timeout=30)
    if parse(output) != {"catalog_sha256": catalog_sha256}:
        raise ValueError("Resident service does not report the approved embedded scoring catalog")


def qualify(signed, destination, signing_sha256, build_sha256):
    commit, tree = checkout("scoring-windows-qualify")
    inputs, catalog, catalog_pin, lock = approved_inputs()
    native = script("build-service-runtime")
    package = script("package-native")
    signer = script("sign-native")
    signing_bytes, signing_pin = read_pin(signed / SIGNING, signing_sha256, 65_536)
    signing = parse(signing_bytes)
    built, build_pin = read_pin(signed / BUILD, build_sha256, 65_536)
    install, install_pin = read_pin(signed / INSTALL, signing["install_manifest_sha256"])
    runtime = checked(signed / "runtime", is_file=False)
    version = parse(install)["version"]
    source = native.source_identity()
    _, names = package.validate_runtime(runtime, version, TARGET, source)
    if (lock["schema"] != "airk.workbench.scoring-release-lock/1" or lock["source_commit"] != commit or lock["source_tree"] != tree or lock["target"] != TARGET
            or lock["release_tag"] != "v" + version or lock["release_qualification"] is not True
            or lock["catalog_sha256"] != catalog_pin["sha256"]
            or lock["source_inputs_sha256"] != parse(built)["source"]["sha256"]
            or lock["static_ort_receipt_sha256"] != parse(built)["static_ort"]["build_receipt_sha256"]
            or lock["static_ort_lock_sha256"] != native.digest(ROOT / "scripts/static-onnx-runtime-lock.json")
            or signing["schema"] != "airk-service-pair-signing/1" or signing["commit"] != commit
            or signing["target"] != TARGET
            or signing["cargo_lock_sha256"] != native.digest(ROOT / "Cargo.lock")
            or set(signing["components"]) != set(names)):
        raise ValueError("Signed candidate does not bind the approved Windows source and pair")
    tool = checked(os.environ["AIRK_SCORING_SIGNTOOL"])
    components = {}
    for name in names:
        component = signing["components"][name]
        binary = checked(runtime / name)
        image = file_pin(binary, 256 << 20)
        if (component["schema"] != "airk-native-signing/1" or component["platform"] != "Windows"
                or component["target"] != TARGET or component["commit"] != commit
                or component["azure"] != signer.AZURE_SIGNING
                or component["cargo_lock_sha256"] != signing["cargo_lock_sha256"]
                or component["binary_sha256"] != image["sha256"]):
            raise ValueError("Signed component binding differs")
        signer.verify(binary, component, tool)
        components[name] = image

    review_inputs = {"frozen-suite.json": "frozen_suite", "publisher-fp16-reference.json": "publisher_fp16_reference",
                     "review.json": "review", "frozen-tolerances.json": "frozen_tolerances",
                     EXPORTS[0]: "export_cuda", EXPORTS[1]: "export_d3d12"}
    evidence_files = {}
    for name, key in review_inputs.items():
        if name in EXPORTS:
            data, pin = read_pin(inputs / name, lock[key]["sha256"])
            evidence_files[name] = data
        else:
            pin = file_pin(inputs / name, 1 << 30)
        if pin != lock[key]:
            raise ValueError(f"Reviewed qualification input pin differs: {name}")

    if destination.exists():
        raise ValueError("Qualification evidence destination must be fresh")
    checked(destination.parent, is_file=False)
    with native.runtime_staging(destination) as staging:
        service, client = (runtime / name for name in names)
        observe_catalog(service, catalog_pin["sha256"])
        observed = staging / EVIDENCE
        # The native service owns the observations. There is no synthetic
        # fallback or separately built qualification executable.
        with tempfile.TemporaryDirectory(prefix="scoring-native-", dir=os.environ["RUNNER_TEMP"]) as scratch:
            subprocess.run([str(service), "--workbench-scoring-qualification",
                            "--signed-dir", str(signed), "--input-dir", str(inputs),
                            "--scratch-dir", scratch, "--output", str(observed),
                            "--signing-sha256", signing_sha256, "--build-sha256", build_sha256,
                            "--catalog-sha256", catalog_pin["sha256"],
                            "--release-lock-sha256", setting("AIRK_SCORING_RELEASE_LOCK_SHA256"),
                            "--source-commit", commit, "--source-tree", tree,
                            "--run-id", os.environ["GITHUB_RUN_ID"],
                            "--run-attempt", os.environ["GITHUB_RUN_ATTEMPT"]],
                           cwd=runtime, check=True, timeout=5400)
        observed_data, observed_pin = read_pin(observed)
        row = parse(observed_data)
        expected = {"schema": "airk.workbench.windows-scoring-evidence/1", "source_commit": commit,
                    "source_tree": tree, "run_id": int(os.environ["GITHUB_RUN_ID"]),
                    "run_attempt": int(os.environ["GITHUB_RUN_ATTEMPT"]),
                    "catalog_sha256": catalog_pin["sha256"], "build_sha256": build_pin["sha256"],
                    "signing_sha256": signing_pin["sha256"],
                    "service": components[service.name], "client": components[client.name]}
        if any(row.get(key) != value for key, value in expected.items()):
            raise ValueError("Native evidence has a different image or staged attempt")
        for name, pin in components.items():
            if file_pin(runtime / name, 256 << 20) != pin:
                raise ValueError("Native qualification changed a signed image")
        for name, pin in ((BUILD, build_pin), (INSTALL, install_pin), (SIGNING, signing_pin)):
            if read_pin(signed / name, pin["sha256"])[1] != pin:
                raise ValueError("Native qualification changed a signed receipt")
        package.validate_runtime(runtime, version, TARGET, source)
        filenames = {BUILD: build_pin, INSTALL: install_pin, SIGNING: signing_pin, EVIDENCE: observed_pin,
                     CATALOG: catalog_pin}
        for name, data in {CATALOG: catalog, **evidence_files}.items():
            (staging / name).write_bytes(data)
            filenames[name] = read_pin(staging / name)[1]
        lock_data, _ = read_pin(inputs / LOCK, setting("AIRK_SCORING_RELEASE_LOCK_SHA256"))
        (staging / LOCK).write_bytes(lock_data)
        admission = {"schema": "airk.workbench.scoring-admission/1", "target": TARGET,
                     "release_tag": "v" + version, "source_commit": commit,
                     "source_tree": tree, "files": filenames}
        (staging / "admission.json").write_text(json.dumps(admission, sort_keys=True) + "\n", encoding="utf-8")
        native.publish_staging(staging, destination)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    build_args = sub.add_parser("build")
    build_args.add_argument("--runtime-dir", type=Path, required=True)
    qualify_args = sub.add_parser("qualify")
    qualify_args.add_argument("--signed-dir", type=Path, required=True)
    qualify_args.add_argument("--evidence-dir", type=Path, required=True)
    qualify_args.add_argument("--signing-sha256", type=sha, required=True)
    qualify_args.add_argument("--build-sha256", type=sha, required=True)
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("Windows x64 native runner required")
    if args.command == "build":
        build(args.runtime_dir.absolute())
    else:
        qualify(checked(args.signed_dir, is_file=False), args.evidence_dir.absolute(), args.signing_sha256, args.build_sha256)


if __name__ == "__main__":
    try:
        main()
    except (OSError, KeyError, TypeError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
        print(f"Windows scoring candidate refused: {error}", file=sys.stderr)
        raise SystemExit(1)
