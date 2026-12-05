# SPDX-License-Identifier: Apache-2.0
"""Require a pinned scoring smoke test before the Windows launcher runs it."""
import importlib.util
import io
from pathlib import Path
import sys
import unittest
from unittest.mock import Mock, patch

SCRIPTS = Path(__file__).resolve().parents[1] / "workbench-scoring"
TEST = "service_runtime::workbench_scoring::smoke::score_frozen_pairs_in_service"
SPEC = importlib.util.spec_from_file_location("scoring_smoke_launcher", SCRIPTS / "launch_smoke.py")
LAUNCHER = importlib.util.module_from_spec(SPEC)
with patch.object(sys, "path", [str(SCRIPTS), *sys.path]):
    SPEC.loader.exec_module(LAUNCHER)


class SmokeSelectionTests(unittest.TestCase):
    def list_tests(self, output, *, successful=True):
        owner = Mock()
        owner.successful.return_value = successful
        owner.plain.return_value.open.return_value = io.BytesIO(output)
        return owner

    def test_one_exact_ignored_test_is_required(self):
        image = Path("scoring-fixture.exe")
        output = Path("fixture-output")
        owner = self.list_tests(f"{TEST}: test\n\n1 test, 0 benchmarks\n".encode("ascii"))

        LAUNCHER.require_smoke_selection(owner, image, output, {})

        owner.run_owned.assert_called_once_with(
            [image, "--exact", TEST, "--ignored", "--list"],
            output, output / "service-selection.log", 30, {},
        )

    def test_empty_wrong_or_ambiguous_selection_refuses(self):
        for output in (
            b"0 tests, 0 benchmarks\n",
            b"unrelated::score_frozen_pairs_in_service: test\n",
            f"{TEST}: test\n{TEST}: test\n".encode("ascii"),
        ):
            with self.subTest(output=output), self.assertRaisesRegex(ValueError, "Expected exactly one"):
                LAUNCHER.require_smoke_selection(self.list_tests(output), Path("scoring.exe"), Path("run"), {})

    def test_failed_listing_refuses_even_with_the_expected_test_name(self):
        owner = self.list_tests(f"{TEST}: test\n".encode("ascii"), successful=False)
        with self.assertRaisesRegex(ValueError, "Could not list"):
            LAUNCHER.require_smoke_selection(owner, Path("scoring.exe"), Path("run"), {})
        owner.plain.assert_not_called()
