# SPDX-License-Identifier: Apache-2.0
"""Verify a reviewed universal VSIX and read back its isolated installation."""

import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import re
import stat
import sys
from zipfile import ZipFile

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))
spec = importlib.util.spec_from_file_location("extension_packager", SCRIPTS / "package-extension.py")
packager = importlib.util.module_from_spec(spec)
spec.loader.exec_module(packager)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def archive_payload(file, expected_digest, *, predecessor=False):
    if digest(file.read_bytes()) != expected_digest.lower():
        raise ValueError("VSIX SHA-256 differs from the reviewed input")
    with ZipFile(file) as archive:
        members = [member for member in archive.infolist() if not member.is_dir()]
        names = {member.filename for member in members}
        if len(names) != len(members) or len(names) > 15000 or sum(m.file_size for m in members) > 64 * 1024**2:
            raise ValueError("VSIX inventory is duplicated or exceeds the inspection budget")
        manifest = json.loads(archive.read("extension/package.json"))
        if (manifest.get("publisher"), manifest.get("name")) != ("iokaio", "airk"):
            raise ValueError("Unexpected VSIX identity")
        if predecessor:
            roster = {
                "1.8.230": "expected-vsix-files-1.8.230.txt",
                "1.9.0": "expected-vsix-files-1.9.0.txt",
            }.get(manifest.get("version"))
            if roster is None:
                raise ValueError("No reviewed VSIX inventory for the requested predecessor version")
        else:
            roster = "expected-vsix-files.txt"
        sealed = {name for name in Path(__file__).with_name(roster).read_text().splitlines()
                  if name and not name.startswith("#")}
        for member in members:
            packager.safe_name(member.filename)
            mode = member.external_attr >> 16
            if stat.S_ISLNK(mode):
                raise ValueError(f"VSIX link: {member.filename}")
            with archive.open(member) as stream:
                reason = packager.native_content(member.filename.removeprefix("extension/"), stream.read(16), mode)
            historical_renderer = roster == "expected-vsix-files-1.8.230.txt" and member.filename == "extension/out/workbench/evidenceWebview.js"
            if reason and not (historical_renderer and reason == "outside the reviewed client file inventory"):
                raise ValueError(f"VSIX payload {member.filename}: {reason}")
        if names - {"[Content_Types].xml", "extension.vsixmanifest"} != {name for name in names if name.startswith("extension/")}:
            raise ValueError("Unexpected content beside the VSIX extension directory")
        payload = {name.removeprefix("extension/"): archive.read(name) for name in names if name.startswith("extension/")}
        update = json.loads(payload["airk-update.json"])
        if update.get("version") != manifest["version"] or update.get("schema") != "airk-extension-update/1":
            raise ValueError("Update inventory identity differs from the VSIX manifest")
        if set(update["files"]) != sealed:
            raise ValueError(f"Sealed VSIX inventory differs: {sorted(set(update['files']) ^ sealed)}")
        expected = sealed | {
            "airk-update.json", "readme.md", "LICENSE.txt", "NOTICE", "THIRD_PARTY_NOTICES.md",
            "node_modules/jsonc-parser/LICENSE.md",
            "images/airk.svg", "images/icon.png", "images/local-evidence.png", "images/index-to-context.png",
            "notices/gte-reranker-modernbert-base/LICENSE-Apache-2.0.txt",
            "notices/gte-reranker-modernbert-base/NOTICE.md", "notices/gte-reranker-modernbert-base/provenance.json",
            "notices/all-MiniLM-L6-v2/LICENSE", "notices/all-MiniLM-L6-v2/provenance.json",
        }
        if set(payload) != expected:
            raise ValueError(f"VSIX inventory differs: missing {sorted(expected - set(payload))}, "
                             f"unexpected {sorted(set(payload) - expected)}")
        for name in ("out/help-manifest.json", "NOTICE", "THIRD_PARTY_NOTICES.md", "LICENSE.txt"):
            if not payload.get(name):
                raise ValueError(f"Required VSIX asset absent: {name}")
        for name, hash_ in update["files"].items():
            packager.safe_name(name)
            if digest(payload[name]) != hash_:
                raise ValueError(f"Update inventory digest differs: {name}")
        return manifest, payload, archive.read("extension.vsixmanifest")


def compare_installed(directory, payload, vsix_manifest):
    installed = {}
    for file in directory.rglob("*"):
        if file.is_symlink() or file.is_junction():
            raise ValueError(f"Linked installed entry: {file}")
        if file.is_file():
            installed[file.relative_to(directory).as_posix()] = file.read_bytes()
    if installed.pop(".vsixmanifest", None) != vsix_manifest:
        raise ValueError("Installed VS Code registration manifest differs from the archive")
    if set(installed) != set(payload):
        raise ValueError(f"Installed inventory differs: {sorted(set(installed) ^ set(payload))}")
    for name, original in payload.items():
        if name == "package.json":
            actual = json.loads(installed[name])
            actual.pop("__metadata", None)  # The VS Code installer adds its own registration metadata.
            if actual == json.loads(original):
                continue
        elif digest(installed[name]) == digest(original):
            continue
        raise ValueError(f"Installed bytes differ: {name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("vsix", type=Path)
    parser.add_argument("sha256")
    parser.add_argument("--installed", type=Path)
    parser.add_argument("--predecessor", action="store_true")
    args = parser.parse_args()
    manifest, payload, vsix_manifest = archive_payload(args.vsix, args.sha256, predecessor=args.predecessor)
    if args.installed:
        compare_installed(args.installed, payload, vsix_manifest)
    # Read the packaged decoder's constant from the verified bytes. Source tags
    # and filenames alone cannot identify the decoder shipped inside a VSIX.
    schemas = re.findall(rb"(?m)^exports\.RECORD_SCHEMA = ['\"](airk-install-record/[0-9]+)['\"];\r?$",
                         payload["out/airkctl/install.js"])
    print(json.dumps({
        "version": manifest["version"],
        "installRecordSchema": schemas[0].decode("ascii") if len(schemas) == 1 else None,
        "inventory": {name: digest(data) for name, data in sorted(payload.items())},
    }))


if __name__ == "__main__":
    try:
        main()
    except (KeyError, OSError, ValueError) as error:
        raise SystemExit(str(error)) from None
