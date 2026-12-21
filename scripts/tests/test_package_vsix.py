# SPDX-License-Identifier: Apache-2.0
"""A target VSIX is refused when any one of its own members is wrong; fictional bytes only."""
import copy
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
import zipfile

from scripts.tests import test_package_extension as extension

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("package_vsix_tests", ROOT / "scripts/package-vsix.py")
vsix = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(vsix)
VERSION, COMMIT, TREE, TARGET = "1.9.201", "c" * 40, "d" * 40, "x86_64-pc-windows-msvc"
INSTALLER = f"airk-{VERSION}-{TARGET}-installer.exe"
TYPES = "[Content_Types].xml"
SETUP, GUIDE = "extension/installer/setup.json", "extension/installer/guide.md"


class TargetVsix(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        (ROOT / "artifacts").mkdir(exist_ok=True)
        holder = tempfile.TemporaryDirectory(dir=ROOT / "artifacts", prefix="package-vsix-")
        cls.addClassCleanup(holder.cleanup)
        cls.root = Path(holder.name)
        base_receipt, cls.base = extension.universal_candidate(cls.root / "base", version=VERSION, commit=COMMIT, tree=TREE,
                                                               preview=False)
        installers = cls.root / "installer"
        installers.mkdir()
        (installers / INSTALLER).write_bytes(b"MZ fictional installer")
        cls.digest = hashlib.sha256(b"MZ fictional installer").hexdigest()
        cls.pair = {"airk": {"name": "airksvc.exe", "sha256": "1" * 64}, "airkctl": {"name": "airk.exe", "sha256": "2" * 64}}
        cls.receipt = vsix.package(
            installers, cls.root / "vsix", target=TARGET, commit=COMMIT, version=VERSION, channel="stable", tree=TREE,
            base_receipt=base_receipt, base_archive=cls.base,
            installer={"target": TARGET, "version": VERSION, "commit": COMMIT, "artifact": INSTALLER,
                       "artifact_sha256": cls.digest, "installer_kind": "windows_inno",
                       "payload": {"payload/service/airksvc.exe": "1" * 64, "payload/bin/airk.exe": "2" * 64}})
        cls.archive = cls.root / "vsix" / cls.receipt["archive"]

    def verify(self, archive, receipt):
        vsix.verify_archive(archive, receipt, "stable", pair=self.pair, base_archive=self.base)

    def changed(self, name, change):
        """The package with one change, and a receipt that was resealed for every changed member."""
        with zipfile.ZipFile(self.archive) as source:
            members = [(member, source.read(member)) for member in source.infolist()]
        members = change(members)
        path, receipt = self.root / (name + ".vsix"), copy.deepcopy(self.receipt)
        with zipfile.ZipFile(path, "w") as output:
            for member, data in members:
                output.writestr(member, data)
                relative = member.filename.removeprefix("extension/")
                if relative in receipt["payload"]:
                    receipt["payload"][relative] = hashlib.sha256(data).hexdigest()
        receipt["archive_bytes"] = path.stat().st_size
        return path, receipt

    def test_the_package_is_the_tested_extension_plus_three_setup_files(self):
        self.verify(self.archive, self.receipt)
        with zipfile.ZipFile(self.archive) as target, zipfile.ZipFile(self.base) as base:
            added = set(target.namelist()) - set(base.namelist())
            self.assertEqual(added, {SETUP, GUIDE, "extension/installer/" + INSTALLER})
            unchanged = set(base.namelist()) - {"extension.vsixmanifest", "[Content_Types].xml"}
            self.assertTrue(all(target.read(name) == base.read(name) for name in unchanged))
            setup = json.loads(target.read(SETUP))
        self.assertEqual((setup["platform"], setup["installer"]["sha256"], setup["pair"]), ("win32-x64", self.digest, self.pair))
        self.assertEqual(setup["installer"]["signature"]["kind"], "authenticode")
        self.assertEqual(self.receipt["archive_bytes"], self.archive.stat().st_size)

    def test_one_wrong_member_refuses_a_resealed_package(self):
        def replace(name, edit):
            return lambda members: [(member, edit(data) if member.filename == name else data) for member, data in members]

        def setup(edit):
            def rewrite(data):
                document = json.loads(data)
                edit(document)
                return vsix.encode(document)
            return replace(SETUP, rewrite)

        def mode(name, value):
            def rewrite(members):
                for member, _ in members:
                    if member.filename == name:
                        member.external_attr = value << 16
                return members
            return rewrite
        cases = {
            "private-file": (lambda members: [*members, (zipfile.ZipInfo("extension/.env"), b"x")], "roster differs"),
            "no-guide": (lambda members: [row for row in members if row[0].filename != GUIDE], "roster differs"),
            "executable": (mode(GUIDE, 0o100755), "not a plain file"),
            "link": (mode(GUIDE, 0o120644), "not a plain file"),
            "no-file-type": (mode("extension.vsixmanifest", 0o644), "not a plain file"),
            "malformed-types": (replace(TYPES, lambda data: data.replace(b"</Types>", b"")), "malformed .Content_Types"),
            "malformed-manifest": (replace("extension.vsixmanifest", lambda data: data[:-9]), "malformed extension.vsix"),
            "untyped-file": (replace(TYPES, lambda data: data.replace(b'Extension=".exe"', b'Extension=".com"')),
                             "content types do not describe"),
            "other-element": (replace(TYPES, lambda data: data.replace(b"</Types>", b'<Override PartName="/x" ContentType="y"/></Types>')),
                              "content types do not describe"),
            "changed-type": (replace(TYPES, lambda data: data.replace(b"application/json", b"text/html")),
                             "changed the tested content types"),
            "other-version": (setup(lambda facts: facts.update(version="1.9.200")), "setup facts differ"),
            "other-pair": (setup(lambda facts: facts["pair"]["airk"].update(sha256="3" * 64)), "setup facts differ"),
            "download": (setup(lambda facts: facts.update(url="https://example.invalid")), "setup facts differ"),
            "old-guide": (replace(GUIDE, lambda data: data + b"more"), "guide differs from its source"),
            "other-platform": (replace("extension.vsixmanifest", lambda data: data.replace(b"win32-x64", b"linux-x64")),
                               "identity, version or platform differs"),
        }
        for name, (change, reason) in cases.items():
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, reason):
                self.verify(*self.changed(name, change))

    def test_the_recorded_archive_size_is_the_measured_size(self):
        with self.assertRaisesRegex(ValueError, "size differs from its receipt"):
            self.verify(self.archive, {**self.receipt, "archive_bytes": self.receipt["archive_bytes"] + 1})

    def test_a_member_that_its_receipt_does_not_name_is_refused(self):
        path, _ = self.changed("unsealed", lambda members: [
            (member, data + b"\n" if member.filename == "extension/package.json" else data) for member, data in members])
        with self.assertRaisesRegex(ValueError, "member differs: extension/package.json"):
            self.verify(path, {**self.receipt, "archive_bytes": path.stat().st_size})


if __name__ == "__main__":
    unittest.main()
