# SPDX-License-Identifier: Apache-2.0
"""Build the macOS installer executable and run its window-free contract checks."""
import argparse
import importlib.util
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]
BRIDGE = ROOT / "installers/macos/InstallerBridge.swift"
DECISION = ROOT / "installers/macos/InstallerDecision.swift"
APP_SOURCES = (BRIDGE, DECISION, *(ROOT / "installers/macos" / name for name in (
    "InstallerView.swift", "InstallerSnapshots.swift", "main.swift",
)))
TARGETS = {"aarch64-apple-darwin": "arm64", "x86_64-apple-darwin": "x86_64"}


def compile_swift(sources, output, module_cache, architecture, frameworks=(), *, define=None):
    command = ["/usr/bin/xcrun", "swiftc", "-target", f"{architecture}-apple-macosx13.3",
               "-j", "2", "-Osize", "-warnings-as-errors", "-module-cache-path", str(module_cache)]
    if define:
        command += ["-D", define]
    for framework in frameworks:
        command += ["-framework", framework]
    subprocess.run([*command, *map(str, sources), "-o", str(output)],
                   cwd=ROOT, check=True, timeout=180)


def check_decisions(work):
    tests = ROOT / "scripts/tests"
    executable = work / "installer-decisions"
    compile_swift((BRIDGE, DECISION, tests / "mac_installer_decision_checks.swift"),
                  executable, work / "swift-cache", platform.machine())
    subprocess.run([str(executable), str(tests / "mac-installer-reviewed.json")],
                   cwd=ROOT, check=True, timeout=30)


def check_window_text(work):
    tests = ROOT / "scripts/tests"
    executable = work / "installer-window-text"
    compile_swift((BRIDGE, DECISION, ROOT / "installers/macos/InstallerView.swift",
                   ROOT / "installers/macos/InstallerSnapshots.swift", tests / "mac_installer_view_checks.swift"),
                  executable, work / "swift-cache", platform.machine(), ("AppKit",),
                  define="AIRK_INSTALLER_VIEW_TESTS")
    subprocess.run([str(executable), str(tests / "mac-installer-reviewed.json")],
                   cwd=ROOT, check=True, timeout=30)


def check_processes(work, mac):
    tests = ROOT / "scripts/tests"
    executable = work / "installer-processes"
    compile_swift((BRIDGE, DECISION, tests / "mac_installer_process_checks.swift"),
                  executable, work / "swift-cache", platform.machine())
    contents = work / "inert-wrapper"
    contents.mkdir()
    shutil.copyfile(tests / "mac-installer-process-fixture.sh", contents / "Install AIRK.command")
    image = work / "inert-wrapper.dmg"
    mac.create_disk_image(contents, image, "AIRK bridge checks")
    for check in ("temporary-folder", "output-open", "output-clipped", "cancel-before-start",
                  "cancel-running", "timeout", "sleep-assertion", "before-start"):
        mount = work / check
        command = [str(executable), str(mount), check, str(tests / "mac-installer-reviewed.json")]
        if check == "before-start":
            subprocess.run(command, cwd=ROOT, check=True, timeout=10)
            continue
        mount.mkdir()
        try:
            mac.run(["/usr/bin/hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", mount, image])
            subprocess.run(command, cwd=ROOT, check=True, timeout=10)
        finally:
            if mount.is_mount():
                mac.run(["/usr/bin/hdiutil", "detach", mount])


def build_snapshot(executable, work, target):
    compile_swift(APP_SOURCES, executable, work / "swift-cache", TARGETS[target], ("AppKit",),
                  define="AIRK_INSTALLER_SNAPSHOTS")


def build_installer(executable, work, target):
    if sys.platform != "darwin":
        raise ValueError("The installer app requires a Mac build host")
    check_decisions(work)
    compile_swift(APP_SOURCES, executable, work / "swift-cache", TARGETS[target], ("AppKit",))


def check_snapshot_refusal(executable, directory):
    directory.mkdir()
    checked = subprocess.run([str(executable), "--render-states", str(directory)],
                             cwd=ROOT, timeout=10)
    if checked.returncode != 64 or any(directory.iterdir()):
        raise ValueError("The production installer did not refuse the snapshot argument")


def installer_packager():
    spec = importlib.util.spec_from_file_location("installer_package", ROOT / "scripts/package-standalone-macos.py")
    mac = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mac)
    return mac


def check_candidate(publish, work, target):
    if platform.machine() != TARGETS[target]:
        raise ValueError("Run the finished installer check on its native Mac architecture")
    mac = installer_packager()
    native = mac.module("installer_image_inventory", "package-native.py")
    receipt = native.bounded_json(publish / "installer.json", 4 << 20)
    version, identity = receipt["version"], receipt["signing"]["identity"]
    mac.verify_installer_app_receipt(receipt.get("installer_app"), receipt["payload"], identity, version, target)
    name = f"airk-{version}-{target}-installer.dmg"
    image = publish / name
    if (receipt.get("schema") != "airk-standalone-installer/1" or receipt.get("target") != target
            or receipt.get("artifact") != name or image.is_symlink() or mac.digest(image) != receipt.get("artifact_sha256")):
        raise ValueError("Finished installer and receipt differ")
    mac.verify_mounted_payload(image, work / "verify-mount", receipt["payload"], native,
                               version=version, target=target, identity=identity,
                               probe=lambda executable: check_snapshot_refusal(executable, work / "probe"))
    print("Verified finished installer refuses the snapshot option.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=TARGETS, required=True)
    parser.add_argument("--temp-parent", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, help="Verify the finished signed DMG in this publish directory")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="airk-macos-installer-", dir=args.temp_parent) as directory:
        work = Path(directory)
        if args.candidate:
            check_candidate(args.candidate.resolve(strict=True), work, args.target)
        else:
            executable = work / "Install AIRK"
            build_installer(executable, work, args.target)
            check_window_text(work)
            check_processes(work, installer_packager())
            if platform.machine() == TARGETS[args.target]:
                check_snapshot_refusal(executable, work / "probe")


if __name__ == "__main__":
    main()
