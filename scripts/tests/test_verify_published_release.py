# SPDX-License-Identifier: Apache-2.0
"""Consumer verification of published releases; fictional bytes, nothing is executed."""
import importlib.util
import json
from pathlib import Path
import shutil
import io
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import zipfile

if __package__:
    from . import test_github_release as fixtures
else:
    import test_github_release as fixtures

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("verify_published_release", ROOT / "scripts/verify-published-release.py")
published = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(published)
VERSION, COMMIT = fixtures.VERSION, fixtures.COMMIT
TARGETS = {"win32-x64": "x86_64-pc-windows-msvc", "linux-x64": "x86_64-unknown-linux-gnu",
           "darwin-x64": "x86_64-apple-darwin", "darwin-arm64": "aarch64-apple-darwin"}
CONTAINS_INSTALLER = "the VS Code package holds its listed files and exactly the standalone installer"
PORTABLE = "portable ZIP matches the published native pair and VS Code package"


class PublishedRelease(unittest.TestCase):
    def setUp(self):
        holder = fixtures.workspace()
        self.addCleanup(holder.cleanup)
        self.root = Path(holder.name)
        context = patch.dict("os.environ", {"GITHUB_REF": "refs/heads/main"})
        context.start()
        self.addCleanup(context.stop)
        fixtures.use_own_screenshots(self, fixtures.release)

    def published_set(self, name, channel="stable"):
        """One complete release from the real packagers and release assembly."""
        root = self.root / name
        root.mkdir()
        maker = fixtures.SplitReleaseContracts()
        inputs, producer = maker.split_inputs(root, channel)
        maker.assemble(inputs, root / "out", channel, producer)
        return root / "out"

    def reseal(self, bundle):
        """Record changed bytes everywhere, so only the checks between packages can object."""
        record = json.loads((bundle / "release.json").read_text())
        record["assets"] = {name: fixtures.release.digest(bundle / name) for name in record["assets"]}
        (bundle / "release.json").write_text(json.dumps(record))
        fixtures.reseal(bundle)

    def change_json(self, path, change):
        document = json.loads(path.read_text())
        change(document)
        path.write_text(json.dumps(document))

    def test_older_release_is_refused_before_reading_any_packages(self):
        for version in ("1.8.24", "1.9.0", "1.9.200"):
            with self.subTest(version=version), self.assertRaisesRegex(ValueError, "current package set"):
                published.verify(self.root, version, "win32-x64")

    def test_complete_releases_pass_for_each_channel_and_platform(self):
        for channel in ("stable", "preview"):
            bundle = self.published_set(channel, channel)
            for platform, target in TARGETS.items():
                with self.subTest(platform=platform, channel=channel):
                    result = published.verify(bundle, VERSION, platform, COMMIT)
                    self.assertEqual(result["failed"], [])
                    for passed in (CONTAINS_INSTALLER, PORTABLE, "installer places both tested images",
                                   "both images (airksvc and airk) match the native manifest"):
                        self.assertIn(passed, result["passed"])
                    self.assertEqual((result["vsix_sha256"], result["installer_sha256"], result["portable_sha256"]), tuple(
                        fixtures.release.digest(bundle / name) for name in (
                            f"airk-{VERSION}-{platform}.vsix", fixtures.release.standalone.artifact(VERSION, target),
                            f"airk-{VERSION}-{target}-portable.zip")))
                    self.assertEqual(any("Windows/macOS installer" in item for item in result["not_verified"]),
                                     platform != "linux-x64")

    def test_a_missing_package_stops_the_check(self):
        bundle = self.published_set("missing")
        for name in (f"airk-{VERSION}-win32-x64.vsix", f"airk-{VERSION}-x86_64-pc-windows-msvc-installer.exe",
                     f"airk-{VERSION}-x86_64-pc-windows-msvc-portable.zip"):
            with self.subTest(name=name):
                held = self.root / "held"
                shutil.move(bundle / name, held)
                with self.assertRaises(FileNotFoundError):
                    published.verify(bundle, VERSION, "win32-x64")
                shutil.move(held, bundle / name)

    def test_packages_that_do_not_belong_together_fail(self):
        original = self.published_set("original")
        windows, linux = TARGETS["win32-x64"], TARGETS["linux-x64"]
        def other_installer(bundle):
            name = f"airk-{VERSION}-{windows}-installer"
            (bundle / f"{name}.exe").write_bytes(b"another signed installer")
            self.change_json(bundle / f"{name}.manifest.json", lambda document: document.update(
                artifact_sha256=fixtures.release.digest(bundle / f"{name}.exe")))
        def changed_vsix(bundle):
            path = bundle / f"airk-{VERSION}-win32-x64.vsix"
            with zipfile.ZipFile(path, "a") as archive:
                archive.writestr("extension/native/airk.exe", b"MZ")
            self.change_json(bundle / f"{path.name}-manifest.json", lambda document: document.update(
                archive_sha256=fixtures.release.digest(path), archive_bytes=path.stat().st_size))
        def changed_portable(bundle):
            path = bundle / f"airk-{VERSION}-{windows}-portable.zip"
            with zipfile.ZipFile(path, "a") as archive:
                archive.writestr("extra.txt", b"unlisted")
            self.change_json(bundle / f"airk-{VERSION}-{windows}-portable.manifest.json", lambda document: document.update(
                archive_sha256=fixtures.release.digest(path), archive_bytes=path.stat().st_size))
        def another_pair(bundle):
            self.change_json(bundle / f"airk-{VERSION}-{windows}-installer.manifest.json",
                             lambda document: document.update(runtime_install_sha256="0" * 64))
        def no_inventory(bundle):
            self.change_json(bundle / f"airk-{VERSION}-{windows}-installer.manifest.json",
                             lambda document: document.update(payload_schema=None))
        def pair_drift(bundle):
            self.change_json(bundle / f"airk-{VERSION}-{windows}.native-manifest.json",
                             lambda document: document.update(airkctl_sha256="1" * 64))
        def swapped_images(bundle):
            def swap(document):
                files = document["payload"]
                service, cli = "payload/service/airksvc.exe", "payload/bin/airk.exe"
                files[service], files[cli] = files[cli], files[service]
            self.change_json(bundle / f"airk-{VERSION}-{windows}-installer.manifest.json", swap)
        def rewritten(bundle, edit):
            """The same Linux archive with changed members, and a manifest that names its new digest."""
            path = bundle / f"airk-{VERSION}-{linux}-installer.tar.gz"
            with tarfile.open(path) as archive:
                members = [(member, archive.extractfile(member).read()) for member in archive]
            with tarfile.open(path, "w:gz") as archive:
                for member, data in edit(members):
                    archive.addfile(member, io.BytesIO(data))
            self.change_json(bundle / f"airk-{VERSION}-{linux}-installer.manifest.json", lambda document: document.update(
                artifact_sha256=fixtures.release.digest(path)))
        def duplicate_member(bundle):
            rewritten(bundle, lambda members: [*members, members[-1]])
        def wrong_mode(bundle):
            def edit(members):
                for member, _ in members:
                    if member.name.endswith("/install.sh"):
                        member.mode = 0o644
                return members
            rewritten(bundle, edit)
        def extra_member(bundle):
            path = bundle / f"airk-{VERSION}-{linux}-installer.tar.gz"
            with tempfile.TemporaryDirectory(dir=self.root) as scratch:
                with tarfile.open(path) as archive:
                    archive.extractall(scratch, filter="data")
                folder, = Path(scratch).iterdir()
                (folder / "payload/extra").write_bytes(b"unlisted")
                with tarfile.open(path, "w:gz") as archive:
                    for member in sorted(item for item in folder.rglob("*") if item.is_file()):
                        archive.add(member, member.relative_to(scratch).as_posix())
            self.change_json(bundle / f"airk-{VERSION}-{linux}-installer.manifest.json", lambda document: document.update(
                artifact_sha256=fixtures.release.digest(path)))
        for change, platform, expected in (
                (other_installer, "win32-x64", CONTAINS_INSTALLER), (changed_vsix, "win32-x64", CONTAINS_INSTALLER),
                (changed_portable, "win32-x64", PORTABLE),
                (another_pair, "win32-x64", "installer was packaged from this release's service pair"),
                (no_inventory, "win32-x64", "installer pins its service payload inventory"),
                (pair_drift, "win32-x64", "both images (airksvc and airk) match the native manifest"),
                (swapped_images, "win32-x64", "installer places both tested images"),
                (extra_member, "linux-x64", "installer archive files match the installer manifest"),
                (duplicate_member, "linux-x64", "installer archive files match the installer manifest"),
                (wrong_mode, "linux-x64", "installer archive files match the installer manifest")):
            with self.subTest(change=change.__name__):
                bundle = self.root / change.__name__
                shutil.copytree(original, bundle)
                change(bundle)
                self.reseal(bundle)
                failed = published.verify(bundle, VERSION, platform)["failed"]
                self.assertTrue(any(expected in failure for failure in failed), failed)

    def test_bytes_that_differ_from_the_published_record_fail(self):
        bundle = self.published_set("record")
        name = f"airk-{VERSION}-x86_64-unknown-linux-gnu-portable.zip"
        with (bundle / name).open("ab") as archive:
            archive.write(b"changed after publication")
        failed = published.verify(bundle, VERSION, "linux-x64", "b" * 40)["failed"]
        for expected in (f"{name} matches SHA256SUMS", f"{name} matches release.json", PORTABLE,
                         "release commit matches the expected source commit"):
            self.assertIn(expected, failed)


if __name__ == "__main__":
    unittest.main()
