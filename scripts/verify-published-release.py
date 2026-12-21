# SPDX-License-Identifier: Apache-2.0
"""Verify downloaded AIRK release assets against their published records.

Read-only consumer check for one platform: SHA256SUMS, release.json, the native pair, the
standalone installer, the VS Code package that contains that installer, and the portable ZIP that
contains that VS Code package. It never executes downloaded files. Optional Authenticode
inspection reads signatures only. The chain ends at GitHub's release record
and its producer workflow run; it does not prove bit-for-bit reproducibility.

Download first, into an empty directory, for example:
  gh release download v1.10.0 --dir DIR --pattern SHA256SUMS --pattern release.json \\
     --pattern 'airk-1.10.0-win32-x64.vsix*' --pattern 'airk-1.10.0-x86_64-pc-windows-msvc*'
The installer is checked against its manifest, the pair and (Linux) every archive member.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import importlib.util
import sys
import tarfile
import tempfile
import zipfile

PLATFORMS = {"win32-x64": "x86_64-pc-windows-msvc", "linux-x64": "x86_64-unknown-linux-gnu",
             "darwin-x64": "x86_64-apple-darwin", "darwin-arm64": "aarch64-apple-darwin"}
# The owner of the package roster and receipt validators, beside this file.
_SPEC = importlib.util.spec_from_file_location("published_split_receipts", Path(__file__).with_name("split_receipts.py"))
receipts = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(receipts)
_SPEC = importlib.util.spec_from_file_location("published_publication_contract", Path(__file__).with_name("publication-contract.py"))
publication = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(publication)
_SPEC = importlib.util.spec_from_file_location("published_inno_setup", Path(__file__).with_name("inno_setup.py"))
inno = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(inno)
_SPEC = importlib.util.spec_from_file_location("published_vsix_package", Path(__file__).with_name("package-vsix.py"))
vsix_packages = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(vsix_packages)
standalone = publication.standalone
INSTALLERS = {"win32-x64": "exe", "linux-x64": "tar.gz", "darwin-x64": "dmg", "darwin-arm64": "dmg"}
# Split plan §9.5: where each tested image is placed inside the installer's payload/ folder.


def linux_layout():
    spec = importlib.util.spec_from_file_location("published_linux", Path(__file__).with_name("package-standalone-linux.py"))
    owner = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(owner)
    return owner


SERVICE_PATHS = {"win32-x64": {"airksvc.exe": "payload/service/airksvc.exe", "airk.exe": "payload/bin/airk.exe"},
                 "linux-x64": {"airksvc": "payload/service/airksvc", "airk": "payload/bin/airk"},
                 "darwin-x64": {name: "payload/" + name for name in receipts.IMAGES["macos"].values()},
                 "darwin-arm64": {name: "payload/" + name for name in receipts.IMAGES["macos"].values()}}


def sha256_file(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


class Checks:
    def __init__(self):
        self.passed, self.failed = [], []

    def expect(self, condition, message):
        (self.passed if condition else self.failed).append(message)
        return condition


def read_sums(directory):
    sums = {}
    for line in (directory / "SHA256SUMS").read_text(encoding="utf-8").splitlines():
        if line.strip():
            digest, name = line.split(maxsplit=1)
            sums[name.strip().lstrip("*")] = digest
    return sums


def authenticode_status(path):
    """Reads the embedded signature; the file is never executed."""
    # Windows PowerShell started from PowerShell 7 must not inherit its module path.
    environment = {key: value for key, value in os.environ.items() if key.upper() != "PSMODULEPATH"}
    powershell = Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32" / "WindowsPowerShell" / "v1.0" / "powershell.exe"
    output = subprocess.run([str(powershell), "-NoProfile", "-NonInteractive", "-Command",
                             f"$s=Get-AuthenticodeSignature -LiteralPath '{path}'; "
                             "[pscustomobject]@{status=[string]$s.Status;subject=$s.SignerCertificate.Subject} | ConvertTo-Json -Compress"],
                            capture_output=True, text=True, check=False, env=environment)
    return json.loads(output.stdout or "{}") or {"error": output.stderr.strip()[:500]}


def accepted(validator, document):
    try:
        validator(document)
    except ValueError:
        return False
    return True


def verify_packages(directory, version, platform, commit, authenticode):
    """This platform's pair ZIP and its three packages."""
    checks = Checks()
    target = PLATFORMS[platform]
    vsix = directory / f"airk-{version}-{platform}.vsix"
    vsix_manifest_path = directory / f"airk-{version}-{platform}.vsix-manifest.json"
    native = directory / f"airk-{version}-{target}.zip"
    native_manifest_path = directory / f"airk-{version}-{target}.native-manifest.json"
    installer = directory / f"airk-{version}-{target}-installer.{INSTALLERS[platform]}"
    installer_manifest_path = directory / f"airk-{version}-{target}-installer.manifest.json"
    sums = read_sums(directory)
    release = json.loads((directory / "release.json").read_text(encoding="utf-8"))
    checks.expect(sha256_file(directory / "release.json") == sums.get("release.json"), "release.json matches SHA256SUMS")
    checks.expect(accepted(publication.validate_release, release) and release.get("package_version") == version,
                  "release.json names the requested version and its complete package set")
    if commit:
        checks.expect(release.get("commit") == commit, "release commit matches the expected source commit")
    assets = release.get("assets", {})
    paths = [vsix, vsix_manifest_path, native, native_manifest_path, installer, installer_manifest_path,
             directory / standalone.portable_artifact(version, target),
             directory / standalone.portable_manifest(version, target)]
    for path in paths:
        actual = sha256_file(path)
        checks.expect(actual == sums.get(path.name), f"{path.name} matches SHA256SUMS")
        checks.expect(actual == assets.get(path.name), f"{path.name} matches release.json")
    vsix_manifest = json.loads(vsix_manifest_path.read_text(encoding="utf-8"))
    native_manifest = json.loads(native_manifest_path.read_text(encoding="utf-8"))
    manifest = json.loads(installer_manifest_path.read_text(encoding="utf-8"))
    for record, label in ((vsix_manifest, "VSIX manifest"), (native_manifest, "native manifest")):
        checks.expect(record.get("commit") == release.get("commit") and record.get("tree") == release.get("tree"),
                      f"{label} commit and tree match release.json")
    checks.expect(accepted(receipts.validate_native_candidate, native_manifest), "native manifest is a service pair receipt")
    checks.expect(native_manifest.get("target") == target and native_manifest.get("dirty_checkout") is False,
                  "native pair was built for this platform from a clean checkout")
    checks.expect(native_manifest.get("archive_sha256") == sha256_file(native), "native manifest binds the pair ZIP bytes")
    try:
        vsix_packages.verify(vsix, vsix_manifest, target=target, commit=release.get("commit"), version=version,
                             channel=release.get("channel"), installer=manifest, installer_path=installer)
        package_failure = None
    except (ValueError, KeyError, OSError, zipfile.BadZipFile) as error:
        package_failure = str(error)
    checks.expect(package_failure is None, "the VS Code package holds its listed files and exactly the standalone installer"
                  + (f" ({package_failure})" if package_failure else ""))
    images = receipts.IMAGES["windows" if platform.startswith("win32") else "macos" if platform.startswith("darwin") else "linux"]
    signatures = {}
    with zipfile.ZipFile(native) as archive:
        inventory_bytes = archive.read("airk-install.json")
        checks.expect(hashlib.sha256(inventory_bytes).hexdigest() == native_manifest.get("install_manifest_sha256"),
                      "pair install inventory matches the native manifest")
        inventory = json.loads(inventory_bytes).get("files", {})
        names = {name for name in archive.namelist() if not name.endswith("/")}
        mismatched = []
        for name, expected_digest in inventory.items():
            if name not in names or archive.getinfo(name).file_size > (1 << 32):
                mismatched.append(name)
                continue
            with archive.open(name) as member:
                if hashlib.file_digest(member, "sha256").hexdigest() != expected_digest:
                    mismatched.append(name)
        build = json.loads(archive.read("airk-build.json"))
        checks.expect(accepted(receipts.validate_build_receipt, build)
                      and build.get("source") == native_manifest.get("source"),
                      "the build receipt follows the model-free schema and binds the native source")
        checks.expect(not mismatched and names == set(inventory) | {"airk-install.json"},
                      f"all {len(inventory)} pair files match their install inventory, with nothing else")
        checks.expect((inventory.get(images["airk"]), inventory.get(images["airkctl"]))
                      == (native_manifest.get("airk_sha256"), native_manifest.get("airkctl_sha256")),
                      "both images (airksvc and airk) match the native manifest")
        if authenticode and platform.startswith("win32"):
            # Extract beside the downloads; some hosts isolate the process temporary directory.
            with tempfile.TemporaryDirectory(dir=directory) as scratch:
                for name in images.values():
                    path = Path(scratch) / name
                    path.write_bytes(archive.read(name))
                    signatures[name] = authenticode_status(path)
                    checks.expect(signatures[name].get("status") == "Valid", f"{name} has a valid Authenticode signature")
    installer_sha256 = sha256_file(installer)
    roster = manifest.get("payload", {})
    checks.expect(manifest.get("artifact") == installer.name and manifest.get("artifact_sha256") == installer_sha256,
                  "installer manifest binds the installer bytes")
    checks.expect(manifest.get("version") == version and manifest.get("target") == target
                  and manifest.get("commit") == release.get("commit"),
                  "installer manifest names this version, platform and commit")
    checks.expect(manifest.get("runtime_install_sha256") == native_manifest.get("install_manifest_sha256")
                  and manifest.get("runtime_source") == native_manifest.get("source"),
                  "installer was packaged from this release's service pair")
    checks.expect(manifest.get("payload_schema") == "airk-service-payload/1"
                  and manifest.get("payload_inventory_sha256") == roster.get("payload/payload-inventory.json"),
                  "installer pins its service payload inventory")
    checks.expect(all(name in inventory and placed in roster and roster[placed] == inventory[name]
                      for name, placed in SERVICE_PATHS[platform].items()),
                  "installer places both tested images")
    if platform.startswith("linux"):
        checks.expect(manifest.get("signing") == {"platform": "Linux", "trust": "unsigned"},
                      "Linux installer is labeled unsigned")
        try:
            # The packager's own check: one plain file for each listed name, with its mode and digest.
            linux_layout().verify_installer(installer, roster, installer.name.removesuffix(".tar.gz"))
            archived = True
        except (ValueError, OSError, tarfile.TarError):
            archived = False
        checks.expect(archived, f"all {len(roster)} installer archive files match the installer manifest")
    elif platform.startswith("win32"):
        try:
            inno.verify_receipt(manifest.get("compiler"), version)
            compiler_valid = True
        except ValueError:
            compiler_valid = False
        checks.expect(compiler_valid, "the Windows installer binds its required Inno Setup compiler evidence")
        if authenticode:
            signatures[installer.name] = authenticode_status(installer)
            checks.expect(signatures[installer.name].get("status") == "Valid", "the installer has a valid Authenticode signature")
    portable_sha256 = None
    spec = importlib.util.spec_from_file_location("published_portable", Path(__file__).with_name("package-portable.py"))
    portable_owner = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(portable_owner)
    try:
        _, portable = portable_owner.verify(directory, native_manifest, sha256_file(native_manifest_path),
                                            published=True, channel=release.get("channel"), vsix_sha256=sha256_file(vsix))
        portable_sha256 = sha256_file(portable)
    except (ValueError, KeyError, OSError, zipfile.BadZipFile):
        pass
    checks.expect(portable_sha256 is not None, "portable ZIP matches the published native pair and VS Code package")
    not_verified = ["bit-for-bit reproduction of the binaries from source",
                    f"authenticity of producer run {release.get('run_id')}: confirm it with `gh run view {release.get('run_id')} --repo iokaio/airk`",
                    "AIRK installation, upgrade and removal on this platform",
                    "running the portable ZIP on this platform"]
    if not platform.startswith("linux"):
        not_verified.append("files inside the Windows/macOS installer beyond its signed manifest (open it on that OS)")
    return {"version": version, "platform": platform, "commit": release.get("commit"), "tree": release.get("tree"),
            "producer_run": release.get("run_id"), "channel": release.get("channel"),
            "vsix_sha256": sha256_file(vsix), "native_sha256": sha256_file(native), "installer_sha256": installer_sha256, "portable_sha256": portable_sha256,
            "signed_distribution": native_manifest.get("signed_distribution"), "authenticode": signatures,
            "qualification": {"native": native_manifest.get("qualification"), "vsix": vsix_manifest.get("qualification")},
            "passed": checks.passed, "failed": checks.failed, "not_verified": not_verified}


def verify(directory, version, platform, commit=None, authenticode=False):
    directory = Path(directory)
    if not standalone.required(version, "stable"):
        raise ValueError("Release verification requires a release with the current package set")
    return verify_packages(directory, version, platform, commit, authenticode)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--platform", choices=sorted(PLATFORMS), required=True)
    parser.add_argument("--commit", help="expected source commit, for example from `git rev-parse v<version>^{commit}`")
    parser.add_argument("--authenticode", action="store_true", help="also read Windows Authenticode signatures")
    args = parser.parse_args(argv)
    result = verify(args.directory, args.version, args.platform, args.commit, args.authenticode)
    print(json.dumps(result, indent=2))
    return 1 if result["failed"] else 0


if __name__ == "__main__":
    sys.exit(main())
