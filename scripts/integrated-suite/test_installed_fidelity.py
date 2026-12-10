# SPDX-License-Identifier: Apache-2.0
"""Independent candidate identity and pixel comparison controls for installed review."""
import importlib.util
from pathlib import Path
import tempfile
import unittest

from PIL import Image

path = Path(__file__).resolve().parents[1] / "ui-review" / "installed-fidelity.py"
spec = importlib.util.spec_from_file_location("installed_fidelity", path)
fidelity = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fidelity)


class InstalledFidelity(unittest.TestCase):
    def test_pairs_require_one_source_version_and_installed_cli(self):
        browser = {"source": "a" * 40, "version": "1.8.230", "installed_cli_sha256": "B" * 64}
        editor = {"source": browser["source"], "service": "1.8.230", "candidate": "1.8.230",
                  "versionSkew": False, "installedCliSha256": "b" * 64, "candidateSha256": "c" * 64}
        self.assertEqual(fidelity.candidate_identity(browser, editor)["vsix_sha256"], "c" * 64)
        for changed in ({"source": "d" * 40}, {"candidate": "1.9.0"}, {"versionSkew": True},
                        {"installedCliSha256": "e" * 64}, {"candidateSha256": ""}):
            with self.subTest(changed=changed), self.assertRaisesRegex(ValueError, "fidelity_"):
                fidelity.candidate_identity(browser, dict(editor, **changed))

    def test_difference_preserves_dimension_change_and_changed_pixel(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            actual, design = root / "actual.png", root / "design.png"
            capture = Image.new("RGB", (7, 4))
            capture.putpixel((1, 2), (255, 0, 0))
            capture.save(actual)
            Image.new("RGB", (4, 5)).save(design)
            row = fidelity.pair(actual, design, root, "comparison")
            self.assertEqual(row["compared_size"], [4, 4])
            self.assertEqual(row["changed_bounds"], (1, 2, 2, 3))
            self.assertNotEqual(row["actual_sha256"], row["reference_sha256"])
            with Image.open(root / row["pair"]) as side_by_side:
                self.assertEqual(side_by_side.size, (23, 5))
