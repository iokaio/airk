# SPDX-License-Identifier: Apache-2.0
"""Controls for the keep-data suite's search comparison and future-format registry."""

from contextlib import chdir, closing, contextmanager
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import sqlite3
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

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
        # macOS reaches its temporary folder through a link, which the reader refuses.
        self.root = Path(folder.name).resolve()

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

    # A process that ends without closing SQLite, so its log and shared index stay as they are.
    WRITER = """if True:
        import os, sqlite3, sys
        db = sqlite3.connect(sys.argv[1], isolation_level=None)
        db.executescript("PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0; PRAGMA user_version = 15;"
                         "CREATE TABLE service_jobs(seq INTEGER, id TEXT, kind TEXT, project TEXT);"
                         "INSERT INTO service_jobs VALUES (3, 'new', 'rebuild', 'payments'),"
                         " (1, 'first', 'index', 'payments'), (2, 'other', 'gc', 'payments');"
                         "PRAGMA wal_checkpoint(TRUNCATE);" + sys.argv[2])
        os._exit(0)
    """
    LOG, SHARED = "service-1.4.sqlite3-wal", "service-1.4.sqlite3-shm"
    KEPT = [(1, "first", "index", "payments"), (3, "new", "rebuild", "payments")]
    LATE = "INSERT INTO service_jobs VALUES (4, 'late', 'index', 'payments');"
    # 40 rows of 1,000 characters fill more than ten new pages in one transaction.
    MANY = ("INSERT INTO service_jobs WITH RECURSIVE n(i) AS (SELECT 10 UNION ALL SELECT i + 1 FROM n WHERE i < 49)"
            " SELECT i, printf('%01000d', i), 'gc', 'payments' FROM n;")

    def stopped(self, statements=""):
        """The files that a stopped writer leaves, by name."""
        with tempfile.TemporaryDirectory(dir=self.root) as folder:
            path = Path(folder) / "service-1.4.sqlite3"
            subprocess.run([sys.executable, "-B", "-c", self.WRITER, str(path), statements], check=True, timeout=60)
            return {file.name: file.read_bytes() for file in Path(folder).iterdir()}

    def place(self, files):
        folder = Path(tempfile.mkdtemp(dir=self.root))
        for name, data in files.items():
            (folder / name).write_bytes(data)
        return folder / "service-1.4.sqlite3"

    def census(self, path):
        return {file.name: (file.stat().st_mtime_ns, file.read_bytes()) for file in path.parent.iterdir()}

    def assert_jobs(self, files, jobs):
        path = self.place(files)
        before = self.census(path)
        self.assertEqual(self.module.index_requests(path), {"jobs": jobs})
        self.assertEqual(self.census(path), before)

    @contextmanager
    def opened(self):
        """The names of the registry files that are opened and, with a suffix, read."""
        seen, reader = [], self.module.census.Directory.reader

        class Stream:
            def __init__(self, stream, name):
                self.fileno, self.stream, self.name = stream.fileno, stream, name

            def read(self, size):
                seen.append(f"{self.name} read")
                return self.stream.read(size)

        @contextmanager
        def watched(folder, name):
            seen.append(name)
            with reader(folder, name) as stream:
                yield Stream(stream, name)
        with mock.patch.object(self.module.census.Directory, "reader", watched):
            yield seen

    def reopened(self, files, statements=""):
        """The files after another process opened them, ran the statements and ended without closing."""
        path = self.place(files)
        subprocess.run([sys.executable, "-B", "-c", (
            "import os, sqlite3, sys; db = sqlite3.connect(sys.argv[1], isolation_level=None);"
            "db.execute('SELECT count(*) FROM service_jobs').fetchall(); db.executescript(sys.argv[2]); os._exit(0)"),
            str(path), statements], check=True, timeout=60)
        return {file.name: file.read_bytes() for file in path.parent.iterdir()}

    def sums(self, data):
        """The checksum of SQLite, computed apart from the reader."""
        first = second = 0
        for left, right in struct.iter_unpack("<II", data):
            first = (first + left + second) % 2**32
            second = (second + right + first) % 2**32
        return first, second

    def with_index(self, shared, **changed):
        """A shared index with other header values and correct checksums."""
        names = ("version", "unused", "change", "ready", "big_endian", "page_size", "frames", "pages", "first", "second", "salt")
        header = struct.pack("<IIIBBHIIII8s", *(dict(zip(names, struct.unpack("<IIIBBHIIII8s", shared[:40]))) | changed).values())
        return (header + struct.pack("<II", *self.sums(header))) * 2 + shared[96:]

    def assert_refused(self, files, message):
        path = self.place(files)
        before = self.census(path)
        with self.assertRaisesRegex(ValueError, message):
            self.module.index_requests(path)
        self.assertEqual(self.census(path), before)

    def main_file_jobs(self, files):
        """What SQLite reads from the main file when it is told to ignore the log."""
        path = self.place(files)
        with closing(sqlite3.connect(path.resolve().as_uri() + "?mode=ro&immutable=1", uri=True)) as db:
            return db.execute("SELECT seq, id, kind, project FROM service_jobs "
                              "WHERE kind IN ('index', 'rebuild') ORDER BY seq").fetchall()

    def frames(self, files):
        """The commit size and the salts of each whole frame in the log."""
        log, page = files[self.LOG], struct.unpack(">I", files[self.LOG][8:12])[0]
        return [(struct.unpack(">I", log[at + 4:at + 8])[0], log[at + 8:at + 16])
                for at in range(32, len(log) - 23 - page, 24 + page)]

    def test_a_stopped_registry_with_an_empty_log_keeps_its_files(self):
        files = self.stopped()
        self.assertEqual((set(files), len(files[self.LOG]), len(files[self.SHARED])),
                         ({"service-1.4.sqlite3", self.LOG, self.SHARED}, 0, 32768))
        self.assert_jobs(files, self.KEPT)

    def fixture(self, files, suite="AIRK KeepData Suite " + "0a" * 16, case="15.10-inno"):
        """The registry of the format fixture, in the folder where the runner makes it."""
        folder = Path(tempfile.mkdtemp(dir=self.root)) / suite / case / "state"
        folder.mkdir(parents=True)
        for name, data in files.items():
            (folder / name).write_bytes(data)
        return folder / "service-1.4.sqlite3"

    def assert_not_settled(self, path, message="", error=ValueError):
        before = self.census(path)
        with self.assertRaisesRegex(error, message):
            self.module.settle_registry(path)
        self.assertEqual(self.census(path), before)

    @contextmanager
    def before_sqlite(self, action, mode="ro"):
        """Another process acts after the proof, before the connection with this mode opens the registry."""
        connect, done = sqlite3.connect, []

        def late(target, *arguments, **options):
            if str(target).endswith("?mode=" + mode):
                done.append(target)
                action()
            return connect(target, *arguments, **options)
        with mock.patch.object(sqlite3, "connect", late):
            yield done

    @unittest.skipUnless(os.name == "nt", "only Windows settles the format fixture")
    def test_sqlite_settles_the_stopped_format_fixture_without_changing_it(self):
        empty = "PRAGMA wal_checkpoint(TRUNCATE);"
        for name, files, jobs in (
                ("stopped", self.stopped(), self.KEPT), ("opened again", self.reopened(self.stopped()), self.KEPT),
                ("grown", self.stopped(self.MANY + self.LATE + empty), [*self.KEPT, (4, "late", "index", "payments")]),
                ("shrunk", self.stopped(self.MANY + empty + "DELETE FROM service_jobs WHERE seq > 9; VACUUM;" + empty),
                 self.KEPT)):
            with self.subTest(name):
                path = self.fixture(files)
                kept = path.with_name("service-1.4.owner.json")
                kept.write_text("{}")
                before = self.census(path)
                with self.assertRaisesRegex(ValueError, "still has SQLite sidecars"):
                    self.module.future_registry(path)
                self.assertEqual((self.census(path), before[self.LOG][1], self.main_file_jobs(files)), (before, b"", jobs))
                done = subprocess.run([sys.executable, "-B", str(SUITE / "keep-data-evidence.py"), "settle-registry", str(path)],
                                      capture_output=True, text=True, timeout=60)
                self.assertEqual((done.returncode, done.stderr), (0, ""))
                self.assertEqual(self.census(path), {file: before[file] for file in (path.name, kept.name)})
                info = path.stat()
                rows = [{"name": file, "bytes": len(files[file]), "sha256": hashlib.sha256(files[file]).hexdigest()}
                        for file in (path.name, self.SHARED, self.LOG)]
                receipt = json.loads(done.stdout)
                self.assertEqual([{key: row[key] for key in rows[0]} for row in receipt["before"]], rows)
                self.assertEqual(receipt["after"], receipt["before"][:1])
                self.assertEqual(receipt["after"][0], {
                    **rows[0], "device": info.st_dev, "inode": info.st_ino, "modified_ns": info.st_mtime_ns})
                # There is nothing left to settle, and only now does the unchanged guard admit the registry.
                self.assert_not_settled(path, "sidecars")
                self.assertEqual(self.module.future_registry(path)["original_user_version"], 15)
                self.assertEqual({file.name for file in path.parent.iterdir()}, {path.name, kept.name})
                self.assertEqual(int.from_bytes(path.read_bytes()[60:64], "big"), self.module.FUTURE_VERSION)
                self.assert_not_settled(path, "sidecars")

    @unittest.skipUnless(os.name == "nt", "only Windows settles the format fixture")
    def test_a_registry_that_is_not_proven_is_not_settled(self):
        name, files = "service-1.4.sqlite3", self.stopped()
        main, late = files[name], self.stopped(self.LATE)
        larger = self.stopped(self.MANY + "PRAGMA wal_checkpoint(TRUNCATE);")
        header = struct.pack(">6I", 0x377F0682, 3007000, 4096, 0, 1, 2)
        for label, other, message in (
                ("commit in the log", late, "log of the stopped fixture is not empty"),
                ("log that a checkpoint kept", self.stopped(self.LATE + "PRAGMA wal_checkpoint(PASSIVE);"), "not empty"),
                ("log with a header only", {**files, self.LOG: header + struct.pack(">II", *self.sums(header))}, "not empty"),
                ("log cut to nothing", {**late, self.LOG: b""}, "names a commit"),
                ("damaged log", {**late, self.LOG: late[self.LOG][:-1]}, "ends inside a frame"),
                ("no log", {name: main, self.SHARED: files[self.SHARED]}, "sidecars"),
                ("no shared index", {name: main, self.LOG: b""}, "sidecars"), ("main file alone", {name: main}, "sidecars"),
                ("rollback mode", {name: main[:18] + b"\1\1" + main[20:]}, "kept no log and shared index"),
                ("rollback mode with companions", {**files, name: main[:18] + b"\1\1" + main[20:]}, "sidecars"),
                ("journal", {**files, name + "-journal": b""}, "sidecars"), ("copy", {**files, name + "-bak": b""}, "sidecars"),
                ("empty shared index", {**files, self.SHARED: b""}, "shared index"),
                ("index of another registry", {**files, self.SHARED: larger[self.SHARED]}, "another registry"),
                ("cut main file", {**files, name: main[:-1]}, "ends inside a page"),
                ("damaged page", {**files, name: main[:4096] + b"\xff" * 4096}, "is damaged"),
                ("earlier format", self.stopped("PRAGMA user_version = 14; PRAGMA wal_checkpoint(TRUNCATE);"), "unexpected format"),
                ("future format", self.stopped("PRAGMA user_version = 777077; PRAGMA wal_checkpoint(TRUNCATE);"),
                 "unexpected format")):
            with self.subTest(label):
                self.assert_not_settled(self.fixture(other), message)
        for file in files:
            with self.subTest("hard link", name=file):
                path = self.fixture(files)
                os.link(path.with_name(file), path.parents[1] / "alias")
                self.assert_not_settled(path, "plain file of its own")
            limits = {**self.module.LIMITS, file: len(files[file]) - 1}
            with self.subTest("too large", name=file), mock.patch.object(self.module, "LIMITS", limits):
                self.assert_not_settled(self.fixture(files), f"^{file} is too large")
        with self.subTest("owner"), mock.patch.object(self.module, "owned_by_this_user", lambda stream: False):
            self.assert_not_settled(self.fixture(files), "another user")
        with self.subTest("open"):
            path = self.fixture(files)
            with closing(sqlite3.connect(path)) as db:
                db.execute("SELECT count(*) FROM service_jobs").fetchall()
                with self.assertRaises(PermissionError):
                    self.module.settle_registry(path)
                self.assertEqual({file.name for file in path.parent.iterdir()}, set(files))

    def test_only_the_disposable_format_fixture_on_windows_is_settled(self):
        files, suite = self.stopped(), "AIRK KeepData Suite " + "0a" * 16
        with self.subTest("another platform"), mock.patch.object(self.module.sys, "platform", "linux"), self.opened() as seen:
            self.assert_not_settled(self.fixture(files), "Only Windows")
            self.assertEqual(seen, [])
        with mock.patch.object(self.module.sys, "platform", "win32"), self.opened() as seen:
            for name, place in {"elsewhere": self.place(files), "installation": self.fixture(files, "AIRK Service", "trim"),
                                "another case": self.fixture(files, case="15.4-silent"),
                                "suite of another name": self.fixture(files, suite + "0"),
                                "case outside the suite": self.fixture(files, suite, "15.10-inno-old")}.items():
                with self.subTest(name):
                    self.assert_not_settled(place, "disposable format fixture")
            path = self.fixture(files)
            self.assert_not_settled(path.with_name(self.LOG), "disposable format fixture")
            with self.subTest("dot-dot"):
                self.assert_not_settled(path.parent / ".." / "state" / path.name, "plain absolute path")
            with self.subTest("relative"), chdir(path.parents[3]):
                self.assert_not_settled(path.relative_to(path.parents[3]), "plain absolute path")
            if os.name == "nt":
                import _winapi
                alias = path.parents[1] / "alias"
                _winapi.CreateJunction(str(path.parent), str(alias))
                self.addCleanup(alias.rmdir)
                with self.subTest("junction"):
                    self.assert_not_settled(alias / path.name, "link or unexpected type")
            self.assertEqual(seen, [])

    @unittest.skipUnless(os.name == "nt", "only Windows settles the format fixture")
    def test_a_change_after_the_proof_is_refused_and_never_settled(self):
        files, name = self.stopped(), "service-1.4.sqlite3"
        writer = ("import os, sqlite3, sys; db = sqlite3.connect(sys.argv[1], isolation_level=None);"
                  "db.executescript(sys.argv[2]); os._exit(0)")
        # The last transaction writes a page as it was, so only the log shows that something was written.
        for statement, jobs in ((self.LATE, [*self.KEPT, (4, "late", "index", "payments")]),
                                ("BEGIN; UPDATE service_jobs SET id = 'other' WHERE seq = 1;"
                                 "UPDATE service_jobs SET id = 'first' WHERE seq = 1; COMMIT;", self.KEPT)):
            for mode in ("ro", "rw"):
                with self.subTest("commit", mode=mode, statement=statement):
                    path = self.fixture(files)
                    commit = lambda: subprocess.run([sys.executable, "-B", "-c", writer, str(path), statement],
                                                    check=True, timeout=60)
                    with self.before_sqlite(commit, mode) as done, self.assertRaisesRegex(ValueError, "changed after it was proven"):
                        self.module.settle_registry(path)
                    self.assertEqual(len(done), 1)
                    # The main file is as before, and the log still holds the commit.
                    self.assertEqual(path.read_bytes(), files[name])
                    self.assertGreater(path.with_name(self.LOG).stat().st_size, 0)
                    self.assertEqual(self.module.index_requests(path)["jobs"], jobs)
        with self.subTest("commit that reached the main file"):
            path = self.fixture(files)

            def replace():
                with closing(sqlite3.connect(path, isolation_level=None)) as db:
                    db.execute(self.LATE)
                for file in (self.SHARED, self.LOG):
                    path.with_name(file).write_bytes(files[file])
                os.utime(path, ns=(1, stamp))
            stamp = path.stat().st_mtime_ns
            with self.before_sqlite(replace), self.assertRaisesRegex(ValueError, "changed after it was proven"):
                self.module.settle_registry(path)
            self.assertEqual({file.name for file in path.parent.iterdir()}, set(files))
        with self.subTest("another user"):
            path, others = self.fixture(files), []

            def join():
                others.append(sqlite3.connect(path))
                others[0].execute("SELECT count(*) FROM service_jobs").fetchall()
            with self.before_sqlite(join), self.assertRaises(PermissionError):
                self.module.settle_registry(path)
            self.assertEqual({file.name for file in path.parent.iterdir()}, set(files))
            others[0].close()

        for kept, message in ((self.LOG,), "missing or unexpected"), ((self.LOG, self.SHARED), "kept a companion"):
            with self.subTest("companions that cannot be removed", kept=kept):
                path, held = self.fixture(files), []
                with self.before_sqlite(lambda: held.extend(path.with_name(file).open("rb") for file in kept)):
                    try:
                        with self.assertRaisesRegex(ValueError, message):
                            self.module.settle_registry(path)
                    finally:
                        for file in held:
                            file.close()
                self.assertEqual({file.name for file in path.parent.iterdir()}, {name, *kept})
                self.assertEqual((path.read_bytes(), path.with_name(self.LOG).read_bytes()), (files[name], b""))
        with self.subTest("writer during the comparison"):
            path, names, refused = self.fixture(files), self.module.registry_names, []

            def write(folder):
                if opened and not refused:
                    refused.append(True)
                    with closing(sqlite3.connect(path, timeout=0, isolation_level=None)) as db:
                        with self.assertRaisesRegex(sqlite3.OperationalError, "locked"):
                            db.execute(self.LATE)
                return names(folder)
            with self.before_sqlite(lambda: None, "rw") as opened, mock.patch.object(self.module, "registry_names", write):
                self.module.settle_registry(path)
            self.assertEqual((refused, path.read_bytes()), ([True], files[name]))
        def swap(path):
            copy = path.with_name("copy")
            copy.write_bytes(path.read_bytes())
            os.utime(copy, ns=(path.stat().st_atime_ns, path.stat().st_mtime_ns))
            os.replace(copy, path)
        for label, change, message in (
                ("equal copy", swap, "changed after it was proven"),
                ("write time", lambda path: os.utime(path, ns=(1, 10**18)), "changed after it was proven"),
                ("journal", lambda path: path.with_name(name + "-journal").touch(), "changed after it was proven")):
            with self.subTest(label):
                path = self.fixture(files)
                with self.before_sqlite(lambda: change(path)) as done, self.assertRaisesRegex(ValueError, message):
                    self.module.settle_registry(path)
                self.assertEqual((len(done), path.read_bytes()), (1, files[name]))
                self.assertLessEqual(set(files), {file.name for file in path.parent.iterdir()})
        with self.subTest("folder"):
            path = self.fixture(files)
            with self.before_sqlite(lambda: path.parent.rename(path.parents[1] / "moved")), self.assertRaises(PermissionError):
                self.module.settle_registry(path)
            self.assertEqual({file.name: file.read_bytes() for file in path.parent.iterdir()}, files)

    def test_what_sqlite_leaves_in_the_index_without_a_commit_is_accepted(self):
        def index(files):
            size, frames, pages, first, second = struct.unpack("<HIIII", files[self.SHARED][14:32])
            return frames, size, pages, bool(first or second)
        # A checkpoint keeps the sizes and the checksum of the emptied log. A process that opens it finds zeros.
        checkpoint = self.stopped()
        self.assertEqual(index(checkpoint), (0, 4096, 2, True))
        fresh = self.reopened(checkpoint)
        self.assertEqual((index(fresh), len(fresh[self.LOG])), ((0, 0, 0, False), 0))
        grown = self.stopped(self.MANY + "PRAGMA wal_checkpoint(TRUNCATE);")
        spill = "PRAGMA wal_autocheckpoint = 0; PRAGMA cache_size = 5; BEGIN; UPDATE service_jobs SET kind = 'index';"
        unfinished = self.reopened(grown, spill)
        again = self.reopened(unfinished)
        for files in (unfinished, again):
            self.assertEqual(index(files)[:3], (0, 0, 0))
            self.assertGreater(len(self.frames(files)), 5)
        for name, files in {"checkpoint": checkpoint, "fresh": fresh, "grown": grown, "unfinished": unfinished,
                            "opened after an unfinished log": again,
                            "unfinished after a restart": self.stopped(
                                self.MANY + "PRAGMA wal_checkpoint(RESTART);" + spill),
                            "shrunk": self.stopped(self.MANY + "PRAGMA wal_checkpoint(TRUNCATE); DELETE FROM service_jobs"
                                                   " WHERE seq > 9; VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")}.items():
            with self.subTest(name):
                self.assert_jobs(files, self.KEPT)
        # These checkpoints keep the log. It still holds the last commit.
        for mode in ("PASSIVE", "FULL", "RESTART"):
            files = self.stopped(self.LATE + f"PRAGMA wal_checkpoint({mode});")
            self.assertGreater(len(files[self.LOG]), 0)
            for name, state in {mode: files, f"{mode}, opened again": self.reopened(files)}.items():
                with self.subTest(name):
                    self.assert_jobs(state, [*self.KEPT, (4, "late", "index", "payments")])

    def test_an_index_of_another_registry_is_refused_also_without_a_commit(self):
        files = self.stopped()
        shared = files[self.SHARED]
        self.assertEqual(self.with_index(shared), shared)
        for name, changed in {"page size": {"page_size": 1024}, "page count": {"pages": 3},
                              "only a page size": {"pages": 0}, "only a page count": {"page_size": 0},
                              "another byte order": {"big_endian": 1}, "not ready": {"ready": 0},
                              "another version": {"version": 3007001}}.items():
            with self.subTest(name):
                self.assert_refused({**files, self.SHARED: self.with_index(shared, **changed)}, "shared index")
        larger = self.stopped(self.MANY + "PRAGMA wal_checkpoint(TRUNCATE);")
        self.assert_refused({**files, self.SHARED: larger[self.SHARED]}, "belongs to another registry")
        # A log that ends after its header holds nothing. It still has to name the page size of the registry.
        for size in (4096, 1024):
            header = struct.pack(">6I", 0x377F0682, 3007000, size, 0, 1, 2)
            log = {**files, self.LOG: header + struct.pack(">II", *self.sums(header))}
            with self.subTest("log without frames", size=size):
                if size == 4096:
                    self.assert_jobs(log, self.KEPT)
                else:
                    self.assert_refused(log, "unexpected format")
        # With a commit, each of these values has to be the one in the log.
        files = self.stopped(self.LATE)
        for name, changed in {"page size": {"page_size": 1024}, "page count": {"pages": 3},
                              "no page count": {"pages": 0}, "salt": {"salt": b"old salt"},
                              "checksum": {"first": 1}, "another byte order": {"big_endian": 1}}.items():
            with self.subTest("with a commit", name=name):
                self.assert_refused({**files, self.SHARED: self.with_index(files[self.SHARED], **changed)}, "shared index")

    def test_nothing_is_opened_beside_an_unexpected_name(self):
        name, files = "service-1.4.sqlite3", self.stopped(self.LATE)
        expected = [name, self.SHARED, self.LOG]
        with self.opened() as seen:
            self.assert_jobs(files, [*self.KEPT, (4, "late", "index", "payments")])
        # Each file is read twice and nothing else is opened.
        self.assertEqual(seen, 2 * [entry for file in expected for entry in (file, f"{file} read")])
        sets = {"many files": {**files, **{f"{name}-bak-{number}": b"x" for number in range(20)}},
                "journal": {**files, name + "-journal": b""}, "super-journal": {**files, name + "-mj0123ABCD": b""},
                "no log": {name: files[name], self.SHARED: files[self.SHARED]},
                "no shared index": {name: files[name], self.LOG: files[self.LOG]},
                "other spelling": {name: files[name], self.SHARED: files[self.SHARED], name + "-WAL": files[self.LOG]}}
        for label, other in sets.items():
            with self.subTest(label), self.opened() as seen:
                self.assert_refused(other, "sidecars")
                self.assertEqual(seen, [])
        with self.subTest("folder"), self.opened() as seen:
            path = self.place(files)
            path.with_name(name + "-old").mkdir()
            with self.assertRaisesRegex(ValueError, "sidecars"):
                self.module.index_requests(path)
            self.assertEqual(seen, [])
        # The second read has the same rule.
        path, build = self.place(files), self.module.committed_database

        def during(read):
            path.with_name(name + "-journal").touch()
            return build(read)
        with self.opened() as seen, mock.patch.object(self.module, "committed_database", during):
            with self.assertRaisesRegex(ValueError, "changed during the read"):
                self.module.index_requests(path)
        self.assertEqual(seen, [entry for file in expected for entry in (file, f"{file} read")])

    def test_a_file_above_its_limit_is_not_read(self):
        name, files = "service-1.4.sqlite3", self.stopped(self.LATE)
        expected = [name, self.SHARED, self.LOG]
        for at, file in enumerate(expected):
            limits = {**self.module.LIMITS, file: len(files[file]) - 1}
            with self.subTest(file), mock.patch.object(self.module, "LIMITS", limits), self.opened() as seen:
                self.assert_refused(files, f"^{file} is too large")
                self.assertNotIn(f"{file} read", seen)
                self.assertEqual(seen[-1], file)
            exact = {**self.module.LIMITS, file: len(files[file])}
            with self.subTest(file, limit="exact"), mock.patch.object(self.module, "LIMITS", exact):
                self.assert_jobs(files, [*self.KEPT, (4, "late", "index", "payments")])
        # A log can make the database larger than its main file may be.
        files = self.stopped(self.MANY)
        with mock.patch.object(self.module, "LIMITS", {**self.module.LIMITS, name: len(files[name])}):
            self.assert_refused(files, "registry is too large")

    def test_a_path_that_is_not_plain_and_absolute_is_refused(self):
        path = self.place(self.stopped(self.LATE))
        self.assertEqual(len(self.module.index_requests(path)["jobs"]), 3)
        inner = path.parent / "inner"
        inner.mkdir()
        alias, outer = self.root / "alias", self.root / "outer"
        if os.name == "nt":
            import _winapi
            _winapi.CreateJunction(str(path.parent), str(alias))
            _winapi.CreateJunction(str(self.root), str(outer))
        else:
            alias.symlink_to(path.parent, target_is_directory=True)
            outer.symlink_to(self.root, target_is_directory=True)
        self.addCleanup(lambda: [link.rmdir() if os.name == "nt" else link.unlink() for link in (alias, outer)])
        for name, other, message in (
                ("parent link", alias / path.name, None), ("ancestor link", outer / path.parent.name / path.name, None),
                ("dot-dot", inner / ".." / path.name, "plain absolute path"),
                ("dot-dot through a link", alias / "inner" / ".." / path.name, "plain absolute path"),
                ("relative", Path(path.name), "plain absolute path"),
                ("relative folder", Path(path.parent.name, path.name), "plain absolute path")):
            with self.subTest(name), chdir(self.root if name == "relative folder" else path.parent), self.opened() as seen:
                self.assertTrue(other.is_file())
                with self.assertRaisesRegex((OSError, ValueError), message or ""):
                    self.module.index_requests(other)
                self.assertEqual(seen, [])

    def test_a_committed_job_that_only_the_log_holds_is_listed(self):
        files = self.stopped(self.LATE)
        self.assertEqual(self.main_file_jobs(files), self.KEPT)
        self.assert_jobs(files, [*self.KEPT, (4, "late", "index", "payments")])
        path = self.place(files)
        before = self.census(path)
        done = subprocess.run([sys.executable, "-B", str(SUITE / "keep-data-evidence.py"), "index-requests", str(path)],
                              capture_output=True, text=True, timeout=60)
        self.assertEqual((done.returncode, done.stderr), (0, ""))
        self.assertEqual(json.loads(done.stdout), {"jobs": [
            [1, "first", "index", "payments"], [3, "new", "rebuild", "payments"], [4, "late", "index", "payments"]]})
        self.assertEqual(self.census(path), before)

    def test_the_last_commit_of_every_page_counts(self):
        # A growing transaction, then a change, a removal and a new job on pages that the log already holds.
        files = self.stopped(self.MANY + "UPDATE service_jobs SET kind = 'index' WHERE seq = 49;"
                             "UPDATE service_jobs SET project = 'moved' WHERE seq = 1;"
                             "DELETE FROM service_jobs WHERE seq = 3;" + self.LATE)
        commits = [pages for pages, _ in self.frames(files) if pages]
        self.assertEqual(len(commits), 5)
        self.assertGreater(commits[-1] * 4096, len(files["service-1.4.sqlite3"]) + 10 * 4096)
        self.assert_jobs(files, [(1, "first", "index", "moved"), (4, "late", "index", "payments"),
                                 (49, "0" * 998 + "49", "index", "payments")])
        # A log may also make the database smaller than its main file.
        files = self.stopped(self.MANY + "PRAGMA wal_checkpoint(TRUNCATE);"
                             "DELETE FROM service_jobs WHERE seq > 9; VACUUM;" + self.LATE)
        self.assertLess(self.frames(files)[-1][0] * 4096, len(files["service-1.4.sqlite3"]))
        self.assert_jobs(files, [*self.KEPT, (4, "late", "index", "payments")])

    def test_the_rest_of_an_earlier_log_and_an_open_transaction_are_left_out(self):
        restarted = self.MANY + "PRAGMA wal_checkpoint(PASSIVE);" + self.LATE
        late = [*self.KEPT, (4, "late", "index", "payments")]
        files = self.stopped(restarted)
        salts = [salt for _, salt in self.frames(files)]
        self.assertNotEqual(salts[0], salts[-1])
        self.assert_jobs(files, late)
        # SQLite shortens such a log to its limit, also inside an old frame.
        files = self.stopped("PRAGMA journal_size_limit = 20000;" + restarted)
        self.assertEqual(len(files[self.LOG]), 20000)
        self.assertNotEqual((20000 - 32) % (4096 + 24), 0)
        self.assert_jobs(files, late)
        # Whole and valid frames without a commit, from a transaction that never ended.
        files = self.stopped(self.MANY + "PRAGMA wal_checkpoint(TRUNCATE);" + self.LATE +
                             "PRAGMA cache_size = 5; BEGIN; UPDATE service_jobs SET kind = 'index';")
        self.assertGreater(len(self.frames(files)), 5)
        self.assertEqual(self.frames(files)[-1][0], 0)
        self.assert_jobs(files, late)

    def test_a_cut_or_damaged_log_is_refused(self):
        files = self.stopped(self.LATE + "UPDATE service_jobs SET project = 'moved' WHERE seq = 4;")
        log, frame = files[self.LOG], 4096 + 24
        self.assertEqual(len(log), 32 + 2 * frame)
        # Both commits are whole frames, so only the shared index still knows of a cut at a frame.
        for name, cut in {"empty": 0, "header": 32, "one commit": 32 + frame}.items():
            with self.subTest(name):
                self.assert_refused({**files, self.LOG: log[:cut]}, "shared index")
        for name, cut in {"inside the header": 31, "inside the salts": 32 + frame + 15,
                          "inside the last frame": len(log) - 1, "after a frame header": 32 + frame + 24}.items():
            with self.subTest(name):
                self.assert_refused({**files, self.LOG: log[:cut]}, "incomplete|inside a frame")
        for name, place in {"magic": 3, "version": 7, "page size": 10, "header salt": 16, "header checksum": 31,
                            "page number": 32 + 3, "commit size": 32 + 7, "first salt": 32 + 8, "first checksum": 32 + 16,
                            "first page": 32 + 24, "last commit size": 32 + frame + 7, "last salt": 32 + frame + 15,
                            "last checksum": 32 + frame + 23, "last page": len(log) - 1}.items():
            changed = bytearray(log)
            changed[place] ^= 1
            with self.subTest(name):
                self.assert_refused({**files, self.LOG: bytes(changed)}, "write-ahead log")
        for name, other in {"zeros": bytes(len(log)), "partial tail": log + log[32:32 + 40], "short tail": log + b"\0" * 8,
                            "repeated frame": log + log[-frame:]}.items():
            with self.subTest(name):
                self.assert_refused({**files, self.LOG: other}, "write-ahead log")
        parted = log[:-frame] + bytes(frame) + log[-frame:]
        self.assert_refused({**files, self.LOG: parted}, "continues after its end")
        # A log of another version whose header is whole: 24 bytes and their checksum.
        header, first, second = log[:7] + bytes([log[7] ^ 1]) + log[8:24], 0, 0
        for left, right in struct.iter_unpack("<II", header):
            first = (first + left + second) % 2**32
            second = (second + right + first) % 2**32
        self.assert_refused({**self.stopped(), self.LOG: header + struct.pack(">II", first, second)}, "unexpected format")
        # A shared index that knows of no commit, and the log and index of another run, are valid by themselves.
        self.assert_refused({**files, self.SHARED: self.stopped()[self.SHARED]}, "different commits")
        other = self.stopped(self.LATE + "UPDATE service_jobs SET project = 'other' WHERE seq = 4;")
        self.assert_refused({**files, self.LOG: other[self.LOG]}, "different commits")
        self.assert_refused({**files, self.SHARED: other[self.SHARED]}, "different commits")

    def test_a_partial_or_suspicious_file_set_is_refused(self):
        name = "service-1.4.sqlite3"
        for state in ("", self.LATE):
            files = self.stopped(state)
            shared, main = files[self.SHARED], files[name]
            sets = {
                "no log": {name: main, self.SHARED: shared}, "no shared index": {name: main, self.LOG: files[self.LOG]},
                "main file alone": {name: main}, "empty journal": {**files, name + "-journal": b""},
                "journal": {**files, name + "-journal": b"\xd9\xd5\x05\xf9\x20\xa1\x63\xd7"},
                "super-journal": {**files, name + "-mj0123ABCD": b""},
            }
            for label, other in sets.items():
                with self.subTest(label, log=bool(state)):
                    self.assert_refused(other, "sidecars")
            both = bytearray(shared)
            # The change counter, which nothing but the checksum of the header covers.
            both[8] ^= 1
            both[56] ^= 1
            indexes = {"empty": b"", "zeros": bytes(len(shared)), "short": shared[:135], "both copies": bytes(both),
                       "first copy": bytes([shared[0] ^ 1]) + shared[1:],
                       "second copy": shared[:48] + bytes([shared[48] ^ 1]) + shared[49:]}
            for label, other in indexes.items():
                with self.subTest("shared index", change=label, log=bool(state)):
                    self.assert_refused({**files, self.SHARED: other}, "shared index")
            databases = {"empty": b"", "cut page": main[:-1], "cut header": main[:99], "text": b"x" * len(main),
                         "mixed modes": main[:18] + b"\1\2" + main[20:]}
            for label, other in databases.items():
                with self.subTest("main file", change=label, log=bool(state)):
                    self.assert_refused({**files, name: other}, "registry")
        # The main file may lack a page only while the log still holds a committed copy of it.
        files = self.stopped()
        self.assert_refused({**files, name: files[name][:-4096]}, "size that its header names")
        files = self.stopped(self.LATE)
        self.assert_jobs({**files, name: files[name][:-4096]}, [*self.KEPT, (4, "late", "index", "payments")])
        files = self.stopped(self.MANY + "PRAGMA wal_checkpoint(TRUNCATE);" + self.LATE)
        self.assert_refused({**files, name: files[name][:-3 * 4096]}, "lost a page")
        with self.assertRaisesRegex(ValueError, "disposable service registry"):
            self.module.index_requests(self.place({self.LOG: b""}))
        with self.assertRaisesRegex(ValueError, "disposable service registry"):
            self.module.index_requests(self.place(self.stopped()).with_name("other.sqlite3"))
        files = self.stopped()
        main = files[name]
        for modes in (b"\1\2", b"\3\3"):
            self.assert_refused({name: main[:18] + modes + main[20:]}, "not a SQLite database")
        # A header that counts a free page which the file does not have.
        self.assert_refused({**files, name: main[:39] + b"\1" + main[40:]}, "is damaged")
        self.assert_refused(self.stopped("PRAGMA user_version = 14;"), "unexpected format")

    def test_a_linked_foreign_or_replaced_file_is_refused(self):
        files = self.stopped(self.LATE)
        for name in files:
            with self.subTest("hard link", name=name):
                path = self.place(files)
                os.link(path.with_name(name), self.root / f"alias-of-{name}")
                with self.assertRaisesRegex(ValueError, "not a plain file"):
                    self.module.index_requests(path)
            with self.subTest("folder", name=name):
                path = self.place({other: data for other, data in files.items() if other != name})
                path.with_name(name).mkdir()
                with self.assertRaises((OSError, ValueError)):
                    self.module.index_requests(path)
            with self.subTest("symbolic link", name=name):
                path = self.place({other: data for other, data in files.items() if other != name})
                (self.root / f"target-of-{name}").write_bytes(files[name])
                try:
                    path.with_name(name).symlink_to(self.root / f"target-of-{name}")
                except OSError as error:
                    self.skipTest(f"This account cannot make a symbolic link: {error}")
                with self.assertRaises((OSError, ValueError)):
                    self.module.index_requests(path)
        for foreign in files:
            # The files are read in the order of their names.
            owned = [name != foreign for name in sorted(files)]
            with self.subTest("owner", name=foreign), \
                    mock.patch.object(self.module, "owned_by_this_user", side_effect=owned):
                self.assert_refused(files, f"^{foreign} belongs to another user")

    def test_the_owner_of_an_open_file_is_read(self):
        own = self.root / "own"
        own.touch()
        with own.open("rb") as stream:
            self.assertTrue(self.module.owned_by_this_user(stream))
            if os.name != "nt":
                with mock.patch.object(self.module.os, "geteuid", return_value=os.geteuid() + 1):
                    self.assertFalse(self.module.owned_by_this_user(stream))
        if os.name == "nt":
            with (Path(os.environ["SystemRoot"]) / "System32/kernel32.dll").open("rb") as stream:
                self.assertFalse(self.module.owned_by_this_user(stream))

    @unittest.skipUnless(os.name == "nt", "only Windows names an owner by a SID")
    def test_a_missing_or_invalid_sid_is_never_compared(self):
        import ctypes
        for name, owner, valid, size, expected in (
                ("no owner", None, 1, 28, False), ("invalid owner", 4096, 0, 28, False),
                ("valid owner", 4096, 1, 28, True), ("no token user", 4096, 1, 0, "did not name the user")):
            library = mock.Mock()

            def security(*arguments, owner=owner):
                arguments[3]._obj.value = owner
                return 0

            def token(_, kind, facts, length, returned, size=size):
                facts[:8] = (8192).to_bytes(8, "little")
                returned._obj.value = size
                return 1
            library.GetSecurityInfo.side_effect, library.GetTokenInformation.side_effect = security, token
            library.IsValidSid.return_value, library.EqualSid.return_value = valid, 1
            path = self.root / "owned"
            path.touch()
            with self.subTest(name), path.open("rb") as stream, mock.patch.object(ctypes, "WinDLL", lambda *_, **__: library):
                if isinstance(expected, str):
                    with self.assertRaisesRegex(ValueError, expected):
                        self.module.owned_by_this_user(stream)
                else:
                    self.assertIs(self.module.owned_by_this_user(stream), expected)
                self.assertEqual(library.EqualSid.called, expected is True)
                self.assertEqual((library.CloseHandle.call_count, library.LocalFree.call_count), (1, 1))

    def test_files_that_change_during_the_read_are_refused(self):
        files = self.stopped(self.LATE)
        build = self.module.committed_database

        def replaced(path):
            copy = self.root / "copy"
            copy.write_bytes(path.read_bytes())
            os.replace(copy, path)

        changes = {"journal added": lambda path: path.with_name(path.name + "-journal").touch()}
        for name in files:
            changes[f"{name} written"] = lambda path, name=name: os.truncate(path.with_name(name), 0)
            changes[f"{name} replaced"] = lambda path, name=name: replaced(path.with_name(name))
        for label, change in changes.items():
            path = self.place(files)
            blocked = []

            def during(seen):
                try:
                    change(path)
                except PermissionError as error:
                    blocked.append(error)
                return build(seen)

            with self.subTest(label), mock.patch.object(self.module, "committed_database", during):
                if os.name == "nt" and label != "journal added":
                    # Windows keeps the held files unchanged, so the read is complete.
                    self.assertEqual(len(self.module.index_requests(path)["jobs"]), 3)
                    self.assertEqual(len(blocked), 1)
                else:
                    with self.assertRaisesRegex(ValueError, "changed during the read"):
                        self.module.index_requests(path)
                    self.assertEqual(blocked, [])

    @unittest.skipUnless(os.name == "nt", "only Windows refuses to share a file that another process writes")
    def test_a_registry_that_is_still_open_is_refused(self):
        path = self.place(self.stopped(self.LATE))
        with closing(sqlite3.connect(path)) as db:
            db.execute("SELECT count(*) FROM service_jobs").fetchone()
            with self.assertRaises(PermissionError):
                self.module.index_requests(path)

    def test_the_future_format_guard_still_refuses_every_sidecar(self):
        for state in ("", self.LATE):
            path = self.place(self.stopped(state))
            before = self.census(path)
            with self.assertRaisesRegex(ValueError, "still has SQLite sidecars"):
                self.module.future_registry(path)
            self.assertEqual(self.census(path), before)


if __name__ == "__main__":
    unittest.main()
