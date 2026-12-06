# SPDX-License-Identifier: Apache-2.0
"""Focused controls for the integrated section 6A verdicts."""
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from agent_turn_suite import (
    Suite, case_plan, check_live, client_skip, file_tree, usage_from,
)


class AgentTurnSuiteTests(unittest.TestCase):
    def test_inventory_keeps_exact_status_for_unverified_available_client(self):
        label = "Sign-in unverified. Ask before editing"
        self.assertEqual(client_skip({"available": True, "status_label": label}), label)
        self.assertIsNone(client_skip({"available": True, "status_label": "ChatGPT subscription"}))

    def test_web_switch_leaves_browser_pending(self):
        self.assertEqual(case_plan(["codex"], ["6A.3", "6A.7"], False), [
            {"agent": "codex", "case": "6A.3", "status": "PLANNED"},
        ])
        self.assertEqual(case_plan(["codex"], ["6A.7"], True)[0]["status"], "PENDING")

    def test_fixture_hash_detects_content_and_hidden_files(self):
        with tempfile.TemporaryDirectory() as path:
            root = Path(path)
            sample = root / "payout.py"
            sample.write_bytes(b"one\n")
            original = file_tree(root)
            sample.write_bytes(b"two\n")
            self.assertNotEqual(file_tree(root)["tree_sha256"], original["tree_sha256"])
            sample.write_bytes(b"one\n")
            (root / ".unexpected").write_bytes(b"")
            self.assertNotEqual(file_tree(root)["tree_sha256"], original["tree_sha256"])

    def test_stop_needs_native_cancel_exit_and_clean_process_tree(self):
        exe = r"C:\fixture\codex.exe"
        client = {"adapter_id": "codex", "executable": exe}
        result = {
            "turn": {
                "receipt": {"intended_write_folder": None, "adapter_id": "codex",
                            "executable": exe, "effective_edit_mode": "read_only"},
                "recording_address": {"index_id": "isolated-index"},
                "terminal_kind": "cancelled", "stop_status": "stopped",
            },
            "processes": {"console_pid": 100, "turn_roots": [{"pid": 101, "parent": 100, "image": exe}], "survivors": []},
            "requested_stop": True,
            "activity": {"events": [{"row": {"event": {"kind": "command_exit"}}}]},
        }
        args = ("6A.4", result, client, r"C:\fixture", "isolated-index", "read-only")
        self.assertEqual(check_live(*args), ("PASS", []))
        result["processes"]["survivors"].append({"pid": 102})
        self.assertEqual(check_live(*args)[0], "PRODUCT_FAIL")
        result["harness_error"] = "Console assertions unavailable"
        self.assertEqual(check_live(*args)[0], "HARNESS_FAIL")

    def test_fixture_writer_cannot_enter_the_real_edit_case(self):
        with tempfile.TemporaryDirectory() as path:
            directory = Path(path)
            suite = Suite(SimpleNamespace(directory=directory, munarium_block=""))
            suite.read_only_writers.add("codex")
            with patch("agent_turn_suite.git_observation", return_value={"status": b""}):
                status, details = suite.munarium_edit({"adapter_id": "codex"}, directory / "case")
            self.assertEqual(status, "BLOCKED")
            self.assertIn("changed the read-only fixture", details[0])

    def test_usage_never_infers_model_from_text(self):
        self.assertEqual(usage_from([
            {"usage": {"output_tokens": 2}},
            {"modelId": "reported-model"},
            {"text": "model saved in untrusted prose"},
        ]), [{"usage": {"output_tokens": 2}}, {"modelId": "reported-model"}])


if __name__ == "__main__":
    unittest.main()
