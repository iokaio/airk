# SPDX-License-Identifier: Apache-2.0
"""Exercise the package's mounted checks with a published payload and ad hoc app.

Takes a checksum-verified predecessor DMG as read-only input, builds the current
installer app for its architecture, and uses disposable images below --temp-parent.
It neither signs with Developer ID nor calls Apple's notarization service.
"""
import argparse
import importlib.util
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
ARM = "aarch64-apple-darwin"
INTEL = "x86_64-apple-darwin"
TARGETS = (ARM, INTEL)


def modules():
    spec = importlib.util.spec_from_file_location("test_mac_package", ROOT / "scripts/package-standalone-macos.py")
    mac = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mac)
    return mac, mac.module("test_mac_inventory", "package-native.py")


def readonly_predecessor(mac, native, fixture, approved, target, mount, contents):
    if fixture.is_symlink() or not fixture.is_file() or mac.digest(fixture) != approved:
        raise ValueError("Predecessor test image differs from its approved checksum")
    mount.mkdir()
    attached = False
    try:
        mac.run(["/usr/bin/hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", mount, fixture])
        attached = True
        payload = mount / "payload"
        inventory = native.bounded_json(payload / "payload-inventory.json", 2 << 20)
        if inventory.get("schema") != "airk-service-payload/1" or inventory.get("target") != target:
            raise ValueError("Predecessor native payload target differs")
        originals = native.inventory(payload)
        shutil.copytree(payload, contents / "payload", copy_function=shutil.copy2)
        if native.inventory(contents / "payload") != originals:
            raise ValueError("The predecessor payload changed during the fixture copy")
        sums = contents / "payload.sha256"
        shutil.copyfile(mount / sums.name, sums)
        version = inventory["version"]
        wrappers = mac.split_installer_files(version, target, originals["payload-inventory.json"], mac.digest(sums),
                                             originals["AIRK.app/Contents/MacOS/airksvc"], len(originals))
        for name, data in wrappers.items():
            (contents / name).write_bytes(data)
        (contents / "Install AIRK.command").chmod(0o755)
        return version
    finally:
        if attached or mount.is_mount():
            mac.run(["/usr/bin/hdiutil", "detach", mount])


def exercise(mac, native, args, work):
    contents = work / "contents"
    version = readonly_predecessor(mac, native, args.fixture, args.sha256, args.target, work / "predecessor", contents)
    app = mac.stage_installer_app(contents, version, args.target, work / "build")
    mac.run(["/usr/bin/codesign", "--force", "--sign", "-", "--timestamp=none", app])
    mac.run(["/usr/bin/codesign", "--verify", "--strict", app])
    identity = "4d8496dcab73794378194d040d9177fb28a0f982"

    def image(name):
        output = work / (name + ".dmg")
        mac.create_disk_image(contents, output, "AIRK offline check")
        return output

    def check(name, path, files, *, target=args.target, certificate=None, diagnostic=None, probe=None):
        mount = work / name
        try:
            mac.verify_mounted_payload(path, mount, files, native, version=version, target=target,
                                       identity=certificate, probe=probe)
        except (RuntimeError, ValueError) as error:
            if diagnostic is None or diagnostic not in str(error):
                raise
            print(f"{args.target}: {name} refused ({error})")
        else:
            if diagnostic:
                raise ValueError(f"{name} passed unexpectedly")
            print(f"{args.target}: {name} passed")
        if mount.is_mount():
            raise ValueError(f"Image stayed mounted after {name}")

    def check_no_snapshots(executable):
        scratch = work / "snapshots"
        scratch.mkdir()
        result = subprocess.run([str(executable), "--render-states", str(scratch)], timeout=15, check=False)
        if result.returncode != 64 or any(scratch.iterdir()):
            raise ValueError("The mounted app accepted the snapshot argument")
        print(f"{args.target}: mounted app refused the snapshot option (exit 64)")

    positive = image("ordinary")
    files = native.inventory(contents)
    probe = check_no_snapshots if platform.machine() == mac.TARGETS[args.target] else None
    check("mounted-ad-hoc", positive, files, probe=probe)
    check("wrong-architecture", positive, files, target=INTEL if args.target == ARM else ARM,
          diagnostic="architecture differs")
    check("no-ticket", positive, files, certificate=identity, diagnostic="lacks signed or stapled resource")

    builder = mac.module("installer_snapshot_build", "check-macos-installer-app.py")
    binary = app / mac.INSTALLER_EXECUTABLE
    real_binary = work / "production-installer"
    binary.rename(real_binary)
    try:
        builder.build_snapshot(binary, work / "build", args.target)
        check("snapshot-build", image("snapshot-build"), native.inventory(contents),
              diagnostic="contains the snapshot entry point")
    finally:
        real_binary.replace(binary)

    # Compare against a freshly inventoried damaged DMG. The verifier still
    # has to compare the signed bundle resource against the actual shell script.
    binding = app / "Contents/Resources/script.sha256"
    saved = binding.read_bytes()
    binding.write_bytes(b"0" * 64 + b"\n")
    check("changed-script-binding", image("bad-binding"), native.inventory(contents),
          diagnostic="differs from reviewed source or script")
    binding.write_bytes(saved)

    # A file called CodeResources is insufficient evidence of any signature.
    # Removing the executable's signature makes this fail at native codesign
    # verification, before this image could reach stapler or Gatekeeper.
    seal = app / "Contents/_CodeSignature/CodeResources"
    previous_seal = seal.read_bytes()
    mac.run(["/usr/bin/codesign", "--remove-signature", app / mac.INSTALLER_EXECUTABLE])
    seal.parent.mkdir(exist_ok=True)
    seal.write_bytes(previous_seal)
    (app / "Contents/CodeResources").write_bytes(b"offline invalid ticket fixture")
    check("unsigned-executable", image("unsigned"), native.inventory(contents), certificate=identity,
          diagnostic="codesign failed")

    app.rename(work / app.name)
    check("missing-app", image("script-only"), files, diagnostic="mounted disk image roster")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=TARGETS, required=True)
    parser.add_argument("--fixture", type=Path, required=True)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--temp-parent", type=Path, required=True)
    args = parser.parse_args()
    mac, native = modules()
    with tempfile.TemporaryDirectory(prefix="airk-macos-image-check-", dir=args.temp_parent) as directory:
        exercise(mac, native, args, Path(directory))


if __name__ == "__main__":
    main()
