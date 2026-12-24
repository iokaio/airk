# SPDX-License-Identifier: Apache-2.0
"""Controls for the keep-data suite's search comparison and future-format registry."""

from contextlib import closing
import importlib.util
import json
from pathlib import Path
import sqlite3
import sys
import tempfile
import unittest

SUITE = Path(__file__).resolve().parents[1] / "integrated-suite"


def load():
    sys.path.insert(0, str(SUITE))
    try:
        spec = importlib.util.spec_from_file_location("keep_data_evidence", SUITE / "keep-data-evidence.py")
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module
    finally:
        sys.path.remove(str(SUITE))


class KeepDataEvidenceTests(unittest.TestCase):
    def setUp(self):
        self.module = load()
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)

    def compare(self, before, after):
        controls = self.root / "controls.json"
        controls.write_text(json.dumps({"before": before, "after": after}), encoding="utf-8")
        self.module.compare_controls(controls)

    def registry(self, version):
        path = self.root / "service-1.4.sqlite3"
        with closing(sqlite3.connect(path)) as db:
            db.execute(f"PRAGMA user_version = {version}")
        return path

    def test_kept_searches_are_compared_whole(self):
        cited = {"revision": 1, "citation": {"revision": 1}}
        search = {"query": "sundial", "data": {"coverage": "complete", "results": [cited]}}
        self.compare([search], [search])
        for changed in ({"coverage": "partial", "results": [cited]}, {"coverage": "complete", "results": [cited, cited]}):
            with self.assertRaisesRegex(ValueError, "Search result changed"):
                self.compare([search], [{**search, "data": changed}])
        # Equal replies that hold no evidence prove nothing about kept data.
        for empty in ({**search, "data": {"coverage": "complete", "results": []}}, {**search, "query": ""},
                      {"query": "sundial", "refusal": {"code": "scope_required"}},
                      {**search, "data": {"coverage": "complete", "results": [cited, {"revision": 1}]}}):
            with self.subTest(empty=empty), self.assertRaisesRegex(ValueError, "cited results"):
                self.compare([empty], [empty])
        with self.assertRaisesRegex(ValueError, "no search"):
            self.compare([], [])
        with self.assertRaises(ValueError):
            self.compare([search], [])

    def test_only_a_registry_of_the_current_format_becomes_the_future_one(self):
        path = self.registry(15)
        self.assertEqual(self.module.future_registry(path)["original_user_version"], 15)
        with closing(sqlite3.connect(path)) as db:
            self.assertEqual(db.execute("PRAGMA user_version").fetchone()[0], self.module.FUTURE_VERSION)
        with self.assertRaisesRegex(ValueError, "current registry version"):
            self.module.future_registry(self.registry(14))

    def test_stopped_registry_lists_all_index_requests_without_changes(self):
        path = self.registry(15)
        with closing(sqlite3.connect(path)) as db, db:
            db.execute("CREATE TABLE service_jobs(seq INTEGER, id TEXT, kind TEXT, project TEXT)")
            db.executemany("INSERT INTO service_jobs VALUES (?, ?, ?, ?)", [
                (3, "new", "rebuild", "payments"), (1, "first", "index", "payments"),
                (2, "other", "gc", "payments"),
            ])
        before = path.read_bytes()
        self.assertEqual(self.module.index_requests(path), {"jobs": [
            (1, "first", "index", "payments"), (3, "new", "rebuild", "payments"),
        ]})
        self.assertEqual(path.read_bytes(), before)
        self.assertEqual(list(path.parent.iterdir()), [path])
        path.with_name(path.name + "-wal").touch()
        with self.assertRaisesRegex(ValueError, "sidecars"):
            self.module.index_requests(path)


if __name__ == "__main__":
    unittest.main()
