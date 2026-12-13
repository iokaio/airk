# SPDX-License-Identifier: Apache-2.0
"""Independent controls for the Workbench Help build gate."""
from contextlib import redirect_stderr, redirect_stdout
import importlib.util
from io import StringIO
from pathlib import Path
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "workbench_help_check", ROOT / "scripts/dev/check-workbench-help.py")
GATE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GATE)


class WorkbenchHelpCoverageTests(unittest.TestCase):
    def setUp(self):
        self.identity = "airk.workbench2.searchSelection"
        self.production = {"vscode_command": [self.identity]}
        self.expected = [{"kind": "vscode_command", "id": self.identity,
                          "topic": "workbench-search", "section": "search-and-open-a-source"}]
        self.native = {"topics": [{"id": "workbench-search", "title": "Search",
                                   "text": "### Search and open a source"}]}
        self.published = {"topics": [{"id": "workbench-search", "body":
                                      "# Search\n\n### Search and open a source"}]}
        self.anchors = {"workbench-search": ["search", "search-and-open-a-source"]}

    def check(self, pending=()):
        return GATE.compare_coverage(self.expected, pending, self.production,
                                     self.published, self.native, self.anchors)

    def test_valid_registered_action_with_exact_citation(self):
        self.assertEqual(self.check(), [])

    def test_uncovered_shipped_action_fails(self):
        self.expected.clear()
        self.assertEqual(self.check(), [f"Uncovered shipped vscode_command: {self.identity}"])

    def test_action_missing_from_registry_and_help_still_fails(self):
        self.production.clear()
        self.published["topics"].clear()
        self.assertEqual(self.check(), [
            f"Expected registration is missing: vscode_command: {self.identity}",
            f"Missing or inconsistent Help mapping: vscode_command: {self.identity}",
        ])

    def test_pending_command_cannot_become_live_without_a_guide(self):
        pending = [{"kind": "cli_command", "id": "workbench", "owner": "CLI", "reason": "Pending parser"}]
        self.assertEqual(self.check(pending), [])
        self.production["cli_command"] = ["workbench"]
        self.assertEqual(self.check(pending), ["Uncovered shipped cli_command: workbench"])



class WorkbenchRouteCoverageTests(unittest.TestCase):
    def test_admitted_view_requires_screen_or_pending_row(self):
        self.assertEqual(GATE.browser_route_errors({"search", "evidence"}, ["search"], []), [
            "Admitted Workbench view needs a browser screen or pending row: evidence",
        ])

    def test_bound_screen_requires_native_admission(self):
        self.assertEqual(GATE.browser_route_errors({"search"}, ["search", "evidence"], []), [
            "Bound browser screen is not natively admitted: evidence",
        ])

    def test_bound_screen_cannot_remain_pending(self):
        pending = [{"kind": "browser_screen", "id": "evidence",
                    "owner": "WP-16", "reason": "Awaiting browser binding"}]
        self.assertEqual(GATE.browser_route_errors({"search", "evidence"}, ["search"], pending), [])
        self.assertEqual(GATE.browser_route_errors({"search", "evidence"}, ["search", "evidence"],
                                                  pending), [
            "Pending browser screen is already bound: evidence",
        ])

    def test_pending_browser_screen_requires_wp_16_owner(self):
        pending = [{"kind": "browser_screen", "id": "evidence",
                    "owner": "wrong-owner", "reason": "Awaiting browser binding"}]
        self.assertEqual(GATE.browser_route_errors({"search", "evidence"}, ["search"], pending), [
            "Pending browser screen must be owned by WP-16: evidence",
        ])

    def test_missing_or_empty_native_roster_fails(self):
        for schema in ({}, {"workbench_routes": []}):
            with self.subTest(schema=schema), patch.object(GATE, "read_json", return_value=schema):
                with self.assertRaisesRegex(ValueError, "requires a nonempty workbench_routes roster"):
                    GATE.admitted_browser_views(ROOT)


class WorkbenchHelpBuildGateTests(unittest.TestCase):
    def check_candidate(self, remove_from_production):
        read_json = GATE.read_json
        fixture = read_json(ROOT, GATE.FIXTURE)
        native = read_json(ROOT, GATE.NATIVE)
        production = GATE.production_roster(ROOT, native)
        identity = "workbench"
        row = next(item for item in fixture["expected"] if item["id"] == identity)
        if remove_from_production:
            production["cli_command"].remove(identity)
            row.pop("topic")
        else:
            fixture["expected"].remove(row)
        with (patch.object(GATE, "read_json", side_effect=lambda _root, path:
                           fixture if path == GATE.FIXTURE else read_json(ROOT, path)),
              patch.object(GATE, "production_roster", return_value=production),
              redirect_stdout(StringIO()),
              redirect_stderr(StringIO()) as diagnostics):
            outcome = GATE.run_check(ROOT)
        return outcome, diagnostics.getvalue()

    def test_build_gate_rejects_a_committed_item_without_help(self):
        outcome, diagnostics = self.check_candidate(remove_from_production=False)
        self.assertEqual(outcome, 1)
        self.assertIn("Uncovered shipped cli_command: workbench", diagnostics)

    def test_build_gate_rejects_a_removed_registration_and_a_removed_guide_mapping(self):
        outcome, diagnostics = self.check_candidate(remove_from_production=True)
        self.assertEqual(outcome, 1)
        self.assertIn("Expected registration is missing: cli_command: workbench",
                      diagnostics)
