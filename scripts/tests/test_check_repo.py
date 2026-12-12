# SPDX-License-Identifier: Apache-2.0
"""Run the repository agent-rules check against an isolated Git checkout."""
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
PWSH = shutil.which("pwsh")


@unittest.skipUnless(PWSH, "PowerShell 7 unavailable")
class RepositoryAgentRules(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        (self.root / "scripts").mkdir()
        shutil.copyfile(ROOT / "scripts/check-repo.ps1", self.root / "scripts/check-repo.ps1")
        subprocess.run(["git", "init", "--quiet"], cwd=self.root, check=True)
        (self.root / ".gitignore").write_text("/temp/\n", encoding="utf-8")
        (self.root / "AGENTS.md").write_text("# Agent rules\n", encoding="utf-8")

    def run_check(self):
        # Keep the real Git and local-file checks. Stub the unrelated child verifiers.
        command = "function python { $global:LASTEXITCODE = 0 }; & ./scripts/check-repo.ps1"
        return subprocess.run(
            [PWSH, "-NoProfile", "-Command", command],
            cwd=self.root, text=True, capture_output=True, timeout=30,
        )

    def test_accepts_agents_and_nested_project_instructions(self):
        nested = self.root / "project"
        nested.mkdir()
        (nested / "CLAUDE.md").write_text("# Project instructions\n", encoding="utf-8")
        result = self.run_check()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_requires_agents_file(self):
        (self.root / "AGENTS.md").unlink()
        result = self.run_check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Root AGENTS.md is required", result.stderr)

    def test_rejects_duplicate_root_claude_file(self):
        shutil.copyfile(self.root / "AGENTS.md", self.root / "CLAUDE.md")
        result = self.run_check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Remove root CLAUDE.md", result.stderr)
