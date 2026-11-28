# SPDX-License-Identifier: Apache-2.0
"""Tests for study_hook.py: map rendering against the working folder, covering tests after an edit, never twice."""

from __future__ import annotations

import io
import json
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

import study_hook


def run_hook(config: Path, event: dict) -> str | None:
    out = io.StringIO()
    with mock.patch.object(sys, "stdin", io.TextIOWrapper(io.BytesIO(json.dumps(event).encode("utf-8")))), redirect_stdout(out):
        study_hook.main(["--config", str(config)])
    text = out.getvalue().strip()
    return json.loads(text)["hookSpecificOutput"]["additionalContext"] if text else None


class StudyHookTests(unittest.TestCase):
    def setUp(self) -> None:
        self.scratch = tempfile.TemporaryDirectory()
        root = Path(self.scratch.name)
        self.work = root / "work"
        (self.work / "src").mkdir(parents=True)
        (self.work / "tests" / "App.Tests").mkdir(parents=True)
        (self.work / "src" / "Widget.cs").write_text("public sealed class WidgetBuilder { }\n", encoding="utf-8")
        (self.work / "tests" / "App.Tests" / "WidgetTests.cs").write_text("var b = new WidgetBuilder();\n", encoding="utf-8")
        (self.work / "tests" / "App.Tests" / "OtherTests.cs").write_text("var x = 1;\n", encoding="utf-8")
        profile = root / "profile.json"
        profile.write_text(json.dumps({"kind": "dotnet-test", "projects": ["tests/App.Tests/App.Tests.csproj"]}), encoding="utf-8")
        map_file = root / "map.md"
        map_file.write_text("Tests: [[tests/App.Tests/WidgetTests.cs|WidgetTests]], [[tests/App.Tests/GoneTests.cs|GoneTests]], "
                            "[[tests/App.Tests/OtherTests.cs|OtherTests]].\n", encoding="utf-8")
        self.config = root / "config.json"
        self.config.write_text(json.dumps({"map": str(map_file), "tests": True, "profile": str(profile),
                                           "state": str(root / "state.json"), "log": str(root / "log.jsonl")}), encoding="utf-8")

    def tearDown(self) -> None:
        self.scratch.cleanup()

    def test_map_names_only_files_that_exist_and_is_given_once(self) -> None:
        event = {"hook_event_name": "SessionStart", "cwd": str(self.work)}
        self.assertEqual(run_hook(self.config, event), "Tests: WidgetTests, OtherTests.")
        self.assertIsNone(run_hook(self.config, event))

    def test_edit_adds_the_tests_that_use_its_names_once(self) -> None:
        event = {"hook_event_name": "PostToolUse", "cwd": str(self.work), "tool_name": "Edit",
                 "tool_input": {"file_path": str(self.work / "src" / "Widget.cs")}}
        self.assertEqual(run_hook(self.config, event),
                         "Tests that cover src/Widget.cs (they use names it defines):\n"
                         "- tests/App.Tests/WidgetTests.cs: uses WidgetBuilder\n"
                         'To run only those: run_tests with selectors ["tests/App.Tests/App.Tests.csproj::WidgetTests"].')
        self.assertIsNone(run_hook(self.config, event))

    def test_a_test_file_edit_and_a_broken_config_add_nothing(self) -> None:
        edit = {"hook_event_name": "PostToolUse", "cwd": str(self.work), "tool_name": "Edit",
                "tool_input": {"file_path": str(self.work / "tests" / "App.Tests" / "WidgetTests.cs")}}
        self.assertIsNone(run_hook(self.config, edit))
        self.config.write_text("{not json", encoding="utf-8")
        self.assertIsNone(run_hook(self.config, {"hook_event_name": "SessionStart", "cwd": str(self.work)}))


if __name__ == "__main__":
    unittest.main()
