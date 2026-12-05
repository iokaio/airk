# SPDX-License-Identifier: Apache-2.0
"""Produce private, unsigned macOS packaging candidates from a tested pair."""

import argparse
import html
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[3]
MAC_TARGETS = ("aarch64-apple-darwin", "x86_64-apple-darwin")
VSIX_INPUTS = (
    "packages", "third_party", "LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md",
    "docs/images", "docs/workbench/images", "docs/explorer/images",
    "crates/airk-mcp/src/help", "fixtures/split/ui_pilot",
    "scripts/package-extension.py", "scripts/promote-vsix.py", "scripts/split_receipts.py",
    "scripts/license-notices.py", "scripts/dev/check-workbench-help.py",
)
WARNING = "Unsigned development candidate. The installed signature checks still apply.\n"


def load(source, filename):
    spec = importlib.util.spec_from_file_location(filename, source / "scripts" / f"{filename}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def write_json(path, document):
    with path.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(document, stream, indent=2)
        stream.write("\n")


def checked_output(path, source):
    if sys.platform != "darwin":
        raise ValueError("Use the native macOS packager")
    uid = os.getuid()
    if uid < 500 or uid != Path("/dev/console").stat().st_uid:
        raise ValueError("macOS packaging requires the logged-in human UID")
    path = path.absolute()
    parent = path.parent.resolve(strict=True)
    boundary = source / "artifacts"
    if parent != path.parent or path.name in (".", "..") or not path.is_relative_to(boundary) or path == boundary:
        raise ValueError("Use a fresh private candidate directory below artifacts/")
    for parent in (path.parent, *path.parent.parents):
        if parent == source.parent:
            break
        if not parent.is_dir() or parent.is_symlink() or parent.stat().st_uid != uid:
            raise ValueError(f"Unusable output parent: {parent}")
    path.mkdir(mode=0o700)
    require_owned(path)
    return path


def require_owned(root):
    uid = os.getuid()
    if root.stat().st_uid != uid or any(path.lstat().st_uid != uid for path in root.rglob("*")):
        raise ValueError("Candidate contains foreign-owned output")


def unsigned_native(args, native):
    runtime = args.runtime_dir.resolve(strict=True)
    receipt_path = args.native_dir.resolve(strict=True) / "manifest.json"
    receipt = native.bounded_json(receipt_path, 4 << 20)
    native.runtime_builder().split_receipts().validate_native_candidate(receipt)
    if receipt["signed_distribution"] is not False or receipt["target"] != args.target:
        raise ValueError("Expected the matching unsigned native candidate")
    archive = receipt_path.parent / receipt["archive"]
    version = receipt["version"]
    if archive.name != f"airk-{version}-{args.target}.zip" or archive.parent != receipt_path.parent:
        raise ValueError("Noncanonical native archive name")
    if native.sha256(archive) != receipt["archive_sha256"]:
        raise ValueError("Native archive digest differs")
    files, images = native.validate_runtime(runtime, version, args.target, receipt["source"])
    if files != receipt["payload"]:
        raise ValueError("Native candidate inventory differs from its tested runtime")
    native.verify_archive(archive, files, images)
    return runtime, receipt, receipt_path, images


def dmg_candidate(runtime, receipt, output, native, source):
    dmg = load(source, "package-standalone-macos")
    version, target = receipt["version"], receipt["target"]
    contents = output / "contents"
    _, wrappers = dmg.stage_service(runtime, contents, receipt["payload"], version, target,
                                    receipt["admin_assets"])
    wrappers["UNSIGNED.txt"] = WARNING.encode("utf-8")
    (contents / "UNSIGNED.txt").write_bytes(wrappers["UNSIGNED.txt"])
    require_owned(contents)
    files = native.inventory(contents / "payload")
    image = output / f"airk-{version}-{target}-UNSIGNED-installer.dmg"
    dmg.run(["/usr/bin/hdiutil", "create", "-quiet", "-format", "UDZO", "-fs", "HFS+",
             "-volname", f"AIRK {version} UNSIGNED", "-srcfolder", contents, image], timeout=600)
    require_owned(image)
    dmg.run(["/usr/bin/hdiutil", "verify", image], timeout=600)
    dmg.verify_mounted_payload(image, output / "verify-mount", files, wrappers, native)
    return image, native.inventory(contents)


def verified_vsix(args, receipt):
    commit, tree = receipt["commit"], receipt["tree"]
    proof = None
    if args.vsix_source_commit is not None:
        original = args.vsix_source_commit
        if not re.fullmatch(r"[a-f0-9]{40}", original):
            raise ValueError("Use the full VSIX source commit")
        subprocess.run(["git", "merge-base", "--is-ancestor", original, commit],
                       cwd=args.source_root, check=True, timeout=30)
        comparison = ["git", "diff", "--exit-code", "--name-status", original, commit, "--", *VSIX_INPUTS]
        differences = subprocess.run(comparison, cwd=args.source_root, capture_output=True,
                                     text=True, check=True, timeout=60)
        if differences.stdout:
            raise ValueError("Extension inputs differ from the universal VSIX source")
        proof = {"command": comparison, "changed_paths": differences.stdout.splitlines()}
        commit = original
        tree = subprocess.check_output(["git", "rev-parse", commit + "^{tree}"],
                                       cwd=args.source_root, text=True, timeout=30).strip()
    promoter = load(args.source_root, "promote-vsix")
    extension, archive = promoter.verified_universal(args.vsix_dir, commit, receipt["version"], tree)
    if extension["pre_release"] != (args.channel == "preview") or archive.stat().st_size > (48 << 20):
        raise ValueError("Portable VSIX channel or size differs")
    return archive, {"commit": extension["commit"], "tree": extension["tree"],
                     "sha256": extension["archive_sha256"], "source_comparison": proof}


def portable_candidate(runtime, receipt, receipt_path, images, output, args, native):
    portable = load(args.source_root, "package-portable")
    version, target = receipt["version"], receipt["target"]
    if not portable.contract.portable_required(version, args.channel):
        raise ValueError("This version does not ship a portable candidate")
    vsix, vsix_receipt = None, None
    if portable.contract.portable_bundles_extension(version):
        if args.vsix_dir is None:
            raise ValueError("The current portable format requires the matching universal VSIX")
        vsix, vsix_receipt = verified_vsix(args, receipt)
    stage = output / "stage"
    staged_runtime = stage / "runtime"
    shutil.copytree(runtime, staged_runtime)
    require_owned(staged_runtime)
    if native.inventory(staged_runtime) != receipt["payload"]:
        raise ValueError("Portable staging changed the tested runtime")
    executable = {f"runtime/{name}" for name in images}
    signing = portable.inventory_signing(target)
    inventory_path = stage / "payload-inventory.json"
    if vsix is None:
        inventory = portable.layouts.payload_inventory(
            staged_runtime, version, receipt["admin_assets"], target,
            dict(zip(("airk", "airkctl"), images)), signing)
        inventory["channel"] = args.channel
        write_json(inventory_path, inventory)
    if vsix is not None:
        (stage / "extension").mkdir()
        shutil.copyfile(vsix, stage / portable.extension_name(version))
        for name in portable.LEGAL:
            shutil.copyfile(staged_runtime / name, stage / name)
    text = WARNING + "\n" + portable.instructions(version, target)
    (stage / "README.txt").write_text(text, encoding="utf-8")
    (stage / "manual.html").write_text(
        '<!doctype html><meta charset="utf-8"><title>AIRK unsigned portable</title><pre>'
        + html.escape(text) + "</pre>\n", encoding="utf-8")
    shortcut = portable.shortcuts.portable(version, target)
    if shortcut is not None:
        name, body, is_executable = shortcut
        (stage / name).write_bytes(body)
        if is_executable:
            executable.add(name)
    projected = portable.native_paths(receipt)
    bound = native.inventory(stage)
    if {name: bound.get(path) for name, path in projected.items()} != receipt["payload"]:
        raise ValueError("Portable runtime differs from the native archive")
    manifest = {
        "schema": "airk-portable/1", "version": version, "target": target,
        "runtime_prefix": "runtime/", "native_manifest_sha256": native.sha256(receipt_path),
        "files": bound,
    }
    write_json(stage / "portable-manifest.json", manifest)
    if vsix is not None:
        inventory = portable.layouts.payload_inventory(
            stage, version, receipt["admin_assets"], target,
            dict(zip(("airk", "airkctl"), ("runtime/" + name for name in images))), signing)
        inventory["channel"] = args.channel
        write_json(inventory_path, inventory)
    require_owned(stage)
    payload = native.inventory(stage)
    archive = output / f"airk-{version}-{target}-UNSIGNED-portable.zip"
    native.write_archive(stage, archive, payload, executable)
    require_owned(archive)
    sizes, metadata = portable.read_archive(archive, payload, executable, portable.METADATA)
    if (json.loads(metadata[inventory_path.name]) != inventory
            or json.loads(metadata["portable-manifest.json"]) != manifest):
        raise ValueError("Portable metadata differs from staging")
    if vsix is not None:
        archived_files = {name: {"sha256": digest, "bytes": sizes[name]}
                          for name, digest in payload.items() if name != inventory_path.name}
        if inventory["files"] != archived_files or payload[portable.extension_name(version)] != vsix_receipt["sha256"]:
            raise ValueError("Portable inventory does not cover the archive and its verified VSIX")
    scorer = native.runtime_builder().load_script("package-workbench-model")
    if scorer.required(version):
        scorer.verify_inventory("macos", receipt["payload"], lambda name: sizes[projected[name]])
    return archive, payload, vsix_receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=("dmg", "portable"))
    parser.add_argument("--target", choices=MAC_TARGETS, required=True)
    parser.add_argument("--runtime-dir", type=Path, required=True)
    parser.add_argument("--native-dir", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--channel", choices=("stable", "preview"), default="stable")
    parser.add_argument("--vsix-dir", type=Path)
    parser.add_argument("--vsix-source-commit", help="Ancestor commit used to build the verified universal VSIX")
    parser.add_argument("--source-root", type=Path, default=ROOT,
                        help="Exact source checkout used to build the tested runtime")
    args = parser.parse_args()
    os.umask(0o077)
    sys.dont_write_bytecode = True

    args.source_root = args.source_root.resolve(strict=True)
    native = load(args.source_root, "package-native")
    runtime, receipt, receipt_path, images = unsigned_native(args, native)
    if (native.capture("git", "rev-parse", "HEAD") != receipt["commit"]
            or native.capture("git", "rev-parse", "HEAD^{tree}") != receipt["tree"]
            or native.runtime_builder().source_identity() != receipt["source"]):
        raise ValueError("Packaging source differs from the tested runtime")
    output = checked_output(args.output, args.source_root)
    vsix_receipt = None
    if args.kind == "dmg":
        archive, payload = dmg_candidate(runtime, receipt, output, native, args.source_root)
    else:
        archive, payload, vsix_receipt = portable_candidate(runtime, receipt, receipt_path, images, output, args, native)
    require_owned(output)
    result = {
        "target": args.target, "version": receipt["version"], "artifact": archive.name,
        "bytes": archive.stat().st_size, "sha256": native.sha256(archive),
        "native_manifest_sha256": native.sha256(receipt_path), "payload": payload,
        "source_commit": receipt["commit"], "universal_vsix": vsix_receipt,
        "signed_distribution": False, "notarized": False,
    }
    manifest = output / "unsigned-candidate.json"
    write_json(manifest, result)
    require_owned(manifest)
    print(f"{archive} {result['bytes']} bytes SHA-256 {result['sha256']}")


if __name__ == "__main__":
    main()
