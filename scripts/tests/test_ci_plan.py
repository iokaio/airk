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
                        ["packages/vscode/README.md"], ["docs/screenshots/airk.png"], ["THIRD_PARTY_NOTICES.md"],
                        ["NEW-PACKAGE.md"], ["docs/releases/release-1.9.0.md"]):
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

    def test_candidate_builds_on_four_standard_native_hosts_and_checks_before_upload(self):
        workflow = (ROOT / ".github/workflows/github-release.yml").read_text()
        header, jobs = workflow.split("\njobs:\n", 1)
        self.assertEqual(re.findall(r"^  ([\w-]+):$", header, re.M), ["workflow_dispatch"])
        self.assertRegex(header, r"publish:\n(?:        [^\n]+\n){2}        default: false")
        self.assertIn('test "$GITHUB_REF_PROTECTED" = true', jobs)
        self.assertIn('test "$NOMINATED_SHA" = "$GITHUB_SHA"', jobs)
        self.assertEqual(set(re.findall(r"^  ([\w-]+):$", jobs, re.M)), {
            "nominate", "native", "extension", "preflight", "sign",
            "package-linux", "assemble", "publish_qualified", "downloads"})
        native = jobs.split("\n  native:\n")[1].split("\n  extension:\n")[0]
        self.assertEqual(re.findall(r"- os: ([\w.-]+)\n            target: ([\w-]+)", native), [
            ("ubuntu-24.04", "x86_64-unknown-linux-gnu"), ("windows-2025", "x86_64-pc-windows-msvc"),
            ("macos-15", "aarch64-apple-darwin"), ("macos-15-intel", "x86_64-apple-darwin")])
        # The hosted release canary is the build (with its model self-test) and the
        # real-model indexing and retrieval check. Install lifecycle and fault recovery
        # run in local qualification only (owner decision, 13 December 2026).
        commands = ("build-service-runtime.py --profile release", "check-transformer-model.py --binary",
                    "package-native.py --target", "name: airk-native-", "windows-staging-diagnostics.py")
        self.assertEqual([native.count(command) for command in commands], [1] * len(commands))
        positions = [native.index(command) for command in commands]
        self.assertEqual(positions, sorted(positions))
        for local_only in ("check-service-install.py", "check-publication-faults.py"):
            self.assertNotIn(local_only, native)
        self.assertIn("fail-fast: false", native)
        self.assertIn("!inputs.publish", native)
        self.assertNotIn("secrets.", native)
        self.assertEqual(workflow.count("build-service-runtime.py --profile release"), 1)
        # No container build in the release (owner decision, 13 December 2026).
        self.assertNotIn("docker/build-push-action", workflow)
        self.assertNotIn("check-container.py", workflow)
        signing = jobs.split("\n  sign:\n")[1].split("\n  package-linux:\n")[0]
        self.assertIn("environment: native-signing", signing)
        self.assertIn("environment: macos-signing", signing)
        self.assertGreater(signing.index("windows-staging-diagnostics.py"), signing.rindex("uses: actions/upload-artifact"))
        for paid in ("airk-linux-8", "airk-windows-8", "macos-15-xlarge", "macos-15-large"):
            self.assertNotIn(paid, workflow)


if __name__ == "__main__":
    unittest.main()
