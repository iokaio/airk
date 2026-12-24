# SPDX-License-Identifier: Apache-2.0
"""Produce a private, unsigned macOS installer image from a tested pair.

package-local.py builds the VS Code package and the portable ZIP around it.
"""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import sys


ROOT = Path(__file__).resolve().parents[1]
MAC_TARGETS = ("aarch64-apple-darwin", "x86_64-apple-darwin")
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
    return runtime, receipt, receipt_path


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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=MAC_TARGETS, required=True)
    parser.add_argument("--runtime-dir", type=Path, required=True)
    parser.add_argument("--native-dir", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--source-root", type=Path, default=ROOT,
                        help="Exact source checkout used to build the tested runtime")
    args = parser.parse_args()
    os.umask(0o077)
    sys.dont_write_bytecode = True

    args.source_root = args.source_root.resolve(strict=True)
    native = load(args.source_root, "package-native")
    runtime, receipt, receipt_path = unsigned_native(args, native)
    if (native.capture("git", "rev-parse", "HEAD") != receipt["commit"]
            or native.capture("git", "rev-parse", "HEAD^{tree}") != receipt["tree"]
            or native.runtime_builder().source_identity() != receipt["source"]):
        raise ValueError("Packaging source differs from the tested runtime")
    output = checked_output(args.output, args.source_root)
    archive, payload = dmg_candidate(runtime, receipt, output, native, args.source_root)
    require_owned(output)
    result = {
        "target": args.target, "version": receipt["version"], "artifact": archive.name,
        "bytes": archive.stat().st_size, "sha256": native.sha256(archive),
        "native_manifest_sha256": native.sha256(receipt_path), "payload": payload,
        "source_commit": receipt["commit"],
        "signed_distribution": False, "notarized": False,
    }
    manifest = output / "unsigned-candidate.json"
    write_json(manifest, result)
    require_owned(manifest)
    print(f"{archive} {result['bytes']} bytes SHA-256 {result['sha256']}")


if __name__ == "__main__":
    main()
