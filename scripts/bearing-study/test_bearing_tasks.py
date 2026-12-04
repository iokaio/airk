# SPDX-License-Identifier: Apache-2.0
"""Model-free controls for the task loader, schedule and freeze, on a synthetic book only."""
import json
import tempfile
import unittest
from collections import Counter
from pathlib import Path

import _paths  # noqa: F401
import bearing_tasks as tasks

PIN = "0123456789abcdef0123456789abcdef01234567"
BOOK = f"""# Synthetic book

| Repository | Commit | Date |
| --- | --- | --- |
| munarium | `{PIN}` | 2026-01-01 |
| askthefiles | `{PIN.replace('0', '1')}` | 2026-01-01 |
| ServiceWire | `{PIN.replace('0', '2')}` | 2026-01-01 |

## Main sample (6 tasks)

### Category A: coding (3)

**A1** · C1 · munarium · reason one.
> Do the first thing
> across two lines.

Key writer: never shown to the actor.

**A2** · C2 · askthefiles · reason two.
> Do the second thing.

**A3** · C3 · ServiceWire · reason three.
> Do the third thing.

### Category B: review (3)

**B1** · N1 · munarium · reason.
> Review one.

**B2** · N2 · askthefiles · reason.
> Review two.

**B3** · N3 · ServiceWire · reason.
> Review three.

## Confirmation reserve (1 task; untouched)

**R1** · C1 · ServiceWire.
> Reserve task.

## Shakedown (2 tasks)

**P1** · ServiceWire.
> Shake one.

**P2** · munarium.
> Shake two.
"""


class TaskTests(unittest.TestCase):
    def test_book_parses_sets_categories_pins_and_text(self):
        book = tasks.parse_book(BOOK)
        by_id = {t["id"]: t for t in book["tasks"]}
        self.assertEqual(Counter(t["set"] for t in book["tasks"]), {"main": 6, "reserve": 1, "shakedown": 2})
        self.assertEqual(by_id["A1"]["instruction"], "Do the first thing across two lines.")
        self.assertNotIn("Key writer", json.dumps(by_id))
        self.assertEqual((by_id["B2"]["category"], by_id["R1"]["category"], by_id["P1"]["cases"]), ("B", None, ""))
        self.assertEqual(by_id["A2"]["commit"], PIN.replace("0", "1"))

    def test_bad_books_refuse(self):
        for broken in (BOOK.replace("> Review two.", ""), BOOK.replace("**B1**", "**A1**"),
                       BOOK.replace(f"| munarium | `{PIN}` | 2026-01-01 |\n", "")):
            with self.assertRaises(ValueError):
                tasks.parse_book(broken)

    def test_tasks_schedule_and_freeze(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            book = root / "book.md"
            book.write_text(BOOK, encoding="utf-8")
            manifest = tasks.write_tasks(book, root / "tasks")
            solver = json.loads((root / "tasks" / "A1" / "solver.json").read_text(encoding="utf-8"))
            self.assertEqual(solver["instruction"], "Do the first thing across two lines.")
            self.assertNotIn("instruction", json.dumps(manifest))

            plan = tasks.schedule(manifest, seed=7)
            self.assertEqual(plan, tasks.schedule(manifest, seed=7))
            runs = plan["runs"]
            self.assertEqual([r["phase"] for r in runs[:4]], ["shakedown"] * 4)
            main = [r for r in runs if r["phase"] == "main"]
            self.assertEqual(len(main), 12)
            self.assertNotIn("R1", {r["task"] for r in runs})
            self.assertEqual(plan["reserve"], ["R1"])
            # Both arms of a task are back to back, and S0 goes first for one or two of each category's three.
            for first, second in zip(main[::2], main[1::2]):
                self.assertEqual(first["task"], second["task"])
                self.assertEqual({first["arm"], second["arm"]}, {"S0", "S1"})
            for category in "AB":
                s0_first = sum(1 for r in main[::2] if r["category"] == category and r["arm"] == "S0")
                self.assertIn(s0_first, (1, 2))
            # Interleaved: no repository runs two tasks in a row while another still has tasks.
            repos = [r["repository"] for r in main[::2]]
            self.assertTrue(all(a != b for a, b in zip(repos, repos[1:])), repos)

            (root / "schedule.json").write_text(json.dumps(plan), encoding="utf-8")
            (root / "arms.json").write_text("{}", encoding="utf-8")
            keys = root / "keys"
            keys.mkdir()
            for task_id in ("A1", "A2", "A3", "B1", "B2", "B3"):
                (keys / f"{task_id}.md").write_text("key", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "R1"):
                tasks.freeze(book, keys, root / "tasks" / "manifest.json", root / "schedule.json", root / "arms.json", None)
            (keys / "R1.md").write_text("key", encoding="utf-8")
            frozen = tasks.freeze(book, keys, root / "tasks" / "manifest.json", root / "schedule.json",
                                  root / "arms.json", None)
            self.assertEqual(frozen["counts"], {"main": 6, "reserve": 1, "shakedown": 2})
            self.assertEqual(sorted(frozen["keys"]), ["A1", "A2", "A3", "B1", "B2", "B3", "R1"])
            checks = root / "checks"
            checks.mkdir()
            (checks / "A1.py").write_bytes(b"offline check")
            (checks / "R1.py").write_bytes(b"reserve check")
            freeze_inputs = (book, keys, root / "tasks" / "manifest.json", root / "schedule.json", root / "arms.json", None)
            with self.assertRaisesRegex(ValueError, "missing hidden-check proof"):
                tasks.freeze(*freeze_inputs, checks)
            overlay = [{"sha256": tasks.common.sha256_file(checks / "A1.py")}]
            for task_id in ("A1", "A2", "A3"):
                proof = {"schema": "airk.private.study-task-proof/1", "task": task_id, "sound": True,
                         "base": {"passed": False, "overlay": overlay}, "solution": {"passed": True, "overlay": overlay}}
                (keys / f"{task_id}.check-proof.json").write_text(json.dumps(proof), encoding="utf-8")
            dispositions = root / "check-dispositions.json"
            dispositions.write_text(json.dumps({"schema": "airk.bearing.check-dispositions/1", "checks": {
                "R1": {"status": "judges-only", "reason": "synthetic check passed the base"}}}), encoding="utf-8")
            classes = root / "exposure.json"
            classes.write_text(json.dumps({"bearing": [{"case": "C1", "pattern": "^Check"}]}), encoding="utf-8")
            result = tasks.freeze(*freeze_inputs, checks, classes, dispositions)
            frozen = result["hidden_check_proofs"]
            self.assertEqual(set(frozen), {"A1", "A2", "A3"})
            self.assertEqual(set(result["judge_only"]), {"R1"})
            self.assertEqual(result["files"]["exposure_classes"]["sha256"], tasks.common.sha256_file(classes))
            self.assertEqual(frozen["A1"]["sha256"], tasks.common.sha256_file(keys / "A1.check-proof.json"))
            self.assertEqual(frozen["A1"]["check_sha256"], tasks.common.sha256_file(checks / "A1.py"))
            (checks / "A1.py").write_bytes(b"changed offline check")
            with self.assertRaisesRegex(ValueError, "proof does not cover the sealed check"):
                tasks.freeze(*freeze_inputs, checks, classes, dispositions)
            book.write_text(BOOK + "\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "book changed"):
                tasks.freeze(book, keys, root / "tasks" / "manifest.json", root / "schedule.json", root / "arms.json", None)


if __name__ == "__main__":
    unittest.main()
