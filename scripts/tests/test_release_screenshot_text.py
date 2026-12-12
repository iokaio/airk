# SPDX-License-Identifier: Apache-2.0
import importlib.util
import json
from pathlib import Path
import unittest

CAPTURE = Path(__file__).resolve().parents[1] / "release-screenshots"
SPEC = importlib.util.spec_from_file_location("visible_text", CAPTURE / "visible_text.py")
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


class ReleaseScreenshotTextTests(unittest.TestCase):
    def test_console_uses_the_same_visible_text_policy_as_browser_and_editor(self):
        cases = json.loads((CAPTURE / "visible-text-cases.json").read_text(encoding="utf-8"))
        forbidden = ["another catalog name"]
        for value in cases["safe"]:
            with self.subTest(value=value):
                MODULE.assert_public_text(value, forbidden, "Fixture")
        for value in cases["unsafe"]:
            with self.subTest(value=value):
                with self.assertRaisesRegex(ValueError, "^Fixture shows another catalog entry or a local path"):
                    MODULE.assert_public_text(value, forbidden, "Fixture")
