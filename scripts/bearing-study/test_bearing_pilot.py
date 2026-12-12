# SPDX-License-Identifier: Apache-2.0
"""Tests for the pilot task prover and its check runner, on a synthetic repository."""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import bearing_pilot_check as check  # noqa: E402
import bearing_pilot_prove as prove  # noqa: E402

GIT = ["git", "-c", "user.name=test", "-c", "user.email=test@localhost", "-c", "commit.gpgsign=false",
       "-c", "core.autocrlf=false"]


def git(cwd: Path, *args: str) -> str:
    return subprocess.run([*GIT, *args], cwd=cwd, check=True, capture_output=True, text=True).stdout.strip()


class ProverTests(unittest.TestCase):
    """One synthetic task: the check passes when value.txt holds 'fixed' and the hidden file is present."""

    def setUp(self) -> None:
        self.scratch = tempfile.TemporaryDirectory(prefix="pilot-prove-test-")
        root = Path(self.scratch.name)
        self.repos, self.tasks, self.work, self.output = (root / n for n in ("repos", "tasks", "work", "proof"))
        repository = self.repos / "sample"
        repository.mkdir(parents=True)
        git(repository, "init", "-q")
        (repository / "value.txt").write_text("original\n", encoding="utf-8")
        git(repository, "add", "-A")
        git(repository, "commit", "-q", "-m", "base")
        self.base = git(repository, "rev-parse", "HEAD")
        self.folder = self.tasks / "S01"
        (self.folder / "check" / "files").mkdir(parents=True)
        (self.folder / "check" / "files" / "hidden.txt").write_text("hidden\n", encoding="utf-8")
        self.patch("setup.patch", repository, "broken\n")
        git(repository, "commit", "-q", "-am", "start")
        self.patch("reference.patch", repository, "fixed\n")
        self.patch("incomplete.patch", repository, "half\n")
        git(repository, "checkout", "-q", "--detach", self.base)

    def tearDown(self) -> None:
        subprocess.run(["git", "worktree", "prune"], cwd=self.repos / "sample", capture_output=True, check=False)
        self.scratch.cleanup()

    def patch(self, name: str, repository: Path, content: str) -> None:
        (repository / "value.txt").write_text(content, encoding="utf-8")
        (self.folder / name).write_text(git(repository, "diff") + "\n", encoding="utf-8")
        git(repository, "checkout", "--", "value.txt") if name != "setup.patch" else None

    def write_task(self, incomplete_expect: str = "fail", public: dict | None = None) -> None:
        probe = ("import sys, pathlib; ok = pathlib.Path('value.txt').read_text().strip() == 'fixed' "
                 "and pathlib.Path('hidden.txt').is_file(); sys.exit(0 if ok else 1)")
        task = {
            "id": "S01", "repository": "sample", "base": self.base,
            "check": {"overlay": "check/files", "command": ["{python}", "-c", probe]},
            "variants": {"hazard": {"setup": "setup.patch", "states": {
                "start": {"expect": "fail"},
                "reference": {"patch": "reference.patch", "expect": "pass"},
                "incomplete": {"patch": "incomplete.patch", "expect": incomplete_expect}}}},
        }
        if public:
            task["public"] = public
        (self.folder / "task.json").write_text(json.dumps(task), encoding="utf-8")

    def run_prover(self) -> tuple[int, dict]:
        args = argparse.Namespace(tasks=str(self.tasks), repos=str(self.repos), work=str(self.work),
                                  output=str(self.output), env_root=None, task=None, variant=None, state=None, keep=False)
        code = prove.prove(args)
        return code, json.loads((self.output / "S01.proof.json").read_text(encoding="utf-8"))

    def test_three_states_are_proved_and_no_content_leaks(self) -> None:
        self.write_task()
        code, proof = self.run_prover()
        self.assertEqual(code, 0)
        self.assertTrue(proof["proved"])
        self.assertEqual({k: v["observed"] for k, v in proof["results"].items()},
                         {"hazard/start": "fail", "hazard/reference": "pass", "hazard/incomplete": "fail"})
        text = json.dumps(proof)
        for private in ("broken", "fixed", "hidden"):
            self.assertNotIn(private, text)

    def test_a_wrong_expectation_is_reported_as_not_proved(self) -> None:
        self.write_task(incomplete_expect="pass")
        code, proof = self.run_prover()
        self.assertEqual(code, 1)
        self.assertFalse(proof["proved"])
        self.assertFalse(proof["results"]["hazard/incomplete"]["proved"])

    def test_public_probe_runs_without_the_hidden_files(self) -> None:
        probe = "import sys, pathlib; sys.exit(1 if pathlib.Path('hidden.txt').exists() else 0)"
        self.write_task(public={"command": ["{python}", "-c", probe], "expect": {"start": "pass", "reference": "pass"}})
        code, proof = self.run_prover()
        self.assertEqual(code, 0)
        self.assertEqual(proof["results"]["hazard/start"]["public_observed"], "pass")
        self.assertNotIn("public_observed", proof["results"]["hazard/incomplete"])

    def test_a_patch_that_does_not_apply_is_an_error_not_a_pass(self) -> None:
        self.write_task()
        (self.folder / "reference.patch").write_text("not a patch\n", encoding="utf-8")
        code, proof = self.run_prover()
        self.assertEqual(code, 1)
        self.assertEqual(proof["results"]["hazard/reference"]["observed"], "error")


class CheckTests(unittest.TestCase):
    def test_verdict_requires_enough_passed_and_no_failures(self) -> None:
        self.assertEqual(check.verdict("x", passed=3, failed=0, skipped=0, minimum=3, allow_skipped=False), 0)
        self.assertEqual(check.verdict("x", passed=2, failed=0, skipped=0, minimum=3, allow_skipped=False), 1)
        self.assertEqual(check.verdict("x", passed=5, failed=1, skipped=0, minimum=3, allow_skipped=False), 1)
        self.assertEqual(check.verdict("x", passed=5, failed=0, skipped=1, minimum=3, allow_skipped=False), 1)
        self.assertEqual(check.verdict("x", passed=5, failed=0, skipped=1, minimum=3, allow_skipped=True), 0)

    def test_a_runner_that_selects_nothing_fails(self) -> None:
        # pytest exits 5 and writes an empty report when nothing is collected; that must not pass.
        with tempfile.TemporaryDirectory(prefix="pilot-check-test-") as scratch:
            (Path(scratch) / "test_none.py").write_text("x = 1\n", encoding="utf-8")
            done = subprocess.run([sys.executable, "-B", str(HERE / "bearing_pilot_check.py"), "pytest",
                                   "--min-passed", "1", "--selectors", "test_none.py"],
                                  cwd=scratch, capture_output=True, text=True, env=dict(os.environ))
            try:
                import pytest  # noqa: F401
            except ImportError:
                self.skipTest("pytest is not installed for this interpreter")
            self.assertNotEqual(done.returncode, 0, done.stdout + done.stderr)


if __name__ == "__main__":
    unittest.main()
