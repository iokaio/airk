# SPDX-License-Identifier: Apache-2.0
"""Fictional payloads prove packaging boundaries, never native qualification."""
import hashlib
import html
import importlib.util
import json
from pathlib import Path
import subprocess
import tarfile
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


def matching_vsix(directory):
    extension = directory / f"airk-{TRIM_VERSION}.vsix"
    extension.write_bytes(VSIX_BYTES)
    promoter = mock.Mock()
    promoter.verified_universal.return_value = (
        {"pre_release": False, "archive_sha256": hashlib.sha256(VSIX_BYTES).hexdigest()},
        extension,
    )
    module = package.module
    return mock.patch.object(
        package, "module",
        side_effect=lambda name, filename: promoter if filename == "promote-vsix.py" else module(name, filename),
    )


class PortablePackage(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        (ROOT / "artifacts").mkdir(exist_ok=True)

    def test_complete_runtime_bytes_roster_inventory_manuals_and_determinism(self):
        target = "x86_64-pc-windows-msvc"
        with tempfile.TemporaryDirectory(dir=ROOT / "artifacts") as directory:
            base = Path(directory)
            native, original = candidate(base, target=target)
            with matching_vsix(base):
                first = package.package(native, base / "first", vsix_dir=base)
                second = package.package(native, base / "second", vsix_dir=base)
            self.assertEqual(first["archive"], f"airk-{TRIM_VERSION}-{target}-portable.zip")
            self.assertEqual(first["archive_sha256"], second["archive_sha256"])
            metadata = {"README.txt", "manual.html", "payload-inventory.json", "portable-manifest.json"}
            outer = {"rk.cmd", "LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md", f"extension/airk-{TRIM_VERSION}.vsix"}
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
            native, original = candidate(base)
            pack = base / "pack"
            with self.assertRaisesRegex(ValueError, "require the matching universal VSIX"):
                package.package(native, pack)
            self.assertFalse(pack.exists())
            with matching_vsix(base):
                result = package.package(native, pack, vsix_dir=base)
            self.assertEqual(result["archive"], f"airk-{TRIM_VERSION}-x86_64-unknown-linux-gnu-portable.tar.gz")
            self.assertEqual(result["payload"][f"extension/airk-{TRIM_VERSION}.vsix"], hashlib.sha256(VSIX_BYTES).hexdigest())
            self.assertEqual(result["payload"]["LICENSE"], original["payload"]["LICENSE"])
            with tarfile.open(pack / "publish" / result["archive"], "r:gz") as archive:
                launcher = archive.getmember("rk")
                self.assertEqual(launcher.mode, 0o755)
                self.assertEqual(archive.extractfile(launcher).read(), b'#!/bin/sh\n# SPDX-License-Identifier: Apache-2.0\ncase "$0" in\n  */*) rk_dir=${0%/*} ;;\n  *) rk_dir=. ;;\nesac\nexec "$rk_dir/runtime/airk" --portable-launch "$@"\n')
                inventory = json.load(archive.extractfile("payload-inventory.json"))
                self.assertEqual(set(archive.getnames()) - {"payload-inventory.json"}, set(inventory["files"]))
                self.assertEqual(inventory["executables"], {"airk": "runtime/airksvc", "airkctl": "runtime/airk"})
                embedded = json.load(archive.extractfile("portable-manifest.json"))
                self.assertEqual(set(archive.getnames()) - {"portable-manifest.json", "payload-inventory.json"}, set(embedded["files"]))
                self.assertFalse(any(name.endswith(".safetensors") for name in archive.getnames()))
            with self.assertRaisesRegex(ValueError, "bundled VSIX differs"):
                package.verify(pack / "publish", original, package.native.sha256(native / "manifest.json"),
                               vsix_sha256="1" * 64)

    def test_current_mac_zips_bind_physical_path_instructions(self):
        for target in ("aarch64-apple-darwin", "x86_64-apple-darwin"):
            with self.subTest(target=target), tempfile.TemporaryDirectory(dir=ROOT / "artifacts") as directory:
                base = Path(directory)
                native, _ = candidate(base, target=target)
                output = base / "pack"
                with matching_vsix(base):
                    result = package.package(native, output, vsix_dir=base)
                self.assertEqual(result["archive"], f"airk-{TRIM_VERSION}-{target}-portable.zip")
                with zipfile.ZipFile(output / "publish" / result["archive"]) as archive:
                    readme = archive.read("README.txt")
                    exported_manual = archive.read("manual.html")
                    text = readme.decode("utf-8")
                    self.assertIn("Use a physical extraction path.", text)
                    self.assertIn("use /private/tmp rather than\n/tmp", text)
                    self.assertIn("./rk open", text)
                    self.assertIn("./rk service stop", text)
                    self.assertIn(b'exec "$rk_dir/runtime/AIRK.app/Contents/MacOS/airk" --portable-launch "$@"',
                                  archive.read("rk"))
                    self.assertIn(html.escape(text), exported_manual.decode("utf-8"))
                    inventory = json.loads(archive.read("payload-inventory.json"))
                    for name, content in (("README.txt", readme), ("manual.html", exported_manual)):
                        self.assertEqual(inventory["files"][name], {
                            "sha256": hashlib.sha256(content).hexdigest(), "bytes": len(content),
                        })

    def test_universal_vsix_refuses_service_model_assets(self):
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
            with self.assertRaisesRegex(ValueError, "requires a Trim package"):
                package.package(native, output)
            self.assertFalse(output.exists())
            with self.assertRaisesRegex(ValueError, "requires a Trim package"):
                package.verify(base, receipt, package.native.sha256(native / "manifest.json"))

    def test_changed_archive_and_unexpected_roster_refuse_before_output(self):
        with tempfile.TemporaryDirectory(dir=ROOT / "artifacts") as directory:
            base=Path(directory);native,receipt=candidate(base)
            (native / receipt["archive"]).write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError,"digest differs"):
                package.package(native,base / "output")
            self.assertFalse((base / "output").exists())

    def test_four_target_manuals_teach_extract_and_run(self):
        targets = (
            "x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu",
            "aarch64-apple-darwin", "x86_64-apple-darwin",
        )
        for target in targets:
            with self.subTest(target=target):
                text = package.instructions(TRIM_VERSION, target)
                self.assertIn("Extract the complete", text)
                for command in (r".\rk.cmd open", "./rk open", r".\rk.cmd service stop", "./rk service stop"):
                    self.assertIn(command, text)
                self.assertIn("Approve each source folder separately", text)
                self.assertIn(".airk-portable", text)
                self.assertNotIn("service setup", text)
                self.assertNotIn("service uninstall", text)
                self.assertNotIn("code --install-extension", text)
                self.assertEqual("/private/tmp" in text, target.endswith("apple-darwin"))

if __name__ == "__main__":unittest.main()
