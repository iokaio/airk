# SPDX-License-Identifier: Apache-2.0
import json
import unittest

from heron_hook_text import extract, sha
from heron_report import actor_intervention

OWNERS = {"SessionStart": [("*", "airk")], "PostToolUse": [("Edit|Write", "guard"), ("*", "airk")]}


def event(key, name, phase, **more):
    return dict(type="system", subtype="hook_" + phase, hook_name=name, hook_event=name.split(":")[0],
                session_id="client", hook_id=key, **more)


def capture(*events):
    init = dict(type="system", subtype="init", session_id="client")
    return extract(b"\n".join(json.dumps(e).encode() for e in (init, *events)), OWNERS)


def response(key, name, text):
    out = json.dumps({"hookSpecificOutput": {"hookEventName": name.split(":")[0], "additionalContext": text}})
    return event(key, name, "response", outcome="success", exit_code=0, stdout=out)


class HookTextTests(unittest.TestCase):
    def test_map_and_post_edit_preserve_exact_utf8_whitespace_and_link_to_source_rows(self):
        start, edit = "SessionStart:startup", "PostToolUse:Edit"
        text = "\r\nπ\t  \n\n</pre>  \r\n"
        _, items, groups = capture(event("s", start, "started"), response("s", start, text),
                                   event("g", edit, "started"), event("a", edit, "started"),
                                   response("a", edit, " \t\n"), event("g", edit, "response", stdout="", outcome="success", exit_code=0))
        self.assertEqual([x["text"].encode() for x in items], [text.encode(), b" \t\n"])
        self.assertEqual([(x["hook_started"], x["hook_response"]) for x in items], [(2, 3), (5, 6)])
        self.assertEqual(groups[edit]["counts"], {"addition": 1, "empty": 0})

    def test_new_decision_excludes_parallel_siblings_and_subagents(self):
        def assistant(msg, *blocks, parent=None):
            return dict(type="assistant", session_id="client", parent_tool_use_id=parent,
                        message=dict(id=msg, content=list(blocks)))

        def tool(name, key):
            return dict(type="tool_use", name=name, id=key, input={"file_path": "notes.txt"})

        name = "PostToolUse:Read"
        _, additions, _ = capture(
            assistant("old", tool("Read", "t1")), event("x", name, "started"), response("x", name, "hint"),
            assistant("old", tool("Grep", "t2")), assistant("child", tool("Read", "c"), parent="t1"),
            assistant("new", {"type": "thinking", "thinking": "private"}),
            assistant("new", {"type": "text", "text": "I'll inspect its test."}),
            assistant("new", tool("Read", "t3")), assistant("later", tool("Edit", "t4")),
        )
        message = additions[0]["next_decision"]
        self.assertEqual((message["id"], message["first_line"]), ("new", 7))
        self.assertEqual([b["line"] for b in message["blocks"]], [8, 9])
        self.assertEqual(message["blocks"][1]["tool_use_id"], "t3")
        self.assertNotIn("private", json.dumps(message))
        _, end, _ = capture(assistant("old", tool("Read", "t1")), event("x", name, "started"),
                            response("x", name, "hint"), assistant("old", tool("Grep", "t2")))
        self.assertEqual(end[0]["next_decision"], {"status": "no_later_assistant_message"})
        _, unknown, _ = capture(event("x", name, "started"), response("x", name, "hint"),
                                assistant(None, tool("Read", "t3")), assistant("later", tool("Read", "t4")))
        self.assertEqual(unknown[0]["next_decision"]["status"], "missing_message_id")

    def test_4b_observed_contrast_requires_paid_binding_and_exact_client_addition(self):
        arm = "study-4b"
        text = "relevant test\n"
        proof = {"model_sha256": "m", "score_receipt_sha256": "r"}
        qualified = {"source": arm, "reason": "applied", "ordered": ["b", "a"],
                     "selected": "b", "candidates": ["a", "b"], "addition": text,
                     "addition_sha256": sha(text.encode())}
        decision = {**qualified, "mode": arm, "binding": "paid", "model": {"binding": "paid",
                    "model": "Qwen3-Reranker-4B", "model_sha256": "m", "receipt_sha256": "r"}}
        addition = {"name": "PostToolUse:Read", "text": text}
        def verified(decisions, additions):
            return actor_intervention(arm, decisions, additions, qualified, "paid", proof)["verified"]
        self.assertTrue(verified([decision], [addition]))
        self.assertFalse(verified([{**decision, "binding": "preflight"}], [addition]))
        self.assertFalse(verified([{**decision, "source": "literal"}], [addition]))
        self.assertFalse(verified([decision], [{**addition, "text": text.rstrip()}]))
        self.assertFalse(verified([decision], [addition, addition]))
        self.assertFalse(verified([decision], [{**addition, "name": "PostToolUse:Edit"}]))

    def test_two_empty_responses_count_once_and_ambiguous_failure_is_disclosed(self):
        name = "PostToolUse:Edit"
        started = [event(i, name, "started") for i in ("a", "b")]
        ok = event("a", name, "response", outcome="success", exit_code=0, stdout="")
        _, _, good = capture(*started, ok, dict(ok, hook_id="b"))
        self.assertEqual(good[name]["counts"]["empty"], 1)
        _, _, unknown = capture(*started, ok, event("b", name, "response", outcome="cancelled", exit_code=1, stdout=""))
        self.assertIsNone(unknown[name]["counts"]["empty"])
        self.assertEqual(unknown[name]["counts"]["overlapping_handler_outcomes"], {"empty": 1, "failed": 1})

    def test_failed_missing_and_invalid_stdout_are_not_deliveries(self):
        name = "SessionStart:startup"
        _, items, groups = capture(event("a", name, "started"), event("b", name, "started"), event("c", name, "started"),
                                   event("b", name, "response", stdout="{}", exit_code=0, outcome="success"),
                                   event("c", name, "response", stdout="", exit_code=1, outcome="cancelled"))
        self.assertFalse(items)
        self.assertEqual(groups[name]["counts"], {"missing-response": 1, "unrecognized-stdout": 1, "failed": 1})


if __name__ == "__main__":
    unittest.main()
