# SPDX-License-Identifier: Apache-2.0
"""Promote tested universal VSIX bytes, changing only channel metadata."""
import argparse
import copy
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import xml.etree.ElementTree as ET
import zipfile

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("release_promotion", ROOT / "scripts/github-release.py")
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)


def channel_manifest(data, channel):
    """extension.vsixmanifest with only its pre-release property set for `channel`."""
    metadata = ET.fromstring(data)
    properties = next((node for node in metadata.iter() if node.tag.rsplit("}", 1)[-1] == "Properties"), None)
    if properties is None:
        raise ValueError("VSIX channel metadata has no Properties element")
    for node in list(properties):
        if node.get("Id") == "Microsoft.VisualStudio.Code.PreRelease":
            properties.remove(node)
    namespace = properties.tag.rsplit("}", 1)[0] + "}" if "}" in properties.tag else ""
    if channel == "preview":
        ET.SubElement(properties, namespace + "Property", Id="Microsoft.VisualStudio.Code.PreRelease", Value="true")
    return ET.tostring(metadata, encoding="utf-8", xml_declaration=True)


def verified_universal(directory, commit, version, tree=None):
    """The CI universal VSIX and its C7 receipt, rechecked against this source and lock."""
    package = release.extension.package
    if not package.receipts.split_version(version):
        raise ValueError("A universal VSIX requires a split version")
    receipt, archive = release.candidate(directory, schema=package.receipts.VSIX)
    package.receipts.validate_vsix(receipt)
    if (not package.same_source(receipt, commit, tree) or receipt["version"] != version
            or receipt["extension_id"] != "iokaio.airk"
            or receipt["locks"] != {package.LOCK: release.digest(ROOT / package.LOCK)}
            or archive.name != f"airk-{version}.vsix"):
        raise ValueError("CI universal VSIX differs from this source/lock/version")
    package.verify_vsix(archive, receipt["payload"], version=version, pre_release=receipt["pre_release"],
                        display_name=receipt["display_name"])
    return receipt, archive


def promote_universal(vsix_directory, output, commit, version, channel, tree=None):
    """Copy the tested universal VSIX, rewriting only its channel metadata when needed."""
    if channel not in ("stable", "preview"):
        raise ValueError("Unknown release channel")
    receipt, archive = verified_universal(vsix_directory, commit, version, tree)
    output.mkdir(parents=True, exist_ok=False)
    if receipt["pre_release"] == (channel == "preview"):
        for name in (archive.name, "manifest.json", "SHA256SUMS"):
            shutil.copyfile(vsix_directory / name, output / name)
        return receipt
    destination = output / archive.name
    expected = {"readme.md" if name == "README.md" else "LICENSE.txt" if name == "LICENSE" else name: value
                for name, value in receipt["payload"].items()}
    with zipfile.ZipFile(archive) as original_zip, \
            zipfile.ZipFile(destination, "w", compression=zipfile.ZIP_DEFLATED) as result:
        for info in original_zip.infolist():
            emitted = copy.copy(info)
            emitted.compress_type = zipfile.ZIP_DEFLATED
            data = original_zip.read(info)
            if info.filename == "extension.vsixmanifest":
                data = channel_manifest(data, channel)
            elif info.filename.startswith("extension/") and expected.get(info.filename.removeprefix("extension/")) != hashlib.sha256(data).hexdigest():
                raise ValueError("CI extension bytes changed during promotion")
            result.writestr(emitted, data)
    release.extension.package.verify_vsix(destination, receipt["payload"], version=version,
                                          pre_release=channel == "preview", display_name=receipt["display_name"])
    # same_source admitted the receipt: an equal commit (its tree stands) or an identical tree.
    receipt = {**receipt, "commit": commit, "tree": tree or receipt["tree"], "pre_release": channel == "preview",
               "archive_sha256": release.digest(destination)}
    release.extension.package.receipts.validate_vsix(receipt)
    (output / "manifest.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    (output / "SHA256SUMS").write_text(f"{release.digest(destination)}  {destination.name}\n"
        f"{release.digest(output / 'manifest.json')}  manifest.json\n", encoding="utf-8")
    return receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("channel",))
    parser.add_argument("--vsix", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--channel", choices=("stable", "preview"), default="stable")
    args = parser.parse_args()
    commit, version, _ = release.context()
    tree = release.extension.package.source_tree(commit)
    promote_universal(args.vsix, args.output, commit, version, args.channel, tree)


if __name__ == "__main__":
    main()
