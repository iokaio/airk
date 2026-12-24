# SPDX-License-Identifier: Apache-2.0
import unittest

from bearing_route_transcript import NOTE, summarize


def assistant(request, block):
    return {"type": "assistant", "requestId": request, "message": {"content": [block]}}


def note(kind="hook_additional_context", tool="test"):
    return {"type": "attachment", "attachment": {
        "type": kind, "hookEvent": "PostToolUseFailure", "toolUseID": tool, "content": [NOTE],
    }}


TEST_CALL = assistant("initial", {"type": "tool_use", "id": "test"})
RESULT = {"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "test"}]}}
FINAL = assistant("next", {"type": "text", "text": "done"})


class RouteEvidenceTests(unittest.TestCase):
    def test_immediate_final_counts_once(self):
        result = summarize([TEST_CALL, RESULT, note(), note(), FINAL])
        self.assertEqual(result["notes"], 2)
        self.assertEqual(result["deliveries"], [{"tool_use_id": "test", "note": 3, "next_action": 5}])

    def test_sibling_action_does_not_count_as_new(self):
        sibling = assistant("initial", {"type": "tool_use", "id": "sibling"})
        self.assertFalse(summarize([TEST_CALL, RESULT, note(), sibling])["deliveries"])
        next_tool = assistant("next", {"type": "tool_use", "id": "new"})
        self.assertEqual(summarize([TEST_CALL, RESULT, note(), sibling, next_tool])
                         ["deliveries"][0]["next_action"], 5)

    def test_late_unrelated_or_assistant_echo_does_not_count(self):
        for example in ([TEST_CALL, RESULT, FINAL, note()],
                        [TEST_CALL, RESULT, note(tool="other"), FINAL],
                        [TEST_CALL, RESULT, assistant("next", {"type": "text", "text": NOTE})]):
            with self.subTest(example=example):
                self.assertFalse(summarize(example)["deliveries"])

    def test_answer_request_already_sent_before_note_does_not_count(self):
        request = {"type": "api-request", "id": "request-ref"}
        answer = {**FINAL, "requestRef": "request-ref"}
        self.assertFalse(summarize([TEST_CALL, RESULT, request, note(), answer])["deliveries"])
        self.assertEqual(len(summarize([TEST_CALL, RESULT, note(), request, answer])["deliveries"]), 1)


if __name__ == "__main__":
    unittest.main()
