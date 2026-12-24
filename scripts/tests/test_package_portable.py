# SPDX-License-Identifier: Apache-2.0
"""Fictional payloads prove packaging boundaries, never native qualification."""
import hashlib
import importlib.util
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock
import zipfile
from scripts.tests import test_package_standalone_linux as fixtures

ROOT=Path(__file__).resolve().parents[2]
spec=importlib.util.spec_from_file_location("package_portable_tests",ROOT / "scripts/package-portable.py")
package=importlib.util.module_from_spec(spec);spec.loader.exec_module(package)


TRIM_VERSION = "1.9.201"
VSIX_BYTES = b"verified VSIX fixture"


def candidate(base, version=TRIM_VERSION, *, target="x86_64-unknown-linux-gnu"):
    runtime=base / "runtime";runtime.mkdir()
    source={"sha256":"1"*64,"files":4}
    fixtures.native_tests.split_runtime(runtime,target,source,version=version)
    files,images=package.native.validate_runtime(runtime,version,target,source)
    native=base / "native";native.mkdir();archive=native / f"airk-{version}-{target}.zip"
    package.native.write_archive(runtime,archive,files,images)
    common={"version":version,"target":target,"commit":"c"*40,"tree":"d"*40,"dirty_checkout":False,"source":source,
        "cargo_lock_sha256":package.native.sha256(ROOT / "Cargo.lock"),"toolchain_file_sha256":package.native.sha256(ROOT / "rust-toolchain.toml"),
        "rustc":"rustc fixture","cargo":"cargo fixture","archive":archive.name,"archive_sha256":package.native.sha256(archive),
        "install_manifest_sha256":files["airk-install.json"],"payload":files,"signed_distribution":False,"signing":None}
    if target.endswith(("windows-msvc", "apple-darwin")):
        common["signed_distribution"] = True
        # Invented receipt fields exercise the packager's input contract.
        common["signing"] = {
            "schema": "airk-service-pair-signing/1",
            **{key: common[key] for key in ("target", "commit", "cargo_lock_sha256", "install_manifest_sha256")},
        }
    receipt = package.native.split_candidate(common, files, images, runtime)
    fixtures.seal_receipt(native,receipt)
    return native,receipt


PLATFORMS = {"x86_64-pc-windows-msvc": "win32-x64", "x86_64-unknown-linux-gnu": "linux-x64",
             "aarch64-apple-darwin": "darwin-arm64", "x86_64-apple-darwin": "darwin-x64"}


def matching_packages(directory, target, **changes):
    """Release verification accepted this target's installer and VSIX; only the packager runs."""
    extension = directory / f"airk-{TRIM_VERSION}-{PLATFORMS[target]}.vsix"
    extension.write_bytes(VSIX_BYTES)
    release = mock.Mock()
    release.verify_installer.return_value = ({"installer": "receipt"}, directory / "installer")
    release.vsix_packages.read_directory.return_value = ({
        "tree": "d" * 40, "archive_bytes": len(VSIX_BYTES),
        "archive_sha256": hashlib.sha256(VSIX_BYTES).hexdigest(), **changes}, extension)
    module = package.module
    patcher = mock.patch.object(
        package, "module",
        side_effect=lambda name, filename: release if filename == "github-release.py" else module(name, filename),
    )
    patcher.release = release
    return patcher


class PortablePackage(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        (ROOT / "artifacts").mkdir(exist_ok=True)

    def test_complete_runtime_bytes_roster_inventory_manuals_and_determinism(self):
        target = "x86_64-pc-windows-msvc"
        with tempfile.TemporaryDirectory(dir=ROOT / "artifacts") as directory:
            base = Path(directory)
            native, original = candidate(base, target=target)
            packages = matching_packages(base, target)
            with packages:
                first = package.package(native, base / "first", vsix_dir=base, installer_dir=base / "setup")
                second = package.package(native, base / "second", vsix_dir=base, installer_dir=base / "setup")
            # The ZIP takes its VSIX only after that VSIX is checked against this pair's installer.
            packages.release.verify_installer.assert_called_with(base / "setup", target, "c" * 40, TRIM_VERSION, original)
            self.assertEqual(packages.release.vsix_packages.verify.call_args.kwargs, {
                "target": target, "commit": "c" * 40, "version": TRIM_VERSION, "channel": "stable",
                "installer": {"installer": "receipt"}, "installer_path": base / "installer"})
            self.assertEqual(first["schema"], "airk-portable-candidate/2")
            self.assertEqual(first["archive"], f"airk-{TRIM_VERSION}-{target}-portable.zip")
            self.assertEqual(first["archive_bytes"], (base / "first/publish" / first["archive"]).stat().st_size)
            self.assertEqual(first["archive_sha256"], second["archive_sha256"])
            metadata = {"README.txt", "manual.html", "payload-inventory.json", "portable-manifest.json"}
            outer = {"rk.cmd", "LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md", f"extension/airk-{TRIM_VERSION}-win32-x64.vsix"}
            self.assertEqual(set(first["payload"]), metadata | outer | {"runtime/" + name for name in original["payload"]})
            with zipfile.ZipFile(base / "first/publish" / first["archive"]) as archive:
                for name, digest in original["payload"].items():
                    self.assertEqual(hashlib.sha256(archive.read("runtime/" + name)).hexdigest(), digest)
                inventory = json.loads(archive.read("payload-inventory.json"))
                self.assertEqual(set(inventory["files"]), set(first["payload"]) - {"payload-inventory.json"})
                self.assertEqual(inventory["executables"], {"airk": "runtime/airksvc.exe", "airkctl": "runtime/airk.exe"})
                embedded = json.loads(archive.read("portable-manifest.json"))
                self.assertEqual(set(embedded["files"]), set(first["payload"]) - {"portable-manifest.json", "payload-inventory.json"})
                for name, digest in embedded["files"].items():
                    self.assertEqual(hashlib.sha256(archive.read(name)).hexdigest(), digest)
                self.assertIn(b'"%~dp0runtime\\airk.exe" --portable-launch %*\r\n', archive.read("rk.cmd"))
                self.assertIn(b".\\rk.cmd open", archive.read("README.txt"))
                self.assertIn(b".\\rk.cmd service stop", archive.read("README.txt"))
            self.assertEqual({path.name for path in (base / "first/publish").iterdir()},
                             {first["archive"], f"airk-{TRIM_VERSION}-{target}-portable.manifest.json", "SHA256SUMS"})

    def test_current_linux_bundle_binds_legal_files_extension_and_modes(self):
        with tempfile.TemporaryDirectory(dir=ROOT / "artifacts") as directory:
            base = Path(directory)
            target = "x86_64-unknown-linux-gnu"
            native, original = candidate(base)
            pack = base / "pack"
            for changes in ({"tree": "e" * 40}, {"archive_bytes": (1 << 30) + 1}):
                with self.subTest(changes=changes), matching_packages(base, target, **changes):
                    with self.assertRaisesRegex(ValueError, "Portable VSIX source or size differs"):
                        package.package(native, pack, vsix_dir=base, installer_dir=base)
                self.assertFalse(pack.exists())
            with matching_packages(base, target):
                result = package.package(native, pack, vsix_dir=base, installer_dir=base)
            self.assertEqual(result["archive"], f"airk-{TRIM_VERSION}-x86_64-unknown-linux-gnu-portable.zip")
            self.assertEqual(result["payload"][f"extension/airk-{TRIM_VERSION}-linux-x64.vsix"],
                             hashlib.sha256(VSIX_BYTES).hexdigest())
            self.assertEqual(result["payload"]["LICENSE"], original["payload"]["LICENSE"])
            with zipfile.ZipFile(pack / "publish" / result["archive"]) as archive:
                modes = {member.filename: member.external_attr >> 16 for member in archive.infolist()}
                for name, mode in modes.items():
                    self.assertEqual(mode, 0o100755 if name in ("rk", "runtime/airk", "runtime/airksvc") else 0o100644, name)
                self.assertEqual(archive.read("rk"), b'#!/bin/sh\n# SPDX-License-Identifier: Apache-2.0\ncase "$0" in\n  */*) rk_dir=${0%/*} ;;\n  *) rk_dir=. ;;\nesac\nexec "$rk_dir/runtime/airk" --portable-launch "$@"\n')
                inventory = json.loads(archive.read("payload-inventory.json"))
                self.assertEqual(set(archive.namelist()) - {"payload-inventory.json"}, set(inventory["files"]))
                self.assertEqual(inventory["executables"], {"airk": "runtime/airksvc", "airkctl": "runtime/airk"})
                embedded = json.loads(archive.read("portable-manifest.json"))
                self.assertEqual(set(archive.namelist()) - {"portable-manifest.json", "payload-inventory.json"}, set(embedded["files"]))
                self.assertFalse(any(name.endswith(".safetensors") for name in archive.namelist()))
            with self.assertRaisesRegex(ValueError, "bundled VSIX differs"):
                package.verify(pack / "publish", original, package.native.sha256(native / "manifest.json"),
                               vsix_sha256="1" * 64)

    def test_current_mac_zips_bind_physical_path_instructions(self):
        for target in ("aarch64-apple-darwin", "x86_64-apple-darwin"):
            with self.subTest(target=target), tempfile.TemporaryDirectory(dir=ROOT / "artifacts") as directory:
                base = Path(directory)
                native, _ = candidate(base, target=target)
                output = base / "pack"
                with matching_packages(base, target):
                    result = package.package(native, output, vsix_dir=base, installer_dir=base)
                self.assertEqual(result["archive"], f"airk-{TRIM_VERSION}-{target}-portable.zip")
                with zipfile.ZipFile(output / "publish" / result["archive"]) as archive:
                    readme = archive.read("README.txt")
                    exported_manual = archive.read("manual.html")
                    text = readme.decode("ascii")
                    self.assertIn("/private/tmp instead of /tmp", " ".join(text.split()))
                    self.assertIn("./rk open", text)
                    self.assertIn("./rk service stop", text)
                    self.assertIn(b'exec "$rk_dir/runtime/AIRK.app/Contents/MacOS/airk" --portable-launch "$@"',
                                  archive.read("rk"))
                    self.assertIn(b"/private/tmp instead of /tmp", b" ".join(exported_manual.split()))
                    inventory = json.loads(archive.read("payload-inventory.json"))
                    for name, content in (("README.txt", readme), ("manual.html", exported_manual)):
                        self.assertEqual(inventory["files"][name], {
                            "sha256": hashlib.sha256(content).hexdigest(), "bytes": len(content),
                        })

    def test_base_vsix_refuses_service_model_assets(self):
        extension = package.module("portable_extension_test", "package-extension.py")
        self.assertEqual(extension.native_content("runtime-data/arbitrary.safetensors", b"fixture", 0),
                         "service model payload")
        self.assertEqual(extension.native_content(
            "models/workbench-scoring/gte-reranker-modernbert-base/tokenizer.json", b"{}", 0),
            "outside the reviewed client file inventory")

    def test_pre_trim_native_candidate_is_refused_before_output(self):
        with tempfile.TemporaryDirectory(dir=ROOT / "artifacts") as directory:
            base = Path(directory)
            native, receipt = candidate(base, "1.9.15")
            output = base / "output"
            with self.assertRaisesRegex(ValueError, "Unsupported portable candidate"):
                package.package(native, output, vsix_dir=base, installer_dir=base)
            self.assertFalse(output.exists())
            with self.assertRaisesRegex(ValueError, "requires a Trim package"):
                package.verify(base, receipt, package.native.sha256(native / "manifest.json"))

    def test_changed_archive_and_unexpected_roster_refuse_before_output(self):
        with tempfile.TemporaryDirectory(dir=ROOT / "artifacts") as directory:
            base=Path(directory);native,receipt=candidate(base)
            (native / receipt["archive"]).write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError,"digest differs"):
                package.package(native, base / "output", vsix_dir=base, installer_dir=base)
            self.assertFalse((base / "output").exists())

    def test_one_manual_covers_every_target_and_the_existing_vsix(self):
        files = package.manual(TRIM_VERSION)
        self.assertEqual(set(files), {"README.txt", "manual.html"})
        text = files["README.txt"].decode("ascii")
        self.assertIn("Extract the whole ZIP", text)
        for command in (r".\rk.cmd open", "./rk open", r".\rk.cmd service stop", "./rk service stop"):
            self.assertIn(command, text)
        for heading in ("If you already installed the VS Code extension", "Use the portable ZIP",
                        "If an upgrade stops", "Moving from AIRK 1.9"):
            self.assertIn(heading, text)
            self.assertIn(heading.encode(), files["manual.html"])
        self.assertIn(".airk-portable", text)
        self.assertNotIn("@VERSION@", text)
        for retired in ("service setup", "airk library", "airk workbench", "agents connect"):
            self.assertNotIn(retired, text)

if __name__ == "__main__":unittest.main()
