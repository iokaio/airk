# SPDX-License-Identifier: Apache-2.0
import importlib.util
import json
from pathlib import Path
import shutil
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("release", Path(__file__).parents[1] / "verify-extension-release.py")
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)
COMMIT = "a" * 40
_fixtures = importlib.util.spec_from_file_location("universal_fixtures", Path(__file__).with_name("test_package_extension.py"))
universal = importlib.util.module_from_spec(_fixtures)
_fixtures.loader.exec_module(universal)


targets = release.targets
VERSION = "1.9.201"
PLATFORMS = {"x86_64-pc-windows-msvc": "win32-x64", "x86_64-unknown-linux-gnu": "linux-x64",
             "aarch64-apple-darwin": "darwin-arm64", "x86_64-apple-darwin": "darwin-x64"}


def packages(root, channel="stable"):
    """Four real target packages around fictional installers; the packager checks each one."""
    base, archive = universal.universal_candidate(root / "base", version=VERSION, preview=channel == "preview",
                                                  commit=COMMIT)
    directory = root / "packages"
    directory.mkdir()
    for target, platform in PLATFORMS.items():
        setup = root / "setup" / target
        setup.mkdir(parents=True)
        name = targets.standalone.artifact(VERSION, target)
        (setup / name).write_bytes(b"fictional installer for " + target.encode())
        suffix = ".exe" if platform == "win32-x64" else ""
        installer = {"target": target, "version": VERSION, "commit": COMMIT, "artifact": name,
                     "artifact_sha256": targets.sha256(setup / name),
                     "installer_kind": targets.standalone.TARGETS[target][2],
                     "payload": {"payload/service/airksvc" + suffix: "1" * 64, "payload/bin/airk" + suffix: "2" * 64}}
        targets.package(setup, directory / platform, target=target, commit=COMMIT, version=VERSION, channel=channel,
                        tree=universal.TREE, base_receipt=base, base_archive=archive, installer=installer)
    return directory


def workspace():
    base = release.ROOT / "artifacts"
    base.mkdir(exist_ok=True)
    return tempfile.TemporaryDirectory(dir=base, prefix="extension-release-")


class ReleaseContracts(unittest.TestCase):
    def test_a_release_is_exactly_one_vsix_for_each_target(self):
        for channel in ("preview", "stable"):
            with self.subTest(channel=channel), workspace() as temporary:
                directory = packages(Path(temporary), channel)
                self.assertEqual(
                    sorted(release.verify(directory, COMMIT, VERSION, channel)),
                    sorted(str((directory / platform / f"airk-{VERSION}-{platform}.vsix").resolve())
                           for platform in PLATFORMS.values()))
                with self.assertRaisesRegex(ValueError, "identity/channel/lock"):
                    release.verify(directory, "c" * 40, VERSION, channel)
                with self.assertRaisesRegex(ValueError, "identity/channel/lock"):
                    release.verify(directory, COMMIT, VERSION, "stable" if channel == "preview" else "preview")
                shutil.copytree(directory / "win32-x64", directory / "second")
                with self.assertRaisesRegex(ValueError, "exactly one VSIX for each"):
                    release.verify(directory, COMMIT, VERSION, channel)
                shutil.rmtree(directory / "second")
                shutil.rmtree(directory / "darwin-x64")
                with self.assertRaisesRegex(ValueError, "exactly one VSIX for each"):
                    release.verify(directory, COMMIT, VERSION, channel)

    def test_one_damaged_package_fails_the_whole_set(self):
        cases = {
            "retired native payload": (lambda r, a: r["payload"].update({"native/runtime/airk.exe": "0" * 64}), "native_entry"),
            "second installer": (lambda r, a: r["payload"].update({"installer/extra.exe": "0" * 64}), "native_entry"),
            "lock": (lambda r, a: r["locks"].update({"packages/vscode/package-lock.json": "0" * 64}), "identity/channel/lock"),
            "ui inventory": (lambda r, a: r.update(ui_inventory_sha256="0" * 64), "identity/channel/lock"),
            "archive bytes": (lambda r, a: a.write_bytes(a.read_bytes() + b"tampered"), "digest mismatch"),
            "platform": (lambda r, a: r.update(vsix_platform="linux-x64"), "vsix_platform"),
            "base schema": (lambda r, a: r.update(schema="airk-extension-candidate/2"), "schema_mismatch"),
        }
        with workspace() as temporary:
            directory = packages(Path(temporary))
            folder = directory / "win32-x64"
            manifest, archive = folder / "manifest.json", folder / f"airk-{VERSION}-win32-x64.vsix"
            original, packed = manifest.read_bytes(), archive.read_bytes()
            for name, (change, message) in cases.items():
                with self.subTest(name=name):
                    receipt = json.loads(original)
                    change(receipt, archive)
                    manifest.write_text(json.dumps(receipt), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, message):
                        release.verify(directory, COMMIT, VERSION, "stable")
                    manifest.write_bytes(original)
                    archive.write_bytes(packed)
            release.verify(directory, COMMIT, VERSION, "stable")
            with self.assertRaisesRegex(ValueError, "current package set"):
                release.verify(directory, COMMIT, "1.9.0", "stable")


if __name__ == "__main__":
    unittest.main()
