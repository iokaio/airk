# SPDX-License-Identifier: Apache-2.0
"""Verify, assemble and publish versioned AIRK GitHub Releases."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import tarfile
import tempfile
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parent.parent


def module(name, filename):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts" / filename)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


extension = module("extension_release", "verify-extension-release.py")
native = module("native_package", "package-native.py")
signer = module("native_signer", "sign-native.py")
producers = module("ci_candidates", "ci-candidates.py")
reads = module("github_read", "github-read.py")
authority = module("release_authority", "release-authority.py")
standalone = module("standalone_contract", "standalone-installer-contract.py")
inno = module("release_inno_setup", "inno_setup.py")
publication = module("publication_contract", "publication-contract.py")
media = module("release_media", "release-media.py")
# The C7 owner of the split threshold, receipt validators and release catalog names.
receipts = extension.package.receipts
SIGNED_TARGETS = {"x86_64-pc-windows-msvc", "aarch64-apple-darwin", "x86_64-apple-darwin"}
REPOSITORY = "iokaio/airk"
SCREENSHOT_SOURCE = ROOT / "site" / "screenshots"
WORKFLOW = REPOSITORY + "/.github/workflows/github-release.yml@refs/heads/main"


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def identity(version):
    if not re.fullmatch(r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)", version):
        raise ValueError("Expected a numeric checked-in package version")
    return f"v{version}"


def context():
    campaign = os.environ.get("GITHUB_REF") == "refs/heads/" + authority.CAMPAIGN_BRANCH
    if campaign:
        authority.manual_context(os.environ, "github-release.yml")
    elif (os.environ.get("GITHUB_REPOSITORY") != REPOSITORY
          or os.environ.get("GITHUB_REF") != "refs/heads/main"
          or os.environ.get("GITHUB_EVENT_NAME") != "workflow_dispatch"
          or os.environ.get("GITHUB_WORKFLOW_REF") != WORKFLOW):
        raise ValueError("Release requires the manual AIRK main-branch or qualified campaign workflow")
    commit = os.environ["GITHUB_SHA"]
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("Expected full source commit")
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    if not receipts.split_version(version):
        raise ValueError("Release requires the current native and universal VSIX catalog")
    if json.loads((ROOT / "packages/vscode/package.json").read_text(encoding="utf-8"))["version"] != version:
        raise ValueError("Native and extension source versions differ")
    tag = identity(version)
    for field in ("GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT"):
        if not re.fullmatch(r"[1-9]\d*", os.environ[field]):
            raise ValueError("Invalid workflow run identity")
    return commit, version, tag


def require_campaign_producer(producer):
    if os.environ.get("GITHUB_REF") == "refs/heads/" + authority.CAMPAIGN_BRANCH:
        authority.manual_context(os.environ, "github-release.yml")
        if not isinstance(producer, dict) or authority.record_branch(producer) != authority.CAMPAIGN_BRANCH:
            raise ValueError("Campaign requires its explicit full campaign producer")


def candidate(directory, *, schema):
    if directory.is_symlink() or not directory.is_dir():
        raise ValueError("Missing or linked candidate directory")
    receipt = extension.read_receipt(directory / "manifest.json")
    if receipt.get("schema") != schema:
        raise ValueError(f"Candidate receipt requires {schema}")
    name = receipt["archive"]
    extension.package.safe_name(name)
    if "/" in name:
        raise ValueError("Candidate archive must be a filename")
    if set(p.name for p in directory.iterdir()) != {name, "manifest.json", "SHA256SUMS"}:
        raise ValueError("Unexpected candidate files")
    if any(p.is_symlink() or not p.is_file() for p in directory.iterdir()):
        raise ValueError("Linked or non-file candidate payload")
    archive = directory / name
    if digest(archive) != receipt["archive_sha256"]:
        raise ValueError("Candidate archive digest mismatch")
    expected = f'{digest(archive)}  {name}\n{digest(directory / "manifest.json")}  manifest.json\n'
    if (directory / "SHA256SUMS").read_text(encoding="utf-8") != expected:
        raise ValueError("Candidate checksums differ")
    return receipt, archive


CUDA_WITNESS = "cuda-build-inputs.json"
TESTED_BUILD = "tested-airk-build.json"


def verified_cuda_files(target, static, witness):
    builder = native.runtime_builder()
    if (target not in (builder.CUDA_TARGET, "x86_64-unknown-linux-gnu")
            or static["target"] != target
            or builder.cuda_witness_digest(witness) != static["verified_inputs_sha256"]):
        raise ValueError("CUDA witness differs from the tested build commitment")
    row = json.loads(witness)
    original = row["gpu_static_inputs"]
    if (set(original) != set(static) or {**original, "verified_inputs_sha256": static["verified_inputs_sha256"]} != static
            or row["files"].get("airk-cuda-runtime.json") != row["descriptor_sha256"]):
        raise ValueError("CUDA projection differs from the tested static inputs or descriptor")
    return row["files"]


def host_cuda_witness(cuda):
    if cuda is None:
        return None
    builder = native.runtime_builder()
    static = builder.reverify_cuda_inputs(cuda)
    witness = builder.cuda_build_witness(cuda["handoff"]["static_ort"], cuda["projection"])
    return static, witness


def verify_native(directory, target, commit, version, signed, *, tree=None, cuda_witness=None):
    if not receipts.split_version(version):
        raise ValueError("Native candidate requires the current service and CLI pair")
    receipt, archive = candidate(directory, schema=receipts.NATIVE_CANDIDATE)
    if (receipt.get("target") != target or "vsix_target" in receipt
            or not extension.package.same_source(receipt, commit, tree) or receipt.get("version") != version
            or receipt.get("dirty_checkout") is not False
            or receipt.get("cargo_lock_sha256") != digest(ROOT / "Cargo.lock")
            or receipt.get("toolchain_file_sha256") != digest(ROOT / "rust-toolchain.toml")
            or receipt.get("signed_distribution") is not signed
            or archive.name != f"airk-{version}-{target}.zip"):
        raise ValueError("Native candidate provenance or signing state differs")
    try:
        receipts.validate_native_candidate(receipt)
    except ValueError as error:
        raise ValueError(f"Native candidate differs from the split receipt contract: {error}") from error
    os_name = "windows" if "windows" in target else "macos" if "apple" in target else "linux"
    builder = native.runtime_builder()
    executables = builder.runtime_executables(os_name, version)
    launcher = builder.launcher_name(os_name, version)
    required = {*executables, launcher, "airk-runtime.json", "airk-build.json",
                "airk-install.json", "LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md"}
    bundle_files = builder.macos_bundle_files(version) if os_name == "macos" else {}
    required.update(bundle_files)
    inference_assets = builder.inference_assets(os_name, "aarch64" if target.startswith("aarch64-") else "x86_64", version) if builder.int8_version(version) else {}
    required.update(inference_assets)
    if builder.int8_version(version):
        builder.load_script("int8-policy").verify_embedded(receipt.get("embedded_models", {}))
    bundle_signatures = {"AIRK.app/Contents/_CodeSignature/CodeResources", "AIRK.app/Contents/CodeResources"} if bundle_files else set()
    if signed:
        required.update(bundle_signatures)
    payload = receipt["payload"]
    if "airk-cuda-runtime.json" in payload and cuda_witness is None:
        raise ValueError("The CUDA package requires its tested source witness")
    if cuda_witness is not None:
        cuda_files = verified_cuda_files(target, *cuda_witness)
        layout = module("standalone_cuda_layout", "package-standalone-linux.py")
        layout.layout_names(payload, os_name, cuda_files=cuda_files)
        required.update(cuda_files)
    embedded_scorer = builder.load_script("package-workbench-model")
    if embedded_scorer.required(version):
        with zipfile.ZipFile(archive) as zipped:
            required.update(embedded_scorer.verify_inventory(os_name, payload, lambda name: zipped.getinfo(name).file_size))
    if not required.issubset(payload):
        raise ValueError("Native legal files or executable missing")
    for name in payload:
        extension.package.safe_name(name)
        if name not in required | bundle_signatures and not name.startswith("notices/"):
            raise ValueError("Unexpected native payload path")
    with zipfile.ZipFile(archive) as zipped:
        if len(zipped.infolist()) > 15_000 or sum(p.file_size for p in zipped.infolist()) > 4_294_967_296:
            raise ValueError("Native archive exceeds verification budget")
        if any(stat.S_ISLNK(p.external_attr >> 16) or p.is_dir() for p in zipped.infolist()):
            raise ValueError("Native archive links/directories rejected")
        if builder.single_image_version(version):
            notice_name = "notices/static-onnx-runtime/inventory.json"
            if zipped.getinfo(notice_name).file_size > 524_288:
                raise ValueError("Static ORT notice inventory exceeds bound")
            builder.static_notice_inventory(json.loads(zipped.read(notice_name)), target, payload)
        for name, expected in bundle_files.items():
            if zipped.read(name) != expected:
                raise ValueError("Mac service bundle resources differ")
        for name, row in inference_assets.items():
            if row.get("macho_payload_sha256"):
                if zipped.getinfo(name).file_size > 64 << 20 or builder.load_script("macho-identity").payload_digest(zipped.read(name)) != row["macho_payload_sha256"]:
                    raise ValueError("Signed inference library content differs")
            elif payload.get(name) != row["sha256"]:
                raise ValueError("Inference library/notice digest differs")
        install = json.loads(zipped.read("airk-install.json"))
        native.validate_install_manifest(install)
        pair = json.loads(zipped.read("airk-runtime.json"))
        build = json.loads(zipped.read("airk-build.json"))
        architecture = "aarch64" if target.startswith("aarch64-") else "x86_64"
        if (install.get("schema") != receipts.INSTALL_MANIFEST or install.get("version") != version or install.get("os") != os_name or install.get("arch") != architecture
                or not builder.runtime_metadata_matches(pair, version, os_name, architecture, payload)):
            raise ValueError("Native pair installer platform/version differs")
        if (install.get("files") != {name: value for name, value in payload.items() if name != "airk-install.json"}
                or receipt.get("install_manifest_sha256") != payload["airk-install.json"]
                or build.get("schema") != receipts.BUILD_RECEIPT or build.get("runtime") != pair
                or build.get("source") != receipt.get("source")):
            raise ValueError("Native pair build/installer identities differ")
        if cuda_witness is not None and build.get("static_ort") != cuda_witness[0]:
            raise ValueError("Archived build differs from the tested CUDA commitment")
        try:
            receipts.validate_build_receipt(build)
        except ValueError as error:
            raise ValueError(f"Native pair build receipt differs from the split contract: {error}") from error
        # The embedded admin shell and interface versions are one identity across receipts.
        admin = build["admin_assets"]
        if (receipt["admin_assets"] != {"inventory_sha256": admin["inventory_sha256"],
                                        "bundle_sha256": admin["bundle_sha256"]}
                or pair["admin_inventory_sha256"] != admin["inventory_sha256"]
                or (receipt["i1_protocol"], receipt["i2_contract"]) != (pair["i1_protocol"], pair["i2_contract"])
                or (receipt["airk_sha256"], receipt["airkctl_sha256"]) != (pair["airk_sha256"], pair["airkctl_sha256"])):
            raise ValueError("Native pair admin, interface or image identities differ")
    executable_names = tuple(dict.fromkeys((*executables, launcher)))
    native.verify_archive(archive, payload, executable_names)
    signing = receipt.get("signing")
    if signed:
        if (not isinstance(signing, dict) or signing.get("schema") != "airk-service-pair-signing/1"
                or signing.get("target") != target or signing.get("commit") != commit
                or signing.get("cargo_lock_sha256") != receipt["cargo_lock_sha256"]
                or signing.get("install_manifest_sha256") != payload["airk-install.json"]
                or not re.fullmatch(r"[0-9a-f]{64}", signing.get("source_install_sha256", ""))
                or set(signing.get("components", {})) != set(builder.signing_names(os_name, version))):
            raise ValueError("Pair signing receipt does not bind this build")
        components = signing["components"]
        if bundle_files and not signer.stapled_app_ticket(components):
            raise ValueError("Mac service pair lacks matching stapled app notarization")
        for component, signing in components.items():
            if (not isinstance(signing, dict) or signing.get("schema") != "airk-native-signing/1"
                    or signing.get("target") != target or signing.get("commit") != commit
                    or signing.get("cargo_lock_sha256") != receipt["cargo_lock_sha256"]
                    or signing.get("binary_sha256") != payload[component]
                    or not re.fullmatch(r"[0-9a-f]{64}", signing.get("source_sha256", ""))):
                raise ValueError("Signing receipt does not bind this build")
            verification = signing.get("verification", {})
            if verification.get("timestamp_present") is not True:
                raise ValueError("Trusted signing timestamp missing")
            if "apple" in target:
                if (signing.get("platform") != "Darwin" or signing.get("team_id") != "5PX7D99PXA"
                        or verification.get("trust") != "apple_developer_id"
                        or verification.get("team_id") != "5PX7D99PXA"
                        or verification.get("hardened_runtime") is not True
                        or (signing.get("notarization") or {}).get("status") != "Accepted"
                        or not (signing.get("notarization") or {}).get("id")):
                    raise ValueError("Apple signature or accepted notarization missing")
            elif (signing.get("platform") != "Windows" or signing.get("azure") != signer.AZURE_SIGNING
                  or verification.get("trust") != "authenticode_valid"
                  or not re.fullmatch(r"[0-9a-fA-F]{40}", signing.get("identity", ""))
                  or verification.get("signer_thumbprint") != signing["identity"]):
                raise ValueError("Azure Authenticode identity missing")
    elif signing is not None:
        raise ValueError("Unsigned native candidate contains signing metadata")
    return receipt, archive


def stage_signing(directory, target, commit, version, *, tree=None, cuda=None):
    """Restore only the inventory of the verified native candidate."""
    if target not in SIGNED_TARGETS:
        raise ValueError("Unsupported signing target")
    receipt, archive = verify_native(directory, target, commit, version, False, tree=tree, cuda_witness=host_cuda_witness(cuda))
    builder = native.runtime_builder()
    os_name = "windows" if "windows" in target else "macos"
    executables = tuple(dict.fromkeys((*builder.runtime_executables(os_name, version),
                                       builder.launcher_name(os_name, version))))
    output = ROOT / "artifacts" / "runtime" / target
    output.mkdir(parents=True, exist_ok=False)
    with zipfile.ZipFile(archive) as zipped:
        for name in receipt["payload"]:
            destination = output / name
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(zipped.read(name))
    for name in executables:
        (output / name).chmod(0o755)


def screenshot_file(path):
    """A published product screenshot: a regular, bounded PNG file."""
    if (path.is_symlink() or not path.is_file() or not 0 < path.stat().st_size <= media.SCREENSHOT_BYTES):
        raise ValueError("Product screenshot is missing, linked, oversized or not a PNG: " + str(path))
    try:
        media.png_size(path.read_bytes())
    except ValueError as error:
        raise ValueError(f"{path}: {error}") from error
    return path


def screenshot_sources(version, source=None):
    """The checked-in screenshots a release of `version` publishes, validated before assembly."""
    source = SCREENSHOT_SOURCE if source is None else source
    paths, errors = [], []
    for name in sorted(publication.screenshot_assets(version)):
        try:
            paths.append(screenshot_file(source / name))
        except ValueError as error:
            errors.append(str(error))
    if errors:
        raise ValueError("Release requires captured PNGs in site/screenshots/ "
                         "(see scripts/release-screenshots/README.md):\n" + "\n".join(errors))
    return paths


def interface_previews(version, commit, tag=None):
    if tuple(map(int, version.split("."))) < (1, 7, 1):
        return ""
    if publication.screenshot_assets(version):
        base = f"https://github.com/{REPOSITORY}/releases/download/{tag or identity(version)}"
        return ("\n## Screenshots\n\n"
                f"![AIRK Admin in the browser]({base}/airk-admin-web.png)\n\n"
                f"![AIRK Workbench in the browser]({base}/airk-workbench-web.png)\n\n"
                f"![AIRK Workbench in VS Code]({base}/airk-workbench-vscode.png)\n\n"
                f"![AIRK Workbench console]({base}/airk-workbench-console.png)\n\n"
                "Captured from an installed build with a fictional fixture index.\n")
    base = f"https://raw.githubusercontent.com/{REPOSITORY}/{commit}/docs"
    return ("\n## Workbench and Explorer\n\n"
            "Collect cited evidence directly in Workbench, or inspect sources and manage indexing in Explorer. "
            "Workbench uses no generative AI; supported intent parsing and semantic retrieval use local models.\n\n"
            f"![AIRK Workbench]({base}/workbench/images/workbench-1.7.1-results.png)\n\n"
            f"![AIRK Explorer]({base}/explorer/images/explorer-1.7.1.png)\n\n"
            "Compiled UI previews with fictional project data; installed-editor qualification is separate.\n")


def producer_fingerprint(producer):
    return hashlib.sha256(json.dumps(producer, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


def write_source_record(output, directory, producer, target, commit, *, verified=None):
    raw = (directory / "manifest.json").read_bytes().decode("utf-8")
    manifest = json.loads(raw)
    receipts.validate_native_candidate(manifest)
    if verified is not None and manifest != verified:
        raise ValueError("Tested native candidate changed after archive verification")
    # The verified candidate's own version selects the producer catalog it must belong to.
    producers.validate_record(producer, commit, **producers.catalog_args(manifest["version"]))
    name = producers.native_artifact(producer, target)
    record = {"schema": "airk-release-source/1", "commit": commit, "target": target,
              "producer_sha256": producer_fingerprint(producer), "artifact": producer["artifacts"][name],
              "manifest_sha256": hashlib.sha256(raw.encode()).hexdigest(), "manifest_json": raw}
    output.mkdir(parents=True, exist_ok=False)
    (output / "source.json").write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")


def write_split_source_record(directory, output, producer, target, commit, version, *, tree=None, cuda=None):
    """Split versions: the source record binds the tested native pair alone (no VSIX is per target)."""
    require_campaign_producer(producer)
    witness = host_cuda_witness(cuda)
    receipt, archive = verify_native(directory, target, commit, version, False, tree=tree, cuda_witness=witness)
    if witness is not None:
        with zipfile.ZipFile(archive) as zipped:
            if zipped.getinfo("airk-build.json").file_size > 65_536:
                raise ValueError("Tested CUDA build receipt exceeds bound")
            build = zipped.read("airk-build.json")
        if hashlib.sha256(build).hexdigest() != receipt["payload"]["airk-build.json"]:
            raise ValueError("Tested CUDA build receipt changed")
    write_source_record(output, directory, producer, target, commit, verified=receipt)
    if witness is not None:
        (output / TESTED_BUILD).write_bytes(build)
        (output / CUDA_WITNESS).write_bytes(witness[1])


def read_tested_cuda(directory, original):
    if "airk-cuda-runtime.json" not in original["payload"]:
        if any((directory / name).exists() for name in (CUDA_WITNESS, TESTED_BUILD)):
            raise ValueError("Unexpected CUDA witness for a CPU candidate")
        return None
    def read(name, limit):
        path = directory / name
        facts = path.lstat()
        if (not stat.S_ISREG(facts.st_mode) or facts.st_nlink != 1 or facts.st_size > limit
                or getattr(facts, "st_file_attributes", 0) & 0x400):
            raise ValueError("Invalid protected CUDA source artifact")
        with path.open("rb") as stream:
            data = stream.read(limit + 1)
        if len(data) != facts.st_size:
            raise ValueError("Protected CUDA source artifact changed")
        return data
    build = read(TESTED_BUILD, 65_536)
    if hashlib.sha256(build).hexdigest() != original["payload"]["airk-build.json"]:
        raise ValueError("Protected CUDA build differs from the tested producer")
    parsed = json.loads(build)
    receipts.validate_build_receipt(parsed)
    witness = read(CUDA_WITNESS, 4 << 20)
    files = verified_cuda_files(original["target"], parsed["static_ort"], witness)
    if any(original["payload"].get(name) != digest for name, digest in files.items()):
        raise ValueError("CUDA roster differs from original tested package")
    return parsed["static_ort"], witness


def source_receipt(directory, producer, target, commit, version, tree=None):
    # A protected platform job emits this after verifying the complete pinned
    # native/VSIX artifacts. Assembly downloads it from the same release run.
    record = extension.read_receipt(directory / "source.json")
    name = producers.native_artifact(producer, target)
    raw = record.get("manifest_json", "")
    if (record.get("schema") != "airk-release-source/1" or record.get("commit") != commit
            or record.get("target") != target or record.get("producer_sha256") != producer_fingerprint(producer)
            or record.get("artifact") != producer["artifacts"][name]
            or not isinstance(raw, str) or hashlib.sha256(raw.encode()).hexdigest() != record.get("manifest_sha256")):
        raise ValueError("Source receipt differs from this release's pinned producer")
    original = json.loads(raw)
    if not receipts.split_version(version):
        raise ValueError("Original native receipt requires the current service and CLI pair")
    try:
        receipts.validate_native_candidate(original)
    except ValueError as error:
        raise ValueError(f"Original native receipt differs from the split contract: {error}") from error
    if (original.get("target") != target
            or original.get("version") != version
            or not extension.package.same_source(original, commit, tree) or original.get("dirty_checkout") is not False
            or original.get("signed_distribution") is not False or original.get("signing") is not None
            or original.get("cargo_lock_sha256") != digest(ROOT / "Cargo.lock")
            or original.get("toolchain_file_sha256") != digest(ROOT / "rust-toolchain.toml")):
        raise ValueError("Original native receipt has different provenance")
    return original


def verify_installer(directory, target, commit, version, runtime, *, published=False, cuda_witness=None):
    """Recheck sealed bytes and native/signing provenance from the platform job.

    Windows/Mac OS signature checks happen on their native signing runners. The
    assembly host validates their exact retained receipts and final artifact hash.
    """
    if not receipts.split_version(version) or runtime.get("schema") != receipts.NATIVE_CANDIDATE:
        raise ValueError("Standalone installer requires a current AIRK Service candidate")
    name = standalone.artifact(version, target)
    manifest_name = standalone.manifest(version, target) if published else "installer.json"
    if (directory.is_symlink() or not directory.is_dir()
            or not published and {path.name for path in directory.iterdir()} != {name, manifest_name, "SHA256SUMS"}
            or any((directory / entry).is_symlink() or not (directory / entry).is_file()
                   for entry in (name, manifest_name, "SHA256SUMS"))):
        raise ValueError("Unexpected standalone installer files")
    receipt = extension.read_receipt(directory / manifest_name)
    archive = directory / name
    metadata = archive.stat()
    if not 0 < metadata.st_size <= 4_294_967_296 or metadata.st_nlink != 1:
        raise ValueError("Linked, empty or oversized standalone installer")
    if (receipt.get("schema") != "airk-standalone-installer/1"
            or receipt.get("version") != version or receipt.get("target") != target
            or receipt.get("commit") != commit
            or receipt.get("cargo_lock_sha256") != digest(ROOT / "Cargo.lock")
            or receipt.get("runtime_install_sha256") != runtime.get("install_manifest_sha256")
            or receipt.get("runtime_source") != runtime.get("source")
            or receipt.get("artifact") != name or receipt.get("artifact_sha256") != digest(archive)
            or receipt.get("installer_kind") != standalone.TARGETS[target][2]):
        raise ValueError("Standalone installer source, runtime or artifact identity differs")
    expected = f'{digest(archive)}  {name}\n{digest(directory / manifest_name)}  {manifest_name}\n'
    if not published and (directory / "SHA256SUMS").read_text(encoding="utf-8") != expected:
        raise ValueError("Standalone installer checksums differ")
    payload = receipt.get("payload")
    if not isinstance(payload, dict) or not 0 < len(payload) <= 15_000:
        raise ValueError("Invalid standalone installer payload roster")
    for path, value in payload.items():
        extension.package.safe_name(path)
        if not re.fullmatch(r"[0-9a-f]{64}", value):
            raise ValueError("Invalid standalone installer payload digest")
    service = split_service_payload(receipt, target, runtime, payload, cuda_witness=cuda_witness)
    wrappers = set(payload) - set(service)
    if "windows" not in target:
        # The pinned roster of every payload/ file; install.sh / Install AIRK.command check it first.
        sums = "".join(f"{payload[path]}  {path}\n" for path in sorted(service)).encode()
        if payload.get("payload.sha256") != hashlib.sha256(sums).hexdigest():
            raise ValueError("Standalone installer payload roster differs from its payload")
    if "windows" in target:
        # The Inno license is already checked in the service payload roster.
        if wrappers:
            raise ValueError("Unexpected Windows installer payload files")
        signing, uninstaller = receipt.get("signing"), receipt.get("uninstaller")
        if not isinstance(signing, dict) or not isinstance(uninstaller, dict):
            raise ValueError("Standalone Windows installer lacks signature evidence")
        for item in (signing, uninstaller):
            identity = item.get("identity", "")
            verification = item.get("verification", {})
            if (item.get("azure") != signer.AZURE_SIGNING
                    or not re.fullmatch(r"[0-9a-fA-F]{40}", identity)
                    or verification.get("trust") != "authenticode_valid"
                    or verification.get("timestamp_present") is not True
                    or verification.get("signer_thumbprint") != identity):
                raise ValueError("Standalone Windows Authenticode evidence differs")
        if (signing.get("platform") != "Windows" or signing.get("binary_sha256") != digest(archive)
                or not re.fullmatch(r"[0-9a-f]{64}", uninstaller.get("unsigned_sha256", ""))
                or not re.fullmatch(r"[0-9a-f]{64}", uninstaller.get("binary_sha256", ""))
                or receipt.get("installer_source_sha256") != digest(ROOT / "installers/windows/airk-service.iss")):
            raise ValueError("Standalone Windows installer/uninstaller provenance differs")
        inno.verify_receipt(receipt.get("compiler"), version)
    elif "apple" in target:
        signing = receipt.get("signing", {})
        notarization = signing.get("notarization", {})
        mac_wrappers = {"Install AIRK.command", "README.txt", "payload.sha256"}
        if (wrappers != mac_wrappers
                or receipt.get("runtime_signing") != runtime.get("signing")
                or not re.fullmatch(r"[0-9a-f]{64}", receipt.get("runtime_signing_sha256", ""))
                or signing.get("platform") != "Darwin" or signing.get("trust") != "apple_developer_id"
                or not re.fullmatch(r"[0-9a-f]{40}", signing.get("identity", ""))
                or signing.get("team_id") != "5PX7D99PXA"
                or signing.get("certificate_sha256") != "4260bd90b8623e45da6d67144a2bff4fd8fa0a8186c7281c0125e39877c3f5c1"
                or signing.get("timestamp_present") is not True
                or notarization.get("status") != "Accepted" or not notarization.get("id")
                or notarization.get("stapled") is not True or notarization.get("scope") != name):
            raise ValueError("Standalone Mac signature, payload or notarization evidence differs")
        mac = module("standalone_macos_package", "package-standalone-macos.py")
        bootstrap = mac.split_installer_files(version, target, receipt["payload_inventory_sha256"],
                                              payload["payload.sha256"],
                                              payload["payload/AIRK.app/Contents/MacOS/airksvc"], len(service))
        for path, encoded in bootstrap.items():
            if payload[path] != hashlib.sha256(encoded).hexdigest():
                raise ValueError("Standalone Mac installer bootstrap differs from reviewed source")
    else:
        if (wrappers != {"install.sh", "README.txt", "payload.sha256"}
                or receipt.get("signing") != {"platform": "Linux", "trust": "unsigned"}):
            raise ValueError("Standalone Linux installer must retain explicit unsigned provenance")
        linux = module("standalone_linux_package", "package-standalone-linux.py")
        values = {"VERSION": version, "ARCHIVE_NAME": name, "DIRECTORY_NAME": name.removesuffix(".tar.gz"),
                  "PAYLOAD_FILE_COUNT": len(service), "PAYLOAD_SUMS_SHA256": payload["payload.sha256"],
                  "INVENTORY_SHA256": receipt["payload_inventory_sha256"],
                  "AIRK_SHA256": payload["payload/service/airksvc"]}
        expected_wrappers = {path: linux.render_template(path + ".in", values).encode()
                             for path in ("install.sh", "README.txt")}
        if any(payload[path] != hashlib.sha256(encoded).hexdigest() for path, encoded in expected_wrappers.items()):
            raise ValueError("Standalone Linux installer bootstrap differs from reviewed source")
        if receipt.get("native_archive_sha256") != runtime["archive_sha256"]:
            raise ValueError("Standalone Linux native archive identity differs")
        linux.verify_installer(archive, payload, name.removesuffix(".tar.gz"))
        verify_linux_inventory(archive, name.removesuffix(".tar.gz"), version, runtime, service, linux)
    return receipt, archive


SERVICE_PAYLOAD = "airk-service-payload/1"


def split_service_payload(receipt, target, runtime, payload, *, cuda_witness=None):
    """The installer's payload/ roster: the plan §9.5 layout of the tested (signed) pair, its
    pinned `airk-service-payload/1` inventory and, on Windows, the Inno Setup license notice."""
    linux = module("standalone_linux_layout", "package-standalone-linux.py")
    os_name = receipts.platform_of(target)[0]
    cuda_files = verified_cuda_files(target, *cuda_witness) if cuda_witness is not None else None
    expected = {"payload/" + placed: runtime["payload"][name]
                for placed, name in linux.layout_names(runtime["payload"], os_name, cuda_files=cuda_files).items()}
    inventory = receipt.get("payload_inventory_sha256")
    if (receipt.get("payload_schema") != SERVICE_PAYLOAD or not isinstance(inventory, str)
            or not re.fullmatch(r"[0-9a-f]{64}", inventory) or payload.get("payload/payload-inventory.json") != inventory):
        raise ValueError("Split installer lacks its pinned service payload inventory")
    service = {path: value for path, value in payload.items() if path.startswith("payload/")}
    extra = {"payload/payload-inventory.json", *(("payload/notices/inno-setup/LICENSE.txt",) if os_name == "windows" else ())}
    if not extra <= set(service) or {path: value for path, value in service.items() if path not in extra} != expected:
        raise ValueError("Standalone installer contains a different native runtime")
    return service


def verify_linux_inventory(archive, directory_name, version, runtime, service, linux):
    """The tar's payload-inventory.json describes exactly the placed files, images and admin shell."""
    with tarfile.open(archive, "r|gz") as packaged:
        for member in packaged:
            if member.name == directory_name + "/payload/payload-inventory.json":
                if not member.isfile() or member.size > 1 << 20:
                    raise ValueError("Linux service payload inventory exceeds its bound")
                inventory = json.loads(packaged.extractfile(member).read())
                break
        else:
            raise ValueError("Linux installer lacks its service payload inventory")
    files = inventory.get("files") if isinstance(inventory, dict) else None
    expected = {path.removeprefix("payload/"): value for path, value in service.items()
                if path != "payload/payload-inventory.json"}
    if (not isinstance(files, dict) or set(files) != set(expected)
            or any(not isinstance(row, dict) or set(row) != {"sha256", "bytes"} or row["sha256"] != expected[path]
                   or type(row["bytes"]) is not int or row["bytes"] < 0 for path, row in files.items())
            or {key: value for key, value in inventory.items() if key != "files"} != {
                "schema": SERVICE_PAYLOAD, "version": version, "channel": "stable", "target": linux.TARGET,
                "executables": linux.SERVICE_IMAGES, "admin_assets": runtime["admin_assets"],
                "signing": linux.LINUX_SIGNING}):
        raise ValueError("Linux service payload inventory differs from the tested pair")


def assemble(directory, output, commit, version, tag, channel, run_id, attempt, producer=None, *, tree=None,
             pinned=False, source_records=False):
    if tag != identity(version) or channel not in ("preview", "stable"):
        raise ValueError("Invalid release identity/channel")
    if not receipts.split_version(version):
        raise ValueError("Assembly requires the current native and universal VSIX catalog")
    return assemble_split(directory, output, commit, version, tag, channel, run_id, attempt, producer,
                          tree=tree, pinned=pinned, source_records=source_records)


def universal_vsix(directory, producer, commit, version, channel, run_id, *, tree=None):
    """The release run's channel-promoted universal VSIX, bound to the producer's tested VSIX.

    Only the pre-release property may differ (promote-vsix.py channel); every extension byte,
    the UI inventory and the supported I2 contracts are the tested ones. No native identity
    participates: a universal VSIX is never native platform evidence.
    """
    tested_dir = directory / producers.universal_artifact(producer)
    tested, _ = candidate(tested_dir, schema=receipts.VSIX)
    receipts.validate_vsix(tested)
    if not extension.package.same_source(tested, commit, tree) or tested["version"] != version:
        raise ValueError("Producer universal VSIX has different provenance")
    released_dir = directory / f"{producers.UNIVERSAL}{commit}-{run_id}"
    released, archive = candidate(released_dir, schema=receipts.VSIX)
    extension.verify(released_dir, commit, version, channel, receipts=[released_dir / "manifest.json"], tree=tree)
    keys = ("version", "tree", "extension_id", "display_name", "target", "i2_contracts", "required_capabilities",
            "ui_inventory_sha256", "locks", "node", "vsce", "archive", "payload")
    if (any(released[key] != tested[key] for key in keys)
            or released["pre_release"] == tested["pre_release"] and released["archive_sha256"] != tested["archive_sha256"]):
        raise ValueError("Release VSIX differs from the producer's tested universal VSIX")
    return released_dir / "manifest.json", archive


def assemble_split(directory, output, commit, version, tag, channel, run_id, attempt, producer, *, tree=None,
                   pinned=False, source_records=False):
    """Split catalog: per target the signed (Linux: promoted) pair and installer, one universal VSIX."""
    require_campaign_producer(producer)
    if producer is None or not source_records:
        raise ValueError("Split releases require an authenticated producer and source receipts")
    (producers.validate_record if pinned else producers.verify_record)(producer, commit, version=version)
    manifest, vsix = universal_vsix(directory, producer, commit, version, channel, run_id, tree=tree)
    vsix_sha256 = digest(vsix)
    selected = []
    for target in native.TARGETS:
        signed = target in SIGNED_TARGETS
        prefix = "airk-signed" if signed else "airk"
        native_dir = directory / f"{prefix}-native-{target}-{commit}-{run_id}"
        source_dir = directory / f"airk-source-{target}-{commit}-{run_id}"
        original = source_receipt(source_dir, producer, target, commit, version, tree)
        witness = read_tested_cuda(source_dir, original)
        receipt, archive = verify_native(native_dir, target, commit, version, signed, tree=tree, cuda_witness=witness)
        if signed:
            if receipt["signing"]["source_install_sha256"] != original["payload"]["airk-install.json"]:
                raise ValueError("Signed pair did not originate in the tested candidate")
            for name, component in receipt["signing"]["components"].items():
                if component["source_sha256"] != original["payload"][name]:
                    raise ValueError("Signed component did not originate in the tested candidate")
            if "windows" in target:
                mutable = set(receipt["signing"]["components"]) | {"airk-runtime.json", "airk-build.json", "airk-install.json"}
                if ({k: v for k, v in receipt["payload"].items() if k not in mutable}
                        != {k: v for k, v in original["payload"].items() if k not in mutable}):
                    raise ValueError("Signing changed an immutable tested Windows payload")
            # Signing transforms executables only: the admin shell and interfaces stay the tested ones.
            if any(receipt[key] != original[key] for key in ("tree", "source", "admin_assets", "i1_protocol",
                                                             "i2_contract", "cargo_lock_sha256")):
                raise ValueError("Signed pair changed the tested source, admin or interface identity")
        elif receipt != original:
            raise ValueError("Linux native package differs from the tested producer")
        selected.extend(((archive, archive.name),
                         (native_dir / "manifest.json", f"airk-{version}-{target}.native-manifest.json")))
        if publication.current(version, channel):
            portable_dir = directory / f"airk-portable-{target}-{commit}-{run_id}"
            portable_owner = module("portable_package", "package-portable.py")
            _, portable_archive = portable_owner.verify(portable_dir, receipt, digest(native_dir / "manifest.json"),
                                                        channel=channel, vsix_sha256=vsix_sha256)
            selected.extend(((portable_archive, portable_archive.name),
                             (portable_dir / standalone.portable_manifest(version, target), standalone.portable_manifest(version, target))))
        if standalone.required(version, channel):
            installer_dir = directory / f"airk-installer-{target}-{commit}-{run_id}"
            _, installer = verify_installer(installer_dir, target, commit, version, receipt, cuda_witness=witness)
            selected.extend(((installer, installer.name),
                             (installer_dir / "installer.json", standalone.manifest(version, target))))
    selected.extend(((vsix, vsix.name), (manifest, f"airk-{version}.vsix-manifest.json")))
    if ({name for _, name in selected}
            != publication.catalog_names(version, channel, commit, producer, dict(run_id=str(run_id)))[2]):
        raise ValueError("Assembled assets differ from the split release catalog")
    screenshots = screenshot_sources(version)
    output.mkdir(parents=True, exist_ok=False)
    for source, name in selected:
        shutil.copyfile(source, output / name)
    for source in screenshots:
        shutil.copyfile(source, output / source.name)
    record = {"schema": "airk-github-release/1", "tag": tag, "package_version": version,
              "commit": commit, "tree": tree, "channel": channel, "run_id": str(run_id), "attempt": str(attempt),
              "assets": {name: digest(output / name) for _, name in selected}, "producer": producer}
    if publication.current(version, channel):
        record["schema"] = publication.RELEASE
        record["installers"] = publication.installer_rows(version, channel)
        publication.validate_release(record)
    (output / "release.json").write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
    notes = (f"AIRK {tag} ({channel})\n\n"
             "**Give Claude Code, Codex, Gemini CLI/Antigravity, GitHub Copilot and other MCP-capable agents "
             "a shared, local index of your workspace.** AIRK returns small, cited passages and facts, each "
             "with its file path, content hash and original location, instead of whole files. Your agent "
             "does the reasoning; you can check exactly what it used.\n\n"
             f"Package version: {version}. Source commit: {commit}.\n"
             f"Changes and upgrade guidance: https://github.com/{REPOSITORY}/blob/{commit}/docs/releases/release-{version}.md\n"
             f"Build and checks: https://github.com/{REPOSITORY}/actions/runs/{producer['run_id']}/attempts/{producer['attempt']}\n"
             f"Signing and assembly: https://github.com/{REPOSITORY}/actions/runs/{run_id}/attempts/{attempt}\n\n"
             + ("Installers: signed Windows EXE, signed/notarized macOS DMG and unsigned Linux tar.gz. "
                if standalone.required(version, channel) else "") +
             "Each native ZIP holds the AIRK service (`airksvc`) and its command-line client (`airk`) for one "
             "OS/architecture. The VS Code extension is one universal VSIX "
             f"(airk-{version}.vsix) with no native code; it connects to a separately installed AIRK service. "
             "Windows uses Ioka LLC Azure Artifact Signing. macOS executables use Developer ID signing, accepted "
             "Apple notarization and a stapled app ticket. Linux is unsigned.\n\n"
             "SHA256SUMS covers packages and build records" + (" and product screenshots" if screenshots else "") +
             ". The release tag matches the service and "
             "extension version.\n\n"
             "Installed-editor and oldest-OS qualification remain separate. Review the release checklist "
             "and dependency notices. This release does not publish to Visual Studio Marketplace.\n")
    notes += interface_previews(version, commit, tag)
    (output / "release-notes.md").write_text(notes, encoding="utf-8")
    sums = {path.name: digest(path) for path in output.iterdir()}
    checksums = "".join(f"{value}  {name}\n" for name, value in sorted(sums.items()))
    (output / "SHA256SUMS").write_text(checksums, encoding="utf-8")
    return record


def github(path, *, missing=False, paginate=False):
    return reads.get(f"repos/{REPOSITORY}/{path}", missing=missing, paginate=paginate)


def release_id_for_tag(tag):
    # The by-tag endpoint returns published releases only. Include drafts and
    # every page, so an earlier partial publication cannot be overwritten.
    pages = github("releases?per_page=100", paginate=True)
    matches = [entry for page in pages for entry in page if entry.get("tag_name") == tag]
    if not matches:
        return None
    if len(matches) != 1 or type(matches[0].get("id")) is not int or matches[0]["id"] <= 0:
        raise ValueError("Ambiguous or invalid release identity; inspect retained drafts")
    return matches[0]["id"]


def require_unused_tag(tag):
    if (github(f"releases/tags/{tag}", missing=True) is not None
            or release_id_for_tag(tag) is not None
            or github(f"git/ref/tags/{tag}", missing=True) is not None):
        raise ValueError("Release/tag already exists; finish the existing release or select an unused package version")


def verify_bundle(directory, commit, version, tag, run_id, attempt):
    record = extension.read_receipt(directory / "release.json")
    expected_schema = publication.RELEASE if publication.current(version, record.get("channel")) else "airk-github-release/1"
    if (record.get("schema") != expected_schema or record.get("commit") != commit
            or record.get("tag") != tag or record.get("package_version") != version
            or record.get("run_id") != str(run_id) or record.get("attempt") != str(attempt)
            or record.get("channel") not in ("preview", "stable")):
        raise ValueError("Release bundle belongs to another run or commit")
    if expected_schema == publication.RELEASE:
        publication.validate_release(record)
    if not receipts.split_version(version):
        raise ValueError("Release bundle requires the current native and universal VSIX catalog")
    if not isinstance(record.get("producer"), dict) or "release_tooling_repair" in record:
        raise ValueError("Release bundle lacks its authenticated producer")
    expected = set(publication.catalog_names(version, record["channel"], commit, record["producer"],
                                            dict(run_id=str(run_id)))[2])
    if set(record["assets"]) != expected:
        raise ValueError("Release bundle asset set differs")
    expected.update(publication.record_files(version))
    actual_names = set(p.name for p in directory.iterdir())
    if directory.is_symlink() or actual_names != expected:
        raise ValueError("Unexpected release bundle files")
    if any(p.is_symlink() or not p.is_file() for p in directory.iterdir()):
        raise ValueError("Release bundle links rejected")
    for name in publication.screenshot_assets(version):
        screenshot_file(directory / name)
    for name, value in record["assets"].items():
        if digest(directory / name) != value:
            raise ValueError("Release bundle digest mismatch")
    sums = {p.name: digest(p) for p in directory.iterdir() if p.name != "SHA256SUMS"}
    if (directory / "SHA256SUMS").read_text(encoding="utf-8") != "".join(f"{value}  {name}\n" for name, value in sorted(sums.items())):
        raise ValueError("Release bundle checksums differ")
    vsix = extension.read_receipt(directory / f"airk-{version}.vsix-manifest.json")
    receipts.validate_vsix(vsix)
    for target in native.TARGETS:
        manifest_path = directory / f"airk-{version}-{target}.native-manifest.json"
        runtime = extension.read_receipt(manifest_path)
        receipts.validate_native_candidate(runtime)
        if (runtime["target"] != target or runtime["version"] != version
                or runtime["signed_distribution"] is not (target in SIGNED_TARGETS)
                or runtime["signed_distribution"] and runtime["signing"].get("schema") != receipts.HOSTED_PAIR_SIGNING):
            raise ValueError("Native manifest provenance or signing state differs")
        if standalone.required(version, record["channel"]):
            verify_installer(directory, target, commit, version, runtime, published=True)
        if publication.current(version, record["channel"]):
            portable_owner = module("portable_package", "package-portable.py")
            portable_owner.verify(directory, runtime, digest(manifest_path), published=True,
                                  channel=record["channel"], vsix_sha256=record["assets"][vsix["archive"]])
    return record


def stage_marketplace_bundle(directory, output, commit, version, channel, run_id, attempt, *, tree=None,
                             published_only=False):
    """Revalidate the signed producer's complete set and copy its exact VSIX bytes.

    No compilation, signing, channel rewriting or package regeneration is allowed.
    GitHub and Marketplace therefore share native and compiled extension identities.
    """
    record = verify_bundle(directory, commit, version, identity(version), run_id, attempt)
    if record["channel"] != channel:
        raise ValueError("Signed bundle has a different channel")
    producer = record.get("producer")
    if producer is None:
        raise ValueError("Signed release has no authenticated CI producer")
    producers.verify_record(producer, commit, **producers.catalog_args(version))
    if published_only:
        published = github(f"releases/tags/{identity(version)}", missing=True)
        tag = github(f"git/ref/tags/{identity(version)}", missing=True)
        if (not published or published.get("draft") is not False
                or published.get("tag_name") != identity(version)
                or published.get("target_commitish") != commit
                or published.get("prerelease") is not (channel == "preview")
                or not tag or tag.get("object", {}).get("sha") != commit):
            raise ValueError("Marketplace publication requires the matching published GitHub release first")
        assets = published.get("assets", [])
        actual = {asset.get("name"): asset.get("digest") for asset in assets}
        expected = {path.name: "sha256:" + digest(path) for path in directory.iterdir()}
        if len(actual) != len(assets) or actual != expected:
            raise ValueError("Published GitHub assets differ from the selected signed producer")
        verify_marketplace_screenshots(directory / f"airk-{version}.vsix", version, assets)
    if output.exists():
        raise ValueError("Marketplace staging destination must be fresh")
    return stage_universal(directory, output, record, commit, version, channel, run_id, attempt, tree=tree)


def verify_marketplace_screenshots(archive, version, assets):
    """Require the signed VSIX's literal image URLs to serve the release-pinned bytes."""
    names = publication.screenshot_assets(version)
    if not names:
        return
    tag = identity(version)
    with zipfile.ZipFile(archive) as package:
        entry = package.getinfo("extension/readme.md")
        if not 0 < entry.file_size <= 1_048_576:
            raise ValueError("Marketplace README is empty or oversized")
        listing = package.read(entry).decode("utf-8")
    urls = extension.package.verify_listing_images(listing)
    if sorted(urls) != sorted(media.screenshot_url(tag, name) for name in names):
        raise ValueError("Marketplace README must link each matching GitHub release screenshot exactly once")
    images = [asset for asset in assets if asset["name"] in names]
    if len(images) != len(names) or {asset["name"] for asset in images} != names:
        raise ValueError("Published GitHub release screenshot set differs")
    for asset in images:
        media.public_screenshot(tag, asset)


def stage_universal(directory, output, record, commit, version, channel, run_id, attempt, *, tree=None):
    """Copy the signed release's one universal VSIX for Marketplace; no native byte participates."""
    archive_name, manifest_name = f"airk-{version}.vsix", f"airk-{version}.vsix-manifest.json"
    with tempfile.TemporaryDirectory(prefix="airk-marketplace-verify-") as temporary:
        staging = Path(temporary) / "vsix"
        destination = staging / "universal"
        destination.mkdir(parents=True)
        shutil.copyfile(directory / archive_name, destination / archive_name)
        shutil.copyfile(directory / manifest_name, destination / "manifest.json")
        (destination / "SHA256SUMS").write_text(
            f"{digest(destination / archive_name)}  {archive_name}\n"
            f"{digest(destination / 'manifest.json')}  manifest.json\n", encoding="utf-8")
        extension.verify(staging, commit, version, channel, tree=tree)
        # Recheck complete source bytes after validation, before emitting anything.
        verify_bundle(directory, commit, version, identity(version), run_id, attempt)
        shutil.copytree(staging, output)
        if (digest(output / "universal" / archive_name) != record["assets"][archive_name]
                or digest(output / "universal" / "manifest.json") != record["assets"][manifest_name]):
            raise ValueError("Marketplace staging changed the signed producer's package bytes")
    return record


def qualified_signed_preflight(run_id):
    commit, version, tag = context()
    if os.environ.get("GITHUB_REF") != "refs/heads/" + authority.CAMPAIGN_BRANCH or not publication.current(version, "stable"):
        raise ValueError("Retained signed publication is only the current campaign path")
    authority.verify_campaign_publisher(producers.api, os.environ["GITHUB_RUN_ID"], os.environ["GITHUB_RUN_ATTEMPT"], commit)
    if producers.positive(run_id) == producers.positive(os.environ["GITHUB_RUN_ID"]):
        raise ValueError("Retained signed publication needs an earlier successful run")
    origin = {"branch": authority.CAMPAIGN_BRANCH}
    record = producers.attest_signed_release(run_id, commit, **origin)
    return commit, version, tag, record


def publish_qualified(signed_producer, expected_producer, channel, resume=False):
    """Publish only an API-authenticated owned snapshot of the qualified assembly."""
    if channel not in ("stable", "preview"):
        raise ValueError("Retained publication requires its reviewed channel")
    if not isinstance(signed_producer, dict) or not isinstance(expected_producer, dict):
        raise ValueError("Retained publication requires both protected producer records")
    commit, version, tag, observed = qualified_signed_preflight(signed_producer.get("run_id"))
    if authority.canonical(observed) != authority.canonical(signed_producer):
        raise ValueError("Qualified signed assembly identity changed")
    producers.validate_record(expected_producer, commit, version=version)
    require_campaign_producer(expected_producer)
    tree = extension.package.source_tree(commit)
    with tempfile.TemporaryDirectory(prefix="airk-qualified-publish-") as temporary:
        snapshot = Path(temporary) / "bundle"
        # The bytes come from the artifact whose digest the actual GitHub API
        # authenticated. A caller's local directory/JSON never substitutes.
        producers.download_signed_release(signed_producer, commit, snapshot, version, channel,
                                         tree=tree, full_bundle=True)
        record = verify_bundle(snapshot, commit, version, tag, signed_producer["run_id"], signed_producer["attempt"])
        if authority.canonical(record.get("producer")) != authority.canonical(expected_producer):
            raise ValueError("Qualified bundle does not contain the pinned complete CI producer")
        require_campaign_producer(record["producer"])
        producers.verify_record(record["producer"], commit, **producers.catalog_args(version))
        authority.verify_campaign_publisher(producers.api, os.environ["GITHUB_RUN_ID"], os.environ["GITHUB_RUN_ATTEMPT"], commit)
        origin = {"branch": authority.CAMPAIGN_BRANCH}
        final_signed = producers.attest_signed_release(signed_producer["run_id"], commit, **origin)
        if authority.canonical(final_signed) != authority.canonical(signed_producer):
            raise ValueError("Qualified signed assembly changed before publication")
        return _publish_assets(snapshot, record, tag, commit, resume)


def publish(directory, resume=False, signed_producer=None, expected_producer=None, qualified_channel=None):
    if signed_producer is not None:
        if directory is not None:
            raise ValueError("Qualified publication takes its bytes only from the authenticated signed artifact")
        return publish_qualified(signed_producer, expected_producer, qualified_channel, resume)
    commit, version, tag = context()
    if os.environ.get("GITHUB_REF") == "refs/heads/" + authority.CAMPAIGN_BRANCH:
        raise ValueError("Campaign publication requires its previously qualified signed assembly")
    attempt = os.environ["GITHUB_RUN_ATTEMPT"]
    if resume:
        attempt = extension.read_receipt(directory / "release.json")["attempt"]
        if not 0 < producers.positive(attempt) <= producers.positive(os.environ["GITHUB_RUN_ATTEMPT"]):
            raise ValueError("Release bundle comes from a future attempt")
    record = verify_bundle(directory, commit, version, tag, os.environ["GITHUB_RUN_ID"], attempt)
    require_campaign_producer(record.get("producer"))
    producers.verify_record(record["producer"], commit, **producers.catalog_args(version))
    return _publish_assets(directory, record, tag, commit, resume)


def _publish_assets(directory, record, tag, commit, resume):
    """Upload/read back the caller's already verified owned bundle; no rebuilds."""
    assets = sorted(directory.iterdir())
    release_id = release_id_for_tag(tag) if resume else None
    expected = {p.name: "sha256:" + digest(p) for p in assets}
    if release_id is not None:
        uploaded = github(f"releases/{release_id}")
        actual = {p["name"]: p.get("digest") for p in uploaded["assets"]}
        if (uploaded.get("id") != release_id or uploaded.get("tag_name") != tag
                or uploaded.get("target_commitish") != commit
                or uploaded.get("prerelease") is not (record["channel"] == "preview")
                or len(uploaded["assets"]) != len(actual)
                or any(name not in expected or expected[name] != value for name, value in actual.items())):
            raise ValueError("Existing release identity/assets differ; draft retained for inspection")
        tag_ref = github(f"git/ref/tags/{tag}", missing=True)
        if tag_ref is not None and tag_ref.get("object", {}).get("sha") != commit:
            raise ValueError("Release tag points at another commit; draft retained for inspection")
        if uploaded.get("draft") is False:
            if actual != expected or tag_ref is None:
                raise ValueError("Published release is incomplete or has no matching tag")
            print("Verified release already published")
            return
        if uploaded.get("draft") is not True:
            raise ValueError("Invalid remote draft state")
        missing = [str(p) for p in assets if p.name not in actual]
        if missing:
            subprocess.run(["gh", "release", "upload", tag, "--repo", REPOSITORY, *missing], check=True)
    else:
        require_unused_tag(tag)
        create_draft(tag, commit, record["channel"], directory, assets)
        release_id = release_id_for_tag(tag)
    if release_id is None:
        raise ValueError("Uploaded draft not found; rerun the failed publish job after inspection")
    uploaded = github(f"releases/{release_id}")
    actual = {p["name"]: p.get("digest") for p in uploaded["assets"]}
    if (uploaded.get("id") != release_id or uploaded.get("tag_name") != tag
            or uploaded["draft"] is not True or uploaded["target_commitish"] != commit
            or uploaded["prerelease"] is not (record["channel"] == "preview")
            or len(uploaded["assets"]) != len(expected) or actual != expected):
        raise ValueError("Uploaded draft identity/assets differ; draft retained for inspection")
    tag_ref = github(f"git/ref/tags/{tag}", missing=True)
    if tag_ref is not None and tag_ref.get("object", {}).get("sha") != commit:
        raise ValueError("Release tag points at another commit; draft retained for inspection")
    subprocess.run(["gh", "api", f"repos/{REPOSITORY}/releases/{release_id}", "--method", "PATCH",
                    "-F", "draft=false", "-f", "make_latest=" + ("true" if record["channel"] == "stable" else "false")],
                   check=True)


def create_draft(tag, commit, channel, directory, assets):
    command = ["gh", "release", "create", tag, "--repo", REPOSITORY, "--draft",
               "--target", commit, "--title", f"AIRK {tag}", "--notes-file", str(directory / "release-notes.md")]
    if channel == "preview":
        command.append("--prerelease")
    subprocess.run(command + [str(p) for p in assets], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("preflight", "stage-signing", "source-record", "assemble", "publish"))
    parser.add_argument("--directory", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--target", choices=native.TARGETS)
    parser.add_argument("--producer", type=Path)
    native.add_cuda_arguments(parser)
    parser.add_argument("--signed-run-id")
    parser.add_argument("--signed-producer", type=Path)
    parser.add_argument("--resume", action="store_true")
    parser.add_argument("--pinned-producer", action="store_true")
    parser.add_argument("--source-records", action="store_true")
    parser.add_argument("--channel", choices=("preview", "stable"), default="stable")
    args = parser.parse_args()
    if args.command not in ("stage-signing", "source-record") and any(
            value is not None for name, value in vars(args).items() if name.startswith("cuda_")):
        parser.error("Native CUDA inputs belong to the protected source-record or stage-signing step")
    commit, version, tag = context()
    if args.command == "preflight":
        if args.signed_run_id:
            _, _, _, signed = qualified_signed_preflight(args.signed_run_id)
            selected = ROOT / "artifacts/signed-producer.json"
            selected.parent.mkdir(parents=True, exist_ok=True)
            selected.write_text(json.dumps(signed, indent=2) + "\n", encoding="utf-8")
        else:
            require_unused_tag(tag)
            screenshot_sources(version)
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            output.write(f"version={version}\ntag={tag}\nportable={str(publication.current(version, 'stable')).lower()}\n")
            if args.signed_run_id:
                output.write("action=publish-qualified\n")
        print(f"Release {tag}, package version {version}, source {commit}")
    elif args.command == "stage-signing":
        stage_signing(args.directory, args.target, commit, version, tree=extension.package.source_tree(commit),
                      cuda=native.cuda_from_args(args, native.runtime_builder()))
    elif args.command == "source-record":
        if not (args.directory and args.target and args.producer and args.output):
            parser.error("source-record requires --directory, --target, --producer and --output")
        write_split_source_record(args.directory, args.output, json.loads(args.producer.read_text(encoding="utf-8")),
                                  args.target, commit, version, tree=extension.package.source_tree(commit),
                                  cuda=native.cuda_from_args(args, native.runtime_builder()))
    elif args.command == "assemble":
        assemble(args.directory, args.output, commit, version, tag, args.channel,
                 os.environ["GITHUB_RUN_ID"], os.environ["GITHUB_RUN_ATTEMPT"],
                 json.loads(args.producer.read_text(encoding="utf-8")) if args.producer else None,
                 tree=extension.package.source_tree(commit), pinned=args.pinned_producer, source_records=args.source_records)
        print(f"Verified release assets: {args.output}")
    else:
        if args.signed_producer and not args.producer:
            parser.error("Retained signed publication requires its protected CI producer record")
        if args.signed_producer:
            publish(args.directory, resume=args.resume,
                    signed_producer=json.loads(args.signed_producer.read_text(encoding="utf-8")),
                    expected_producer=json.loads(args.producer.read_text(encoding="utf-8")),
                    qualified_channel=args.channel)
        else:
            publish(args.directory, resume=args.resume)


if __name__ == "__main__":
    main()
