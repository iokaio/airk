# SPDX-License-Identifier: Apache-2.0
"""Behavior of the W0 evidence collector using disposable recovery folders."""

import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

COLLECTOR = Path(__file__).resolve().parents[1] / "integrated-suite" / "recovery-census.py"
SPEC = importlib.util.spec_from_file_location("recovery_census", COLLECTOR)
census = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(census)
FINISHED = census.PREFIX + "1" * 32
KEPT = census.PREFIX + "2" * 32


class RecoveryCensusTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        self.local = self.root / "Local"
        self.pointer = self.local / census.POINTER
        self.pointer.mkdir(parents=True)
        self.locations = {key: str(self.root / key)
                          for key in ("program", "data", "state", "cache", "logs")}
        self.write_active("settled")
        (self.pointer / "current.json").write_text(
            json.dumps({"program": self.locations["program"]}), encoding="utf-8")
        (self.pointer / "setup-history").mkdir()
        (self.pointer / "setup-history/history.json").write_bytes(b"keep")
        (self.local / FINISHED).mkdir()
        (self.local / FINISHED / "wrapper-outcome.txt").write_bytes(b"marker")
        self.kept = self.local / KEPT
        self.kept.mkdir()
        (self.kept / "request.json").write_bytes(b"original")
        (self.kept / "small.EXE").write_bytes(b"x")
        (self.kept / "small.Dll").write_bytes(b"x")
        (self.kept / "small.dat").write_bytes(b"x")
        with (self.kept / "large.log").open("wb") as stream:
            stream.truncate(census.MAX_FILE + 1)
        self.expected = {
            FINISHED: {"class": "finished by marker", "reason": "", "bytes": 6},
            KEPT: {"class": "kept", "reason": "unfinished", "bytes": census.MAX_FILE + 12},
        }
        self.helper = self.root / "private-stage" / "airk-setup.exe"
        self.helper.parent.mkdir()
        self.signals = {"review_action": "upgrade", "review_locations": self.locations,
                        "doctor_exit": 0, "service_status_exit": 0,
                        "temporary_helper_paths": [str(self.helper)]}

    def write_active(self, stage):
        (self.pointer / "active-setup.json").write_text(json.dumps({
            "stage": stage, "operation": {"locations": self.locations},
        }), encoding="utf-8")

    def take_before_and_copy(self):
        before = census.observe(self.local, self.expected)
        backup = self.root / "backup"
        self.assertEqual(census.backup(self.local, before, backup), 2)
        self.assertEqual(sorted(path.name for path in (backup / KEPT).iterdir()), ["request.json"])
        self.assertEqual((backup / KEPT / "request.json").read_bytes(), b"original")
        manifest = json.loads((backup / "backup.json").read_text(encoding="utf-8"))
        return before, manifest

    def test_lists_truth_and_checks_verified_backup_and_forecast_after_upgrade(self):
        before, manifest = self.take_before_and_copy()
        self.assertIn("setup-history/history.json", before["authority"])
        self.assertEqual(before["recovery"][KEPT]["entries"]["small.EXE"]["bytes"], 1)
        self.assertIn("modified_ns", before["recovery"][KEPT]["entries"]["small.EXE"])
        shutil.rmtree(self.local / FINISHED)
        after = census.observe(self.local, self.expected, after=True)
        self.assertEqual(census.compare(before, after, manifest, self.signals, ""), {"retired": 1, "kept": 1})

    def test_dry_run_requires_matching_totals_and_unique_names(self):
        path = self.root / "dry-run.log"
        log = (f"{FINISHED}\tfinished by marker\t6\t\n"
               f"{KEPT}\tkept\t{census.MAX_FILE + 12}\tunfinished\n"
               "TOTAL\t2\tmarker=1\trelay=0\tkept=1\n")
        path.write_text(log, encoding="utf-8")
        self.assertEqual(census.forecast(path), self.expected)
        path.write_text(log.replace("marker=1", "marker=0"), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "forecast total"):
            census.forecast(path)
        path.write_text(log.replace(KEPT, FINISHED), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "duplicate"):
            census.forecast(path)

    def test_unsettled_or_changed_before_roster_stops(self):
        self.write_active("prepared")
        with self.assertRaisesRegex(ValueError, "not settled"):
            census.observe(self.local, self.expected)
        self.write_active("settled")
        (self.local / (census.PREFIX + "3" * 32)).mkdir()
        with self.assertRaisesRegex(ValueError, "roster changed"):
            census.observe(self.local, self.expected)

    def test_does_not_follow_a_link_or_copy_a_hard_link(self):
        outside = self.root / "outside"
        outside.mkdir()
        sentinel = outside / "secret"
        sentinel.write_bytes(b"unchanged")
        if os.name == "nt":
            paths = dict(os.environ, W0_LINK=str(self.kept / "out"), W0_TARGET=str(outside))
            subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
                            "New-Item -ItemType Junction -Path $env:W0_LINK -Target $env:W0_TARGET | Out-Null"],
                           env=paths, check=True)
        else:
            (self.kept / "out").symlink_to(outside, target_is_directory=True)
        os.link(sentinel, self.kept / "hard")
        before = census.observe(self.local, self.expected)
        rows = before["recovery"][KEPT]["entries"]
        self.assertEqual(rows["out"], {"kind": "link"})
        self.assertEqual(rows["hard"], {"kind": "link"})
        self.assertNotIn("out/secret", rows)
        dest = self.root / "backup"
        with self.assertRaisesRegex(ValueError, "safely back up linked"):
            census.backup(self.local, before, dest)
        self.assertFalse(dest.exists())
        self.assertEqual(sentinel.read_bytes(), b"unchanged")

    def test_refuses_outputs_in_either_listed_area_and_existing_outputs(self):
        before = census.observe(self.local, self.expected)
        with self.assertRaisesRegex(ValueError, "inside recovery"):
            census.output_json(self.local, self.kept / "before.json", before)
        with self.assertRaisesRegex(ValueError, "inside the installation pointer"):
            census.backup(self.local, before, self.pointer / "backup")
        target = self.root / "existing.json"
        target.write_bytes(b"kept")
        with self.assertRaises(FileExistsError):
            census.output_json(self.local, target, before)
        self.assertEqual(target.read_bytes(), b"kept")

    def test_backup_refuses_a_file_changed_after_the_list(self):
        before = census.observe(self.local, self.expected)
        (self.kept / "request.json").write_bytes(b"changed file")
        target = self.root / "backup"
        with self.assertRaisesRegex(ValueError, "changed since listing"):
            census.backup(self.local, before, target)
        self.assertFalse((target / "backup.json").exists())

    def test_content_changes_and_wrong_deletions_are_reported(self):
        before, manifest = self.take_before_and_copy()
        path = self.kept / "request.json"
        observed = path.stat()
        path.write_bytes(b"modified")
        os.utime(path, ns=(observed.st_atime_ns, observed.st_mtime_ns))
        after = census.observe(self.local, self.expected, after=True)
        with self.assertRaisesRegex(ValueError, "(?s)forecast deletions still present.*kept folder changed"):
            census.compare(before, after, manifest, self.signals, "")
        shutil.rmtree(self.kept)
        after = census.observe(self.local, self.expected, after=True)
        with self.assertRaisesRegex(ValueError, "outside the forecast disappeared"):
            census.compare(before, after, manifest, self.signals, "")

    def test_after_gates_detect_review_health_history_and_unreported_temp_helper(self):
        before, manifest = self.take_before_and_copy()
        shutil.rmtree(self.local / FINISHED)
        self.helper.write_bytes(b"stranded")
        (self.pointer / "setup-history/history.json").write_bytes(b"edited")
        after = census.observe(self.local, self.expected, after=True)
        with self.assertRaisesRegex(ValueError, "(?s)Upgrade.*doctor.*setup-history.*without a named reason"):
            census.compare(before, after, manifest,
                           dict(self.signals, review_action="repair", doctor_exit=1), "")

    def test_named_current_image_failure_is_visible_and_old_cohort_still_matches(self):
        before, manifest = self.take_before_and_copy()
        shutil.rmtree(self.local / FINISHED)
        self.helper.write_bytes(b"locked")
        after = census.observe(self.local, self.expected, after=True)
        log = f"{self.helper}: Setup could not delete this file. If a program is using it, close that program."
        self.assertEqual(census.compare(before, after, manifest, self.signals, log)["retired"], 1)


if __name__ == "__main__":
    unittest.main()
