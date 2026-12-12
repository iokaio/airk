# SPDX-License-Identifier: Apache-2.0
"""Model-free controls for the arm profiles: no airkctl, no service, no model."""
import json
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import _paths  # noqa: F401
import bearing_arms as arms

SOURCE = '''
    fact_map: bool = true, "hooks.facts.map", "Hook facts", Limit::Flag, false, "Map.";
    fact_rollout_compatibility: bool = false, "hooks.facts.rolloutCompatibility", "Hook facts", Limit::Flag, false, "R.";
    fact_upgrade_path: bool = false, "hooks.facts.upgradePath", "Hook facts", Limit::Flag, false, "U.";
    trace_level: String = "off".to_owned(), "trace.level", "Settings", Limit::OneOf(TRACE_LEVELS), true,
'''
SWITCHES = ["hooks.facts.rolloutCompatibility", "hooks.facts.upgradePath"]


class ArmTests(unittest.TestCase):
    def test_switch_list_is_the_default_off_fact_switches(self):
        self.assertEqual(arms.list_switches(SOURCE), SWITCHES)

    def test_written_profiles_differ_only_in_trace_and_the_switches(self):
        out = arms.write_settings({}, SWITCHES)
        self.assertEqual(out["trace.level"], "summary")
        self.assertEqual(out["[profile:bearing-s0]"], {"trace.label": "bearing-s0"})
        self.assertEqual(out["[profile:bearing-s1]"],
                         {"trace.label": "bearing-s1", "hooks.facts.rolloutCompatibility": True,
                          "hooks.facts.upgradePath": True})

    def test_global_only_receipts_belong_to_s1_globals(self):
        receipt = "hooks.facts.testBoundary"
        source = SOURCE + f'    fact_boundary: bool = false, "{receipt}", "Hook facts", Limit::Flag, true, "B.";'
        self.assertEqual(arms.switch_scopes(source),
                         {"hooks.facts.rolloutCompatibility": False, "hooks.facts.upgradePath": False, receipt: True})
        switches = SWITCHES + [receipt]
        global_only = frozenset({receipt})
        self.assertEqual(arms.write_settings({}, switches, arm="S0", global_only=global_only),
                         {"trace.level": "summary", "[profile:bearing-s0]": {"trace.label": "bearing-s0"}})
        self.assertEqual(arms.write_settings({}, switches, arm="S1", global_only=global_only),
                         {"trace.level": "summary", receipt: True, "[profile:bearing-s1]": {
                             "trace.label": "bearing-s1", "hooks.facts.rolloutCompatibility": True,
                             "hooks.facts.upgradePath": True}})
        with self.assertRaisesRegex(ValueError, "separate S0 and S1"):
            arms.write_settings({}, switches, global_only=global_only)

    def test_anything_that_would_make_s0_non_default_refuses(self):
        for current in ({"find.defaultLimit": 6}, {"profile.active": "small"}, {"hooks.facts.upgradePath": True},
                        {"[repository:D:/x]": {"find.defaultLimit": 6}}, {"trace.label": "x"},
                        {"[profile:bearing-s0]": {}}):
            with self.assertRaises(ValueError, msg=current):
                arms.write_settings(current, SWITCHES)
        for switches in ([], ["find.defaultLimit"], SWITCHES + SWITCHES[:1]):
            with self.assertRaises(ValueError, msg=switches):
                arms.write_settings({}, switches)
        # Other profiles and an existing trace level are kept.
        out = arms.write_settings({"trace.level": "full", "[profile:other]": {"a": 1}}, SWITCHES)
        self.assertEqual(out["[profile:other]"], {"a": 1})
        self.assertEqual(out["trace.level"], "summary")

    def probe_with(self, rows, returncode=0):
        """Run probe against a stub hook that appends the given trace rows for the probe's session."""
        with tempfile.TemporaryDirectory() as folder:
            control = Path(folder)

            def fake(command, input, env, **_):
                event = json.loads(input)
                self.assertEqual(env["AIRK_ASSIST_PROFILE"], "bearing-s1")
                self.assertEqual(command[1:], ["--service-runtime-dir", str(control), "hook", "claude-code"])
                with (control / "agent-trace.jsonl").open("a", encoding="utf-8") as file:
                    for row in rows:
                        file.write(json.dumps({**row, "session": event["session_id"]}) + "\n")
                    file.write(json.dumps({"session": "someone-else", "profile": "x"}) + "\n")
                return subprocess.CompletedProcess(command, returncode, b"{}", b"")

            with mock.patch.object(arms.subprocess, "run", side_effect=fake):
                return arms.probe(Path("airkctl.exe"), control, Path(folder), "S1")

    def test_probe_reads_the_profile_and_digest_back_from_the_trace(self):
        row = {"profile": "bearing-s1", "label": "bearing-s1", "digest": "0123456789abcdef", "event": "session_start",
               "reason": "not_indexed"}
        found = self.probe_with([row])
        self.assertEqual((found["profile"], found["settings_digest"]), ("bearing-s1", "0123456789abcdef"))

    def test_probe_refuses_a_wrong_profile_missing_trace_text_mode_or_failure(self):
        good = {"profile": "bearing-s1", "label": "bearing-s1", "digest": "0123456789abcdef"}
        for rows, code in (([], 0), ([dict(good, profile="bearing-s0")], 0), ([dict(good, text="x")], 0),
                           ([dict(good, digest=None)], 0), ([good, good], 0), ([good], 2)):
            with self.assertRaises(RuntimeError, msg=(rows, code)):
                self.probe_with(rows, code)

    def test_pin_and_verify(self):
        probes = {arm: {"arm": arm, "profile": arms.PROFILES[arm], "settings_digest": digest}
                  for arm, digest in (("S0", "a" * 16), ("S1", "b" * 16))}
        pinned = arms.pin(probes, Path("airkctl.exe"), Path("control"))
        product = pinned["arms"]["S1"]["product_hooks"]
        self.assertEqual(product["profile"], "bearing-s1")
        self.assertEqual(product["fixture_publication"], {"settings_digest": "b" * 16, "map_enabled": True})
        with self.assertRaises(ValueError):
            arms.pin(dict(probes, S1=dict(probes["S1"], settings_digest="a" * 16)), Path("a"), Path("c"))
        session = {"product_hooks": product,
                   "hook_delivery": {"valid": True, "profile": "bearing-s1", "settings_digest": "b" * 16}}
        self.assertTrue(arms.verify_session(pinned, "S1", session)["valid"])
        self.assertFalse(arms.verify_session(pinned, "S0", session)["valid"])
        broken = dict(session, hook_delivery={"valid": False, "error": "digest differs"})
        self.assertIn("digest differs", arms.verify_session(pinned, "S1", broken)["problems"][0])


if __name__ == "__main__":
    unittest.main()
