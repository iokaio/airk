# SPDX-License-Identifier: Apache-2.0
"""Model-free checks for retiring only completed, vector-only fixture work."""
import json
from pathlib import Path
import sqlite3
import unittest
from unittest.mock import patch

from heron_pause_settled import eligible_jobs, settled


class RetiredWork(unittest.TestCase):
    def test_vector_only_project_requires_matching_root_and_registration(self):
        work = Path(__file__).resolve().parent
        with sqlite3.connect(":memory:") as db:
            db.execute("CREATE TABLE projects(binding,registered,paused,payload)")
            db.execute("CREATE TABLE service_jobs(project,id,kind,state)")
            db.execute("INSERT INTO projects VALUES('b',1,0,?)", (json.dumps({"root": str(work)}),))
            db.execute("INSERT INTO service_jobs VALUES('b','v','vectors','running')")
            self.assertEqual(eligible_jobs(db, "b", work), [("v", "vectors", "running")])
            self.assertEqual(eligible_jobs(db, "b", work.parent), [])
            self.assertEqual(eligible_jobs(db, "foreign", work), [])
            db.execute("INSERT INTO service_jobs VALUES('b','x','verify','pending')")
            self.assertEqual(eligible_jobs(db, "b", work), [])
            db.execute("UPDATE service_jobs SET state='succeeded' WHERE id='x'")
            db.execute("UPDATE projects SET paused=1")
            self.assertEqual(eligible_jobs(db, "b", work), [])
            db.execute("UPDATE projects SET paused=0,registered=0")
            self.assertEqual(eligible_jobs(db, "b", work), [])

    def test_provisional_or_incomplete_actor_cannot_qualify(self):
        self.assertIsNone(settled(None, {"completed": False}, None, None))
        self.assertIsNone(settled(None, {"completed": True, "runner_exit": 1}, None, None))
        with patch("heron_pause_settled.read", return_value={"completed": False}):
            self.assertIsNone(settled(Path("unused"), {"completed": True, "runner_exit": 0}, None, None))
    def test_actor_transport_can_differ_from_the_measured_product_hook_profile(self):
        folder = Path("measure")
        work = folder / "work"
        control, cli = Path("control"), Path("airkctl")
        pub = {"binding": "b", "ok": True, "profile": "small-map", "publication": "p", "revision": "p"}
        hooks = {"control": str(control), "airkctl": str(cli), "profile": "small-map", "fixture_publication": pub}
        row = {"task": "a", "arm": "small-map", "runner_exit": 0, "completed": True, "cost_usd": 0.25, "graded": False}
        session = {"arm": "plain", "product_hooks": hooks, "completed": True, "exit_code": 0, "timed_out": False,
                   "cost_usd": 0.25, "prepared_workspace": {"work": str(work)}}
        grade = {"session": str(folder), "task": "a", "graded": False}
        with (patch("heron_pause_settled.read", side_effect=[session, grade, hooks]),
              patch("heron_pause_settled.canonical", side_effect=Path),
              patch("heron_pause_settled.terminal_result", return_value=True),
              patch.object(Path, "is_dir", return_value=True), patch.object(Path, "is_file", return_value=True)):
            self.assertEqual(settled(folder, row, control, cli), pub)