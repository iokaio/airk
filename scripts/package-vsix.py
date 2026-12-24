# SPDX-License-Identifier: Apache-2.0
"""Build one self-contained VS Code package: the tested extension plus one verified installer.

The base VSIX holds no native files. This step adds the standalone installer for one target,
unchanged, with the facts the extension needs to check and run it, and declares the platform.
It does not rebuild the extension, sign or publish.
"""
import argparse
import copy
import hashlib
import importlib.util
import json
from pathlib import Path
import re
import shutil
import stat
import xml.etree.ElementTree as ET
import zipfile

ROOT = Path(__file__).resolve().parent.parent
FOLDER = "installer/"
SETUP = "setup.json"
GUIDE = "guide.md"
SETUP_SCHEMA = "airk-extension-setup/1"
MAX_ARCHIVE_BYTES = 4 << 30
MAX_METADATA_BYTES = 4 << 20
CONTENT_TYPES = "http://schemas.openxmlformats.org/package/2006/content-types"
# Receipt fields that a target package takes unchanged from the tested base VSIX.
BASE_FIELDS = ("version", "extension_id", "display_name", "i2_contracts", "required_capabilities",
               "ui_inventory_sha256", "locks", "node", "vsce")


def _load(name, filename):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts" / filename)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


extension = _load("vsix_extension", "package-extension.py")
guide = _load("vsix_guide", "install_guide.py")
signer = _load("vsix_signer", "sign-native.py")
receipts = extension.receipts
standalone = receipts.standalone


def sha256(path):
    with Path(path).open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def signature(target):
    """The identity the extension checks before it runs the installer. Linux has none."""
    system = receipts.platform_of(target)[0]
    if system == "windows":
        identity = signer.SIGNING_IDENTITY["windows"]
        return {"kind": "authenticode", "publisher": identity["publisher"], "identity_eku": identity["identity_eku"]}
    if system == "macos":
        return {"kind": "developer_id", "team_id": signer.SIGNING_IDENTITY["macos"]["team_id"], "notarized": True}
    return {"kind": "unsigned"}


def installer_facts(installer, size):
    """The receipt's record of the embedded installer, from the verified installer receipt."""
    return {"artifact": installer["artifact"], "bytes": size, "sha256": installer["artifact_sha256"],
            "kind": installer["installer_kind"]}


def installer_pair(target, installer):
    """The service and CLI images this installer places, for the extension's reuse check."""
    pair = {}
    for component, image in receipts.IMAGES[receipts.platform_of(target)[0]].items():
        name = image.rsplit("/", 1)[-1]
        found = [value for path, value in installer["payload"].items() if path.rsplit("/", 1)[-1] == name]
        if len(found) != 1:
            raise ValueError("Installer payload lacks one exact " + name)
        pair[component] = {"name": name, "sha256": found[0]}
    return pair


def setup_document(version, target, channel, facts, pair):
    """`airk-extension-setup/1`: which installer this package carries and how to run it."""
    return {"schema": SETUP_SCHEMA, "version": version, "target": target, "platform": standalone.platform(target),
            "channel": channel, "guide": GUIDE,
            "installer": {"file": facts["artifact"], "bytes": facts["bytes"], "sha256": facts["sha256"],
                          "kind": facts["kind"], "signature": signature(target)},
            "pair": pair, "invocation": standalone.setup_invocation(target)}


def packaged_pair(target, setup):
    """The image record inside setup.json, after a check of its exact shape."""
    pair = json.loads(setup).get("pair")
    images = receipts.IMAGES[receipts.platform_of(target)[0]]
    if (not isinstance(pair, dict) or set(pair) != set(images)
            or any(not isinstance(pair[key], dict) or set(pair[key]) != {"name", "sha256"}
                   or pair[key]["name"] != image.rsplit("/", 1)[-1]
                   or not re.fullmatch(r"[0-9a-f]{64}", str(pair[key]["sha256"])) for key, image in images.items())):
        raise ValueError("Target VSIX setup facts name another service pair")
    return pair


def encode(document):
    return (json.dumps(document, indent=2) + "\n").encode("utf-8")


def base_name(name):
    """A payload name as vsce stores it in the archive."""
    return {"README.md": "readme.md", "LICENSE": "LICENSE.txt"}.get(name, name)


def target_manifest(data, platform):
    """extension.vsixmanifest with only its target platform added."""
    ET.register_namespace("", "http://schemas.microsoft.com/developer/vsx-schema/2011")
    ET.register_namespace("d", "http://schemas.microsoft.com/developer/vsx-schema-design/2011")
    document = ET.fromstring(data)
    identity = [node for node in document.iter() if node.tag.rsplit("}", 1)[-1] == "Identity"]
    if len(identity) != 1 or "TargetPlatform" in identity[0].attrib:
        raise ValueError("Base VSIX identity cannot receive a target platform")
    identity[0].set("TargetPlatform", platform)
    return ET.tostring(document, encoding="utf-8", xml_declaration=True)


def parse_xml(data, name):
    try:
        return ET.fromstring(data)
    except ET.ParseError as error:
        raise ValueError(f"Target VSIX has malformed {name}: {error}") from error


def content_types(data, names):
    """[Content_Types].xml with a default for each added file extension."""
    namespace = CONTENT_TYPES
    ET.register_namespace("", namespace)
    document = parse_xml(data, "[Content_Types].xml")
    known = {node.get("Extension", "").lower() for node in document}
    for suffix in sorted({Path(name).suffix.lower() for name in names} - known):
        ET.SubElement(document, f"{{{namespace}}}Default", Extension=suffix, ContentType="application/octet-stream")
    return ET.tostring(document, encoding="utf-8", xml_declaration=True)


def added_files(version, target, channel, installer, installer_path):
    """The complete added roster: archive name -> bytes, or the installer's path."""
    setup = setup_document(version, target, channel, installer_facts(installer, installer_path.stat().st_size),
                           installer_pair(target, installer))
    return {FOLDER + SETUP: encode(setup), FOLDER + GUIDE: guide.markdown(version).encode("utf-8"),
            FOLDER + installer["artifact"]: installer_path}


def write(base, destination, platform, added):
    with zipfile.ZipFile(base) as source, zipfile.ZipFile(destination, "x", compression=zipfile.ZIP_DEFLATED) as output:
        for info in source.infolist():
            data = source.read(info)
            if info.filename == "extension.vsixmanifest":
                data = target_manifest(data, platform)
            elif info.filename == "[Content_Types].xml":
                data = content_types(data, added)
            emitted = copy.copy(info)
            emitted.compress_type = zipfile.ZIP_DEFLATED
            output.writestr(emitted, data)
        for name, content in sorted(added.items()):
            info = zipfile.ZipInfo("extension/" + name, (1980, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = (stat.S_IFREG | 0o644) << 16
            # The installer is already compressed.
            info.compress_type = zipfile.ZIP_STORED if isinstance(content, Path) else zipfile.ZIP_DEFLATED
            if isinstance(content, Path):
                info.file_size = content.stat().st_size
                with content.open("rb") as data, output.open(info, "w", force_zip64=True) as member:
                    shutil.copyfileobj(data, member, 1 << 20)
            else:
                output.writestr(info, content)


def same_base_manifest(target_data, base_data):
    """Both extension.vsixmanifest files, equal apart from the target platform and the channel."""
    def plain(data):
        document = ET.fromstring(data)
        for node in document.iter():
            if node.tag.rsplit("}", 1)[-1] == "Identity":
                node.attrib.pop("TargetPlatform", None)
            for child in list(node):
                if child.get("Id") == "Microsoft.VisualStudio.Code.PreRelease":
                    node.remove(child)
        return ET.canonicalize(ET.tostring(document, encoding="unicode"), strip_text=True)
    return plain(target_data) == plain(base_data)


def require_content_types(data, names, base_data, added):
    """One content type for each file extension in the package, and nothing else.

    With the tested base, exactly its document plus the types of the added files.
    """
    document = parse_xml(data, "[Content_Types].xml")
    known = [node.get("Extension", "").lower() for node in document]
    if (document.tag != f"{{{CONTENT_TYPES}}}Types" or document.attrib or len(known) != len(set(known))
            or any(node.tag != f"{{{CONTENT_TYPES}}}Default" or set(node.attrib) != {"Extension", "ContentType"}
                   or not all(node.attrib.values()) or len(node) for node in document)
            or {Path(name).suffix.lower() for name in names} - {""} - set(known)):
        raise ValueError("Target VSIX content types do not describe its files")
    if base_data is not None and (ET.canonicalize(data, strip_text=True)
                                  != ET.canonicalize(content_types(base_data, added), strip_text=True)):
        raise ValueError("Target VSIX changed the tested content types")


def verify_archive(archive, receipt, channel, *, pair=None, base_archive=None):
    """Check every member of a target VSIX against its receipt.

    `pair` is the installer's own image record. Without it, only the packaged record's shape is
    checked. `base_archive` is the tested base VSIX.
    """
    version, target = receipt["version"], receipt["target"]
    installer = receipt["installer"]
    expected = {"extension/" + base_name(name): value for name, value in receipt["payload"].items()}
    artifact = "extension/" + FOLDER + installer["artifact"]
    if Path(archive).stat().st_size != receipt["archive_bytes"]:
        raise ValueError("Target VSIX size differs from its receipt")
    with zipfile.ZipFile(archive) as zipped:
        members = zipped.infolist()
        names = [member.filename for member in members]
        if (len(names) != len(set(names)) or set(names) != {*expected, "extension.vsixmanifest", "[Content_Types].xml"}
                or sum(member.file_size for member in members) > MAX_ARCHIVE_BYTES):
            raise ValueError("Target VSIX roster differs")
        for member in members:
            mode = member.external_attr >> 16
            if member.is_dir() or not stat.S_ISREG(mode) or mode & 0o111:
                raise ValueError("Target VSIX has an entry that is not a plain file: " + member.filename)
            if member.filename not in expected:
                continue
            with zipped.open(member) as source:
                head = source.read(16)
                digest = hashlib.sha256(head)
                while block := source.read(1 << 20):
                    digest.update(block)
            if digest.hexdigest() != expected[member.filename]:
                raise ValueError("Target VSIX member differs: " + member.filename)
            reason = extension.native_content(member.filename.removeprefix("extension/"), head, mode)
            if reason and not member.filename.startswith("extension/" + FOLDER):
                raise ValueError(f"Target VSIX has forbidden content ({reason}): {member.filename}")
        if zipped.getinfo(artifact).file_size != installer["bytes"]:
            raise ValueError("Target VSIX installer size differs")
        for name in ("extension/" + FOLDER + SETUP, "extension/" + FOLDER + GUIDE, "extension.vsixmanifest",
                     "[Content_Types].xml"):
            if zipped.getinfo(name).file_size > MAX_METADATA_BYTES:
                raise ValueError("Target VSIX setup data exceeds its bound")
        setup = zipped.read("extension/" + FOLDER + SETUP)
        packaged = packaged_pair(target, setup)
        if pair not in (None, packaged) or setup != encode(setup_document(version, target, channel, installer, packaged)):
            raise ValueError("Target VSIX setup facts differ from its installer")
        if zipped.read("extension/" + FOLDER + GUIDE) != guide.markdown(version).encode("utf-8"):
            raise ValueError("Target VSIX guide differs from its source")
        manifest = zipped.read("extension.vsixmanifest")
        types = zipped.read("[Content_Types].xml")
    metadata = parse_xml(manifest, "extension.vsixmanifest")
    base_types = None
    if base_archive is not None:
        with zipfile.ZipFile(base_archive) as base:
            base_types = base.read("[Content_Types].xml")
            if not same_base_manifest(manifest, base.read("extension.vsixmanifest")):
                raise ValueError("Target VSIX changed the tested extension manifest")
    require_content_types(types, set(names) - {"[Content_Types].xml"}, base_types,
                          [name for name in expected if name.startswith("extension/" + FOLDER)])
    identity = next((node for node in metadata.iter() if node.tag.rsplit("}", 1)[-1] == "Identity"), None)
    if identity is None or {key: identity.get(key) for key in ("Id", "Publisher", "Version", "TargetPlatform")} != {
            "Id": "airk", "Publisher": "iokaio", "Version": version, "TargetPlatform": standalone.platform(target)}:
        raise ValueError("Target VSIX identity, version or platform differs")
    preview = any(node.tag.rsplit("}", 1)[-1] == "Property" and node.get("Value") == "true"
                  and node.get("Id") == "Microsoft.VisualStudio.Code.PreRelease" for node in metadata.iter())
    if preview != (channel == "preview") or receipt["pre_release"] != preview:
        raise ValueError("Target VSIX channel differs")


def verify(archive, receipt, *, target, commit, version, channel, installer, installer_path, base=None,
           base_archive=None):
    """One verifier for packaging, release assembly and published downloads.

    `installer` is the already verified installer receipt and `installer_path` its bytes, so the
    embedded installer is compared with the standalone file itself. `base` and `base_archive`,
    when present, are the producer's tested extension.
    """
    receipts.validate_target_vsix(receipt)
    if (receipt["target"] != target or receipt["commit"] != commit or receipt["version"] != version
            or archive.name != receipt["archive"] or sha256(archive) != receipt["archive_sha256"]):
        raise ValueError("Target VSIX receipt belongs to another package")
    size = installer_path.stat().st_size
    if (installer["target"] != target or installer["version"] != version or installer["commit"] != commit
            or installer["artifact_sha256"] != sha256(installer_path)
            or receipt["installer"] != installer_facts(installer, size)):
        raise ValueError("Target VSIX does not contain the verified standalone installer")
    if base is not None and (any(receipt[key] != base[key] for key in BASE_FIELDS)
                             or {name: value for name, value in receipt["payload"].items()
                                 if not name.startswith(FOLDER)} != base["payload"]
                             or base["pre_release"] == receipt["pre_release"]
                             and base["archive_sha256"] != receipt["base_archive_sha256"]):
        raise ValueError("Target VSIX changed the tested extension")
    verify_archive(archive, receipt, channel, pair=installer_pair(target, installer), base_archive=base_archive)
    return receipt, archive


def package(installer_dir, output, *, target, commit, version, channel, tree, base_receipt, base_archive,
            installer):
    """Write `<output>/{vsix,manifest.json,SHA256SUMS}` from inputs the caller has verified."""
    if base_receipt["pre_release"] != (channel == "preview"):
        raise ValueError("Base VSIX channel differs; promote its channel first")
    installer_path = Path(installer_dir) / installer["artifact"]
    output = Path(output).resolve()
    output.relative_to(ROOT / "artifacts")
    output.mkdir(parents=True, exist_ok=False)
    added = added_files(version, target, channel, installer, installer_path)
    archive = output / standalone.vsix_artifact(version, target)
    write(base_archive, archive, standalone.platform(target), added)
    payload = {**base_receipt["payload"], **{
        name: sha256(content) if isinstance(content, Path) else hashlib.sha256(content).hexdigest()
        for name, content in added.items()}}
    receipt = {"schema": receipts.TARGET_VSIX, **{key: base_receipt[key] for key in BASE_FIELDS},
               "commit": commit, "tree": tree, "pre_release": channel == "preview", "target": target,
               "vsix_platform": standalone.platform(target), "base_archive_sha256": base_receipt["archive_sha256"],
               "installer": installer_facts(installer, installer_path.stat().st_size),
               "archive": archive.name, "archive_bytes": archive.stat().st_size, "archive_sha256": sha256(archive),
               "payload": payload,
               "qualification": "verified package contents; clean offline installation is qualified separately"}
    verify(archive, receipt, target=target, commit=commit, version=version, channel=channel,
           installer=installer, installer_path=installer_path, base=base_receipt, base_archive=base_archive)
    manifest = output / "manifest.json"
    manifest.write_bytes(encode(receipt))
    (output / "SHA256SUMS").write_bytes(
        f"{receipt['archive_sha256']}  {archive.name}\n{sha256(manifest)}  manifest.json\n".encode())
    return receipt


def read_directory(directory):
    """The receipt and archive of one packaged target VSIX directory, before `verify`."""
    directory = Path(directory)
    manifest = directory / "manifest.json"
    if manifest.is_symlink() or not manifest.is_file() or manifest.stat().st_size > MAX_METADATA_BYTES:
        raise ValueError("Missing, linked or oversized target VSIX receipt")
    receipt = json.loads(manifest.read_text(encoding="utf-8"))
    receipts.validate_target_vsix(receipt)
    archive = directory / receipt["archive"]
    files = list(directory.iterdir())
    if ({path.name for path in files} != {archive.name, "manifest.json", "SHA256SUMS"}
            or any(path.is_symlink() or not path.is_file() for path in files)):
        raise ValueError("Unexpected target VSIX files")
    if (directory / "SHA256SUMS").read_text(encoding="utf-8") != (
            f"{sha256(archive)}  {archive.name}\n{sha256(directory / 'manifest.json')}  manifest.json\n"):
        raise ValueError("Target VSIX checksums differ")
    return receipt, archive


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--target", choices=tuple(standalone.TARGETS), required=True)
    parser.add_argument("--vsix", type=Path, required=True, help="Verified base VSIX directory for this channel")
    parser.add_argument("--native-dir", type=Path, required=True, help="Verified package-native.py publish directory")
    parser.add_argument("--installer-dir", type=Path, required=True, help="Verified standalone installer directory")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--channel", choices=("stable", "preview"), default="stable")
    args = parser.parse_args(argv)
    promoter = _load("vsix_promoter", "promote-vsix.py")
    release = promoter.release
    commit, version, _ = release.context()
    if not standalone.required(version, args.channel):
        raise SystemExit("This version does not use target packages")
    tree = extension.source_tree(commit)
    base_receipt, base_archive = promoter.verified_universal(args.vsix, commit, version, tree)
    signed = args.target in release.SIGNED_TARGETS
    runtime, _ = release.verify_native(args.native_dir, args.target, commit, version, signed, tree=tree)
    installer, _ = release.verify_installer(args.installer_dir, args.target, commit, version, runtime)
    receipt = package(args.installer_dir, args.output, target=args.target, commit=commit, version=version,
                      channel=args.channel, tree=tree, base_receipt=base_receipt, base_archive=base_archive,
                      installer=installer)
    print(json.dumps({key: receipt[key] for key in ("archive", "archive_bytes", "archive_sha256", "installer")}))


if __name__ == "__main__":
    main()
