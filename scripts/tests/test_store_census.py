# SPDX-License-Identifier: Apache-2.0
"""Controls for the census of an earlier store across a replacement."""

import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

TOOL = Path(__file__).resolve().parents[1] / "integrated-suite" / "store_census.py"
spec = importlib.util.spec_from_file_location("store_census", TOOL)
CENSUS = importlib.util.module_from_spec(spec)
spec.loader.exec_module(CENSUS)


class StoreCensusTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.data, self.state = self.root / "data", self.root / "state"
        for path, content in ((self.data / "idx_1/lexical/segment.bin", b"index"),
                              (self.state / "service-1.4.sqlite3", b"registry"),
                              (self.state / "admin.json", b"{}"),
                              (self.state / "setup/first.json", b"{}")):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(content)
        self.cache, self.logs = self.root / "cache", self.root / "logs"
        self.cache.mkdir()
        self.logs.mkdir()
        self.roots = (self.data, self.state, self.cache, self.logs)
        self.before = CENSUS.census(*self.roots)

    def compare(self):
        return CENSUS.compare(self.before, CENSUS.census(*self.roots))

    def test_an_unchanged_store_passes_and_names_what_setup_added(self):
        (self.state / "setup/first.json").write_bytes(b"{\"closed\":true}")
        (self.state / "setup/second.json").write_bytes(b"{}")
        (self.state / "service-1.4.sqlite3-wal").write_bytes(b"")
        self.assertEqual(self.compare(), {"files": 4, "added": ["state/setup/second.json"]})

    def test_a_registry_of_the_same_size_and_time_with_other_content_is_refused(self):
        path = self.state / "service-1.4.sqlite3"
        saved = path.stat()
        path.write_bytes(b"REGISTRY")
        os.utime(path, ns=(saved.st_atime_ns, saved.st_mtime_ns))
        with self.assertRaisesRegex(ValueError, "service-1.4.sqlite3"):
            self.compare()

    def test_an_index_file_that_was_replaced_at_its_path_is_refused(self):
        path = self.data / "idx_1/lexical/segment.bin"
        saved = path.stat()
        copy = path.with_name("copy")
        copy.write_bytes(b"INDEX")
        os.utime(copy, ns=(saved.st_atime_ns, saved.st_mtime_ns))
        os.replace(copy, path)
        with self.assertRaisesRegex(ValueError, "segment.bin"):
            self.compare()

    def test_a_removed_file_is_refused_even_below_a_setup_folder(self):
        for path in (self.data / "idx_1/lexical/segment.bin", self.state / "setup/first.json"):
            content = path.read_bytes()
            (self.data / "idx_1/kept.bin").write_bytes(b"kept")
            path.unlink()
            with self.subTest(path=path), self.assertRaisesRegex(ValueError, "removed"):
                self.compare()
            path.write_bytes(content)

    def test_a_missing_or_empty_store_is_never_a_census(self):
        with self.assertRaisesRegex(ValueError, "folder is missing"):
            CENSUS.census(self.root / "absent", *self.roots[1:])
        (self.root / "empty").mkdir()
        with self.assertRaisesRegex(ValueError, "holds no file"):
            CENSUS.census(self.root / "empty", *self.roots[1:])
        (self.state / "service-1.4.sqlite3").unlink()
        with self.assertRaisesRegex(ValueError, "no registry database"):
            CENSUS.census(*self.roots)
        with self.assertRaisesRegex(ValueError, "census is empty"):
            CENSUS.compare({}, self.before)

    def test_empty_cache_and_logs_are_valid_but_missing_roots_are_not(self):
        self.assertEqual(self.compare(), {"files": 4, "added": []})
        for folder in (self.cache, self.logs):
            with self.subTest(role=folder.name):
                folder.rmdir()
                with self.assertRaisesRegex(ValueError, f"{folder.name} folder is missing"):
                    self.compare()
                folder.mkdir()

    def test_cache_and_log_changes_and_removals_are_refused(self):
        for folder in (self.cache, self.logs):
            with self.subTest(role=folder.name):
                file = folder / "tail-journal"
                file.write_bytes(b"old")
                self.before = CENSUS.census(*self.roots)
                saved = file.stat()
                file.write_bytes(b"new")
                os.utime(file, ns=(saved.st_atime_ns, saved.st_mtime_ns))
                with self.assertRaisesRegex(ValueError, f"changed.*{folder.name}/tail-journal"):
                    self.compare()
                file.unlink()
                with self.assertRaisesRegex(ValueError, f"removed.*{folder.name}/tail-journal"):
                    self.compare()

    def test_the_command_reads_its_own_recording(self):
        def run(*words):
            return subprocess.run([sys.executable, "-B", str(TOOL), *map(str, words)], capture_output=True, text=True)

        saved = self.root / "census.json"
        saved.write_text(run("record", *self.roots).stdout, encoding="utf-8")
        self.assertEqual(json.loads(run("compare", saved, *self.roots).stdout), {"files": 4, "added": []})
        (self.state / "admin.json").write_bytes(b"[]")
        refused = run("compare", saved, *self.roots)
        self.assertEqual((refused.returncode, refused.stdout), (1, ""))
        self.assertIn("admin.json", refused.stderr)


if __name__ == "__main__":
    unittest.main()
