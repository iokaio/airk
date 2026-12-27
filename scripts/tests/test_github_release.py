# SPDX-License-Identifier: Apache-2.0
import importlib.util
import atexit
import copy
import hashlib
import io
import json
import os
import shutil
from pathlib import Path
import subprocess
import tempfile
import tarfile
import unittest
from unittest.mock import patch
import zipfile

spec = importlib.util.spec_from_file_location("github_release", Path(__file__).parents[1] / "github-release.py")
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)
COMMIT = "a" * 40
VERSION = "1.9.201"
TAG = "v1.9.201"


def write_receipt(directory, receipt):
    path = directory / "manifest.json"
    path.write_text(json.dumps(receipt), encoding="utf-8")
    (directory / "SHA256SUMS").write_text(
        f'{release.digest(directory / receipt["archive"])}  {receipt["archive"]}\n'
        f'{release.digest(path)}  manifest.json\n', encoding="utf-8")


def pair_files(target, signed, version):
    """Fictional bytes in the real service layout; no native trust is asserted."""
    operating_system = "windows" if "windows" in target else "macos" if "apple" in target else "linux"
    builder = release.native.runtime_builder()
    executables = builder.runtime_executables(operating_system, version)
    files = {name: ("signed " if signed else "tested ").encode() + name.encode() for name in executables}
    for name in builder.signing_names(operating_system, version):
        files.setdefault(name, ("signed " if signed else "tested ").encode() + name.encode())
    for name in ("LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md", "notices/bom.cdx.json"):
        files[name] = b"fictional legal metadata"
    files["notices/inventory.json"] = b"[]"
    if operating_system == "macos":
        files.update(builder.macos_bundle_files(version))
        files["AIRK.app/Contents/_CodeSignature/CodeResources"] = b"signed seal" if signed else b"ad-hoc seal"
        if signed:
            files["AIRK.app/Contents/CodeResources"] = b"fictional stapled ticket"
    return files, executables


def seal_pair_files(files):
    pair = json.loads(files["airk-runtime.json"])
    install = {key: pair[key] for key in ("schema", "version", "os", "arch")}
    install["schema"] = 2
    install["files"] = {name: release.hashlib.sha256(data).hexdigest()
                        for name, data in files.items() if name != "airk-install.json"}
    files["airk-install.json"] = json.dumps(install).encode()


def save_pair_candidate(directory, files, receipt, executables):
    directory.mkdir(parents=True, exist_ok=True)
    archive = directory / receipt["archive"]
    with zipfile.ZipFile(archive, "w") as zipped:
        for name, data in files.items():
            info = zipfile.ZipInfo(name)
            info.external_attr = (0o100755 if name in executables or name.endswith("/airk-launcher-image") else 0o100644) << 16
            zipped.writestr(info, data)
    receipt.update(archive_sha256=release.digest(archive),
                   payload={name: release.hashlib.sha256(data).hexdigest() for name, data in files.items()},
                   install_manifest_sha256=release.hashlib.sha256(files["airk-install.json"]).hexdigest())
    write_receipt(directory, receipt)


SPLIT_LAYOUT_IMAGES = {"x86_64-pc-windows-msvc": {"airksvc.exe": "service/airksvc.exe", "airk.exe": "bin/airk.exe"},
                       "x86_64-unknown-linux-gnu": {"airksvc": "service/airksvc", "airk": "bin/airk"}}
SPLIT_EXECUTABLES = {"windows": {"airkctl": "bin/airk.exe", "airk": "service/airksvc.exe"},
                     "linux": {"airk": "service/airksvc", "airkctl": "bin/airk"},
                     "macos": {"airk": "AIRK.app/Contents/MacOS/airksvc", "airkctl": "AIRK.app/Contents/MacOS/airk"}}
SPLIT_SIGNING_CLAIMS = {"windows": {"platform": "windows", "publisher": "CN=Ioka LLC, O=Ioka LLC, L=Mapleton, S=Utah, C=US",
                                    "identity_eku": "1.3.6.1.4.1.311.97.88309284.513035131.587831003.613935669"},
                        "linux": {"platform": "linux", "signed": False, "integrity": "record-sha256"},
                        "macos": {"platform": "macos", "team_id": "5PX7D99PXA"}}


def split_installer_payload(files, target, version, artifact, admin=None, layout_change=None):
    """Fictional split installer contents: payload/ (the §9.5 layout and its inventory) plus wrappers."""
    os_name = "windows" if "windows" in target else "macos" if "apple" in target else "linux"
    images = SPLIT_LAYOUT_IMAGES.get(target, {})
    layout = {}
    for name, data in files.items():
        layout[images.get(name, "notices/" + name if name in ("LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md") else name)] = data
    if os_name == "windows":
        layout["notices/inno-setup/LICENSE.txt"] = b"Fictional compiler license"
    sha = lambda data: release.hashlib.sha256(data).hexdigest()
    inventory = {"schema": "airk-service-payload/1", "version": version, "channel": "stable", "target": target,
                 "executables": SPLIT_EXECUTABLES[os_name],
                 "files": {name: {"sha256": sha(data), "bytes": len(data)} for name, data in sorted(layout.items())},
                 "admin_assets": admin or {"inventory_sha256": "3" * 64, "bundle_sha256": "4" * 64},
                 "signing": SPLIT_SIGNING_CLAIMS[os_name]}
    if layout_change:
        layout.update(layout_change)
    layout["payload-inventory.json"] = (json.dumps(inventory, indent=1) + "\n").encode()
    payload = {"payload/" + name: data for name, data in layout.items()}
    if os_name == "windows":
        return payload
    sums = "".join(f"{sha(payload[path])}  {path}\n" for path in sorted(payload)).encode()
    payload["payload.sha256"] = sums
    if os_name == "macos":
        mac = release.module("test_split_installer_mac", "package-standalone-macos.py")
        payload.update(mac.split_installer_files(version, target, sha(layout["payload-inventory.json"]), sha(sums),
                                                 sha(layout["AIRK.app/Contents/MacOS/airksvc"]), len(layout)))
    else:
        linux = release.module("test_split_installer_linux", "package-standalone-linux.py")
        values = {"VERSION": version, "ARCHIVE_NAME": artifact, "DIRECTORY_NAME": artifact.removesuffix(".tar.gz"),
                  "PAYLOAD_FILE_COUNT": len(layout), "PAYLOAD_SUMS_SHA256": sha(sums),
                  "INVENTORY_SHA256": sha(layout["payload-inventory.json"]), "AIRK_SHA256": sha(layout["service/airksvc"])}
        payload.update(linux.wrapper_files(values))
    return payload


def use_own_screenshots(case, *tools):
    """The images of a release are captured shortly before it, so a test brings its own."""
    folder = tempfile.TemporaryDirectory()
    case.addCleanup(folder.cleanup)
    source = write_screenshots(Path(folder.name))
    for tool in tools:
        replaced = patch.object(tool, "SCREENSHOT_SOURCE", source)
        replaced.start()
        case.addCleanup(replaced.stop)


class MainReleaseFixture(unittest.TestCase):
    def setUp(self):
        # These retained fixtures describe main producers. A manual campaign CI
        # runner must not silently change the context of historical assertions.
        environment = patch.dict(os.environ, {"GITHUB_REF": "refs/heads/main"})
        environment.start()
        self.addCleanup(environment.stop)
        use_own_screenshots(self, release)


class ServicePairReleaseContracts(MainReleaseFixture):
    def standalone_fixture(self, directory, target, version=None, make_pair=None, split_options=None,
                           omit_installer_app=False):
        version = version or SPLIT
        files, runtime, _ = (make_pair or split_fixture)(directory / "native", target, target in release.SIGNED_TARGETS, version)
        output = directory / "installer"
        output.mkdir()
        artifact = release.standalone.artifact(version, target)
        payload = split_installer_payload(files, target, version, artifact, **(split_options or {}))
        if "apple" in target and version == "1.10.4" and not omit_installer_app:
            mac = release.module("test_standalone_mac", "package-standalone-macos.py")
            script_hash = release.hashlib.sha256(payload["Install AIRK.command"]).hexdigest()
            payload.update({f"Install AIRK.app/{path}": data
                            for path, data in mac.installer_app_resources(version, script_hash).items()})
            payload.update({
                "Install AIRK.app/Contents/MacOS/Install AIRK": b"fictional executable",
                "Install AIRK.app/Contents/_CodeSignature/CodeResources": b"fictional seal",
                "Install AIRK.app/Contents/CodeResources": b"fictional app ticket",
            })
        if "linux" in target:
            with tarfile.open(output / artifact, "w:gz", format=tarfile.GNU_FORMAT) as archive:
                for name, encoded in payload.items():
                    info = tarfile.TarInfo(artifact.removesuffix(".tar.gz") + "/" + name)
                    info.size = len(encoded)
                    info.mode = 0o755 if name in ("install.sh", "payload/service/airksvc", "payload/bin/airk") else 0o644
                    archive.addfile(info, io.BytesIO(encoded))
        else:
            (output / artifact).write_bytes(b"Fictional OS installer; these tests assert no actual platform trust")
        receipt = {"schema": "airk-standalone-installer/1", "version": version, "target": target,
            "commit": COMMIT, "cargo_lock_sha256": runtime["cargo_lock_sha256"],
            "runtime_install_sha256": runtime["install_manifest_sha256"], "runtime_source": runtime["source"],
            "artifact": artifact, "artifact_sha256": release.digest(output / artifact),
            "installer_kind": release.standalone.TARGETS[target][2],
            "payload": {name: release.hashlib.sha256(data).hexdigest() for name, data in payload.items()}}
        if "windows" in target:
            verification = {"trust": "authenticode_valid", "timestamp_present": True, "signer_thumbprint": "c" * 40}
            receipt.update(signing={"platform": "Windows", "identity": "c" * 40, "azure": release.signer.AZURE_SIGNING,
                "binary_sha256": receipt["artifact_sha256"], "verification": verification},
                uninstaller={"identity": "c" * 40, "azure": release.signer.AZURE_SIGNING,
                    "unsigned_sha256": "1" * 64, "binary_sha256": "2" * 64, "verification": dict(verification)},
                compiler=dict(REVIEWED_COMPILER),
                installer_source_sha256=release.digest(release.ROOT / "installers/windows/airk-service.iss"))
        elif "apple" in target:
            receipt.update(runtime_signing=runtime["signing"], runtime_signing_sha256="1" * 64,
                signing={"platform": "Darwin", "identity": "c" * 40, "team_id": "5PX7D99PXA",
                    "certificate_sha256": "4260bd90b8623e45da6d67144a2bff4fd8fa0a8186c7281c0125e39877c3f5c1",
                    "trust": "apple_developer_id", "timestamp_present": True,
                    "notarization": {"id": "fictional-notary-job", "status": "Accepted", "stapled": True, "scope": artifact}})
            if "Install AIRK.app/Contents/CodeResources" in payload:
                architecture = "arm64" if target.startswith("aarch64") else "x86_64"
                receipt["installer_app"] = dict(receipt["signing"], hardened_runtime=True, mounted_verified=True,
                    architecture=architecture, notarization={"id": "fictional-app-job", "status": "Accepted",
                                                             "stapled": True, "scope": "Install AIRK.app"})
        else:
            receipt["signing"] = {"platform": "Linux", "trust": "unsigned"}
            receipt["native_archive_sha256"] = runtime["archive_sha256"]
        receipt.update(payload_schema="airk-service-payload/1",
                       payload_inventory_sha256=receipt["payload"]["payload/payload-inventory.json"])
        self.write_installer(output, receipt)
        return output, runtime, receipt

    def write_installer(self, output, receipt):
        (output / "installer.json").write_text(json.dumps(receipt))
        (output / "SHA256SUMS").write_text(
            f'{release.digest(output / receipt["artifact"])}  {receipt["artifact"]}\n'
            f'{release.digest(output / "installer.json")}  installer.json\n')

    def test_standalone_installers_bind_actual_artifact_and_matching_verified_native_candidate(self):
        for target in release.native.TARGETS:
            with self.subTest(target=target), tempfile.TemporaryDirectory() as temporary:
                output, native, receipt = self.standalone_fixture(Path(temporary), target)
                self.assertEqual(release.verify_installer(output, target, COMMIT, SPLIT, native)[0], receipt)
                for field, changed in (("commit", "b" * 40), ("runtime_install_sha256", "0" * 64),
                                       ("runtime_source", {"sha256": "0" * 64, "files": 4}),
                                       ("artifact_sha256", "0" * 64), ("target", "other")):
                    wrong = copy.deepcopy(receipt)
                    wrong[field] = changed
                    self.write_installer(output, wrong)
                    with self.subTest(field=field), self.assertRaisesRegex(ValueError, "identity differs"):
                        release.verify_installer(output, target, COMMIT, SPLIT, native)
                wrong = copy.deepcopy(receipt)
                wrong["payload"]["runtime/airk-install.json"] = "0" * 64
                self.write_installer(output, wrong)
                with self.assertRaisesRegex(ValueError, "payload|provenance"):
                    release.verify_installer(output, target, COMMIT, SPLIT, native)
                wrong = copy.deepcopy(receipt)
                executable = ("AIRK.app/Contents/MacOS/airksvc" if "apple" in target else
                              "service/airksvc.exe" if "windows" in target else "service/airksvc")
                wrong["payload"]["payload/" + executable] = "0" * 64
                self.assertEqual(wrong["payload_inventory_sha256"], receipt["payload_inventory_sha256"])
                self.write_installer(output, wrong)
                with self.assertRaisesRegex(ValueError, "different native runtime"):
                    release.verify_installer(output, target, COMMIT, SPLIT, native)

    def test_1104_release_rejects_a_disk_image_without_the_installer_app(self):
        target, version = "aarch64-apple-darwin", "1.10.4"
        with tempfile.TemporaryDirectory() as directory:
            output, native, _ = self.standalone_fixture(Path(directory), target, version, omit_installer_app=True)
            with self.assertRaisesRegex(ValueError, "installer app roster"):
                release.verify_installer(output, target, COMMIT, version, native)

    def test_1104_release_requires_mounted_notarized_app_evidence_for_both_macos_targets(self):
        for target in ("aarch64-apple-darwin", "x86_64-apple-darwin"):
            with self.subTest(target=target), tempfile.TemporaryDirectory() as directory:
                version = "1.10.4"
                output, native, receipt = self.standalone_fixture(Path(directory), target, version)
                self.assertEqual(release.verify_installer(output, target, COMMIT, version, native)[0], receipt)
                for field, replacement, reason in (
                        ("mounted_verified", False, "mounted assessment"),
                        ("architecture", "wrong", "mounted assessment"),
                        ("hardened_runtime", False, "mounted assessment"),
                        ("notarization", {"status": "Accepted", "id": "fixture", "stapled": False,
                                          "scope": "Install AIRK.app"}, "notarization")):
                    wrong = copy.deepcopy(receipt)
                    wrong["installer_app"][field] = replacement
                    self.write_installer(output, wrong)
                    with self.subTest(field=field), self.assertRaisesRegex(ValueError, reason):
                        release.verify_installer(output, target, COMMIT, version, native)
                wrong = copy.deepcopy(receipt)
                wrong["installer_app"]["notarization"]["id"] = wrong["signing"]["notarization"]["id"]
                self.write_installer(output, wrong)
                with self.assertRaisesRegex(ValueError, "distinct notarization"):
                    release.verify_installer(output, target, COMMIT, version, native)
                for path, replacement, reason in (
                        ("Contents/Resources/script.sha256", "0" * 64, "resource provenance"),
                        ("Contents/CodeResources", None, "installer app roster")):
                    wrong = copy.deepcopy(receipt)
                    path = f"Install AIRK.app/{path}"
                    if replacement is None:
                        del wrong["payload"][path]
                    else:
                        wrong["payload"][path] = replacement
                    self.write_installer(output, wrong)
                    with self.assertRaisesRegex(ValueError, reason):
                        release.verify_installer(output, target, COMMIT, version, native)

    def test_current_windows_installer_assembly_requires_pinned_compiler_receipt(self):
        target = "x86_64-pc-windows-msvc"
        version = SPLIT
        with tempfile.TemporaryDirectory() as directory:
            output, native, receipt = self.standalone_fixture(Path(directory), target, version, split_fixture)
            receipt["compiler"] = {"version": "6.7.1.0", "sha256": "3" * 64}
            self.write_installer(output, receipt)
            with self.assertRaisesRegex(ValueError, "reviewed Inno Setup"):
                release.verify_installer(output, target, COMMIT, version, native)
            receipt["compiler"] = dict(REVIEWED_COMPILER)
            self.write_installer(output, receipt)
            self.assertEqual(release.verify_installer(output, target, COMMIT, version, native)[0], receipt)
            receipt["compiler"]["roster_sha256"] = "a" * 64
            self.write_installer(output, receipt)
            with self.assertRaisesRegex(ValueError, "reviewed Inno Setup"):
                release.verify_installer(output, target, COMMIT, version, native)

    def test_installer_signing_evidence_is_platform_specific_and_cannot_be_relabelled(self):
        for target in release.native.TARGETS:
            with self.subTest(target=target), tempfile.TemporaryDirectory() as temporary:
                output, native, receipt = self.standalone_fixture(Path(temporary), target)
                wrong = copy.deepcopy(receipt)
                if "windows" in target:
                    wrong["uninstaller"]["verification"]["timestamp_present"] = False
                elif "apple" in target:
                    wrong["signing"]["notarization"]["stapled"] = False
                else:
                    wrong["signing"]["trust"] = "os_signed"
                self.write_installer(output, wrong)
                with self.assertRaisesRegex(ValueError, "Authenticode|notarization|unsigned"):
                    release.verify_installer(output, target, COMMIT, SPLIT, native)

    def test_both_channels_need_the_complete_package_set_from_the_first_trim_build(self):
        for channel in ("stable", "preview"):
            for version in ("1.4.4", "1.8.24", "1.9.0", "1.9.200"):
                self.assertFalse(release.standalone.required(version, channel), version)
                with self.assertRaisesRegex(ValueError, "package_version"):
                    release.publication.release_assets(version, channel)
            for version in ("1.9.201", "1.10.0", "2.0.0"):
                self.assertTrue(release.standalone.required(version, channel), version)
        for version, channel in (("v1.10.0", "stable"), ("1.10", "stable"), ("1.10.0", "nightly")):
            with self.subTest(version=version, channel=channel), self.assertRaises(ValueError):
                release.standalone.required(version, channel)

    def test_installer_bootstrap_hashes_must_match_reviewed_source_even_with_resealed_metadata(self):
        for target in release.native.TARGETS:
            with self.subTest(target=target), tempfile.TemporaryDirectory() as temporary:
                output, native, receipt = self.standalone_fixture(Path(temporary), target)
                if "windows" in target:
                    receipt["installer_source_sha256"] = "0" * 64
                elif "apple" in target:
                    receipt["payload"]["Install AIRK.command"] = "0" * 64
                else:
                    receipt["payload"]["install.sh"] = "0" * 64
                self.write_installer(output, receipt)
                with self.assertRaisesRegex(ValueError, "provenance differs|bootstrap differs"):
                    release.verify_installer(output, target, COMMIT, SPLIT, native)

    def test_pre_split_standalone_installer_is_refused_before_reading_any_payload(self):
        for target in release.native.TARGETS:
            with self.subTest(target=target), tempfile.TemporaryDirectory() as temporary:
                with self.assertRaisesRegex(ValueError, "current AIRK Service candidate"):
                    release.verify_installer(Path(temporary), target, COMMIT, "1.8.14",
                                             {"schema": "airk-native-candidate/2"})

    def test_native_packaging_refuses_a_resealed_scoring_offer(self):
        target = "x86_64-pc-windows-msvc"
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            files, receipt, executables = split_fixture(root / "candidate", target)
            install = json.loads(files["airk-install.json"])
            install["scoring_offer"] = {"profile_count": 1}
            files["airk-install.json"] = json.dumps(install).encode()
            save_pair_candidate(root / "candidate", files, receipt, executables)
            with self.assertRaisesRegex(ValueError, "Runtime install manifest fields differ"):
                release.verify_native(root / "candidate", target, COMMIT, SPLIT, False)

            runtime = root / "runtime"
            for name, content in files.items():
                destination = runtime / name
                destination.parent.mkdir(parents=True, exist_ok=True)
                destination.write_bytes(content)
            with self.assertRaisesRegex(ValueError, "Runtime install manifest fields differ"):
                release.native.validate_runtime(runtime, SPLIT, target, receipt["source"])

    def test_promoted_merge_ref_candidate_verifies_only_with_the_identical_tree(self):
        target = "x86_64-pc-windows-msvc"
        for case in ("same tree", "no tree expected", "other tree", "missing receipt tree"):
            with self.subTest(case=case), tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary) / "candidate"
                files, receipt, executables = split_fixture(directory, target)
                receipt = {**receipt, "commit": "d" * 40}
                if case == "missing receipt tree":
                    receipt.pop("tree")
                save_pair_candidate(directory, files, receipt, executables)
                expected = None if case == "no tree expected" else "b" * 40 if case == "other tree" else "c" * 40
                if case == "same tree":
                    observed, _ = release.verify_native(directory, target, COMMIT, SPLIT, False, tree=expected)
                    self.assertEqual(observed["commit"], "d" * 40)
                else:
                    with self.assertRaisesRegex(ValueError, "provenance"):
                        release.verify_native(directory, target, COMMIT, SPLIT, False, tree=expected)

    def test_mac_pair_rejects_resealed_layout_and_signing_tampering(self):
        for mutation in ("flat_names", "foreign_plist", "missing_helper", "unexpected_path", "missing_ticket",
                         "crossed_notary", "unstapled", "wrong_scope", "component_digest", "flat_component", "install_digest"):
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary) / "candidate"
                target = "aarch64-apple-darwin"
                files, receipt, executables = split_fixture(directory, target, True)
                if mutation == "flat_names":
                    for name in executables:
                        files[Path(name).name] = files.pop(name)
                elif mutation == "foreign_plist":
                    files["AIRK.app/Contents/Info.plist"] = b"resealed foreign app configuration"
                elif mutation == "missing_helper":
                    files.pop(executables[1])
                elif mutation == "unexpected_path":
                    files["AIRK.app/Contents/extra-private.txt"] = b"fictional excluded payload"
                elif mutation == "missing_ticket":
                    files.pop("AIRK.app/Contents/CodeResources")
                elif mutation == "flat_component":
                    receipt["signing"]["components"]["airk"] = receipt["signing"]["components"].pop(executables[0])
                elif mutation == "install_digest":
                    receipt["signing"]["install_manifest_sha256"] = "0" * 64
                else:
                    component = receipt["signing"]["components"][executables[1]]
                    if mutation == "component_digest":
                        component["binary_sha256"] = "0" * 64
                    else:
                        field, value = {"crossed_notary": ("id", "another-app-job"),
                                        "unstapled": ("stapled", False), "wrong_scope": ("scope", "airk-embed")}[mutation]
                        component["notarization"][field] = value
                seal_pair_files(files)
                save_pair_candidate(directory, files, receipt, executables)
                with self.assertRaises(ValueError):
                    release.verify_native(directory, target, COMMIT, SPLIT, True)


SPLIT = VERSION
SPLIT_TREE = "c" * 40
# Reviewed, checked-in release catalog, written out rather than read from the code under test.
SPLIT_TARGETS = ("x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc", "aarch64-apple-darwin", "x86_64-apple-darwin")
SPLIT_SIGNED = {"x86_64-pc-windows-msvc", "aarch64-apple-darwin", "x86_64-apple-darwin"}
PLATFORMS = {"x86_64-unknown-linux-gnu": "linux-x64", "x86_64-pc-windows-msvc": "win32-x64",
             "aarch64-apple-darwin": "darwin-arm64", "x86_64-apple-darwin": "darwin-x64"}
# The twelve packages, their manifests, and each target's developer pair ZIP with its manifest.
SPLIT_ASSETS = {
    *(f"airk-1.9.201-{target}{suffix}" for target in SPLIT_TARGETS
      for suffix in (".zip", ".native-manifest.json", "-installer.manifest.json", "-portable.zip",
                     "-portable.manifest.json")),
    *(f"airk-1.9.201-{platform}.vsix{suffix}" for platform in ("win32-x64", "linux-x64", "darwin-arm64", "darwin-x64")
      for suffix in ("", "-manifest.json")),
    "airk-1.9.201-x86_64-unknown-linux-gnu-installer.tar.gz", "airk-1.9.201-x86_64-pc-windows-msvc-installer.exe",
    "airk-1.9.201-aarch64-apple-darwin-installer.dmg", "airk-1.9.201-x86_64-apple-darwin-installer.dmg"}
SPLIT_ADMIN = {"bundle_sha256": "4" * 64, "inventory_sha256": "3" * 64, "node": "v24.15.0", "npm": "11.6.2",
               "locks": {"packages/admin/package-lock.json": "9" * 64}}
# The reviewed Inno Setup compiler receipt a current Windows installer must carry.
REVIEWED_COMPILER = {
    "schema": "airk-inno-compiler/1",
    "version": "6.7.1",
    "sha256": "eb6f4410c8db367a5f74127e8025ad2ccacc0afabbe783959d237df3050f97fb",
    "asset_sha256": "4d11e8050b6185e0d49bd9e8cc661a7a59f44959a621d31d11033124c4e8a7b0",
    "asset_signature_sha256": "09ea9b9931a562cae199fecd76583cab22d0a50506912d211a5cfb2fe4ebf2c5",
    "roster_sha256": "990eea72a4d84742928c02e59072c4a98f997cea80df14c64a3ea7644cda2ba6",
    "authenticode_thumbprint": "E0AB19C8D38CBF9C44709925122A7A02F8C70CB7",
    "file_version": "0.0.0.0",
    "product_version": "0.0.0.0",
}
universal = release.module("universal_fixtures", "tests/test_package_extension.py")
promotion = release.module("split_promote_vsix", "promote-vsix.py")


def split_files(target, signed=False, version=SPLIT, admin=SPLIT_ADMIN, images=True):
    """Fictional bytes in the split pair layout: schema-4 pair metadata and schema-3 build receipt."""
    files, executables = pair_files(target, signed, version)
    if not images:
        files.pop(executables[1])
    operating_system = "windows" if "windows" in target else "macos" if "apple" in target else "linux"
    pair = {"schema": 4, "version": version, "os": operating_system,
            "arch": "aarch64" if target.startswith("aarch64-") else "x86_64",
            "airk_sha256": release.hashlib.sha256(files[executables[0]]).hexdigest(),
            "airkctl_sha256": release.hashlib.sha256(("signed " if signed else "tested ").encode()
                                                     + executables[1].encode()).hexdigest(),
            "i1_protocol": 1, "i2_contract": 1, "admin_inventory_sha256": admin["inventory_sha256"]}
    build = json.loads((release.ROOT / "fixtures/split/receipts/build_receipt_4.json").read_bytes())["base"]
    build.update(source={"sha256": "d" * 64, "files": 4}, runtime=pair, rustc="rustc fixture\nhost: " + target,
                 admin_assets=admin)
    files["airk-runtime.json"] = json.dumps(pair).encode()
    files["airk-build.json"] = json.dumps(build).encode()
    seal_pair_files(files)
    return files, executables


def split_fixture(directory, target, signed=False, version=SPLIT, admin=SPLIT_ADMIN, images=True):
    files, executables = split_files(target, signed, version, admin, images)
    original, _ = split_files(target, version=version, admin=admin)
    signing = None
    if signed:
        builder = release.native.runtime_builder()
        components = {}
        for name in builder.signing_names("windows" if "windows" in target else "macos", version):
            component = {"schema": "airk-native-signing/1", "target": target, "commit": COMMIT,
                         "cargo_lock_sha256": release.digest(release.ROOT / "Cargo.lock"),
                         "source_sha256": release.hashlib.sha256(original[name]).hexdigest(),
                         "binary_sha256": release.hashlib.sha256(files[name]).hexdigest() if name in files else "0" * 64,
                         "identity": "c" * 40}
            if "windows" in target:
                component.update(platform="Windows", azure=release.signer.AZURE_SIGNING,
                    verification={"trust": "authenticode_valid", "timestamp_present": True, "signer_thumbprint": "c" * 40})
            else:
                component.update(platform="Darwin", team_id="5PX7D99PXA",
                    verification={"trust": "apple_developer_id", "team_id": "5PX7D99PXA",
                                  "timestamp_present": True, "hardened_runtime": True},
                    notarization={"status": "Accepted", "id": "fictional-app-job", "stapled": True, "scope": "AIRK.app"})
            components[name] = component
        signing = {"schema": "airk-service-pair-signing/1", "target": target, "commit": COMMIT,
                   "cargo_lock_sha256": release.digest(release.ROOT / "Cargo.lock"),
                   "source_install_sha256": release.hashlib.sha256(original["airk-install.json"]).hexdigest(),
                   "install_manifest_sha256": release.hashlib.sha256(files["airk-install.json"]).hexdigest(),
                   "components": components}
    pair = json.loads(files["airk-runtime.json"])
    receipt = {"schema": "airk-native-candidate/5", "version": version, "target": target, "commit": COMMIT,
               "tree": SPLIT_TREE, "dirty_checkout": False, "source": {"sha256": "d" * 64, "files": 4},
               "cargo_lock_sha256": release.digest(release.ROOT / "Cargo.lock"),
               "toolchain_file_sha256": release.digest(release.ROOT / "rust-toolchain.toml"),
               "rustc": "rustc fixture\nhost: " + target, "cargo": "cargo fixture",
               "archive": f"airk-{version}-{target}.zip", "airk_sha256": pair["airk_sha256"],
               "airkctl_sha256": pair["airkctl_sha256"],
               "admin_assets": {"inventory_sha256": admin["inventory_sha256"], "bundle_sha256": admin["bundle_sha256"]},
               "i1_protocol": 1, "i2_contract": 1, "signed_distribution": signed,
               "signing": signing, "qualification": "native service pair candidate; installed acceptance and oldest OS not qualified"}
    save_pair_candidate(directory, files, receipt, executables)
    return files, receipt, executables


def split_producer():
    names = sorted({f"airk-native-{target}-{COMMIT}-123-1" for target in SPLIT_TARGETS}
                   | {f"airk-vsix-universal-{COMMIT}-123-1"})
    return dict(schema="airk-ci-producer/1", repository="iokaio/airk", commit=COMMIT, workflow_id=42,
                run_id="123", attempt="1", event="push",
                artifacts={name: dict(id=index + 1, digest="sha256:" + f"{index:x}" * 64) for index, name in enumerate(names)})


# The four product screenshots a 1.9.0 release publishes beside release.json, written out
# rather than read from the publication contract.
SCREENSHOT_NAMES = ("airk-admin-vscode.png", "airk-admin-web.png", "airk-workbench-vscode.png", "airk-workbench-web.png")


def screenshot_png(marker):
    return (b"\x89PNG\r\n\x1a\n" + b"\x00\x00\x00\x0dIHDR"
            + (128).to_bytes(4, "big") * 2 + bytes(9) + marker.encode())


def write_screenshots(directory, names=SCREENSHOT_NAMES):
    directory.mkdir(parents=True, exist_ok=True)
    for name in names:
        (directory / name).write_bytes(screenshot_png(name))
    return directory


# The packagers write only below artifacts/. Building one complete input set takes seconds, so
# every case starts from its own copy of one prepared set per channel.
PREPARED = {}


def workspace():
    base = release.ROOT / "artifacts"
    base.mkdir(exist_ok=True)
    return tempfile.TemporaryDirectory(dir=base, prefix="release-fixture-")


def write_portable(directory, receipt):
    """Seal a changed portable receipt again, as its packager does."""
    manifest = directory / release.standalone.portable_manifest(receipt["version"], receipt["target"])
    manifest.write_text(json.dumps(receipt), encoding="utf-8")
    (directory / "SHA256SUMS").write_text(
        f'{release.digest(directory / receipt["archive"])}  {receipt["archive"]}\n'
        f"{release.digest(manifest)}  {manifest.name}\n", encoding="utf-8")


def reseal(bundle):
    (bundle / "SHA256SUMS").write_text("".join(
        f"{release.digest(path)}  {path.name}\n" for path in sorted(bundle.iterdir()) if path.name != "SHA256SUMS"),
        encoding="utf-8")


class SplitReleaseContracts(MainReleaseFixture):
    standalone_fixture = ServicePairReleaseContracts.standalone_fixture
    write_installer = ServicePairReleaseContracts.write_installer

    def split_inputs(self, root, channel):
        """One release run's inputs, built in package order by the real packagers."""
        if channel not in PREPARED:
            holder = workspace()
            atexit.register(holder.cleanup)
            self.prepare_inputs(Path(holder.name), channel)
            PREPARED[channel] = Path(holder.name) / "in"
        shutil.copytree(PREPARED[channel], root / "in")
        return root / "in", split_producer()

    def prepare_inputs(self, root, channel):
        producer, inputs = split_producer(), root / "in"
        portable = release.module("release_fixture_portable", "package-portable.py")
        tested = inputs / f"airk-vsix-universal-{COMMIT}-123-1"
        listing = "\n".join(f"![Fictional]({url})" for url in release.publication.listing_screen_urls(SPLIT))
        universal.universal_candidate(tested, version=SPLIT, commit=COMMIT, tree=SPLIT_TREE, listing=listing.encode())
        base = promotion.promote_universal(tested, root / "base", COMMIT, SPLIT, channel)
        for target in SPLIT_TARGETS:
            original = root / "originals" / target
            split_fixture(original, target)
            release.write_source_record(inputs / f"airk-source-{target}-{COMMIT}-456", original, producer, target, COMMIT)
            signed = target in SPLIT_SIGNED
            native_dir = inputs / f"{'airk-signed' if signed else 'airk'}-native-{target}-{COMMIT}-456"
            if signed:
                split_fixture(native_dir, target, True)
            else:
                shutil.copytree(original, native_dir)
            fixture = root / "installers" / target
            fixture.mkdir(parents=True)
            built, _, installer = self.standalone_fixture(fixture, target, SPLIT, split_fixture)
            installer_dir = inputs / f"airk-installer-{target}-{COMMIT}-456"
            shutil.copytree(built, installer_dir)
            vsix_dir = inputs / f"airk-vsix-{target}-{COMMIT}-456"
            release.vsix_packages.package(installer_dir, vsix_dir, target=target, commit=COMMIT, version=SPLIT,
                                          channel=channel, tree=SPLIT_TREE, base_receipt=base,
                                          base_archive=root / "base" / base["archive"], installer=installer)
            portable.package(native_dir, root / "portable" / target, channel, vsix_dir=vsix_dir,
                             installer_dir=installer_dir)
            shutil.copytree(root / "portable" / target / "publish", inputs / f"airk-portable-{target}-{COMMIT}-456")

    def assemble(self, inputs, output, channel, producer):
        return release.assemble(inputs, output, COMMIT, SPLIT, "v" + SPLIT, channel, "456", "1", producer,
                                tree=SPLIT_TREE, pinned=True, source_records=True)

    def test_split_pair_verifies_both_images_admin_identity_and_restores_both_for_signing(self):
        for target in SPLIT_TARGETS:
            for signed in ((False, True) if target in SPLIT_SIGNED else (False,)):
                with self.subTest(target=target, signed=signed), tempfile.TemporaryDirectory() as temporary:
                    root = Path(temporary)
                    files, receipt, executables = split_fixture(root / "candidate", target, signed)
                    self.assertEqual(len(executables), 2)
                    observed, _ = release.verify_native(root / "candidate", target, COMMIT, SPLIT, signed)
                    self.assertEqual(observed, receipt)
                    # A split candidate never qualifies a pre-split version, and vice versa.
                    with self.assertRaisesRegex(ValueError, "current service and CLI pair"):
                        release.verify_native(root / "candidate", target, COMMIT, "1.8.23", signed)
                    if signed:
                        continue
                    if target not in SPLIT_SIGNED:
                        continue
                    for name in ("Cargo.lock", "rust-toolchain.toml"):
                        (root / name).write_bytes((release.ROOT / name).read_bytes())
                    with patch.object(release, "ROOT", root):
                        release.stage_signing(root / "candidate", target, COMMIT, SPLIT)
                        with self.assertRaises(FileExistsError):
                            release.stage_signing(root / "candidate", target, COMMIT, SPLIT)
                    output = root / "artifacts/runtime" / target
                    self.assertEqual(release.native.inventory(output), receipt["payload"])
                    for name in executables:
                        self.assertEqual((output / name).read_bytes(), files[name])

    def test_split_pair_refuses_missing_image_admin_drift_and_local_or_platform_receipts(self):
        target = "x86_64-pc-windows-msvc"
        for mutation, reason in (("missing_airkctl", "split receipt contract: inventory_mismatch"),
                                 ("admin_receipt", "admin, interface or image identities"),
                                 ("vsix_target", "provenance or signing state"),
                                 ("local_signing", "split receipt contract"),
                                 ("component_signing", "split receipt contract: schema_mismatch")):
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary) / "candidate"
                signed = mutation in ("local_signing", "component_signing")
                files, receipt, executables = split_fixture(directory, target, signed, images=mutation != "missing_airkctl")
                if mutation == "admin_receipt":
                    receipt["admin_assets"] = {**receipt["admin_assets"], "bundle_sha256": "5" * 64}
                elif mutation == "vsix_target":
                    receipt["vsix_target"] = "win32-x64"
                elif mutation == "local_signing":
                    receipt["signing"] = {**receipt["signing"], "schema": "airk-service-pair-signing-local/1"}
                elif mutation == "component_signing":
                    receipt["signing"] = next(iter(receipt["signing"]["components"].values()))
                write_receipt(directory, receipt)
                with self.assertRaisesRegex(ValueError, reason):
                    release.verify_native(directory, target, COMMIT, SPLIT, signed)

    def test_each_channel_assembles_the_twelve_packages_and_their_manifests(self):
        for channel in ("preview", "stable"):
            with self.subTest(channel=channel), workspace() as temporary:
                root = Path(temporary)
                inputs, producer = self.split_inputs(root, channel)
                with patch.object(release.producers, "verify_record") as remote:
                    record = self.assemble(inputs, root / "out", channel, producer)
                    remote.assert_not_called()
                self.assertEqual(set(record["assets"]), SPLIT_ASSETS)
                self.assertEqual(record["producer"], producer)
                self.assertEqual(release.verify_bundle(root / "out", COMMIT, SPLIT, TAG, "456", "1"), record)
                notes = (root / "out/release-notes.md").read_text(encoding="utf-8")
                for text in ("`airksvc`", "airk-1.9.201-<platform>.vsix", "airk-1.9.201-<target>-installer",
                             "airk-1.9.201-<target>-portable.zip", "use either first"):
                    self.assertIn(text, notes)
                files = {}
                for target in SPLIT_TARGETS:
                    out = root / "out"
                    manifest = json.loads((out / f"airk-{SPLIT}-{target}.native-manifest.json").read_text())
                    self.assertEqual(manifest["admin_assets"], {"inventory_sha256": "3" * 64, "bundle_sha256": "4" * 64})
                    self.assertIs(manifest["signed_distribution"], target in SPLIT_SIGNED)
                    vsix = json.loads((out / f"airk-{SPLIT}-{PLATFORMS[target]}.vsix-manifest.json").read_text())
                    self.assertEqual((vsix["target"], vsix["vsix_platform"], vsix["pre_release"]),
                                     (target, PLATFORMS[target], channel == "preview"))
                    # The three packages of a target hold the same bytes, all the way down.
                    installer, = [out / name for name in record["assets"]
                                  if name.startswith(f"airk-{SPLIT}-{target}-installer.") and not name.endswith(".json")]
                    packaged = out / f"airk-{SPLIT}-{PLATFORMS[target]}.vsix"
                    with zipfile.ZipFile(packaged) as archive:
                        self.assertEqual(archive.read("extension/installer/" + installer.name), installer.read_bytes())
                        files[target] = {name: hashlib.sha256(archive.read(name)).hexdigest()
                                         for name in archive.namelist() if name.startswith("extension/")
                                         and not name.startswith("extension/installer/")}
                    with zipfile.ZipFile(out / f"airk-{SPLIT}-{target}-portable.zip") as archive:
                        self.assertEqual(archive.read("extension/" + packaged.name), packaged.read_bytes())
                self.assertEqual(len({json.dumps(value, sort_keys=True) for value in files.values()}), 1)
                # Marketplace staging copies the four VSIX packages and reads no native bytes.
                with patch.object(release.producers, "verify_record") as remote, \
                        patch.object(release, "verify_native", side_effect=AssertionError("native bytes read")):
                    release.stage_marketplace_bundle(root / "out", root / "market", COMMIT, SPLIT, channel, "456", "1")
                    remote.assert_called_once_with(producer, COMMIT, version=SPLIT)
                self.assertEqual(sorted(path.name for path in (root / "market").iterdir()),
                                 ["darwin-arm64", "darwin-x64", "linux-x64", "win32-x64"])
                for platform in PLATFORMS.values():
                    name = f"airk-{SPLIT}-{platform}.vsix"
                    self.assertEqual((root / "market" / platform / name).read_bytes(), (root / "out" / name).read_bytes())
                self.assertEqual(len(release.extension.verify(root / "market", COMMIT, SPLIT, channel)), 4)

    def test_a_published_bundle_is_checked_across_its_packages(self):
        windows = "x86_64-pc-windows-msvc"
        def installer_source(bundle):
            name = f"airk-{SPLIT}-{windows}-installer.manifest.json"
            changed = json.loads((bundle / name).read_text())
            changed["runtime_source"]["sha256"] = "0" * 64
            (bundle / name).write_text(json.dumps(changed))
            return name
        def swapped_vsix(bundle):
            # The other Mac package, byte for byte, under this platform's name.
            source = bundle / f"airk-{SPLIT}-darwin-x64.vsix"
            shutil.copyfile(source, bundle / f"airk-{SPLIT}-darwin-arm64.vsix")
            return f"airk-{SPLIT}-darwin-arm64.vsix"
        def native_zip(bundle):
            name = f"airk-{SPLIT}-{windows}.zip"
            (bundle / name).write_bytes((bundle / name).read_bytes() + b"x")
            return name
        def other_tree(manifest):
            def change(bundle):
                changed = json.loads((bundle / manifest).read_text())
                changed["tree"] = "9" * 40
                (bundle / manifest).write_text(json.dumps(changed))
                return manifest
            change.__name__ = "other tree in " + manifest
            return change
        def malformed_vsix(bundle):
            """Every record around the package names its new bytes; only its own XML is wrong."""
            name, manifest = f"airk-{SPLIT}-win32-x64.vsix", f"airk-{SPLIT}-win32-x64.vsix-manifest.json"
            with zipfile.ZipFile(bundle / name) as source:
                members = [(member, source.read(member)) for member in source.infolist()]
            with zipfile.ZipFile(bundle / name, "w") as output:
                for member, data in members:
                    output.writestr(member, b"<Types" if member.filename == "[Content_Types].xml" else data)
            changed = json.loads((bundle / manifest).read_text())
            changed.update(archive_bytes=(bundle / name).stat().st_size, archive_sha256=release.digest(bundle / name))
            (bundle / manifest).write_text(json.dumps(changed))
            return name, manifest
        def base_vsix(bundle):
            (bundle / f"airk-{SPLIT}.vsix").write_bytes(b"the extension job's build input")
            return f"airk-{SPLIT}.vsix"
        # One case for each channel runs through staging as well, which must refuse the same bundle.
        for change, reason, channel in (
                (installer_source, "identity differs", "stable"), (swapped_vsix, "belongs to another package", "stable"),
                (base_vsix, "asset inventory", "stable"), (native_zip, "Native archive differs", "stable"),
                (other_tree(f"airk-{SPLIT}-{windows}.native-manifest.json"), "another source tree", "stable"),
                (other_tree(f"airk-{SPLIT}-win32-x64.vsix-manifest.json"), "another source tree", "preview"),
                (malformed_vsix, "malformed", "stable"), (malformed_vsix, "malformed", "preview")):
            with self.subTest(change=change.__name__, channel=channel), workspace() as temporary:
                root = Path(temporary)
                inputs, producer = self.split_inputs(root, channel)
                record = self.assemble(inputs, root / "out", channel, producer)
                names = change(root / "out")
                for name in (names,) if isinstance(names, str) else names:
                    record["assets"][name] = release.digest(root / "out" / name)
                (root / "out/release.json").write_text(json.dumps(record))
                reseal(root / "out")
                with self.assertRaisesRegex(ValueError, reason):
                    release.verify_bundle(root / "out", COMMIT, SPLIT, TAG, "456", "1")
                with patch.object(release.producers, "verify_record"), self.assertRaisesRegex(ValueError, reason):
                    release.stage_marketplace_bundle(root / "out", root / "market", COMMIT, SPLIT, channel, "456", "1")
                self.assertFalse((root / "market").exists())

    def test_a_copy_that_differs_from_its_checked_input_stops_the_assembly(self):
        for channel, suffix in (("stable", ".vsix"), ("preview", "-portable.zip"), ("stable", ".native-manifest.json")):
            with self.subTest(channel=channel, suffix=suffix), workspace() as temporary:
                root = Path(temporary)
                inputs, producer = self.split_inputs(root, channel)
                copyfile = shutil.copyfile

                def changed(source, destination, **options):
                    copyfile(source, destination, **options)
                    if Path(destination).parent == root / "out" and str(destination).endswith(suffix):
                        with Path(destination).open("ab") as output:
                            output.write(b" ")
                with patch.object(release.shutil, "copyfile", changed), \
                        self.assertRaisesRegex(ValueError, "Emitted package differs"):
                    self.assemble(inputs, root / "out", channel, producer)
                self.assertFalse((root / "out/release.json").exists())

    def test_split_assembly_fails_closed_before_emitting_output(self):
        windows, linux = "x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu"
        for mutation, reason in (("missing_vsix", "Missing, linked or oversized target VSIX"),
                                 ("missing_installer", "standalone installer files"),
                                 ("missing_portable", "portable|Portable|cannot find|No such file"),
                                 ("vsix_drift", "Target VSIX changed the tested extension"),
                                 ("vsix_size", "size differs from its receipt"),
                                 ("vsix_tree", "source tree differs"),
                                 ("other_installer", "does not contain the verified standalone installer"),
                                 ("other_vsix_in_portable", "Portable bundled VSIX differs"),
                                 ("producer_without_universal", "identity"),
                                 # The admin bundle is sealed in the pair's install manifest.
                                 ("signed_admin_drift", "did not originate in the tested candidate"),
                                 ("pre_split_native", "requires airk-native-candidate/5"),
                                 ("linux_drift", "differs from the tested producer"),
                                 ("no_source_records", "authenticated producer and source receipts")):
            with self.subTest(mutation=mutation), workspace() as temporary:
                root = Path(temporary)
                inputs, producer = self.split_inputs(root, "preview")
                released = inputs / f"airk-vsix-{windows}-{COMMIT}-456"
                portable = inputs / f"airk-portable-{windows}-{COMMIT}-456"
                source_records = mutation != "no_source_records"
                if mutation == "missing_vsix":
                    shutil.rmtree(released)
                elif mutation == "missing_installer":
                    shutil.rmtree(inputs / f"airk-installer-{windows}-{COMMIT}-456")
                elif mutation == "missing_portable":
                    shutil.rmtree(portable)
                elif mutation == "vsix_drift":
                    receipt = json.loads((released / "manifest.json").read_text())
                    receipt["i2_contracts"] = [1, 2]
                    write_receipt(released, receipt)
                elif mutation in ("vsix_size", "vsix_tree"):
                    receipt = json.loads((released / "manifest.json").read_text())
                    receipt.update({"tree": "9" * 40} if mutation == "vsix_tree"
                                   else {"archive_bytes": receipt["archive_bytes"] + 1})
                    write_receipt(released, receipt)
                elif mutation == "other_installer":
                    receipt = json.loads((released / "manifest.json").read_text())
                    receipt["installer"]["sha256"] = "7" * 64
                    receipt["payload"]["installer/" + receipt["installer"]["artifact"]] = "7" * 64
                    write_receipt(released, receipt)
                elif mutation == "other_vsix_in_portable":
                    manifest = portable / f"airk-{SPLIT}-{windows}-portable.manifest.json"
                    receipt = json.loads(manifest.read_text())
                    receipt["payload"][f"extension/airk-{SPLIT}-win32-x64.vsix"] = "7" * 64
                    write_portable(portable, receipt)
                elif mutation == "producer_without_universal":
                    producer = copy.deepcopy(producer)
                    del producer["artifacts"][f"airk-vsix-universal-{COMMIT}-123-1"]
                elif mutation == "signed_admin_drift":
                    directory = inputs / f"airk-signed-native-{windows}-{COMMIT}-456"
                    shutil.rmtree(directory)
                    split_fixture(directory, windows, True, admin={**SPLIT_ADMIN, "bundle_sha256": "5" * 64})
                elif mutation == "pre_split_native":
                    directory = inputs / f"airk-signed-native-{windows}-{COMMIT}-456"
                    shutil.rmtree(directory)
                    _, receipt, _ = split_fixture(directory, windows, True, SPLIT)
                    write_receipt(directory, {**receipt, "schema": "airk-native-candidate/2"})
                elif mutation == "linux_drift":
                    directory = inputs / f"airk-native-{linux}-{COMMIT}-456"
                    receipt = json.loads((directory / "manifest.json").read_text())
                    files, executables = split_files(linux, version=SPLIT)
                    build = json.loads(files["airk-build.json"])
                    build["source"] = receipt["source"] = {"sha256": "f" * 64, "files": 4}
                    files["airk-build.json"] = json.dumps(build).encode()
                    seal_pair_files(files)
                    save_pair_candidate(directory, files, receipt, executables)
                expected = (ValueError, FileNotFoundError) if mutation == "missing_portable" else ValueError
                with patch.object(release.producers, "verify_record"), self.assertRaisesRegex(expected, reason):
                    release.assemble(inputs, root / "out", COMMIT, SPLIT, TAG, "preview", "456", "1", producer,
                                     tree=SPLIT_TREE, pinned=True, source_records=source_records)
                self.assertFalse((root / "out").exists())

    def test_split_installers_bind_the_service_layout_inventory_and_wrappers(self):
        images = {
            "x86_64-pc-windows-msvc": ("payload/service/airksvc.exe", "payload/bin/airk.exe"),
            "x86_64-unknown-linux-gnu": ("payload/service/airksvc", "payload/bin/airk"),
            "aarch64-apple-darwin": ("payload/AIRK.app/Contents/MacOS/airksvc", "payload/AIRK.app/Contents/MacOS/airk"),
            "x86_64-apple-darwin": ("payload/AIRK.app/Contents/MacOS/airksvc", "payload/AIRK.app/Contents/MacOS/airk"),
        }
        for target in SPLIT_TARGETS:
            with self.subTest(target=target), tempfile.TemporaryDirectory() as temporary:
                output, native, receipt = self.standalone_fixture(Path(temporary), target, SPLIT, split_fixture)
                self.assertEqual(release.verify_installer(output, target, COMMIT, SPLIT, native)[0], receipt)
                self.assertNotIn("runtime/airk-install.json", receipt["payload"])
                mutations = [("image", "different native runtime"), ("swapped", "different native runtime"),
                             ("missing client", "different native runtime"), ("schema", "pinned service payload inventory"),
                             ("inventory", "pinned service payload inventory")]
                mutations.append(("presplit_script", "provenance differs") if "windows" in target
                                 else ("roster", "roster differs"))
                for mutation, reason in mutations:
                    wrong = copy.deepcopy(receipt)
                    if mutation == "image":
                        wrong["payload"][images[target][0]] = "0" * 64
                    elif mutation == "swapped":
                        service, cli = images[target]
                        payload = wrong["payload"]
                        payload[service], payload[cli] = payload[cli], payload[service]
                    elif mutation == "missing client":
                        del wrong["payload"][images[target][1]]
                    elif mutation == "schema":
                        del wrong["payload_schema"]
                    elif mutation == "inventory":
                        wrong["payload_inventory_sha256"] = "0" * 64
                    elif mutation == "presplit_script":
                        # SHA-256 of the historical Inno source at 0585e84d6.
                        wrong["installer_source_sha256"] = "a05f437e9613e651851ceb250358c3406a14cec2aa64b307a7d5044330e7cd3e"
                    else:
                        wrong["payload"]["payload.sha256"] = "0" * 64
                    self.write_installer(output, wrong)
                    with self.subTest(mutation=mutation), self.assertRaisesRegex(ValueError, reason):
                        release.verify_installer(output, target, COMMIT, SPLIT, native)

    def test_split_linux_inventory_must_describe_the_tested_pair(self):
        target = "x86_64-unknown-linux-gnu"
        for options, reason in (({"admin": {"inventory_sha256": "3" * 64, "bundle_sha256": "5" * 64}}, "inventory differs"),
                                ({"layout_change": {"notices/NOTICE": b"changed after the inventory"}}, "different native runtime")):
            with self.subTest(options=options), tempfile.TemporaryDirectory() as temporary:
                output, native, _ = self.standalone_fixture(Path(temporary), target, SPLIT, split_fixture, options)
                with self.assertRaisesRegex(ValueError, reason):
                    release.verify_installer(output, target, COMMIT, SPLIT, native)

    def test_split_source_record_binds_the_tested_pair_alone(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            split_fixture(root / "native", "x86_64-pc-windows-msvc")
            producer = split_producer()
            release.write_split_source_record(root / "native", root / "source", producer, "x86_64-pc-windows-msvc",
                                              COMMIT, SPLIT)
            original = release.source_receipt(root / "source", producer, "x86_64-pc-windows-msvc", COMMIT, SPLIT)
            self.assertEqual(original["schema"], "airk-native-candidate/5")
            with self.assertRaisesRegex(ValueError, "current service and CLI pair"):
                release.write_split_source_record(root / "native", root / "other", producer, "x86_64-pc-windows-msvc",
                                                  COMMIT, "1.8.23")
            # The pre-split eight-artifact producer catalog cannot authorize a split candidate.
            legacy = {**producer, "artifacts": {f"airk-{kind}-{target}-{COMMIT}-123-1": dict(id=index * 2 + offset + 1, digest="sha256:" + "1" * 64)
                                                for index, target in enumerate(SPLIT_TARGETS)
                                                for offset, kind in enumerate(("native", "vsix"))}}
            with self.assertRaises(ValueError):
                release.write_split_source_record(root / "native", root / "legacy", producer=legacy,
                                                  target="x86_64-pc-windows-msvc", commit=COMMIT, version=SPLIT)
            self.assertFalse((root / "legacy").exists())


    def test_screenshot_release_assembles_and_verifies_the_four_pngs_beside_release_json(self):
        names = set(SCREENSHOT_NAMES)
        with workspace() as temporary:
            root = Path(temporary)
            inputs, producer = self.split_inputs(root, "preview")
            with patch.object(release, "SCREENSHOT_SOURCE", root / "absent"):
                with self.assertRaisesRegex(ValueError, "missing, linked, oversized or not a PNG"):
                    self.assemble(inputs, root / "missing", "preview", producer)
            self.assertFalse((root / "missing").exists())
            source = write_screenshots(root / "screenshots")
            with patch.object(release, "SCREENSHOT_SOURCE", source):
                record = self.assemble(inputs, root / "out", "preview", producer)
            bundle = root / "out"
            self.assertTrue(names.isdisjoint(record["assets"]))
            for name in SCREENSHOT_NAMES:
                self.assertEqual((bundle / name).read_bytes(), screenshot_png(name))
            sums = (bundle / "SHA256SUMS").read_text(encoding="utf-8")
            for name in SCREENSHOT_NAMES:
                self.assertIn(f"{release.digest(bundle / name)}  {name}\n", sums)
            notes = (bundle / "release-notes.md").read_text(encoding="utf-8")
            self.assertIn("SHA256SUMS covers packages and build records and product screenshots.", notes)
            # The screenshot files are still published as release assets, but the
            # notes show the approved screens on main (owner decision, 12 December 2026).
            for name in SCREENSHOT_NAMES:
                self.assertNotIn(f"/releases/download/{TAG}/{name})", notes)
            self.assertEqual(release.verify_bundle(bundle, COMMIT, SPLIT, TAG, "456", "1"), record)
            (bundle / "airk-admin-web.png").write_bytes(b"GIF89a fictional")
            reseal(bundle)
            with self.assertRaisesRegex(ValueError, "not a PNG"):
                release.verify_bundle(bundle, COMMIT, SPLIT, TAG, "456", "1")
            (bundle / "airk-admin-web.png").unlink()
            reseal(bundle)
            with self.assertRaisesRegex(ValueError, "Unexpected release bundle files"):
                release.verify_bundle(bundle, COMMIT, SPLIT, TAG, "456", "1")


class GithubReleaseContracts(MainReleaseFixture):
    def test_release_files_beside_the_asset_inventory_gain_screenshots_from_190(self):
        records = {"release.json", "release-notes.md", "SHA256SUMS"}
        for version in ("1.8.24", "1.8.35", "1.8.220"):
            self.assertEqual(release.publication.record_files(version), records)
            self.assertEqual(release.publication.screenshot_assets(version), set())
        for version in ("1.9.0", "1.9.1", "1.9.201"):
            self.assertEqual(release.publication.screenshot_assets(version), set(SCREENSHOT_NAMES))
            self.assertEqual(release.publication.record_files(version), records | set(SCREENSHOT_NAMES))
        current = {"airk-admin-web.png", "airk-workbench-web.png", "airk-workbench-vscode.png"}
        for version in ("1.10.0", "2.0.0"):
            self.assertEqual(release.publication.screenshot_assets(version), current)
            self.assertEqual(release.publication.record_files(version), records | current)
        self.assertTrue(current.isdisjoint(release.publication.release_assets("1.10.0", "stable")))
        with self.assertRaises(ValueError):
            release.publication.record_files("v1.9.0")

    def test_screenshot_sources_require_four_bounded_png_files(self):
        with tempfile.TemporaryDirectory() as temporary:
            source = write_screenshots(Path(temporary) / "shots")
            self.assertEqual([path.name for path in release.screenshot_sources("1.9.0", source)], list(SCREENSHOT_NAMES))
            self.assertEqual(release.screenshot_sources("1.8.220", Path(temporary) / "absent"), [])
            (source / "airk-workbench-web.png").write_bytes(screenshot_png("x") + bytes(2_097_152))
            with self.assertRaisesRegex(ValueError, "oversized"):
                release.screenshot_sources("1.9.0", source)
            (source / "airk-workbench-web.png").unlink()
            with self.assertRaisesRegex(ValueError, "missing"):
                release.screenshot_sources("1.9.0", source)

    def test_marketplace_requires_the_signed_listings_public_screenshot_bytes(self):
        version, tag = "1.9.0", "v1.9.0"
        url = "https://github.com/iokaio/airk/releases/download/v1.9.0/"
        images = {name: screenshot_png(name) for name in SCREENSHOT_NAMES}
        assets = [{"name": name, "state": "uploaded", "browser_download_url": url + name,
                   "size": len(data), "digest": "sha256:" + hashlib.sha256(data).hexdigest()}
                  for name, data in images.items()]

        def public_read(address, *, timeout):
            self.assertEqual(timeout, 15)
            return io.BytesIO(images[address.removeprefix(url)])

        main = "https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/"
        screens = [
            "host/w08-outgoing-evidence-human-readable-covering-tests-and-exact-attachment-disclosure/dark-wide.png",
            "workbench/005-search-scored-matches-and-inspected-passage/dark-wide.png",
            "host/c07-search-indexed-passages-and-pagination/dark-120-columns.png",
            "management/008-indexes-and-sources-index-list/dark-wide.png",
            "admin/001-overview-service-running-and-named-index-observations/dark-wide.png",
        ]
        listing = "\n".join(f"![screen]({main}{path})" for path in screens)
        with tempfile.TemporaryDirectory() as temporary:
            archive = Path(temporary) / "airk-1.9.0.vsix"

            def write_listing(data):
                with zipfile.ZipFile(archive, "w") as package:
                    package.writestr("extension/readme.md", data)

            write_listing(listing)
            with patch.object(release.media, "build_opener") as opener:
                opener.return_value.open.side_effect = public_read
                release.verify_marketplace_screenshots(archive, version, assets)
                self.assertEqual(opener.return_value.open.call_count, 4)
                images[SCREENSHOT_NAMES[0]] = b"X" * assets[0]["size"]
                with self.assertRaisesRegex(ValueError, "public screenshot size or SHA-256 differs"):
                    release.verify_marketplace_screenshots(archive, version, assets)
                opener.return_value.open.side_effect = OSError("404")
                with self.assertRaisesRegex(ValueError, "cannot download the public screenshot"):
                    release.verify_marketplace_screenshots(archive, version, assets)
            write_listing(listing.replace("/main/", "/v1.9.1/", 1))
            with self.assertRaisesRegex(ValueError, "approved main-branch screen"):
                release.verify_marketplace_screenshots(archive, version, assets)
            write_listing("\n".join(f"![{name}]({url}{name})" for name in SCREENSHOT_NAMES))
            with self.assertRaisesRegex(ValueError, "approved main-branch screen"):
                release.verify_marketplace_screenshots(archive, version, assets)

    def test_110_listing_notes_and_public_assets_name_the_same_three_screens(self):
        names = ("airk-workbench-vscode.png", "airk-workbench-web.png", "airk-admin-web.png")
        base = "https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/release-1.10/"
        listing = (release.ROOT / "packages/vscode/README.md").read_text(encoding="utf-8")
        self.assertEqual(release.extension.package.verify_listing_images(listing), [base + name for name in names])
        notes = release.interface_previews("1.10.0", COMMIT)
        self.assertEqual(release.extension.package.verify_listing_images(notes), [base + name for name in names])
        admin = f"![AIRK Admin in the browser showing three indexed folders of a fictional payout project]({base}airk-admin-web.png)"
        self.assertIn(admin, listing)
        self.assertIn(admin, notes)
        self.assertNotIn("Workbench console", notes)
        self.assertNotIn("Management in VS Code", notes)

        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            directory = root / "docs/design/screens/release-1.10"
            write_screenshots(directory, names)
            shots = write_screenshots(root / "site/screenshots", names)
            with patch.object(release, "ROOT", root):
                self.assertEqual({path.name for path in release.screenshot_sources("1.10.0", shots)}, set(names))
                added = shots / "airk-admin-vscode.png"
                added.write_bytes(screenshot_png("retired"))
                with self.assertRaisesRegex(ValueError, "Unexpected product screenshot"):
                    release.screenshot_sources("1.10.0", shots)
                added.unlink()
                (shots / names[1]).write_bytes(screenshot_png("different"))
                with self.assertRaisesRegex(ValueError, "screenshot bytes differ"):
                    release.screenshot_sources("1.10.0", shots)
            assets = [{"name": name, "size": (directory / name).stat().st_size,
                       "digest": "sha256:" + release.digest(directory / name)} for name in names]
            archive = root / "candidate.vsix"
            with zipfile.ZipFile(archive, "w") as package:
                package.writestr("extension/readme.md", listing)
            with patch.object(release, "ROOT", root), patch.object(release.media, "public_screenshot") as public:
                release.verify_marketplace_screenshots(archive, "1.10.0", assets)
                self.assertEqual(public.call_count, 3)
                with self.assertRaisesRegex(ValueError, "screenshot set differs"):
                    release.verify_marketplace_screenshots(archive, "1.10.0", assets + assets[:1])
                (directory / names[0]).write_bytes(screenshot_png("other screenshot"))
                with self.assertRaisesRegex(ValueError, "screenshot bytes differ"):
                    release.verify_marketplace_screenshots(archive, "1.10.0", assets)

    def test_190_release_notes_show_the_approved_screens_on_main(self):
        notes = release.interface_previews("1.9.0", COMMIT, "v1.9.0")
        main = "https://raw.githubusercontent.com/iokaio/airk/main/docs/design/screens/"
        for path in ("host/w08-outgoing-evidence-human-readable-covering-tests-and-exact-attachment-disclosure/dark-wide.png",
                     "workbench/005-search-scored-matches-and-inspected-passage/dark-wide.png",
                     "host/c07-search-indexed-passages-and-pagination/dark-120-columns.png",
                     "management/008-indexes-and-sources-index-list/dark-wide.png",
                     "admin/001-overview-service-running-and-named-index-observations/dark-wide.png"):
            self.assertEqual(notes.count(f"({main}{path})"), 1, path)
        self.assertNotIn("/releases/download/", notes)

    def test_product_screenshot_links_are_bound_to_release_source_and_preserve_old_release_notes(self):
        notes = release.interface_previews("1.7.1", COMMIT)
        self.assertIn(f"/{COMMIT}/docs/workbench/images/workbench-1.7.1-results.png", notes)
        self.assertIn(f"/{COMMIT}/docs/explorer/images/explorer-1.7.1.png", notes)
        self.assertNotIn("/main/", notes)
        self.assertEqual(release.interface_previews("1.7.0", COMMIT), "")

    def test_native_candidate_refuses_old_and_unknown_receipts_before_archive_access(self):
        target = "x86_64-unknown-linux-gnu"
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            for schema in ("airk-native-candidate/1", "airk-native-candidate/2", "airk-native-candidate/3", "unknown"):
                with self.subTest(schema=schema):
                    manifest = directory / "manifest.json"
                    original = json.dumps({"schema": schema}).encode()
                    manifest.write_bytes(original)
                    with self.assertRaisesRegex(ValueError, "requires airk-native-candidate/5"):
                        release.verify_native(directory, target, COMMIT, SPLIT, False)
                    output = directory / "source"
                    with self.assertRaisesRegex(ValueError, "schema_mismatch"):
                        release.write_source_record(output, directory, split_producer(), target, COMMIT)
                    self.assertFalse(output.exists())
                    self.assertEqual(manifest.read_bytes(), original)

    def assemble_current(self, root, channel="preview"):
        fixture = SplitReleaseContracts()
        inputs, producer = fixture.split_inputs(root, channel)
        return fixture.assemble(inputs, root / "out", channel, producer)

    def test_promotion_keeps_producer_and_signing_run_distinct(self):
        with workspace() as temporary:
            root = Path(temporary)
            record = self.assemble_current(root)
            self.assertEqual(record["producer"]["run_id"], "123")
            self.assertEqual(record["run_id"], "456")
            self.assertIn(f"/blob/{COMMIT}/docs/releases/release-{VERSION}.md", (root / "out" / "release-notes.md").read_text())
            release.verify_bundle(root / "out", COMMIT, VERSION, TAG, "456", "1")
            with self.assertRaisesRegex(ValueError, "another run"):
                release.verify_bundle(root / "out", COMMIT, VERSION, TAG, "456", "2")
            (root / "out" / next(iter(record["assets"]))).write_bytes(b"tampered")
            with self.assertRaisesRegex(ValueError, "digest mismatch"):
                release.verify_bundle(root / "out", COMMIT, VERSION, TAG, "456", "1")

    def test_verified_bundle_refuses_old_native_and_vsix_receipts_even_if_resealed(self):
        native = f"airk-{VERSION}-x86_64-unknown-linux-gnu.native-manifest.json"
        for name, schema in ((native, "airk-native-candidate/2"),
                             (f"airk-{VERSION}-linux-x64.vsix-manifest.json", "airk-extension-candidate/2")):
            with self.subTest(schema=schema), workspace() as temporary:
                root = Path(temporary)
                record = self.assemble_current(root)
                bundle = root / "out"
                manifest = bundle / name
                receipt = json.loads(manifest.read_text(encoding="utf-8"))
                manifest.write_text(json.dumps({**receipt, "schema": schema}), encoding="utf-8")
                record["assets"][name] = release.digest(manifest)
                (bundle / "release.json").write_text(json.dumps(record), encoding="utf-8")
                files = sorted(path for path in bundle.iterdir() if path.name != "SHA256SUMS")
                (bundle / "SHA256SUMS").write_text(
                    "".join(f"{release.digest(path)}  {path.name}\n" for path in files), encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "schema_mismatch"):
                    release.verify_bundle(bundle, COMMIT, VERSION, TAG, "456", "1")

    def test_resume_uses_original_assembly_and_never_overwrites_conflicts(self):
        for state in ("draft", "missing", "published", "conflicting", "extra", "future"):
            with self.subTest(state=state), workspace() as temporary:
                root = Path(temporary)
                self.assemble_current(root)
                assets = [{"name": p.name, "digest": "sha256:" + release.digest(p)} for p in (root / "out").iterdir()]
                complete = dict(id=7, tag_name=TAG, draft=True, target_commitish=COMMIT, prerelease=True, assets=assets)
                remote = {**complete, "assets": list(assets)}
                if state == "missing":
                    remote["assets"].pop()
                elif state == "published":
                    remote["draft"] = False
                elif state == "conflicting":
                    remote["assets"][0] = {**assets[0], "digest": "sha256:" + "0" * 64}
                elif state == "extra":
                    remote["assets"].append(dict(name="unrecognized", digest=None))
                responses = iter([remote, complete])
                def api(path, **kwargs):
                    if path == "releases/7":
                        return next(responses)
                    if path.startswith("git/ref/"):
                        return {"object": {"sha": COMMIT}} if state == "published" else None
                    self.fail(path)
                with patch.object(release, "context", return_value=(COMMIT, VERSION, TAG)), \
                        patch.dict(os.environ, {"GITHUB_RUN_ID": "456", "GITHUB_RUN_ATTEMPT": "0" if state == "future" else "2"}), \
                        patch.object(release, "release_id_for_tag", return_value=7), \
                        patch.object(release.producers, "verify_record"), \
                        patch.object(release, "github", side_effect=api), \
                        patch.object(release.subprocess, "run") as run:
                    if state in ("conflicting", "extra", "future"):
                        with self.assertRaises(ValueError):
                            release.publish(root / "out", resume=True)
                        run.assert_not_called()
                    else:
                        release.publish(root / "out", resume=True)
                        self.assertEqual(run.call_count, {"draft": 1, "missing": 2, "published": 0}[state])
                        for call in run.call_args_list:
                            self.assertNotIn("--clobber", call.args[0])
                            self.assertNotIn("create", call.args[0])

    def test_native_identity_signing_notarization_and_path_fail_closed(self):
        cases = (
            ("dirty_checkout", True), ("commit", "b" * 40), ("signed_distribution", False),
            ("signing.notarization.status", "Rejected"), ("signing.team_id", "WRONGTEAM1"),
            ("signing.binary_sha256", "0" * 64), ("signing.verification.timestamp_present", False),
            ("archive", "../outside.zip"),
        )
        for field, value in cases:
            with self.subTest(field=field), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                target = "aarch64-apple-darwin"
                _, receipt, executables = split_fixture(root / "in", target, True)
                selected = receipt
                keys = field.split(".")
                if keys[0] == "signing":
                    selected = selected["signing"]["components"][executables[0]]
                    keys = keys[1:]
                for key in keys[:-1]:
                    selected = selected[key]
                selected[keys[-1]] = value
                if field == "archive":
                    (root / "in/manifest.json").write_text(json.dumps(receipt), encoding="utf-8")
                else:
                    write_receipt(root / "in", receipt)
                with self.assertRaises(ValueError):
                    release.verify_native(root / "in", target, COMMIT, VERSION, True)

    def test_version_identity_and_existing_tag(self):
        self.assertEqual(release.identity(VERSION), TAG)
        for version in ("../version", "0.1.0-beta", "01.1.0", "1.1.0\nbad"):
            with self.assertRaises(ValueError):
                release.identity(version)
        with patch.object(release, "github", return_value={"id": 1}), patch.object(release.subprocess, "run") as run:
            with self.assertRaisesRegex(ValueError, "already exists"):
                release.require_unused_tag(TAG)
            run.assert_not_called()

    def test_only_manual_airk_main_context_is_admitted(self):
        environment = {"GITHUB_REPOSITORY": release.REPOSITORY, "GITHUB_REF": "refs/heads/main",
                       "GITHUB_EVENT_NAME": "workflow_dispatch", "GITHUB_WORKFLOW_REF": release.WORKFLOW,
                       "GITHUB_SHA": COMMIT, "GITHUB_RUN_NUMBER": "42", "GITHUB_RUN_ID": "123", "GITHUB_RUN_ATTEMPT": "1"}
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "Cargo.toml").write_text('[workspace.package]\nversion = "1.9.201"\n', encoding="utf-8")
            manifest = root / "packages/vscode/package.json"
            manifest.parent.mkdir(parents=True)
            manifest.write_text('{"version":"1.9.201"}', encoding="utf-8")
            with patch.dict(os.environ, environment, clear=True), patch.object(release, "ROOT", root):
                self.assertEqual(release.context(), (COMMIT, VERSION, TAG))
                for key, value in (("GITHUB_REF", "refs/tags/v0.1.0"), ("GITHUB_EVENT_NAME", "pull_request"),
                                   ("GITHUB_WORKFLOW_REF", release.WORKFLOW.replace("github-release", "ci"))):
                    with patch.dict(os.environ, {key: value}), self.assertRaises(ValueError):
                        release.context()
                manifest.write_text('{"version":"0.1.1"}', encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "versions differ"):
                    release.context()

    def test_publish_checks_uploaded_assets_before_making_draft_public(self):
        cases = ((channel, corruption) for channel in ("preview", "stable")
                 for corruption in (None, "missing_asset", "digest", "tag", "id", "commit", "channel", "published", "tag_ref"))
        for channel, corruption in cases:
            with self.subTest(channel=channel, corruption=corruption), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                self.assemble_current(root, channel)
                assets = [{"name": p.name, "digest": "sha256:" + release.digest(p)} for p in (root / "out").iterdir()]
                if corruption == "missing_asset":
                    assets.pop()
                elif corruption == "digest":
                    assets[0]["digest"] = "sha256:" + "0" * 64
                remote = {"id": 7, "tag_name": TAG, "draft": True, "target_commitish": COMMIT,
                          "prerelease": channel == "preview", "assets": assets}
                changes = {"tag": ("tag_name", "other-tag"), "id": ("id", 8),
                           "commit": ("target_commitish", "b" * 40), "channel": ("prerelease", channel != "preview"),
                           "published": ("draft", False)}
                if corruption in changes:
                    key, value = changes[corruption]
                    remote[key] = value

                def api(path, **kwargs):
                    if path == "releases?per_page=100":
                        self.assertTrue(kwargs.get("paginate"))
                        return [[{"id": 6, "tag_name": "unrelated"}], [{"id": 7, "tag_name": TAG}]]
                    if path == "releases/7":
                        return remote
                    if path == f"git/ref/tags/{TAG}":
                        return {"object": {"sha": "b" * 40}} if corruption == "tag_ref" else None
                    self.fail("Unexpected API endpoint (drafts cannot be fetched by tag): " + path)

                with patch.object(release, "context", return_value=(COMMIT, VERSION, TAG)), \
                        patch.dict(os.environ, {"GITHUB_RUN_ID": "456", "GITHUB_RUN_ATTEMPT": "1"}), \
                        patch.object(release.producers, "verify_record"), \
                        patch.object(release, "require_unused_tag"), \
                        patch.object(release, "github", side_effect=api), \
                        patch.object(release.subprocess, "run") as run:
                    if corruption:
                        with self.assertRaisesRegex(ValueError, "draft retained"):
                            release.publish(root / "out")
                        self.assertEqual(run.call_count, 1)
                    else:
                        release.publish(root / "out")
                        self.assertEqual(run.call_count, 2)
                        self.assertEqual(run.call_args.args[0], [
                            "gh", "api", f"repos/{release.REPOSITORY}/releases/7", "--method", "PATCH",
                            "-F", "draft=false", "-f", "make_latest=" + ("true" if channel == "stable" else "false")])
                    creation = run.call_args_list[0].args[0]
                    self.assertIn("--draft", creation)
                    self.assertEqual(creation[creation.index("--target") + 1], COMMIT)

    def test_existing_draft_without_git_tag_blocks_creation(self):
        def api(path, **kwargs):
            if path == "releases?per_page=100":
                return [[{"id": 1, "tag_name": "unrelated"}], [{"id": 7, "tag_name": TAG, "draft": True}]]
            return None

        with patch.object(release, "github", side_effect=api), patch.object(release.subprocess, "run") as run:
            with self.assertRaisesRegex(ValueError, "already exists"):
                release.require_unused_tag(TAG)
            run.assert_not_called()

    def test_release_lookup_paginates_and_rejects_ambiguous_or_invalid_ids(self):
        response = subprocess.CompletedProcess([], 0, json.dumps([
            [{"id": 1, "tag_name": "unrelated"}], [{"id": 7, "tag_name": TAG, "draft": True}]]), "")
        with patch.object(release.subprocess, "run", return_value=response) as run:
            self.assertEqual(release.release_id_for_tag(TAG), 7)
            self.assertEqual(run.call_args.args[0], ["gh", "api", f"repos/{release.REPOSITORY}/releases?per_page=100",
                                                   "--method", "GET", "--paginate", "--slurp"])
        for entries in ([{"tag_name": TAG, "id": 7}] * 2,
                        [{"tag_name": TAG, "id": "7"}], [{"tag_name": TAG, "id": True}],
                        [{"tag_name": TAG, "id": 0}], [{"tag_name": TAG}]):
            with self.subTest(entries=entries), patch.object(release, "github", return_value=[entries]):
                with self.assertRaisesRegex(ValueError, "release identity"):
                    release.release_id_for_tag(TAG)
        with patch.object(release, "github", return_value=[[]]):
            self.assertIsNone(release.release_id_for_tag(TAG))

    def test_failed_draft_discovery_never_publishes(self):
        for failure in (None, RuntimeError("network unavailable")):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                self.assemble_current(root)
                with patch.object(release, "context", return_value=(COMMIT, VERSION, TAG)), \
                        patch.dict(os.environ, {"GITHUB_RUN_ID": "456", "GITHUB_RUN_ATTEMPT": "1"}), \
                        patch.object(release.producers, "verify_record"), \
                        patch.object(release, "require_unused_tag"), \
                        patch.object(release, "release_id_for_tag", return_value=None,
                                     side_effect=failure), \
                        patch.object(release.subprocess, "run") as run:
                    with self.assertRaises((ValueError, RuntimeError)):
                        release.publish(root / "out")
                    self.assertEqual(run.call_count, 1)
                    self.assertIn("create", run.call_args.args[0])

    def test_network_failure_is_not_mistaken_for_absent_release(self):
        failed = subprocess.CompletedProcess([], 1, "", "network unavailable")
        with patch.object(release.subprocess, "run", return_value=failed), self.assertRaises(RuntimeError):
            release.github("releases/tags/" + TAG, missing=True)


if __name__ == "__main__":
    unittest.main()
