# SPDX-License-Identifier: Apache-2.0
"""Local packages use the release writers; fictional bytes, nothing is signed or executed."""
import copy
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
import zipfile

from scripts.tests import test_package_extension as extension
from scripts.tests import test_package_portable as portable

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("package_local_tests", ROOT / "scripts/package-local.py")
local = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(local)
VERSION, COMMIT, TREE = "1.9.201", "c" * 40, "d" * 40
PLACES = {"x86_64-pc-windows-msvc": ("exe", {"airksvc.exe": "service/airksvc.exe", "airk.exe": "bin/airk.exe"}),
          "x86_64-unknown-linux-gnu": ("tar.gz", {"airksvc": "service/airksvc", "airk": "bin/airk"}),
          "aarch64-apple-darwin": ("dmg", {name: name for name in ("AIRK.app/Contents/MacOS/airksvc",
                                                                  "AIRK.app/Contents/MacOS/airk")})}


def sha(data):
    return hashlib.sha256(data).hexdigest()


class LocalPackages(unittest.TestCase):
    def setUp(self):
        base = ROOT / "artifacts"
        base.mkdir(exist_ok=True)
        holder = tempfile.TemporaryDirectory(dir=base, prefix="local-packages-")
        self.addCleanup(holder.cleanup)
        self.root = Path(holder.name)

    def inputs(self, name, target, channel="stable"):
        """A sealed pair, its installer with the receipt of that platform's builder, and a base VSIX."""
        root = self.root / name
        root.mkdir()
        _, candidate = portable.candidate(root, target=target)
        files, (extension_name, places) = candidate["payload"], PLACES[target]
        installer = root / f"built-setup.{extension_name}"
        installer.write_bytes(b"fictional installer")
        legal = ("LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md")
        placed = {places.get(name, "notices/" + name if name in legal else name): digest
                  for name, digest in files.items()}
        if "windows" in target:
            placed["notices/inno-setup/LICENSE.txt"] = "2" * 64
        if "windows" in target:
            receipt = {"schema": "airk-local-service-installer/1", "result": "built", "signed": True,
                       "installer_sha256": sha(installer.read_bytes()),
                       "files": {name: {"sha256": digest, "bytes": 1} for name, digest in placed.items()}}
        elif "linux" in target:
            receipt = {"schema": "airk-standalone-installer/1", "artifact_sha256": sha(installer.read_bytes()),
                       "signing": {"platform": "Linux", "trust": "unsigned"},
                       "payload": {"payload/" + name: digest for name, digest in placed.items()}}
        else:
            receipt = {"signed_distribution": False, "native_manifest_sha256": "1" * 64,
                       "sha256": sha(installer.read_bytes()),
                       "payload": {"payload/" + name: digest for name, digest in placed.items()}}
        receipt.update(target=target, version=VERSION)
        receipt["source_commit" if "apple" in target else "commit"] = COMMIT
        base_receipt, base_archive = extension.universal_candidate(root / "base", version=VERSION, commit=COMMIT,
                                                                   tree=TREE, preview=channel == "preview")
        return dict(target=target, version=VERSION, commit=COMMIT, tree=TREE, source=candidate["source"], channel=channel,
                    runtime=root / "runtime", installer=installer, installer_receipt=receipt,
                    base_receipt=base_receipt, base_archive=base_archive), files

    def test_each_platform_gets_a_complete_package_set_around_one_installer(self):
        for target, platform, signed in (("x86_64-pc-windows-msvc", "win32-x64", True),
                                         ("x86_64-unknown-linux-gnu", "linux-x64", False),
                                         ("aarch64-apple-darwin", "darwin-arm64", False)):
            with self.subTest(target=target):
                inputs, files = self.inputs(platform, target)
                output = self.root / (platform + "-out")
                result = local.package(output, **inputs)
                self.assertEqual(result, json.loads((output / "packages.json").read_text(encoding="utf-8")))
                self.assertEqual(result["installer_signed"], signed)
                suffix = PLACES[target][0]
                self.assertEqual([row["file"] for row in result["packages"]], [
                    f"installer/airk-1.9.201-{target}-installer.{suffix}", f"vsix/airk-1.9.201-{platform}.vsix",
                    f"portable/publish/airk-1.9.201-{target}-portable.zip"])
                for row in result["packages"]:
                    data = (output / row["file"]).read_bytes()
                    self.assertEqual((row["bytes"], row["sha256"]), (len(data), sha(data)))
                installer, vsix, archive = [output / row["file"] for row in result["packages"]]
                with zipfile.ZipFile(vsix) as package:
                    self.assertEqual(package.read(f"extension/installer/{installer.name}"), b"fictional installer")
                with zipfile.ZipFile(archive) as package:
                    self.assertEqual(package.read(f"extension/{vsix.name}"), vsix.read_bytes())
                    for name, digest in files.items():
                        self.assertEqual(sha(package.read("runtime/" + name)), digest)

    def test_inputs_that_do_not_belong_together_stop_before_any_output(self):
        inputs, _ = self.inputs("mismatch", "x86_64-pc-windows-msvc")
        def receipt(**changes):
            return {**inputs, "installer_receipt": {**copy.deepcopy(inputs["installer_receipt"]), **changes}}
        files = copy.deepcopy(inputs["installer_receipt"]["files"])
        files["bin/airk.exe"]["sha256"] = "0" * 64
        # Both program images still match. Only a supporting file differs, is missing or is added.
        notice, missing, more = (copy.deepcopy(inputs["installer_receipt"]["files"]) for _ in range(3))
        notice["notices/THIRD_PARTY_NOTICES.md"]["sha256"] = "0" * 64
        del missing["notices/LICENSE"]
        more["notices/other.txt"] = {"sha256": "0" * 64, "bytes": 1}
        asset = self.root / "asset.vsix"
        with zipfile.ZipFile(inputs["base_archive"]) as source, zipfile.ZipFile(asset, "w") as changed:
            for member in source.infolist():
                changed.writestr(member, source.read(member) + (b" " if member.filename == "extension/images/airk.svg" else b""))
        for name, changed, message in (
                ("installer bytes", receipt(installer_sha256="0" * 64), "Installer differs"),
                ("another pair", receipt(files=files), "different native runtime"),
                ("changed notice", receipt(files=notice), "different native runtime"),
                ("missing notice", receipt(files=missing), "different native runtime"),
                ("added file", receipt(files=more), "different native runtime"),
                ("changed UI asset", {**inputs, "base_archive": asset}, "Base VSIX comes from another source"),
                ("extension of another source",
                 {**inputs, "base_receipt": {**inputs["base_receipt"], "commit": "a" * 40, "tree": "a" * 40}},
                 "Base VSIX comes from another source"),
                ("another commit", receipt(commit="a" * 40), "another commit"),
                ("another version", receipt(version="1.9.202"), "another target or version"),
                ("another target", receipt(target="x86_64-unknown-linux-gnu"), "another target or version"),
                ("failed build", receipt(result="failed"), "did not finish"),
                ("unknown receipt", receipt(schema="airk-other/1"), "Unknown installer receipt"),
                ("another source", {**inputs, "source": {"sha256": "0" * 64, "files": 4}}, "build receipt differs"),
                ("older version", {**inputs, "version": "1.9.0"}, "does not use target packages")):
            output = self.root / "refused"
            with self.subTest(name=name):
                with self.assertRaisesRegex(ValueError, message):
                    local.package(output, **changed)
                self.assertFalse(output.exists())

    def test_base_extension_of_the_other_channel_is_refused(self):
        inputs, _ = self.inputs("channel", "x86_64-unknown-linux-gnu", channel="preview")
        with self.assertRaisesRegex(ValueError, "channel"):
            local.package(self.root / "other", **{**inputs, "channel": "stable"})


if __name__ == "__main__":
    unittest.main()
