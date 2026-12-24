# SPDX-License-Identifier: Apache-2.0
"""A named move map runs with its own inputs, and the link comparison sees a lost link."""
import contextlib
import importlib.util
import io
from pathlib import Path
import subprocess
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parents[1] / "dev" / "docs-reorg"


def load(name):
    spec = importlib.util.spec_from_file_location(name, TOOLS / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


REORG = load("docs_reorg")
SNAPSHOT = load("link_snapshot")
NOTICES = load("archive_notices")

FILES = {
    "docs/old/page.md": b"# Page\n\n## Part\n\n[guide](../guide.md#use) `git show 0123abc:docs/old/page.md`\n",
    "docs/guide.md": b"# Guide\n\n## Use\n\n[page](old/page.md#part) and `docs/old/page.md`.\n",
    "docs/plan.md": b"# Plan\n\n`docs/old/page.md` moves.\n",
    "tools/maps/later.txt": b"# later moves\ndocs/old/ => docs/archives/old/\n",
    "tools/maps/later.exclusions.txt": b"frozen docs/plan.md\n",
}


def run(root, *args):
    subprocess.run(["git", *args], cwd=root, check=True, capture_output=True)


class NamedMap(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.root = Path(self.temporary.name)
        run(self.root, "init", "-q")
        run(self.root, "config", "core.autocrlf", "false")
        for relative, data in FILES.items():
            path = self.root / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        run(self.root, "add", "-A")
        self.map = str(self.root / "tools/maps/later.txt")

    def tearDown(self):
        self.temporary.cleanup()

    def reorg(self, mode):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            code = REORG.main([mode, "--map", self.map], root=self.root)
        return code, output.getvalue()

    def snapshot(self, side):
        out = self.root / f"{side}.tsv"
        with contextlib.redirect_stdout(io.StringIO()):
            SNAPSHOT.main(["snapshot", "--map", self.map, "--side", side, "--out", str(out)], root=self.root)
        return SNAPSHOT.load(out)

    def test_named_map_moves_and_keeps_references(self):
        before = self.snapshot("old")
        self.assertEqual(self.reorg("apply")[0], 0)
        moved = (self.root / "docs/archives/old/page.md").read_bytes()
        # The outbound link is recomputed; the path inside a commit is kept.
        self.assertIn(b"[guide](../../guide.md#use)", moved)
        self.assertIn(b"0123abc:docs/old/page.md", moved)
        guide = (self.root / "docs/guide.md").read_bytes()
        self.assertIn(b"[page](archives/old/page.md#part) and `docs/archives/old/page.md`", guide)
        # The exclusions beside the named map apply: the frozen file keeps its text.
        self.assertEqual((self.root / "docs/plan.md").read_bytes(), FILES["docs/plan.md"])
        # The map is an input, so its old paths are not rewritten.
        self.assertEqual((self.root / "tools/maps/later.txt").read_bytes(), FILES["tools/maps/later.txt"])
        code, text = self.reorg("check")
        self.assertEqual((code, text.strip()), (0, "docs reorg check: 0 problems"))
        rules = SNAPSHOT.read_map(self.map)
        self.assertEqual(SNAPSHOT.compare(rules, before, self.snapshot("new")), ([], 0))

    def test_comparison_reports_a_lost_fragment(self):
        before = self.snapshot("old")
        self.reorg("apply")
        guide = self.root / "docs/guide.md"
        guide.write_bytes(guide.read_bytes().replace(b"page.md#part", b"page.md#gone"))
        problems, _added = SNAPSHOT.compare(SNAPSHOT.read_map(self.map), before, self.snapshot("new"))
        self.assertEqual(problems, ["missing docs/guide.md -> docs/archives/old/page.md#part (1)"])

    def test_missing_named_map_is_refused(self):
        with self.assertRaises(SystemExit):
            REORG.Config(move_map=str(self.root / "tools/maps/absent.txt"))

    def test_notice_links_from_the_archived_page(self):
        row = {"versions": "1.4", "label": "the guide", "current_page": "docs/guide.md#use"}
        self.assertEqual(
            NOTICES.notice("docs/archives/old/page.md", row),
            "> **Archived page.** It describes AIRK 1.4. For AIRK 1.10, read [the guide](../../guide.md#use).")


if __name__ == "__main__":
    unittest.main()
