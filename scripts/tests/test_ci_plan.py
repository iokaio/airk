# SPDX-License-Identifier: Apache-2.0
"""Required CI selection and hosted runner placement."""
import importlib.util
from pathlib import Path
import re
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("ci_plan", ROOT / "scripts/ci-plan.py")
plan = importlib.util.module_from_spec(spec)
spec.loader.exec_module(plan)


class PlanTests(unittest.TestCase):
    def test_only_complete_prose_diffs_skip_code(self):
        self.assertTrue(plan.docs_only(["docs/roadmap/cleanup.md", "CONTRIBUTING.md"]))
        for changes in ([], ["docs/guide.md", "src/old.rs"], ["crates/airk-core/README.md"],
                        ["packages/vscode/README.md"], ["docs/screenshots/airk.png"]):
            with self.subTest(changes=changes):
                self.assertFalse(plan.docs_only(changes))

    def test_the_pr_base_and_head_include_both_sides_of_a_rename(self):
        base, head = "a" * 40, "b" * 40
        event = {"pull_request": {"base": {"sha": base}, "head": {"sha": head}}}
        with patch.object(plan.subprocess, "check_output", return_value=b"crate.rs\0docs/guide.md\0") as diff:
            self.assertTrue(plan.code_required("pull_request", event))
        diff.assert_called_once_with(["git", "diff", "--no-renames", "--name-only", "-z", base + "..." + head, "--"])
        for event in ("push", "workflow_dispatch", "workflow_call"):
            self.assertTrue(plan.code_required(event, {}))

    def test_gate_rejects_missing_extra_failed_cancelled_and_unexpected_skips(self):
        for code, outcome in (("true", "success"), ("false", "skipped")):
            jobs = {name: {"result": outcome} for name in ("cli", "fixtures", "contracts", "extension")}
            jobs["quick"] = {"outputs": {"code": code}, "result": "success"}
            plan.require_results(jobs)
            for name in jobs:
                for bad in {"failure", "cancelled", "success", "skipped"} - {jobs[name]["result"]}:
                    with self.subTest(name=name, bad=bad, code=code), self.assertRaises(ValueError):
                        plan.require_results({**jobs, name: {**jobs[name], "result": bad}})
            for bad in ({k: v for k, v in jobs.items() if k != "fixtures"},
                        {**jobs, "unexpected": {"result": "success"}},
                        {**jobs, "quick": {"result": "success", "outputs": {}}}):
                with self.assertRaises(ValueError):
                    plan.require_results(bad)

    def test_pr_main_and_manual_have_only_free_feedback(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text()
        self.assertEqual(set(re.findall(r"^  ([\w-]+):$", workflow.split("jobs:\n")[1], re.M)),
                         {"quick", "cli", "fixtures", "contracts", "extension", "required"})
        self.assertEqual(set(re.findall(r"^    runs-on: (.+)$", workflow, re.M)),
                         {"ubuntu-24.04", "${{ matrix.os }}"})
        self.assertIn("os: [ubuntu-24.04, windows-2025, macos-15, macos-15-intel]", workflow)
        self.assertIn("- os: windows-2025", workflow)
        self.assertIn("- os: macos-15\n", workflow)
        self.assertIn("cargo run --locked --timings -p airkctl --bin airk --no-default-features -- --version", workflow)
        self.assertIn("--no-tests fail", workflow)
        self.assertIn("name: Required checks\n    if: ${{ always() }}", workflow)
        self.assertIn("needs: [quick, contracts, extension, cli, fixtures]", workflow)
        self.assertIn("signed-off:", (ROOT / ".github/workflows/dco.yml").read_text())
        for retired in ("build-service-runtime.py", "docker/build-push-action", "--profile release",
                        "airk-linux-8", "airk-windows-8", "macos-15-xlarge", "macos-15-large"):
            self.assertNotIn(retired, workflow)


if __name__ == "__main__":
    unittest.main()
