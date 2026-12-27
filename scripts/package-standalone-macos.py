# SPDX-License-Identifier: Apache-2.0
"""Build a signed, notarized native-only Mac installer from a verified runtime.

Uses the existing Developer ID Application identity; no Installer certificate,
VSIX, installed service, source directory or OS trust store is touched.

The AIRK Service pair is staged as payload/AIRK.app (airksvc and airk in Contents/MacOS),
payload/notices/ and payload/payload-inventory.json (`airk-service-payload/1`), beside
installers/macos/Install AIRK.command.in, which verifies the payload and hands every other
step to airk's private setup role. The separately signed and stapled Install AIRK.app
pins the wrapper. The notices sit beside the unchanged AIRK.app seal. The unsigned
service layout can be staged on any host. The Installer app and DMG build on a Mac.
"""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
TARGETS = {"aarch64-apple-darwin": "arm64", "x86_64-apple-darwin": "x86_64"}
INSTALLER_APP = "Install AIRK.app"
INSTALLER_EXECUTABLE = "Contents/MacOS/Install AIRK"
SNAPSHOT_MARKER = b"airk_installer_snapshot_directory_unavailable"
INSTALLER_SIGNED_FILES = frozenset({
    INSTALLER_EXECUTABLE, "Contents/Info.plist", "Contents/Resources/AIRK.png",
    "Contents/Resources/script.sha256", "Contents/_CodeSignature/CodeResources",
    "Contents/CodeResources",
})


def module(name, filename):
    specification = importlib.util.spec_from_file_location(name, ROOT / "scripts" / filename)
    result = importlib.util.module_from_spec(specification)
    specification.loader.exec_module(result)
    return result


SIGNING_POLICY = module("standalone_macos_signing_policy", "sign-native.py").SIGNING_IDENTITY["macos"]
TEAM = SIGNING_POLICY["team_id"]
CERTIFICATE_SHA256 = SIGNING_POLICY["certificate_sha256"]


def digest(path):
    with path.open("rb") as stream:
        result = hashlib.sha256()
        for block in iter(lambda: stream.read(1 << 20), b""):
            result.update(block)
        return result.hexdigest()


def run(arguments, timeout=180, *, include_stderr=False):
    result = subprocess.run(list(map(str, arguments)), cwd=ROOT, capture_output=True,
                            text=True, encoding="utf-8", errors="replace", timeout=timeout)
    if result.returncode:
        raise RuntimeError(f"{Path(str(arguments[0])).name} failed ({result.returncode}): " + result.stderr[-4096:])
    return f"{result.stdout}\n{result.stderr}" if include_stderr else result.stdout


def template(filename, **values):
    text = (ROOT / "installers/macos" / filename).read_text(encoding="utf-8")
    if filename == "Install AIRK.command.in":
        finish = (ROOT / "installers/unix-finish.sh.in").read_text(encoding="utf-8").rstrip()
        text = text.replace("@@UNIX_FINISH@@", finish)
    for key, value in values.items():
        text = text.replace("@@" + key + "@@", value)
    if "@@" in text:
        raise ValueError("Unresolved Mac installer template value")
    return text.encode("utf-8")


SERVICE_IMAGES = {"airk": "AIRK.app/Contents/MacOS/airksvc", "airkctl": "AIRK.app/Contents/MacOS/airk"}
SHA256 = re.compile(r"[0-9a-f]{64}")


def split_version(version):
    return module("standalone_macos_split", "split_receipts.py").split_version(version)


def split_installer_files(version, target, inventory_sha256, roster_sha256, airk_sha256, file_count):
    """The split wrapper and instructions with the distributor's pinned digests."""
    if (not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version) or not split_version(version)
            or target not in TARGETS):
        raise ValueError("Unsupported split installer version or target")
    if (any(not SHA256.fullmatch(value) for value in (inventory_sha256, roster_sha256, airk_sha256))
            or type(file_count) is not int or not 1 <= file_count <= 4096):
        raise ValueError("Installer requires the distributor's exact payload digests")
    values = {"VERSION": version, "ARCH": TARGETS[target], "INVENTORY_SHA256": inventory_sha256,
              "PAYLOAD_SUMS_SHA256": roster_sha256, "AIRK_SHA256": airk_sha256,
              "PAYLOAD_FILE_COUNT": str(file_count), "TEAM_ID": TEAM}
    return {"Install AIRK.command": template("Install AIRK.command.in", **values),
            "README.txt": template("README.txt.in", VERSION=version, ARCH=TARGETS[target]),
            "GUIDE.txt": module("standalone_macos_guide", "install_guide.py").plain(version).encode("utf-8")}


def service_layout(runtime, files, layout):
    """The section 9.5 macOS program layout from a validated (signed) split runtime: AIRK.app
    as signed, with the original C7 receipts and notices/ beside it."""
    mapping = module("standalone_macos_layout", "package-standalone-linux.py").layout_names(files, "macos")
    layout.mkdir(parents=True, exist_ok=False)
    placed = {}
    for target, name in sorted(mapping.items()):
        expected = files[name]
        source = runtime / name
        if source.is_symlink() or not source.resolve(strict=True).is_relative_to(runtime):
            raise ValueError("Linked or escaped standalone runtime input")
        path = layout / target
        path.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, path)
        path.chmod(0o755 if target.startswith("AIRK.app/Contents/MacOS/") else 0o644)
        if digest(path) != expected:
            raise ValueError("Native payload changed during standalone staging")
        placed[target] = expected
    if not set(SERVICE_IMAGES.values()) <= set(placed):
        raise ValueError("Split runtime lacks the AIRK Service pair")
    return placed


def stage_service(runtime, contents, files, version, target, admin_assets):
    """DMG contents: payload/ (the program layout and its inventory), payload.sha256 and the
    pinned wrappers. Returns the inventory and the wrapper bytes."""
    linux = module("standalone_macos_inventory", "package-standalone-linux.py")
    contents.mkdir()
    layout = contents / "payload"
    service_layout(runtime, files, layout)
    inventory = linux.payload_inventory(layout, version, admin_assets, target=target,
                                        executables=SERVICE_IMAGES,
                                        signing={"platform": "macos", "team_id": TEAM})
    count = linux.write_inventory(layout, inventory, contents)
    wrappers = split_installer_files(version, target, digest(layout / "payload-inventory.json"),
                                     digest(contents / "payload.sha256"),
                                     inventory["files"][SERVICE_IMAGES["airk"]]["sha256"], count)
    for name, encoded in wrappers.items():
        (contents / name).write_bytes(encoded)
        (contents / name).chmod(0o755 if name.endswith(".command") else 0o644)
    return inventory, wrappers


def requires_installer_app(version):
    return tuple(map(int, version.split("."))) >= (1, 10, 4)


def installer_app_resources(version, script_sha256):
    """Canonical resources shared by the builder and the release verifier."""
    if (not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version)
            or not isinstance(script_sha256, str) or not SHA256.fullmatch(script_sha256)):
        raise ValueError("Invalid installer app version or script digest")
    return {
        "Contents/Info.plist": template("InstallerInfo.plist.in", VERSION=version),
        "Contents/Resources/AIRK.png": (ROOT / "packages/vscode/images/icon.png").read_bytes(),
        "Contents/Resources/script.sha256": (script_sha256 + "\n").encode("ascii"),
    }


def stage_installer_app(contents, version, target, work):
    resources = installer_app_resources(version, digest(contents / "Install AIRK.command"))
    app = contents / INSTALLER_APP
    for name, data in resources.items():
        destination = app / name
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(data)
    executable = app / INSTALLER_EXECUTABLE
    executable.parent.mkdir()
    work.mkdir()
    builder = module("installer_app_build", "check-macos-installer-app.py")
    builder.build_installer(executable, work, target)
    executable.chmod(0o755)
    verify_installer_app_build(contents, version, target)
    return app


def verify_installer_app_build(contents, version, target):
    """Check the app's immutable contents before consulting any signing tools."""
    app = contents / INSTALLER_APP
    executable = app / INSTALLER_EXECUTABLE
    resources = installer_app_resources(version, digest(contents / "Install AIRK.command"))
    for name, data in resources.items():
        path = app / name
        if path.is_symlink() or not path.is_file() or path.read_bytes() != data:
            raise ValueError(f"Installer app resource {name} differs from reviewed source or script")
    if executable.is_symlink() or not executable.is_file() or not executable.stat().st_mode & 0o111:
        raise ValueError("Installer app executable is missing, linked or lacks execute permission")
    if run(["/usr/bin/xcrun", "lipo", "-archs", executable]).strip() != TARGETS[target]:
        raise ValueError("Installer app architecture differs from the disk image")
    if SNAPSHOT_MARKER in executable.read_bytes():
        raise ValueError("Installer app contains the snapshot entry point")


def assess_gatekeeper(path, kind, *options):
    assessment = run(["/usr/sbin/spctl", "--assess", "-vv", "--type", kind, *options, path],
                     include_stderr=True)
    if "source=Notarized Developer ID" not in assessment.splitlines():
        raise ValueError(f"Gatekeeper did not identify {path.name} as Notarized Developer ID")


def assess_installable_app(app):
    run(["/usr/bin/xcrun", "stapler", "validate", app])
    assess_gatekeeper(app, "execute")


def notarize(path, scope, args):
    result = json.loads(run(["/usr/bin/xcrun", "notarytool", "submit", path,
        "--keychain-profile", args.notary_profile, "--keychain", args.keychain, "--wait", "--timeout", "20m",
        "--output-format", "json"], timeout=1250))
    if result.get("status") != "Accepted" or not isinstance(result.get("id"), str) or not result["id"]:
        raise RuntimeError(f"Apple notarization for {scope} did not return Accepted")
    return {"id": result["id"], "status": "Accepted", "stapled": True, "scope": scope}


def sign_installer_app(app, work, args):
    run(["/usr/bin/codesign", "--sign", args.identity, "--options", "runtime", "--timestamp",
         "--keychain", args.keychain, app])
    check = verify_image_signature(app, args.identity, args.team_id, args.keychain, hardened=True)
    archive = work / "installer-app-for-notary.zip"
    run(["/usr/bin/ditto", "-c", "-k", "--sequesterRsrc", "--keepParent", app, archive])
    check["notarization"] = notarize(archive, app.name, args)
    run(["/usr/bin/xcrun", "stapler", "staple", app])
    return check


def verify_installer_app_receipt(receipt, payload, identity, version, target):
    """Validate the retained native assessments and the outer inventory on any OS."""
    actual = {name for name in payload if name.startswith(INSTALLER_APP + "/")}
    if actual != {f"{INSTALLER_APP}/{name}" for name in INSTALLER_SIGNED_FILES}:
        raise ValueError("Standalone Mac installer app roster differs")
    resources = installer_app_resources(version, payload["Install AIRK.command"])
    if any(payload[f"{INSTALLER_APP}/{name}"] != hashlib.sha256(data).hexdigest()
           for name, data in resources.items()):
        raise ValueError("Standalone Mac installer app resource provenance differs")
    required = {"platform": "Darwin", "trust": "apple_developer_id", "identity": identity,
                "team_id": TEAM, "certificate_sha256": CERTIFICATE_SHA256, "timestamp_present": True,
                "hardened_runtime": True, "architecture": TARGETS[target], "mounted_verified": True}
    if not isinstance(receipt, dict) or any(receipt.get(key) != value for key, value in required.items()):
        raise ValueError("Standalone Mac installer app signature or mounted assessment differs")
    note = receipt.get("notarization")
    if (not isinstance(note, dict) or note.get("status") != "Accepted" or note.get("stapled") is not True
            or note.get("scope") != INSTALLER_APP or not isinstance(note.get("id"), str) or not note["id"]):
        raise ValueError("Standalone Mac installer app notarization evidence differs")


def verify_signed_mounted_app(mount, identity, team):
    app = mount / INSTALLER_APP
    for name in ("Contents/_CodeSignature/CodeResources", "Contents/CodeResources"):
        member = app / name
        if member.is_symlink() or not member.is_file():
            raise ValueError(f"Installer app lacks signed or stapled resource {name}")
    verify_image_signature(app, identity, team, None, hardened=True)
    assess_installable_app(app)
    service = mount / "payload" / "AIRK.app"
    verify_image_signature(service, identity, team, None)
    assess_installable_app(service)


def verify_image_signature(image, identity, team, keychain, *, hardened=False):
    requirement = (f'=anchor apple generic and certificate leaf[subject.OU] = "{team}" '
                   'and certificate leaf[field.1.2.840.113635.100.6.1.13] exists '
                   f'and certificate leaf = H"{identity}"')
    run(["/usr/bin/codesign", "--verify", "--strict", "--verbose=2", "-R", requirement, image])
    result = subprocess.run(["/usr/bin/codesign", "--display", "--verbose=4", str(image)],
                            capture_output=True, text=True, encoding="utf-8", timeout=30, check=True)
    display = result.stderr.splitlines()
    if (not any(line.startswith("Authority=Developer ID Application:") for line in display)
            or f"TeamIdentifier={team}" not in display or not any(line.startswith("Timestamp=") for line in display)):
        raise ValueError("Installer lacks the expected Developer ID and trusted timestamp")
    if hardened and not any(re.search(r"\bflags=0x[0-9a-f]+\([^)]*\bruntime\b", line) for line in display):
        raise ValueError("Installer app lacks the hardened runtime")
    # The same reviewed public leaf pin used by ci-macos-sign.py binds the outer
    # installer too. Only public certificate material enters this temporary path.
    with tempfile.TemporaryDirectory(prefix="airk-installer-certificate-") as temporary:
        prefix = Path(temporary) / "certificate"
        run(["/usr/bin/codesign", "--display", "--extract-certificates=" + str(prefix), image])
        leaf = Path(str(prefix) + "0")
        if (leaf.is_symlink() or not leaf.is_file() or leaf.stat().st_size > 65536
                or digest(leaf) != CERTIFICATE_SHA256
                or hashlib.sha1(leaf.read_bytes()).hexdigest() != identity.lower()):
            raise ValueError("Installer certificate differs from the reviewed signing pin")
    result = {"platform": "Darwin", "identity": identity.lower(), "team_id": team,
              "certificate_sha256": CERTIFICATE_SHA256, "trust": "apple_developer_id",
              "timestamp_present": True}
    if hardened:
        result["hardened_runtime"] = True
    return result


def create_disk_image(contents, image, volume):
    run(["/usr/bin/hdiutil", "create", "-quiet", "-format", "UDZO", "-fs", "HFS+",
         "-volname", volume, "-srcfolder", contents, image], timeout=600)


def verify_mounted_payload(image, mount, files, package, *, version, target, identity=None, probe=None):
    mount.mkdir()
    attached = False
    try:
        run(["/usr/bin/hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", mount, image])
        attached = True
        if package.inventory(mount) != files:
            raise ValueError("Exact mounted disk image roster differs from the staged image")
        if not (mount / "Install AIRK.command").stat().st_mode & 0o111:
            raise ValueError("Disk image bootstrap is not executable")
        verify_installer_app_build(mount, version, target)
        if identity:
            verify_signed_mounted_app(mount, identity, TEAM)
        if probe:
            probe(mount / INSTALLER_APP / INSTALLER_EXECUTABLE)
    finally:
        if attached or mount.is_mount():
            run(["/usr/bin/hdiutil", "detach", mount])


def package_installer(args):
    if sys.platform != "darwin" or args.target not in TARGETS:
        raise ValueError("Build and verify the installer on its Mac runner")
    if not re.fullmatch(r"[0-9a-fA-F]{40}", args.identity) or args.team_id != TEAM:
        raise ValueError("Use the existing exact Developer ID Application identity and team")
    if not args.notary_profile or not args.keychain:
        raise ValueError("Installer notarization requires the existing explicit keychain profile")
    package = module("standalone_macos_native", "package-native.py")
    signer = module("standalone_macos_signer", "sign-native.py")
    source = args.runtime_dir.resolve(strict=True)
    signed = args.signed_dir.resolve(strict=True)
    descriptor = package.bounded_json(source / "airk-runtime.json", 4096)
    receipts = package.runtime_builder().split_receipts()
    if (descriptor.get("schema") != receipts.PAIR_METADATA
            or not receipts.split_version(descriptor.get("version", ""))):
        raise ValueError("Standalone installer requires a current AIRK Service pair")
    commit = run(["git", "rev-parse", "HEAD"]).strip()
    lock_digest = digest(ROOT / "Cargo.lock")
    runtime, signing = signer.read_verified_pair(signed, source, args.target, commit, lock_digest)
    metadata = package.bounded_json(runtime / "airk-install.json")
    build = package.bounded_json(runtime / "airk-build.json")
    version = metadata["version"]
    expected_source = package.runtime_builder().source_identity()
    if build["source"] != expected_source:
        raise ValueError("Signed runtime source differs from the packaging checkout")
    files, _ = package.validate_runtime(runtime, version, args.target, expected_source)
    manifest_sha256 = digest(runtime / "airk-install.json")
    output = (args.output or ROOT / "artifacts/standalone" / args.target).resolve()
    artifacts = (ROOT / "artifacts").resolve()
    if not output.is_relative_to(artifacts) or output == artifacts:
        raise ValueError("Standalone output must be a fresh subdirectory of artifacts/")
    output.mkdir(parents=True, exist_ok=False)
    publish = output / "publish"
    publish.mkdir()
    contents = output / "contents"
    stage_service(runtime, contents, files, version, args.target, build["admin_assets"])
    placed = package.inventory(contents / "payload")
    work = output / "installer-app-build"
    app = stage_installer_app(contents, version, args.target, work)
    app_claim = sign_installer_app(app, work, args)
    payload = package.inventory(contents)
    if package.inventory(runtime) != files or package.inventory(contents / "payload") != placed:
        raise ValueError("Signed native input changed during installer staging")
    image = publish / f"airk-{version}-{args.target}-installer.dmg"
    create_disk_image(contents, image, f"AIRK {version}")
    keychain = ["--keychain", str(args.keychain)]
    run(["/usr/bin/codesign", "--sign", args.identity, "--timestamp", *keychain, image])
    verification = verify_image_signature(image, args.identity, args.team_id, args.keychain)
    verification["notarization"] = notarize(image, image.name, args)
    run(["/usr/bin/xcrun", "stapler", "staple", image])
    run(["/usr/bin/xcrun", "stapler", "validate", image])
    verify_image_signature(image, args.identity, args.team_id, args.keychain)
    assess_gatekeeper(image, "open", "--context", "context:primary-signature")
    verify_mounted_payload(image, output / "verify-mount", payload, package, version=version,
                           target=args.target, identity=args.identity)
    app_claim.update(architecture=TARGETS[args.target], mounted_verified=True)
    verify_installer_app_receipt(app_claim, payload, args.identity.lower(), version, args.target)
    if package.inventory(runtime) != files:
        raise ValueError("Installer packaging changed its signed native input")
    receipt = {"schema": "airk-standalone-installer/1", "version": version, "target": args.target,
        "commit": commit, "cargo_lock_sha256": lock_digest, "runtime_install_sha256": manifest_sha256,
        "runtime_source": build["source"], "runtime_signing_sha256": digest(signed / "signing.json"),
        "artifact": image.name, "artifact_sha256": digest(image), "installer_kind": "macos_dmg",
        "signing": verification, "runtime_signing": signing, "installer_app": app_claim,
        "payload": payload,
        "payload_schema": "airk-service-payload/1",
        "payload_inventory_sha256": digest(contents / "payload/payload-inventory.json"),
        "qualification": "signed and notarized installer payload; installed guided setup is a separate acceptance"}
    manifest = publish / "installer.json"
    manifest.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    (publish / "SHA256SUMS").write_text(
        f'{digest(image)}  {image.name}\n{digest(manifest)}  installer.json\n', encoding="utf-8")
    print("Verified native-only standalone installer: " + str(image))
    return receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", required=True, choices=tuple(TARGETS))
    parser.add_argument("--runtime-dir", type=Path, required=True)
    parser.add_argument("--signed-dir", type=Path, required=True)
    parser.add_argument("--identity", required=True)
    parser.add_argument("--team-id", default=TEAM)
    parser.add_argument("--notary-profile", required=True)
    parser.add_argument("--keychain", type=Path, required=True)
    parser.add_argument("--output", type=Path)
    package_installer(parser.parse_args())


if __name__ == "__main__":
    main()
