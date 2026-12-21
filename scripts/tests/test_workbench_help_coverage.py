# SPDX-License-Identifier: Apache-2.0
"""Independent controls for the Help coverage gate."""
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


class HelpCoverageTests(unittest.TestCase):
    def setUp(self):
        text = "Run `airk index refresh`.\n\n### In the browser\n\nOpen **Admin**, then **Folders**."
        self.production = {"cli_command": ["index refresh"], "browser_page": ["folders"]}
        self.expected = [
            {"kind": "cli_command", "id": "index refresh", "topic": "indexing", "section": "index-a-folder"},
            {"kind": "browser_page", "id": "folders", "name": "Folders", "topic": "indexing", "section": "in-the-browser"},
        ]
        self.native = {"topics": [{"id": "indexing", "title": "Index a folder", "text": text}]}
        self.published = {"topics": [{"id": "indexing", "body": f"# Index a folder\n\n{text}"}]}
        self.anchors = {"indexing": ["index-a-folder", "in-the-browser"]}

    def check(self, gaps=()):
        return GATE.compare_coverage(self.expected, self.production, self.published, self.native, self.anchors, gaps)

    def test_a_described_command_and_page_pass(self):
        self.assertEqual(self.check(), [])

    def test_a_shipped_command_without_a_guide_fails(self):
        self.production["cli_command"].append("index purge")
        self.assertEqual(self.check(), ["Uncovered shipped cli_command: index purge"])

    def test_a_guide_must_name_the_exact_command(self):
        self.production["cli_command"] = ["index"]
        self.expected[0]["id"] = "index"
        self.assertEqual(self.check(), [])
        self.production["cli_command"] = ["index ref"]
        self.expected[0]["id"] = "index ref"
        self.assertEqual(self.check(), ["The guide indexing does not name cli_command: index ref"])

    def test_a_guide_must_name_the_page_as_the_browser_does(self):
        self.expected[1]["name"] = "Indexes"
        self.assertEqual(self.check(), ["The guide indexing does not name browser_page: folders"])

    def test_a_command_missing_from_the_product_and_from_help_fails_twice(self):
        del self.production["cli_command"]
        self.published["topics"].clear()
        self.assertEqual(self.check(), [
            "Expected registration is missing: cli_command: index refresh",
            "Missing or inconsistent Help mapping: cli_command: index refresh",
            "Missing or inconsistent Help mapping: browser_page: folders",
        ])

    def test_a_guide_or_section_that_does_not_exist_fails(self):
        for change in ({"topic": "no-such-topic"}, {"section": "no-such-section"}):
            with self.subTest(change=change):
                row = dict(self.expected[0])
                self.expected[0].update(change)
                self.assertEqual(self.check(), ["Missing or inconsistent Help mapping: cli_command: index refresh"])
                self.expected[0] = row

    def test_a_gap_names_a_shipped_tool_with_an_owner_and_a_reason(self):
        gap = {"kind": "mcp_tool", "id": "find_code", "topic": "indexing", "owner": "T15", "reason": "The tool goes"}
        self.assertEqual(self.check(gaps=[gap]), ["Expected registration is missing: mcp_tool: find_code"])
        self.production["mcp_tool"] = ["find_code"]
        self.assertEqual(self.check(), ["Uncovered shipped mcp_tool: find_code"])
        self.assertEqual(self.check(gaps=[gap]), [])
        for change in ({"owner": ""}, {"reason": ""}, {"topic": "no-such-topic"}):
            with self.subTest(change=change):
                self.assertEqual(self.check(gaps=[{**gap, **change}]), [
                    "Help gap lacks owner, reason or an existing topic: mcp_tool: find_code"])

    def test_an_entry_point_cannot_be_both_described_and_a_gap(self):
        gap = {"kind": "cli_command", "id": "index refresh", "topic": "indexing", "owner": "T15", "reason": "Old name"}
        self.assertEqual(self.check(gaps=[gap]), ["Duplicate expectation cli_command: index refresh"])


class HelpBuildGateTests(unittest.TestCase):
    def check_roster(self, change):
        production = GATE.production_roster(ROOT, GATE.read_json(ROOT, GATE.NATIVE))
        change(production)
        with (patch.object(GATE, "production_roster", return_value=production),
              redirect_stdout(StringIO()), redirect_stderr(StringIO()) as diagnostics):
            outcome = GATE.run_check(ROOT)
        return outcome, diagnostics.getvalue().splitlines()

    def test_the_gate_rejects_a_new_page_and_a_removed_command(self):
        def change(production):
            production["browser_page"].append("planner")
            production["cli_command"].remove("batch")
        self.assertEqual(self.check_roster(change), (1, [
            "Uncovered shipped browser_page: planner",
            "Expected registration is missing: cli_command: batch",
        ]))

    def test_the_gate_rejects_a_command_whose_mapping_was_removed(self):
        read_json = GATE.read_json
        fixture = read_json(ROOT, GATE.FIXTURE)
        fixture["expected"] = [row for row in fixture["expected"] if row["id"] != "batch"]
        with (patch.object(GATE, "read_json", side_effect=lambda root, path:
                           fixture if path == GATE.FIXTURE else read_json(root, path)),
              redirect_stdout(StringIO()), redirect_stderr(StringIO()) as diagnostics):
            outcome = GATE.run_check(ROOT)
        self.assertEqual((outcome, diagnostics.getvalue().splitlines()),
                         (1, ["Uncovered shipped cli_command: batch"]))


if __name__ == "__main__":
    unittest.main()
