# SPDX-License-Identifier: Apache-2.0
"""Wrap an already verified canonical native candidate in a separate portable archive.
This does not rebuild, sign, publish or claim installed qualification.
"""
import argparse
import gzip
import hashlib
import html
import importlib.util
import json
from pathlib import Path
import stat
import shutil
import tarfile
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


METADATA = {"README.txt", "manual.html", "payload-inventory.json", "portable-manifest.json"}
LEGAL = {"LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md"}
PORTABLE_EXTRA_BYTES = 64 << 20


def extension_name(version):
    return f"extension/airk-{version}.vsix"


def images_for(target):
    receipts = layouts.split_receipts()
    images = receipts.IMAGES[receipts.platform_of(target)[0]]
    return images["airk"], images["airkctl"]


def write_tar(stage, archive, payload, executable):
    with archive.open("xb") as output, gzip.GzipFile(filename="", mode="wb", fileobj=output, mtime=0) as compressed:
        with tarfile.open(fileobj=compressed, mode="w|", format=tarfile.PAX_FORMAT) as result:
            for name in sorted(payload):
                source = stage / name
                entry = tarfile.TarInfo(name)
                entry.size = source.stat().st_size
                entry.mode = 0o755 if name in executable else 0o644
                with source.open("rb") as member:
                    result.addfile(entry, member)


def read_archive(archive, payload, executable, small_members):
    """Hash exact regular files with bounded metadata reads. Never extract a member."""
    sizes, metadata = {}, {}
    total = 0
    is_tar = archive.name.endswith(".tar.gz")
    container = tarfile.open(archive, "r|gz") if is_tar else zipfile.ZipFile(archive)
    with container:
        for member in container if is_tar else container.infolist():
            if is_tar:
                name, size, mode = member.name, member.size, member.mode
                regular = member.type == tarfile.REGTYPE
            else:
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
            with (container.extractfile(member) if is_tar else container.open(member)) as source:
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


def instructions(version, target):
    windows = target.endswith("windows-msvc")
    mac = target.endswith("apple-darwin")
    cli = "runtime/AIRK.app/Contents/MacOS/airk" if mac else "runtime/airk" + (".exe" if windows else "")
    prefix = "& " if windows else ""
    recovery = (f'\nTo resume a retained setup operation, use the matching verified CLI:\n'
                f'{prefix}"{cli}" service setup --resume "<absolute retained operation-request.json>" --portable\n'
                'Keep the original request unchanged. Do not add location overrides or use a PID as authority.\n') if tuple(map(int, version.split('.'))) >= (1, 8, 201) else ""
    shortcut = ("\nPackage-local shortcut: .\\rk.cmd --help\n" if windows else "\nPackage-local shortcut: ./rk --help\n") if shortcuts.portable(version, target) else ""
    extra = ""
    if contract.portable_bundles_extension(version):
        path = (f'  $env:Path = (Resolve-Path "{Path(cli).parent.as_posix()}").Path + ";" + $env:Path'
                if windows else f'  export PATH="$PWD/{Path(cli).parent.as_posix()}:$PATH"')
        login = ""
        if windows or mac:
            login = ('After starting AIRK, opt in to user login startup with the same CLI and\n'
                     'service login install. Before removing or replacing AIRK, remove login startup\n'
                     'with service login uninstall while the on-demand service is running.\n')
        if mac:
            login += "Approve the login item in macOS System Settings when prompted.\n"
        extra = f"""
To use airk by name in this shell session, run:
{path}
{login}
Install the optional VS Code extension with:
  code --install-extension "{extension_name(version)}"
If code is unavailable, use Extensions: Install from VSIX in VS Code.

To update, stop the service and expand the new archive into a fresh directory.
Run its setup command with the new runtime path. If native setup requires
predecessor removal, uninstall using the original route. Keep the prior files
until native setup reports success. For releases through 1.9.0, follow native
setup's clean reinstall instructions. Kept local data stays in its original
folders. Choose empty locations for the new setup. To remove AIRK and its
owned local data together, run
service uninstall --yes --purge-indexes.

If execution is refused, preserve the files and the OS error. On Windows,
inspect the executable with Get-AuthenticodeSignature and Get-Item -Stream
Zone.Identifier. For a policy refusal or macOS Gatekeeper block, use your
organization's approved installation process. On Linux, confirm that the
extraction path is on an executable mount.

"""
    uninstall = ('service uninstall --yes' if contract.portable_bundles_extension(version)
                 else 'service uninstall')
    uninstall_help = ('This command keeps local data, state, cache and logs. Your source files stay in place.'
                      if contract.portable_bundles_extension(version)
                      else 'Uninstall keeps index data by default. Review CLI help before explicitly purging.')
    archive_kind = "tar.gz" if contract.portable_artifact(version, target).endswith(".tar.gz") else "ZIP"
    model_summary = ("The bundled embedding and Workbench reranking models work offline. Source documents remain read-only."
                     if contract.portable_bundles_extension(version)
                     else "The bundled embedding model works offline; source documents remain read-only.")
    program_location = "<absolute extracted folder>" if contract.portable_bundles_extension(version) else "<absolute extracted folder>/runtime"
    program_help = ("PROGRAM is the archive root containing the runtime folder and inventory."
                    if contract.portable_bundles_extension(version)
                    else "PROGRAM is the extracted runtime folder. The inventory is beside that folder.")
    return f"""AIRK {version} portable ({target})

Extract the complete {archive_kind} into a private folder owned by your account. Keep every
file together. You do not need VS Code, a developer toolchain or an installer.
Use an absolute path for PROGRAM and quote paths containing spaces or Unicode.
{program_help}

{prefix}"{cli}" service setup --portable --program "{program_location}"
{prefix}"{cli}" service start
{prefix}"{cli}" service status
{prefix}"{cli}" --help

Setup verifies the runtime, signatures where supported, inventory and locations.
It does not add PATH, login startup or certificate trust. Run the CLI by its full
path. Optional --data, --state, --cache and --logs accept absolute private roots.
{model_summary}
Use CLI help for creating an index, indexing documents and evidence search.{shortcut}

{prefix}"{cli}" service stop
{prefix}"{cli}" {uninstall}

{uninstall_help}
Do not manually remove a running service or delete recovery receipts. If setup
fails, retain its reported private operation and diagnostic paths. A stopped or
damaged existing installation needs recovery; it is not permission to replace it.{recovery}
{extra}Linux distributions must supply the documented system runtime libraries. OS
signature checks may require the platform trust store. Internet is not needed for
offline indexing once this complete verified package has been acquired.
"""


def inventory_signing(target):
    if target.endswith("windows-msvc"):
        signer=module("portable_signer","sign-native.py")
        identity=signer.SIGNING_IDENTITY["windows"]
        return {"platform":"windows","publisher":identity["publisher"],"identity_eku":identity["identity_eku"]}
    if target.endswith("apple-darwin"):
        return {"platform":"macos","team_id":module("portable_macos_signer","sign-native.py").SIGNING_IDENTITY["macos"]["team_id"]}
    return dict(layouts.LINUX_SIGNING)


def native_paths(receipt):
    os_name = layouts.split_receipts().platform_of(receipt["target"])[0]
    scorer = native.runtime_builder().load_script("package-workbench-model")
    sibling = scorer.payload_directory(os_name) if os_name != "macos" and scorer.required(receipt["version"]) else None
    return layouts.split_receipts().portable_payload_paths(receipt, sibling)


def package(native_dir, output, channel="stable", *, vsix_dir=None, cuda=None):
    native_dir = Path(native_dir).resolve(strict=True)
    receipt = native.bounded_json(native_dir / "manifest.json", 4 << 20)
    layouts.split_receipts().validate_native_candidate(receipt)
    version, target = receipt["version"], receipt["target"]
    if target not in contract.TARGETS or not contract.portable_required(version, channel):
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
    vsix = None
    vsix_sha256 = None
    if contract.portable_bundles_extension(version):
        if vsix_dir is None:
            raise ValueError("Current portable packages require the matching universal VSIX")
        promoter = module("portable_vsix", "promote-vsix.py")
        extension, vsix = promoter.verified_universal(Path(vsix_dir), receipt["commit"], version, receipt["tree"])
        if extension["pre_release"] != (channel == "preview") or vsix.stat().st_size > (48 << 20):
            raise ValueError("Portable VSIX channel or size differs")
        vsix_sha256 = extension["archive_sha256"]
    for name in receipt["payload"]:
        layouts.safe_name(name)
    native.verify_archive(archive, receipt["payload"], images)
    output = Path(output).resolve()
    output.relative_to(ROOT / "artifacts")
    output.mkdir(parents=True, exist_ok=False)
    stage = output / "stage"
    runtime = stage / "runtime"
    runtime.mkdir(parents=True)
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
    files, actual_images = native.validate_runtime(runtime, version, target, receipt["source"],
                                                   **({"cuda": cuda} if cuda is not None else {}))
    if files != receipt["payload"] or tuple(actual_images) != images:
        raise ValueError("Extracted canonical runtime differs")
    projected = native_paths(receipt)
    if any(not name.startswith("runtime/") for name in projected.values()):
        (runtime / "models").rename(stage / "models")
    signing = inventory_signing(target)
    current = contract.portable_bundles_extension(version)
    if vsix is not None:
        (stage / "extension").mkdir()
        shutil.copyfile(vsix, stage / extension_name(version))
        for name in LEGAL:
            shutil.copyfile(runtime / name, stage / name)
    text = instructions(version,target)
    (stage / "README.txt").write_text(text,encoding="utf-8",newline="\n")
    (stage / "manual.html").write_text('<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>AIRK portable manual</title><main><h1>AIRK portable</h1><pre style="white-space:pre-wrap">'+html.escape(text)+'</pre></main></html>\n',encoding="utf-8",newline="\n")
    shortcut = shortcuts.portable(version, target)
    if shortcut is not None:
        name, body, executable = shortcut
        (stage / name).write_bytes(body)
        (stage / name).chmod(0o755 if executable else 0o644)
    inventory_path = stage / "payload-inventory.json"
    if not current:
        inventory = layouts.payload_inventory(runtime, version, receipt["admin_assets"], target,
                                              dict(zip(("airk", "airkctl"), images)), signing)
        inventory["channel"] = channel
        inventory_path.write_text(json.dumps(inventory, indent=1) + "\n", encoding="utf-8", newline="\n")
    bound = native.inventory(stage)
    if {name: bound.get(path) for name, path in projected.items()} != receipt["payload"]:
        raise ValueError("Portable canonical native runtime bytes differ")
    embedded = {"schema": "airk-portable/1", "version": version, "target": target, "runtime_prefix": "runtime/",
                "native_manifest_sha256": native.sha256(native_dir / "manifest.json"), "files": bound}
    (stage / "portable-manifest.json").write_text(json.dumps(embedded, indent=2) + "\n", encoding="utf-8", newline="\n")
    if current:
        inventory = layouts.payload_inventory(stage, version, receipt["admin_assets"], target,
                                              dict(zip(("airk", "airkctl"), ("runtime/" + name for name in images))), signing)
        inventory["channel"] = channel
        inventory_path.write_text(json.dumps(inventory, indent=1) + "\n", encoding="utf-8", newline="\n")
    payload = native.inventory(stage)
    publish = output / "publish"
    publish.mkdir()
    portable = publish / contract.portable_artifact(version,target)
    executable = {"runtime/" + name for name in images}
    if shortcut is not None and shortcut[2]:
        executable.add(shortcut[0])
    if portable.name.endswith(".tar.gz"):
        write_tar(stage, portable, payload, executable)
    else:
        native.write_archive(stage, portable, payload, executable)
    manifest = publish / contract.portable_manifest(version,target)
    document = {"schema":"airk-portable-candidate/1","version":version,"target":target,"archive":portable.name,
                "archive_sha256":native.sha256(portable),"payload":payload,"native_candidate_sha256":native.sha256(native_dir / "manifest.json"),
                "qualification":"candidate only; extracted native/platform journeys required"}
    manifest.write_text(json.dumps(document,indent=2)+"\n",encoding="utf-8",newline="\n")
    (publish / "SHA256SUMS").write_text(f"{native.sha256(portable)}  {portable.name}\n{native.sha256(manifest)}  {manifest.name}\n",encoding="utf-8",newline="\n")
    verify(publish,receipt,native.sha256(native_dir / "manifest.json"),channel=channel,vsix_sha256=vsix_sha256)
    return document


def verify(publish_dir, native_receipt, native_manifest_sha256, published=False, channel=None, *, vsix_sha256=None):
    """One portable format verifier, shared by release assembly and downloads."""
    import re
    publish_dir=Path(publish_dir).resolve(strict=True)
    version,target=native_receipt["version"],native_receipt["target"]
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
    fields={"schema","version","target","archive","archive_sha256","payload","native_candidate_sha256","qualification"}
    if (set(receipt)!=fields or receipt["schema"]!="airk-portable-candidate/1" or receipt["version"]!=version
            or receipt["target"]!=target or receipt["archive"]!=archive.name
            or receipt["native_candidate_sha256"]!=native_manifest_sha256 or receipt["archive_sha256"]!=native.sha256(archive)):
        raise ValueError("Portable candidate identity differs")
    payload=receipt["payload"]
    shortcut = shortcuts.portable(version, target)
    projected = native_paths(native_receipt)
    current = contract.portable_bundles_extension(version)
    expected_names = METADATA | set(projected.values())
    if shortcut is not None:
        expected_names.add(shortcut[0])
    if not isinstance(payload, dict):
        raise ValueError("Portable complete roster differs")
    if contract.portable_bundles_extension(version):
        expected_names |= LEGAL | {extension_name(version)}
        if (not isinstance(vsix_sha256, str) or not re.fullmatch(r"[0-9a-f]{64}", vsix_sha256)
                or payload.get(extension_name(version)) != vsix_sha256):
            raise ValueError("Portable bundled VSIX differs from the verified universal VSIX")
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
    small_members = set(METADATA)
    if shortcut is not None:
        small_members.add(shortcut[0])
        if shortcut[2]:
            executable.add(shortcut[0])
    sizes, metadata = read_archive(archive, payload, executable, small_members)
    scorer = native.runtime_builder().load_script("package-workbench-model")
    if scorer.required(version):
        os_name = layouts.split_receipts().platform_of(target)[0]
        scorer.verify_inventory(os_name, native_receipt["payload"], lambda name: sizes[projected[name]])
    if shortcut is not None and metadata[shortcut[0]] != shortcut[1]:
        raise ValueError("Portable launcher differs from reviewed bytes")
    embedded = json.loads(metadata["portable-manifest.json"])
    if embedded != {"schema":"airk-portable/1", "version":version, "target":target, "runtime_prefix":"runtime/",
                    "native_manifest_sha256":native_manifest_sha256,
                    "files": {name: digest for name, digest in payload.items()
                              if name != "portable-manifest.json" and not (current and name == "payload-inventory.json")}}:
        raise ValueError("Portable embedded manifest differs")
    text = instructions(version, target)
    expected_html = ('<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width">'
                     '<title>AIRK portable manual</title><main><h1>AIRK portable</h1><pre style="white-space:pre-wrap">'
                     + html.escape(text) + '</pre></main></html>\n')
    if metadata["README.txt"] != text.encode("utf-8") or metadata["manual.html"] != expected_html.encode("utf-8"):
        raise ValueError("Portable manual differs from reviewed instructions")
    inventory = json.loads(metadata["payload-inventory.json"])
    if current:
        file_rows = {name: {"sha256": digest, "bytes": sizes[name]} for name, digest in payload.items()
                     if name != "payload-inventory.json"}
        images = tuple("runtime/" + name for name in images)
    else:
        file_rows = {name: {"sha256": digest, "bytes": sizes[projected[name]]}
                     for name, digest in native_receipt["payload"].items()}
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
    parser.add_argument("--vsix-dir", type=Path, help="Verified matching universal VSIX directory")
    # A CUDA native archive carries its optional provider roster instead of CPU static notices.
    native.add_cuda_arguments(parser)
    args=parser.parse_args()
    # cuda_from_args defaults to the Windows target; bind the native candidate's own target.
    args.target = native.bounded_json(args.native_dir / "manifest.json", 4 << 20)["target"]
    cuda = native.cuda_from_args(args, native.runtime_builder())
    print(json.dumps(package(args.native_dir,args.output,args.channel,vsix_dir=args.vsix_dir,cuda=cuda),indent=2))

if __name__ == "__main__": main()
