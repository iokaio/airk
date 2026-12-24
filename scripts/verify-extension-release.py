# SPDX-License-Identifier: Apache-2.0
"""Verify the four published VS Code packages; one missing or different package fails them all."""
import argparse
import importlib.util
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("package_vsix", ROOT / "scripts/package-vsix.py")
targets = importlib.util.module_from_spec(spec)
spec.loader.exec_module(targets)
package = targets.extension


def read_receipt(path):
    if path.is_symlink() or path.stat().st_size > 4_194_304:
        raise ValueError("Linked or oversized release receipt")
    return json.loads(path.read_text(encoding="utf-8"))


def verify_package(receipt_path, commit, version, channel, *, tree=None):
    """One target VSIX against its own receipt, this source and this lock file."""
    receipt = read_receipt(receipt_path)
    package.receipts.validate_target_vsix(receipt)
    if (not package.same_source(receipt, commit, tree) or receipt["version"] != version
            or receipt["extension_id"] != "iokaio.airk" or receipt["pre_release"] is not (channel == "preview")
            or receipt["locks"] != {package.LOCK: targets.sha256(ROOT / package.LOCK)}
            or receipt["ui_inventory_sha256"] != receipt["payload"].get("airk-update.json")):
        raise ValueError("Release identity/channel/lock differs")
    archive = receipt_path.parent / receipt["archive"]
    if archive.is_symlink() or targets.sha256(archive) != receipt["archive_sha256"]:
        raise ValueError("Release archive digest mismatch")
    targets.verify_archive(archive, receipt, channel)
    return receipt, archive


def verify(directory, commit, version, channel, *, receipts=None, tree=None):
    if not re.fullmatch(r"[0-9a-f]{40}", commit) or not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("Expected full commit SHA and numeric extension version")
    if channel not in ("preview", "stable"):
        raise ValueError("Unknown release channel")
    if not targets.standalone.required(version, channel):
        raise ValueError("Release requires the current package set")
    receipts = sorted(directory.glob("*/manifest.json")) if receipts is None else receipts
    verified = [verify_package(path, commit, version, channel, tree=tree) for path in receipts]
    if sorted(receipt["target"] for receipt, _ in verified) != sorted(targets.standalone.TARGETS):
        raise ValueError("Expected exactly one VSIX for each of the four targets")
    base = [{name: value for name, value in receipt["payload"].items() if not name.startswith(targets.FOLDER)}
            for receipt, _ in verified]
    if any(files != base[0] for files in base):
        raise ValueError("Target packages contain different extension files")
    return [str(archive.resolve()) for _, archive in verified]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--channel", choices=("preview", "stable"), required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    archives = verify(args.directory, args.commit, args.version, args.channel, tree=package.source_tree(args.commit))
    args.output.write_text(json.dumps(archives, indent=2) + "\n", encoding="utf-8")
    print(f"Verified {len(archives)} VSIX package(s) for {args.version} ({args.channel}) at {args.commit}")


if __name__ == "__main__":
    main()
