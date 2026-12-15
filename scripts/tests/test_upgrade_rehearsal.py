# SPDX-License-Identifier: Apache-2.0
"""Generated-package controls for rehearsal admission. No installer is launched."""

import hashlib
import importlib.util
import io
import json
from pathlib import Path
import tarfile
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("rehearse", ROOT / "scripts/upgrade-rehearsal/rehearse.py")
rehearse = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(rehearse)


class RehearsalTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory(dir=ROOT / "artifacts"))).resolve()
        self.args = SimpleNamespace(old=self.root / "old.exe", new=self.root / "new.exe",
                                    old_sha256=hashlib.sha256(b"old").hexdigest(),
                                    new_sha256=hashlib.sha256(b"new").hexdigest())
        self.args.old.write_bytes(b"old")
        self.args.new.write_bytes(b"new")
        self.probe = dict(pointer=str(self.root / "current.json"), paths=[], jobs=[], processes=[], commands=[])

    def test_valid_package_digests(self):
        self.assertEqual(rehearse.validate_packages(self.args, "exe", self.args.old_sha256),
                         (self.args.old_sha256, self.args.new_sha256))

    def test_refuses_unpublished_predecessor_digest_first(self):
        with self.assertRaisesRegex(ValueError, "published"):
            rehearse.validate_packages(self.args, "exe", "0" * 64)

    def test_refuses_altered_package_on_either_side(self):
        for path, original in [(self.args.old, b"old"), (self.args.new, b"new")]:
            with self.subTest(path=path.name):
                path.write_bytes(b"altered")
                with self.assertRaisesRegex(ValueError, "mismatch"):
                    rehearse.validate_packages(self.args, "exe", self.args.old_sha256)
                path.write_bytes(original)

    def test_refuses_wrong_kind_and_repeated_packages(self):
        with self.assertRaisesRegex(ValueError, "standalone"):
            rehearse.validate_packages(self.args, "dmg", self.args.old_sha256)
        self.args.new_sha256 = self.args.old_sha256
        with self.assertRaisesRegex(ValueError, "distinct"):
            rehearse.validate_packages(self.args, "exe", self.args.old_sha256)

    def test_refuses_occupied_account_regardless_of_indicator(self):
        self.assertIsNone(rehearse.choose_install(self.probe, None))
        for key in ("paths", "jobs", "processes", "commands"):
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "Existing AIRK"):
                rehearse.choose_install(dict(self.probe, **{key: ["occupied"]}), None)

    def test_refuses_unknown_or_wrong_explicit_install(self):
        with self.assertRaisesRegex(ValueError, "does not exist"):
            rehearse.choose_install(self.probe, self.root)
        Path(self.probe["pointer"]).touch()
        with patch.object(rehearse, "read_install", return_value={
                "locations": {"program": str(self.root)}, "version": "1.9.0"}):
            self.assertIsNotNone(rehearse.choose_install(self.probe, self.root))
            with self.assertRaisesRegex(ValueError, "exact recorded"):
                rehearse.choose_install(self.probe, self.root / "other")

    def test_refuses_pointer_with_wrong_digest(self):
        record = self.root / "install-record.json"
        record.write_text("{}", encoding="utf-8")
        pointer = Path(self.probe["pointer"])
        pointer.write_text(json.dumps({"program": str(self.root), "record": record.name,
                                       "record_sha256": "0" * 64}), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "do not agree"):
            rehearse.read_install(pointer)

    def test_linux_extraction_refuses_traversal_links_and_duplicates(self):
        for case in ("traversal", "link", "duplicate", "multiple-roots"):
            with self.subTest(case=case):
                archive = self.root / (case + ".tar.gz")
                with tarfile.open(archive, "w:gz") as package:
                    member = tarfile.TarInfo("pkg/install.sh")
                    member.size = 3
                    package.addfile(member, io.BytesIO(b"abc"))
                    extra = tarfile.TarInfo({"traversal": "pkg/../outside", "link": "pkg/link",
                                             "duplicate": "pkg/install.sh", "multiple-roots": "second/other"}[case])
                    if case == "link":
                        extra.type = tarfile.SYMTYPE
                        extra.linkname = "../outside"
                    package.addfile(extra)
                with self.assertRaisesRegex(ValueError, "unsafe Linux package"):
                    rehearse.unpack(archive, self.root / "extract")
                self.assertFalse((self.root / "extract").exists())

    def test_windows_uses_container_roots_for_data_and_cache(self):
        roots = rehearse.locations(self.root / "program", self.root, "Windows")
        self.assertEqual(roots["data"], self.root / "data-home/data/indexes")
        command = rehearse.install_command("Windows", self.args.new, roots, self.root / "upgrade.log")
        self.assertIn(f"/DATA={self.root / 'data-home'}", command)
        self.assertIn(f"/CACHE={self.root / 'cache-home'}", command)
        self.assertNotIn("/ACKNOWLEDGE-RESET=1", command)

    def test_preflight_refuses_insufficient_space_and_reused_receipt(self):
        args = self.args
        args.disposable, args.name, args.min_free_bytes = "target", "repeat", 1024
        args.human_sid, args.existing_program = None, None
        with patch.object(rehearse, "ARTIFACTS", self.root), \
             patch.object(rehearse.platform, "system", return_value="Linux"), \
             patch.object(rehearse.platform, "machine", return_value="x86_64"), \
             patch.object(rehearse.platform, "node", return_value="target"), \
             patch.object(rehearse, "validate_packages", return_value=("a", "b")), \
             patch.object(rehearse, "unix_preflight", return_value=self.probe), \
             patch.object(rehearse.mac, "native_home", return_value=self.root), \
             patch.object(rehearse.shutil, "which", side_effect=lambda name: name if name == "git" else None), \
             patch.object(rehearse.shutil, "disk_usage", return_value=SimpleNamespace(free=1024)):
            with self.assertRaisesRegex(ValueError, "Insufficient"):
                rehearse.preflight(args)
            (self.root / "upgrade-repeat").mkdir()
            with self.assertRaisesRegex(ValueError, "already in use"):
                rehearse.preflight(args)

    def test_unverified_cleanup_refuses_before_running_any_command(self):
        folder = self.root / "upgrade-existing"
        folder.mkdir()
        (folder / "receipt.json").write_text('{"admitted_existing": true}', encoding="utf-8")
        args = SimpleNamespace(disposable="target", name="existing", human_sid=None)
        with patch.object(rehearse, "ARTIFACTS", self.root), \
             patch.object(rehearse.platform, "node", return_value="target"), \
             patch.object(rehearse.platform, "system", return_value="Linux"), \
             patch.object(rehearse, "unix_preflight", return_value=self.probe), \
             patch.object(rehearse.mac, "Commands") as commands:
            with self.assertRaisesRegex(ValueError, "operator-supplied"):
                rehearse.cleanup(args)
        commands.assert_not_called()

    def test_wrong_host_refuses_before_package_and_os_probes(self):
        self.args.disposable = "another-target"
        with patch.object(rehearse.platform, "system", return_value="Windows"), \
             patch.object(rehearse.platform, "machine", return_value="AMD64"), \
             patch.object(rehearse.platform, "node", return_value="current-target"), \
             patch.object(rehearse, "validate_packages") as verify:
            with self.assertRaisesRegex(ValueError, "disposable"):
                rehearse.preflight(self.args)
        verify.assert_not_called()


if __name__ == "__main__":
    unittest.main()
