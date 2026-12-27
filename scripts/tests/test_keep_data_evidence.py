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

    # The folder report of an unwatched index, as a search reply lists it.
    FOLDER = {"index_id": "idx_" + "1" * 32, "describes": "folder", "state": "unknown", "reason": "unwatched",
              "checked_unix_ms": 200, "last_reconciled_unix_ms": 100}

    def search(self, *folders, **data):
        cited = [{"path": path, "revision": 1, "citation": {"path": path, "revision": 1}} for path in ("a.md", "b.md")]
        return {"query": "sundial", "data": {
            "folders": list(folders), "index_freshness": "unknown", "coverage": "complete",
            "members": [{"index_id": self.FOLDER["index_id"], "revision": 1}], "results": cited, **data}}

    def assert_changed(self, path, before, after):
        with self.assertRaises(ValueError) as refused:
            self.compare([before], [after])
        self.assertEqual(str(refused.exception), f"Search result changed at {path}")

    def test_two_samples_may_report_the_same_freshness_at_different_times(self):
        for state in ("unknown", "changes_detected", "refreshing"):
            folder = {**self.FOLDER, "state": state}
            with self.subTest(state):
                self.compare([self.search(folder, folder)],
                             [self.search({**folder, "checked_unix_ms": 300}, {**folder, "checked_unix_ms": 301})])

    def test_a_current_folder_keeps_the_time_of_its_reconciliation(self):
        # Only the report time of the other states moves. An unknown or absent state opens no allowance.
        stateless = {name: value for name, value in self.FOLDER.items() if name != "state"}
        for folder in ({**self.FOLDER, "state": "current"}, {**self.FOLDER, "state": "later"}, stateless):
            with self.subTest(folder.get("state")):
                self.compare([self.search(folder)], [self.search(folder)])
                self.assert_changed("/data/folders/0/checked_unix_ms", self.search(folder),
                                    self.search({**folder, "checked_unix_ms": 300}))

    def test_every_other_freshness_field_stays_exact_when_the_report_time_moves(self):
        before = {**self.FOLDER, "changes": 2, "job": {"job_id": "a" * 64, "processed": 1}, "failure": "index_busy"}
        for name, value in {"index_id": "idx_" + "2" * 32, "describes": "selection", "state": "changes_detected",
                            "reason": "watch_gap", "last_reconciled_unix_ms": 101, "changes": 3,
                            "job": {"job_id": "a" * 64, "processed": 2}, "failure": "storage_full"}.items():
            after = {**before, "checked_unix_ms": 300, name: value}
            path = f"/data/folders/0/{name}" + ("/processed" if name == "job" else "")
            with self.subTest(name):
                self.assert_changed(path, self.search(before), self.search(after))
                del after[name]
                with self.assertRaisesRegex(ValueError, f"/data/folders/0/{name}$"):
                    self.compare([self.search(before)], [self.search(after)])
        self.assert_changed("/data/folders/0/added", self.search(before), self.search({**before, "added": 1}))

    def test_an_invalid_report_time_is_refused_even_on_both_sides(self):
        valid = self.search(self.FOLDER)
        missing = {name: value for name, value in self.FOLDER.items() if name != "checked_unix_ms"}
        invalid = [missing] + [{**self.FOLDER, "checked_unix_ms": time} for time in (
            None, "200", 200.0, True, [200], -1, 0, 2**64)]
        for folder in invalid:
            broken = self.search(folder)
            for before, after in ((valid, broken), (broken, valid), (broken, broken)):
                with self.subTest(folder=folder), self.assertRaisesRegex(ValueError, "no valid time at /data/folders/0"):
                    self.compare([before], [after])
        edge = self.search({**self.FOLDER, "checked_unix_ms": 2**64 - 1})
        self.compare([self.search({**self.FOLDER, "checked_unix_ms": 1})], [edge])

    def test_the_same_field_name_elsewhere_stays_exact(self):
        dated = lambda time: {"checked_unix_ms": time, "state": "unknown"}
        for path, place in {
            "/data/checked_unix_ms": lambda time: self.search(self.FOLDER, **dated(time)),
            "/data/freshness/checked_unix_ms": lambda time: self.search(self.FOLDER, freshness=dated(time)),
            "/data/context/folders/0/checked_unix_ms":
                lambda time: self.search(self.FOLDER, context={"folders": [dated(time)]}),
            "/data/folders/0/job/checked_unix_ms": lambda time: self.search({**self.FOLDER, "job": dated(time)}),
            "/data/members/0/checked_unix_ms": lambda time: self.search(self.FOLDER, members=[dated(time)]),
            "/folders/0/checked_unix_ms": lambda time: {**self.search(self.FOLDER), "folders": [dated(time)]},
        }.items():
            with self.subTest(path):
                self.assert_changed(path, place(200), place(300))

    def test_the_rest_of_the_reply_stays_exact_when_the_report_time_moves(self):
        later = {**self.FOLDER, "checked_unix_ms": 300}
        before = self.search(self.FOLDER)
        first, second = before["data"]["results"]
        for path, after in {
            "/query": {**self.search(later), "query": "gnomon"},
            "/data/coverage": self.search(later, coverage="partial"),
            "/data/index_freshness": self.search(later, index_freshness="refreshing"),
            "/data/members/0/revision": self.search(
                later, members=[{"index_id": self.FOLDER["index_id"], "revision": 2}]),
            "/data/results/0/revision": self.search(later, results=[{**first, "revision": 2}, second]),
            "/data/results/1/citation/revision": self.search(
                later, results=[first, {**second, "citation": {"path": "b.md", "revision": 2}}]),
            "/data/results": self.search(later, results=[first]),
            "/data/folders": self.search(later, later),
        }.items():
            with self.subTest(path):
                self.assert_changed(path, before, after)
        with self.assertRaisesRegex(ValueError, "/data/results/0/citation/path"):
            self.compare([before], [self.search(later, results=[second, first])])
        other = {**self.FOLDER, "index_id": "idx_" + "2" * 32}
        with self.assertRaisesRegex(ValueError, "/data/folders/0/index_id"):
            self.compare([self.search(self.FOLDER, other)], [self.search(other, self.FOLDER)])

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
