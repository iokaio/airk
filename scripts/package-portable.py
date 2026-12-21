# SPDX-License-Identifier: Apache-2.0
"""Wrap an already verified canonical native candidate in a separate portable archive.
This does not rebuild, sign, publish or claim installed qualification.
"""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import stat
import shutil
import zipfile

ROOT = Path(__file__).resolve().parent.parent

def module(name, filename):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts" / filename)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result

native = module("portable_native", "package-native.py")
layouts = module("portable_layouts", "package-standalone-linux.py")
contract = module("portable_contract", "standalone-installer-contract.py")
shortcuts = module("portable_shortcuts", "installer_shortcuts.py")


guide = module("portable_guide", "install_guide.py")


METADATA = {"README.txt", "manual.html", "payload-inventory.json", "portable-manifest.json"}
LEGAL = {"LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md"}
# The VSIX embeds a complete installer, so it can be as large as the runtime itself.
MAX_VSIX_BYTES = 1 << 30
PORTABLE_EXTRA_BYTES = MAX_VSIX_BYTES + (64 << 20)


def extension_name(version, target):
    return "extension/" + contract.vsix_artifact(version, target)


def images_for(target):
    receipts = layouts.split_receipts()
    images = receipts.IMAGES[receipts.platform_of(target)[0]]
    return images["airk"], images["airkctl"]


def read_archive(archive, payload, executable, small_members):
    """Hash exact regular files with bounded metadata reads. Never extract a member."""
    sizes, metadata = {}, {}
    total = 0
    with zipfile.ZipFile(archive) as container:
        for member in container.infolist():
            name, size = member.filename, member.file_size
            mode = stat.S_IMODE(member.external_attr >> 16)
            regular = stat.S_ISREG(member.external_attr >> 16)
            if name not in payload or name in sizes or not regular:
                raise ValueError("Unexpected, duplicate or special portable archive member")
            if mode != (0o755 if name in executable else 0o644):
                raise ValueError("Portable file mode differs: " + name)
            total += size
            if size < 0 or total > native.MAX_PAYLOAD_BYTES + PORTABLE_EXTRA_BYTES:
                raise ValueError("Portable archive exceeds total payload budget")
            sizes[name] = size
            with container.open(member) as source:
                if name in small_members:
                    if size > 4 << 20:
                        raise ValueError("Portable metadata exceeds bound")
                    data = source.read()
                    metadata[name] = data
                    actual = hashlib.sha256(data).hexdigest()
                else:
                    actual = hashlib.file_digest(source, "sha256").hexdigest()
                if actual != payload[name]:
                    raise ValueError("Portable archive member digest differs: " + name)
    if sizes.keys() != payload.keys():
        raise ValueError("Portable archive omits required files")
    return sizes, metadata


def manual(version):
    """The root README.txt and manual.html, from the one installation guide."""
    return {"README.txt": guide.plain(version).encode("utf-8"),
            "manual.html": guide.page(version, f"AIRK {version}").encode("utf-8")}


def inventory_signing(target):
    if target.endswith("windows-msvc"):
        signer=module("portable_signer","sign-native.py")
        identity=signer.SIGNING_IDENTITY["windows"]
        return {"platform":"windows","publisher":identity["publisher"],"identity_eku":identity["identity_eku"]}
    if target.endswith("apple-darwin"):
        return {"platform":"macos","team_id":module("portable_macos_signer","sign-native.py").SIGNING_IDENTITY["macos"]["team_id"]}
    return dict(layouts.LINUX_SIGNING)


def native_paths(receipt):
    return layouts.split_receipts().portable_payload_paths(receipt)


def package(native_dir, output, channel="stable", *, vsix_dir, installer_dir):
    native_dir = Path(native_dir).resolve(strict=True)
    receipt = native.bounded_json(native_dir / "manifest.json", 4 << 20)
    layouts.split_receipts().validate_native_candidate(receipt)
    version, target = receipt["version"], receipt["target"]
    if target not in contract.TARGETS or not contract.required(version, channel):
        raise ValueError("Unsupported portable candidate")
    signed = target.endswith(("windows-msvc", "apple-darwin"))
    if receipt["signed_distribution"] is not signed or (signed and not isinstance(receipt["signing"], dict)):
        raise ValueError("Portable platform requires the reviewed native signing candidate")
    archive = native_dir / receipt["archive"]
    if archive.name != f"airk-{version}-{target}.zip" or archive.parent != native_dir:
        raise ValueError("Noncanonical native archive")
    if set(p.name for p in native_dir.iterdir()) != {archive.name,"manifest.json","SHA256SUMS"}:
        raise ValueError("Unexpected native candidate directory contents")
    native.inventory(native_dir)
    if native.sha256(archive) != receipt["archive_sha256"]:
        raise ValueError("Native archive digest differs")
    expected_sums = f"{native.sha256(archive)}  {archive.name}\n{native.sha256(native_dir / 'manifest.json')}  manifest.json\n"
    if (native_dir / "SHA256SUMS").read_text(encoding="utf-8") != expected_sums:
        raise ValueError("Native candidate checksum roster differs")
    images = images_for(target)
    # The ZIP carries a copy of the target VSIX, which must hold this pair's verified installer.
    release = module("portable_release", "github-release.py")
    installer, installer_path = release.verify_installer(Path(installer_dir), target, receipt["commit"], version, receipt)
    extension, vsix = release.vsix_packages.read_directory(vsix_dir)
    release.vsix_packages.verify(vsix, extension, target=target, commit=receipt["commit"], version=version,
                                 channel=channel, installer=installer, installer_path=installer_path)
    if extension["tree"] != receipt["tree"] or extension["archive_bytes"] > MAX_VSIX_BYTES:
        raise ValueError("Portable VSIX source or size differs")
    vsix_sha256 = extension["archive_sha256"]
    for name in receipt["payload"]:
        layouts.safe_name(name)
    native.verify_archive(archive, receipt["payload"], images)
    def extract(runtime):
        with zipfile.ZipFile(archive) as zipped:
            for name in sorted(receipt["payload"]):
                info = zipped.getinfo(name)
                if stat.S_IFMT(info.external_attr >> 16) != stat.S_IFREG:
                    raise ValueError("Native archive includes a non-regular file")
                destination = runtime / name
                destination.parent.mkdir(parents=True, exist_ok=True)
                with zipped.open(info) as source, destination.open("xb") as dest:
                    shutil.copyfileobj(source,dest,1 << 20)
                destination.chmod(0o755 if name in images else 0o644)
    return assemble(receipt, native.sha256(native_dir / "manifest.json"), output, channel, vsix, vsix_sha256, extract)


def assemble(receipt, native_manifest_sha256, output, channel, vsix, vsix_sha256, place_runtime):
    """Write one ZIP from a verified pair and its verified VSIX. `place_runtime` fills runtime/."""
    version, target = receipt["version"], receipt["target"]
    shortcut_name, shortcut_bytes, shortcut_executable = shortcuts.portable(version, target)
    images = images_for(target)
    output = Path(output).resolve()
    output.relative_to(ROOT / "artifacts")
    output.mkdir(parents=True, exist_ok=False)
    stage = output / "stage"
    runtime = stage / "runtime"
    runtime.mkdir(parents=True)
    place_runtime(runtime)
    files, actual_images = native.validate_runtime(runtime, version, target, receipt["source"])
    if files != receipt["payload"] or tuple(actual_images) != images:
        raise ValueError("Extracted canonical runtime differs")
    projected = native_paths(receipt)
    signing = inventory_signing(target)
    (stage / "extension").mkdir()
    shutil.copyfile(vsix, stage / extension_name(version, target))
    for name in LEGAL:
        shutil.copyfile(runtime / name, stage / name)
    for name, data in manual(version).items():
        (stage / name).write_bytes(data)
    (stage / shortcut_name).write_bytes(shortcut_bytes)
    (stage / shortcut_name).chmod(0o755 if shortcut_executable else 0o644)
    bound = native.inventory(stage)
    if {name: bound.get(path) for name, path in projected.items()} != receipt["payload"]:
        raise ValueError("Portable canonical native runtime bytes differ")
    embedded = {"schema": "airk-portable/1", "version": version, "target": target, "runtime_prefix": "runtime/",
                "native_manifest_sha256": native_manifest_sha256, "files": bound}
    (stage / "portable-manifest.json").write_text(json.dumps(embedded, indent=2) + "\n", encoding="utf-8", newline="\n")
    inventory = layouts.payload_inventory(stage, version, receipt["admin_assets"], target,
                                          dict(zip(("airk", "airkctl"), ("runtime/" + name for name in images))), signing)
    inventory["channel"] = channel
    (stage / "payload-inventory.json").write_text(json.dumps(inventory, indent=1) + "\n", encoding="utf-8", newline="\n")
    payload = native.inventory(stage)
    publish = output / "publish"
    publish.mkdir()
    portable = publish / contract.portable_artifact(version,target)
    executable = {"runtime/" + name for name in images}
    if shortcut_executable:
        executable.add(shortcut_name)
    native.write_archive(stage, portable, payload, executable)
    manifest = publish / contract.portable_manifest(version,target)
    document = {"schema":"airk-portable-candidate/2","version":version,"target":target,"archive":portable.name,
                "archive_sha256":native.sha256(portable),"archive_bytes":portable.stat().st_size,"payload":payload,"native_candidate_sha256":native_manifest_sha256,
                "qualification":"candidate only; extracted native/platform journeys required"}
    manifest.write_text(json.dumps(document,indent=2)+"\n",encoding="utf-8",newline="\n")
    (publish / "SHA256SUMS").write_text(f"{native.sha256(portable)}  {portable.name}\n{native.sha256(manifest)}  {manifest.name}\n",encoding="utf-8",newline="\n")
    verify(publish,receipt,native_manifest_sha256,channel=channel,vsix_sha256=vsix_sha256)
    return document


def verify(publish_dir, native_receipt, native_manifest_sha256, published=False, channel=None, *, vsix_sha256=None):
    """One portable format verifier, shared by release assembly and downloads."""
    import re
    version, target = native_receipt["version"], native_receipt["target"]
    shortcut_name, shortcut_bytes, shortcut_executable = shortcuts.portable(version, target)
    publish_dir=Path(publish_dir).resolve(strict=True)
    archive=publish_dir / contract.portable_artifact(version,target)
    manifest=publish_dir / contract.portable_manifest(version,target)
    if not re.fullmatch(r"[a-f0-9]{64}",native_manifest_sha256):
        raise ValueError("Invalid native manifest binding")
    if not published:
        if {p.name for p in publish_dir.iterdir()} != {archive.name,manifest.name,"SHA256SUMS"}:
            raise ValueError("Unexpected portable candidate files")
        native.inventory(publish_dir)
        expected=f"{native.sha256(archive)}  {archive.name}\n{native.sha256(manifest)}  {manifest.name}\n"
        if (publish_dir / "SHA256SUMS").read_text(encoding="utf-8")!=expected:
            raise ValueError("Portable checksum roster differs")
    else:
        for path in (archive,manifest):
            facts=path.lstat()
            if not stat.S_ISREG(facts.st_mode) or facts.st_nlink!=1 or getattr(facts,"st_file_attributes",0)&0x400:
                raise ValueError("Linked or special portable publication")
    receipt=native.bounded_json(manifest,4<<20)
    fields={"schema","version","target","archive","archive_sha256","archive_bytes","payload","native_candidate_sha256","qualification"}
    if (set(receipt)!=fields or receipt["schema"]!="airk-portable-candidate/2" or receipt["version"]!=version
            or receipt["target"]!=target or receipt["archive"]!=archive.name
            or receipt["native_candidate_sha256"]!=native_manifest_sha256 or receipt["archive_sha256"]!=native.sha256(archive)
            or receipt["archive_bytes"]!=archive.stat().st_size):
        raise ValueError("Portable candidate identity differs")
    payload=receipt["payload"]
    projected = native_paths(native_receipt)
    expected_names = METADATA | set(projected.values()) | LEGAL | {shortcut_name, extension_name(version, target)}
    if not isinstance(payload, dict):
        raise ValueError("Portable complete roster differs")
    if (not isinstance(vsix_sha256, str) or not re.fullmatch(r"[0-9a-f]{64}", vsix_sha256)
            or payload.get(extension_name(version, target)) != vsix_sha256):
        raise ValueError("Portable bundled VSIX differs from the verified target VSIX")
    if any(payload.get(name) != native_receipt["payload"].get(name) for name in LEGAL):
        raise ValueError("Portable root legal files differ from the native candidate")
    if set(payload)!=expected_names or len(payload)>native.MAX_PAYLOAD_FILES+9:
        raise ValueError("Portable complete roster differs")
    for name,digest in payload.items():
        layouts.safe_name(name)
        if not isinstance(digest,str) or not re.fullmatch(r"[a-f0-9]{64}",digest):
            raise ValueError("Invalid portable file digest")
    if {name: payload.get(path) for name, path in projected.items()} != native_receipt["payload"]:
        raise ValueError("Portable canonical native runtime differs")
    images = images_for(target)
    executable = {"runtime/" + name for name in images}
    if shortcut_executable:
        executable.add(shortcut_name)
    sizes, metadata = read_archive(archive, payload, executable, METADATA | {shortcut_name})
    if metadata[shortcut_name] != shortcut_bytes:
        raise ValueError("Portable launcher differs from reviewed bytes")
    embedded = json.loads(metadata["portable-manifest.json"])
    if embedded != {"schema":"airk-portable/1", "version":version, "target":target, "runtime_prefix":"runtime/",
                    "native_manifest_sha256":native_manifest_sha256,
                    "files": {name: digest for name, digest in payload.items()
                              if name not in {"portable-manifest.json", "payload-inventory.json"}}}:
        raise ValueError("Portable embedded manifest differs")
    if any(metadata[name] != data for name, data in manual(version).items()):
        raise ValueError("Portable manual differs from reviewed instructions")
    inventory = json.loads(metadata["payload-inventory.json"])
    file_rows = {name: {"sha256": digest, "bytes": sizes[name]} for name, digest in payload.items()
                 if name != "payload-inventory.json"}
    images = tuple("runtime/" + name for name in images)
    expected_inventory = {"schema":layouts.INVENTORY_SCHEMA, "version":version,
                          "channel":channel or inventory.get("channel"), "target":target,
                          "executables":dict(zip(("airk", "airkctl"), images)), "files":file_rows,
                          "admin_assets":native_receipt["admin_assets"], "signing":inventory_signing(target)}
    if inventory.get("channel") not in ("stable", "preview") or channel not in (None, "stable", "preview") or inventory != expected_inventory:
        raise ValueError("Portable native inventory differs")
    return receipt,archive


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--native-dir",type=Path,required=True)
    parser.add_argument("--output",type=Path,required=True)
    parser.add_argument("--channel",choices=("stable","preview"),default="stable")
    parser.add_argument("--vsix-dir", type=Path, required=True, help="Verified target VSIX directory")
    parser.add_argument("--installer-dir", type=Path, required=True, help="Verified standalone installer directory")
    args=parser.parse_args()
    print(json.dumps(package(args.native_dir,args.output,args.channel,vsix_dir=args.vsix_dir,installer_dir=args.installer_dir),indent=2))

if __name__ == "__main__": main()
