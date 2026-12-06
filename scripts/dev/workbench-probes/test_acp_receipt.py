# SPDX-License-Identifier: Apache-2.0
"""Independent controls for configuration-free probe evidence."""
import json
import unittest

from acp_receipt import is_acp_initialize, project


class ReceiptTests(unittest.TestCase):
    def test_only_fixed_observations_survive(self):
        private = r"C:\Users\example\.vendor\private-profile"

        def acp(**fields):
            return {"stream": "stdout", "line": json.dumps({"jsonrpc": "2.0", **fields})}

        source = {
            "command": [private], "cwd": private, "send": [private],
            "reason": "stop_marker", "exit_code": 0, "elapsed_seconds": 2.5,
            "job_member_exits": {private: True},
            "events": [
                acp(result={"protocolVersion": 1, "agentInfo": {"name": private}}),
                acp(result={"sessionId": private, "_meta": {"antigravity": {"tier": {"id": private}}},
                            "configOptions": [{"id": "mode", "currentValue": "plan"},
                                              {"id": "model", "currentValue": private}]}),
                acp(method="session/request_permission", params={"toolCall": {"title": private}}),
                acp(method="session/update", params={"update": {"sessionUpdate": "tool_call_update",
                    "kind": "edit", "status": "completed", "rawOutput": private}}),
                acp(result={"stopReason": "end_turn", "usage": {"inputTokens": 4,
                    "outputTokens": private, "thoughtTokens": False, "extra": private}}),
                {"stream": "stderr", "line": private},
            ],
        }
        self.assertEqual(project(source), {
            "schema": "airk.workbench.probe-outcome/1", "reason": "stop_marker",
            "exit_code": 0, "elapsed_seconds": 2.5, "observed_processes": 1,
            "all_observed_processes_exited": True, "acp_initialized": True,
            "session_opened": True, "signed_in_tier_reported": True, "effective_mode": "plan",
            "permission_requests": 1, "edits_completed": 1, "thought_updates": 0,
            "stop_reason": "end_turn", "usage": {"inputTokens": 4},
        })

    def test_acp_initializer_is_distinct_from_other_json_rpc(self):
        self.assertTrue(is_acp_initialize(
            '{"jsonrpc":"2.0","method":"initialize","params":{"protocolVersion":1}}'
        ))
        self.assertFalse(is_acp_initialize('{"id":1,"method":"initialize","params":{}}'))
