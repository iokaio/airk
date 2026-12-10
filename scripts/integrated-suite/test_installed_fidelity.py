# SPDX-License-Identifier: Apache-2.0
"""Independent candidate identity and pixel comparison controls for installed review."""
import importlib.util
import json
import sys
from unittest.mock import patch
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
        browser = {"source": "a" * 40, "installId": "e" * 32, "version": "1.8.230", "installed_cli_sha256": "B" * 64}
        editor = {"source": browser["source"], "installId": browser["installId"], "service": "1.8.230", "candidate": "1.8.230",
                  "versionSkew": False, "installedCliSha256": "b" * 64, "candidateSha256": "c" * 64}
        self.assertEqual(fidelity.candidate_identity(browser, editor)["vsix_sha256"], "c" * 64)
        for changed in ({"source": "d" * 40}, {"installId": "f" * 32}, {"candidate": "1.9.0"}, {"versionSkew": True},
                        {"installedCliSha256": "e" * 64}, {"candidateSha256": ""}):
            with self.subTest(changed=changed), self.assertRaisesRegex(ValueError, "fidelity_"):
                fidelity.candidate_identity(browser, dict(editor, **changed))

    def test_each_role_board_and_required_desktop_surface_has_a_comparison(self):
        boards = {p.stem for p in (fidelity.DESIGN / "images2").glob("*.png")}
        self.assertEqual(len(boards), 14)
        self.assertEqual({board for board, *_ in fidelity.ROLE_SURFACES}, boards)
        self.assertTrue({"overview", "index-library", "records", "logs", "service", "record-note", "role-compose"}
                        <= {stem for _, _, stem, _ in fidelity.CASES})
        for _, _, _, reference in fidelity.CASES:
            self.assertTrue((fidelity.DESIGN / reference).is_file(), reference)

    def test_review_output_distinguishes_installed_components_and_full_role_scenes(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            browser, editor, design, boards, output = (root / n for n in ("browser", "editor", "design", "boards", "out"))
            for folder in (browser, editor, design, boards):
                folder.mkdir()
            image = Image.new("RGB", (4, 3), "white")

            def png(file):
                file.parent.mkdir(parents=True, exist_ok=True)
                image.save(file)

            cases = set()
            catalog = list(fidelity.CASES)
            for board, group, stem, label in fidelity.ROLE_SURFACES:
                catalog.append((label, group, stem, "images2/" + board + ".png"))
                for mode in ("light", "dark"):
                    png(boards / f"{board}-web-{mode}.png")
            for _, group, stem, reference in catalog:
                png(design / reference)
                if group == "editor":
                    for mode in ("airk", "vscode"):
                        png(editor / "13.14" / f"workbench-{stem}-{mode}.png")
                else:
                    cases.add(group)
                    for mode in ("light", "dark"):
                        png(browser / group / f"{stem}-1440x900-{mode}.png")
            identity = {"source": "a" * 40, "installId": "b" * 32}
            (browser / "summary.json").write_text(json.dumps(dict(identity, version="1.8.230",
                installed_cli_sha256="c" * 64, results=[{"id": case, "verdict": "PASS"} for case in cases])))
            (editor / "summary.json").write_text(json.dumps(dict(identity, service="1.8.230", candidate="1.8.230",
                versionSkew=False, installedCliSha256="c" * 64, candidateSha256="d" * 64,
                result=[{"id": "13.14", "result": "pass"}])))
            argv = ["fidelity", "--browser", str(browser), "--editor", str(editor),
                    "--i4-role-boards", str(boards), "--output", str(output)]
            with patch.object(fidelity, "DESIGN", design), patch.object(sys, "argv", argv):
                fidelity.main()
            report = json.loads((output / "report.json").read_text())
            self.assertEqual(report["verdict"], "REVIEW_REQUIRED")
            self.assertEqual(len(report["pairs"]), 2 * len(catalog))
            self.assertEqual(len(report["i4_role_pairs"]), 28)
            self.assertTrue(all(row["reference_appearance"] == "light board only" for row in report["i4_role_pairs"]))
            self.assertIn("Full role scenes from the I4 development fixture", (output / "review.md").read_text())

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
