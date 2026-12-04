# SPDX-License-Identifier: Apache-2.0
import json
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import bearing_replay as replay


def use(tool_id, name):
    return {"type": "assistant", "message": {"content": [
        {"type": "tool_use", "id": tool_id, "name": name, "input": {"display": "shortened"}},
    ]}, "wire_tool_inputs": {tool_id: {"path": f"fictional/{tool_id}.md"}}}


def result(tool_id, *, failed=False):
    return {"type": "user", "message": {"content": [
        {"type": "tool_result", "tool_use_id": tool_id, "is_error": failed},
    ]}, "tool_use_result": {"display": "returned"}}


class BearingReplayTests(unittest.TestCase):
    def test_parallel_requests_keep_recorded_completion_order_and_failed_pre_event(self):
        recorded = [use("first", "Read"), use("second", "Edit"), result("second", failed=True),
                    use("third", "Grep"), result("third"), result("first")]
        planned = replay.events(recorded, "Synthetic prompt")
        self.assertEqual([(kind, data.get("tool_name")) for kind, data in planned], [
            ("SessionStart", None), ("UserPromptSubmit", None), ("PreToolUse", "Read"),
            ("PreToolUse", "Edit"), ("PreToolUse", "Grep"), ("PostToolUse", "Grep"),
            ("PostToolUse", "Read"), ("SessionEnd", None),
        ])
        self.assertEqual(planned[2][1]["tool_input"], {"path": "fictional/first.md"})
        self.assertEqual(planned[6][1]["tool_response"], {"display": "returned"})
        with self.assertRaisesRegex(replay.ReplayError, "lacks a recorded result"):
            replay.events(recorded[:-1], "Synthetic prompt")

    def test_submits_ordinary_events_and_counts_budget_refusals_from_native_trace(self):
        profile = replay.PROFILES["S1"]
        digest = "a" * 16
        task = replay.Task("A1", Path("private"), "idx_fixture", replay.events([
            use("first", "Read"), result("first"), use("second", "Read"), result("second"),
            use("third", "Read"), result("third"),
        ], "Synthetic private prompt"), {name: 5 for name in (
            "SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "SessionEnd",
        )})
        outcomes = iter([
            ("added", "Map"), ("observed", ""), ("observed", ""), ("added", "Related"),
            ("observed", ""), ("added", "Definition"), ("observed", ""), ("budget_spent", ""), ("ended", ""),
        ])
        delivered = []
        trace = []

        def hook(command, *, input, env, **kwargs):
            self.assertEqual(command[-2:], ["hook", "claude-code"])
            self.assertEqual(env["AIRK_ASSIST_PROFILE"], profile)
            event = json.loads(input)
            kind = event["hook_event_name"]
            delivered.append((event["session_id"], kind))
            reason, text = next(outcomes)
            trace.append({"session": event["session_id"], "event": replay.service_kind(kind), "agent": None,
                          "client": "claude-code", "profile": profile, "label": profile, "digest": digest,
                          "reason": reason, "bytes": len(text), "shadow": False})
            stdout = json.dumps({"hookSpecificOutput": {"hookEventName": kind, "additionalContext": text}})
            return subprocess.CompletedProcess(command, 0, stdout.encode() if text else b"", b"")

        classes = replay.load_classes({"bearing": [{"case": "N19", "pattern": "^Definition$"}],
                                       "ordinary": [{"kind": "map", "pattern": "^(Map|Related)$"}]})
        with patch.object(replay.subprocess, "run", side_effect=hook), patch.object(
            replay.common, "read_jsonl", side_effect=lambda path: trace if path.name == replay.TRACE_NAME else [],
        ):
            report = replay.replay(task, Path("airkctl"), Path("control"), "S1", digest, classes)
        self.assertEqual(len({session for session, _ in delivered}), 1)
        self.assertEqual([kind for _, kind in delivered], [kind for kind, _ in task.events])
        self.assertEqual(report["cases"]["hooks.facts.termDefinitions"], 1)
        self.assertEqual((report["ordinary"], report["reasons"]["budget_spent"]), (2, 1))
        self.assertNotIn("Synthetic private prompt", json.dumps(report))
        self.assertNotIn("Definition", json.dumps(report).replace("termDefinitions", ""))

    def test_invalid_trace_cannot_count_an_addition(self):
        row = {"session": "fresh", "event": "session_start", "client": "claude-code",
               "profile": "bearing-s0", "label": "bearing-s0", "reason": "added", "bytes": 12,
               "digest": "a" * 16, "shadow": False}
        args = ("fresh", "bearing-s0", "a" * 16, [("SessionStart", 12)])
        for changes in ({"digest": "b" * 16}, {"bytes": 11}, {"text": "private"}, {"shadow": True}):
            with self.subTest(changes=changes), self.assertRaisesRegex(replay.ReplayError, "pinned treatment"):
                replay.measure_trace([{**row, **changes}], *args)
        with self.assertRaisesRegex(replay.ReplayError, "incomplete"):
            replay.measure_trace([{**row, "session": "old"}], *args)

    def test_restores_private_settings_when_an_arm_fails(self):
        with tempfile.TemporaryDirectory() as temporary:
            control = Path(temporary)
            path = control / "agent-settings.json"
            path.write_bytes(b"{}\n")
            with self.assertRaises(RuntimeError), replay.private_settings(control) as settings:
                replay.replace_settings(settings, b'{"trace.level":"summary"}')
                raise RuntimeError("synthetic failure")
            self.assertEqual(path.read_bytes(), b"{}\n")
            self.assertEqual(list(control.iterdir()), [path])

    def test_refuses_a_second_settings_owner(self):
        with tempfile.TemporaryDirectory() as temporary:
            control = Path(temporary)
            with replay.private_settings(control), self.assertRaisesRegex(replay.ReplayError, "another replay"):
                with replay.private_settings(control):
                    self.fail("the second owner acquired the settings")
            self.assertEqual(list(control.iterdir()), [])

    def test_every_case_maps_to_one_reviewed_s1_switch(self):
        self.assertEqual(sorted(replay.read_json(replay.S1_SWITCHES)), replay.SWITCHES)
        self.assertEqual(len(set(replay.CASE_SWITCH.values())), len(replay.CASE_SWITCH))

    def test_unavailable_sessions_do_not_join_the_measured_denominator(self):
        cases = dict.fromkeys(replay.SWITCHES, 0)
        cases["hooks.facts.termDefinitions"] = 1
        report = replay.summarize({
            "A1": {"S1": {"bearing": 1, "cases": cases}},
            "A2": {"S1": {"unavailable": 1}},
        }, "S1")
        self.assertEqual((report["tasks"], report["measured_tasks"], report["unavailable_tasks"]), (2, 1, 1))
        self.assertEqual(report["exposed_tasks"], 1)
        self.assertEqual(report["cases"]["hooks.facts.termDefinitions"], 1)


if __name__ == "__main__":
    unittest.main()
