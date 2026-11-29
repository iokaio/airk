# SPDX-License-Identifier: Apache-2.0
import unittest
from pathlib import Path
from unittest.mock import patch

from heron_map_dashboard import arm_cell, dashboard, observed_map_table


class MapDashboardTests(unittest.TestCase):
    def test_restart_preserves_two_attempts_but_counts_one_matched_pair(self):
        series = [Path("original"), Path("replacement")]
        roster, judging = Path("roster"), Path("unused")
        rows = [dict(series=name, task="task", repeat=1, arm=arm, session=f"task.{arm}.r1",
                     passed=True, graded=True, round_trips=1, billed_usd=.1,
                     infrastructure_affected=False, matched=name == "replacement")
                for name, arms in (("original", ("small-map",)), ("replacement", ("small-map", "default-map")))
                for arm in arms]
        fake_report = {"sessions": rows, "billed_usd_all_receipts": .3, "receipt_dispositions": []}
        def fixture(path):
            if path == roster:
                return {"tasks": [{"id": "task"}]}
            return {"predecessors": [{"series": "original", "interrupted_reservations": [
                {"session": "task.default-map.r1", "reserved_usd": "1", "actual_usd": None}]}]}
        with (patch("heron_map_dashboard.report", return_value=fake_report),
              patch("heron_map_dashboard.read", side_effect=fixture),
              patch("heron_map_dashboard.scan", return_value={"status": "observed", "additions": []})):
            text = dashboard(series, roster, judging, [1, 2]).decode()
        self.assertIn("1 of 2 planned", text)
        self.assertIn("task r2", text)
        self.assertIn("actual cost unknown", text)
        self.assertIn("Outside matched outcomes", text)

    def test_provider_failure_shows_receipted_cost_even_without_grade(self):
        row = {"graded": False, "disposition": "Provider monthly spend limit · actor failed",
               "round_trips": 7, "billed_usd": .21175, "infrastructure_affected": False}
        text = arm_cell({"status": "observed", "additions": []}, row, {})
        self.assertIn("Provider monthly spend limit", text)
        self.assertIn("7 trips · $0.2117500", text)
        self.assertNotIn("Awaiting grade", text)
        self.assertNotIn("No settled actor", text)

    def test_observed_exposure_group_retains_planned_denominator_and_actual_runs(self):
        pair = {"small-map": dict(passed=True, round_trips=4, test_runs=3, billed_usd=.2),
                "default-map": dict(passed=False, round_trips=8, test_runs=1, billed_usd=.3)}
        html = observed_map_table({"Different bytes": [pair], "Identical bytes": [], "Exposure unknown": []}, 22)
        self.assertIn("Different bytes</th><td>1/22</td><td>small-map</td><td>1/1</td><td>4</td><td>3", html)
        self.assertIn("Different bytes</th><td>1/22</td><td>default-map</td><td>0/1</td><td>8</td><td>1", html)
        self.assertIn("Identical bytes</th><td>0/22</td>", html)

    def test_unsettled_actor_has_unknown_exposure(self):
        text = arm_cell({}, None, {})
        self.assertIn("Exposure and outcome unknown", text)
        self.assertNotIn("No startup map observed", text)

    def test_observed_failures_and_empty_additions_stay_distinct(self):
        item = {"status": "observed", "additions": [], "groups": {"PostToolUse:Read": {
            "counts": {"failed": 1}, "incomplete_or_failed_lifecycle": ["failed"]}}}
        row = {"passed": False, "graded": True, "round_trips": 3, "billed_usd": .2,
               "infrastructure_affected": False}
        text = arm_cell(item, row, {})
        self.assertIn("No startup map observed.", text)
        self.assertIn("No later hook text observed.", text)
        self.assertIn("Failed or incomplete hook records", text)
        self.assertIn("<b>Fail</b>", text)
