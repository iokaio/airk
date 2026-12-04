# SPDX-License-Identifier: Apache-2.0
"""Verify the published candidate for the one universal VSIX."""
import argparse
import importlib.util
import json
from pathlib import Path
import re
import zipfile

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("package_extension", ROOT / "scripts/package-extension.py")
package = importlib.util.module_from_spec(spec)
spec.loader.exec_module(package)


def read_receipt(path):
    if path.is_symlink() or path.stat().st_size > 4_194_304:
        raise ValueError("Linked or oversized release receipt")
    return json.loads(path.read_text(encoding="utf-8"))


def verify_universal(directory, commit, version, channel, *, receipts=None, tree=None):
    """Exactly one universal VSIX with its C7 receipt; no native entry of any kind."""
    receipts = sorted(directory.glob("*/manifest.json")) if receipts is None else receipts
    if len(receipts) != 1:
        raise ValueError("Expected exactly one universal VSIX receipt")
    receipt_path, = receipts
    receipt = read_receipt(receipt_path)
    package.receipts.validate_vsix(receipt)
    if (not package.same_source(receipt, commit, tree) or receipt["version"] != version
            or receipt["extension_id"] != "iokaio.airk" or receipt["pre_release"] is not (channel == "preview")
            or receipt["locks"] != {package.LOCK: package.digest((ROOT / package.LOCK).read_bytes())}):
        raise ValueError("Release identity/channel/lock differs")
    name = receipt["archive"]
    package.safe_name(name)
    if name != f"airk-{version}.vsix":
        raise ValueError("Unexpected release archive name")
    archive = receipt_path.parent / name
    if archive.is_symlink() or package.digest(archive.read_bytes()) != receipt["archive_sha256"]:
        raise ValueError("Release archive digest mismatch")
    package.verify_vsix(archive, receipt["payload"], version=version, pre_release=channel == "preview",
                        display_name=receipt["display_name"])
    with zipfile.ZipFile(archive) as zipped:
        if package.digest(zipped.read("extension/airk-update.json")) != receipt["ui_inventory_sha256"]:
            raise ValueError("Release UI inventory differs from its receipt")
    return [str(archive.resolve())]


def verify(directory, commit, version, channel, *, receipts=None, tree=None):
    if not re.fullmatch(r"[0-9a-f]{40}", commit) or not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("Expected full commit SHA and numeric extension version")
    if channel not in ("preview", "stable"):
        raise ValueError("Unknown release channel")
    if not package.receipts.split_version(version):
        raise ValueError("Release requires the current universal VSIX catalog")
    return verify_universal(directory, commit, version, channel, receipts=receipts, tree=tree)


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
