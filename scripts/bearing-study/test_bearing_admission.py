# SPDX-License-Identifier: Apache-2.0
"""Model-free checks for the actual Bearing actor freeze and capped blind judges."""
from decimal import Decimal
import json
from pathlib import Path
import shlex
import tempfile
import unittest
from unittest.mock import Mock, patch

import _paths  # noqa: F401
import agent_cost_run
import bearing_judge
import bearing_mcp
import common
import heron_hook_text
import prompts_freeze
import tool_names


class AdmissionTests(unittest.TestCase):
    def test_exposure_recognizes_the_private_root_and_read_guard(self):
        folder = Path("private/sessions/actor")
        root = Path("private")
        hp = agent_cost_run.hook_path
        product = {"airkctl": "native airkctl.exe", "control": "private control"}
        guard = ["pwsh", "-NoProfile", "-File", hp(agent_cost_run.HERE / "checked_cost_fixture.ps1"),
                 "-Mode", "BeforeRead", "-Session", hp(folder), "-OutputRoot", hp(root)]
        settings = {"hooks": {"PreToolUse": [
            {"matcher": "Read|Grep|Glob", "hooks": [{"command": shlex.join(guard)}]},
            {"matcher": "*", "hooks": [{"command": agent_cost_run.product_hook_command(product)}]},
        ]}}
        receipt = {"command": ["--settings", json.dumps(settings)], "product_hooks": product, "output_root": str(root)}
        self.assertEqual(heron_hook_text.hook_owners(receipt, folder)["PreToolUse"],
                         [("Read|Grep|Glob", "guard"), ("*", "airk")])
        receipt["output_root"] = "unexpected"
        with self.assertRaisesRegex(ValueError, "unrecognized hook command"):
            heron_hook_text.hook_owners(receipt, folder)

    def test_prompt_freeze_records_actual_actor_and_rejects_changes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            executable = root / "claude.exe"
            executable.write_bytes(b"dummy executable")
            path = root / "freeze.json"
            with patch.object(common, "find_claude", return_value=str(executable)), patch.object(
                common, "claude_version", return_value="test client"
            ):
                record = prompts_freeze.write_bearing(path)
                self.assertEqual(record["agent_model"], "claude-sonnet-5-5")
                self.assertEqual(record["agent_effort"], "default")
                self.assertEqual(record["agent_prompt"], agent_cost_run.SYSTEM_PROMPT)
                self.assertIn("arbiter-answer-eval/agent_cost_run.py", record["files"])
                prompts_freeze.verify(path)
                executable.write_bytes(b"different executable")
                with self.assertRaises(common.HarnessError):
                    prompts_freeze.verify(path)

    def test_native_actor_scope_cannot_be_changed_by_tool_arguments(self):
        tools = [{"name": name, "inputSchema": {"properties": {"query": {"type": "string"}}}}
                 for name in tool_names.mcp_tools()]
        client = Mock()
        client.exchange.side_effect = [{"result": {"instructions": "native"}}, None, {"result": {"tools": tools}}]
        surface = bearing_mcp.read_surface(client)
        bridge = bearing_mcp.product_skill_http.Bridge(client, None, surface)
        response = bridge.handle_message({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {
            "name": tools[0]["name"], "arguments": {"query": "test", "index_ids": ["idx_other"]}}})
        self.assertEqual(response["error"]["code"], -32602)
        self.assertEqual(client.exchange.call_count, 3)

    def test_native_actor_index_must_contain_only_the_work_folder(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            work = root / "work"
            work.mkdir()
            disabled = {"value": {"index_id": "idx_test", "canonical_path": str(root), "enabled": False}}
            enabled = {"value": {"index_id": "idx_test", "canonical_path": str(work), "enabled": True}}
            result = {"status": "catalog_list", "pages": [
                {"status": "catalog_page", "page": {"items": [disabled]}},
                {"status": "catalog_page", "page": {"items": [enabled]}},
            ]}
            with patch.object(bearing_mcp.subprocess, "check_output") as output:
                output.return_value = common.canonical_json(result)
                bearing_mcp.verify_sources(root / "airkctl", root, "idx_test", work)
                self.assertEqual(output.call_args.args[0][-7:],
                                 ["library", "list", "--kind", "sources", "--index", "idx_test", "--all"])
                with self.assertRaises(common.HarnessError):
                    bearing_mcp.verify_sources(root / "airkctl", root, "idx_test", root)
                disabled["value"]["enabled"] = True
                output.return_value = common.canonical_json(result)
                with self.assertRaises(common.HarnessError):
                    bearing_mcp.verify_sources(root / "airkctl", root, "idx_test", work)
                output.return_value = common.canonical_json(result["pages"][1])
                with self.assertRaisesRegex(common.HarnessError, "all-pages catalog document"):
                    bearing_mcp.verify_sources(root / "airkctl", root, "idx_test", work)

    def test_judge_packet_uses_frozen_task_and_ignores_transcript_and_arm(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            solver = root / "solver.json"
            common.write_json(solver, {"kind": "bearing-study", "id": "A1", "instruction": "Synthetic request"})
            receipt = root / "session.json"
            common.write_json(receipt, {"schema": agent_cost_run.SCHEMA, "arm": "S1",
                                       "task": {"path": str(solver), "sha256": common.sha256_file(solver)}})
            (root / "answer.md").write_text("Answer (AIRK, read from the working folder)", encoding="utf-8")
            (root / "changes.patch").write_text("lines", encoding="utf-8")
            (root / "stream.jsonl").write_text("private actor stream", encoding="utf-8")
            key = root / "A1.md"
            key.write_text("Synthetic key", encoding="utf-8")
            hidden = root / "check.json"
            common.write_json(hidden, {"session_sha256": common.sha256_file(receipt), "passed": False})
            freeze = {"keys": {"A1": common.sha256_file(key)}, "hidden_check_proofs": {"A1": {}}}
            self.assertEqual(bearing_judge.build_packet(receipt, key, hidden, freeze), {
                "instruction": "Synthetic request", "deliverable": "Answer [study marker masked]",
                "diff": "lines", "key": "Synthetic key", "hidden_check_passed": False,
            })
            with self.assertRaisesRegex(common.HarnessError, "requires a result"):
                bearing_judge.build_packet(receipt, key, None, freeze)
            solver.write_bytes(b"changed")
            with self.assertRaises(common.HarnessError):
                bearing_judge.build_packet(receipt, key, hidden, freeze)

    def test_judge_cap_accounts_for_failed_and_unsettled_calls(self):
        command = bearing_judge.command("claude")
        self.assertEqual(command[command.index("--max-budget-usd") + 1], "2.00")
        self.assertEqual(command[command.index("--tools") + 1], "")
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            actor = root / "sessions" / "actor"
            failed_judge = root / "judges" / "prior"
            common.write_json(actor / "session.json", {"cost_usd": 107.5, "completed": False})
            common.write_json(failed_judge / "charge.json", {"cost_usd": 0.5})
            self.assertEqual(bearing_judge.admit(root), Decimal("108.0"))
            common.write_json(failed_judge / "charge.json", {"cost_usd": 0.51})
            with self.assertRaisesRegex(common.HarnessError, "ceiling"):
                bearing_judge.admit(root)
            (root / "judges" / "unsettled").mkdir()
            with self.assertRaisesRegex(common.HarnessError, "unsettled"):
                bearing_judge.admit(root)
