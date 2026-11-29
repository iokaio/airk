# SPDX-License-Identifier: Apache-2.0
"""Model-free controls for the cost runner and the one-tool MCP server."""

import argparse
import json
from unittest import mock
import tempfile
import unittest
from pathlib import Path

import agent_cost_run as runner
import study_series as series
import gather_context_mcp as server


def assistant(message_id, *blocks):
    return {"type": "assistant", "message": {"id": message_id, "content": list(blocks)}}


class SummaryTest(unittest.TestCase):
    def test_round_trips_are_distinct_model_requests_and_cost_is_the_agents_own_report(self):
        events = [
            {"type": "system", "subtype": "init", "tools": ["Read", "mcp__airk__gather_context"],
             "mcp_servers": [{"name": "airk"}]},
            assistant("m1", {"type": "tool_use", "name": "mcp__airk__gather_context", "id": "t1", "input": {}}),
            assistant("m2", {"type": "tool_use", "name": "Read", "id": "t2", "input": {}}),
            assistant("m2", {"type": "tool_use", "name": "Read", "id": "t3", "input": {}}),  # same request, second block
            {"type": "user", "message": {"content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": [{"type": "text", "text": "map" * 10}]},
                {"type": "tool_result", "tool_use_id": "t2", "content": "line one\nline two\n"},
                {"type": "tool_result", "tool_use_id": "t3", "content": "abc"}]}},
            assistant("m3", {"type": "text", "text": "Done: a.rs:4"}),
            {"type": "result", "subtype": "success", "is_error": False, "num_turns": 4, "total_cost_usd": 0.0421,
             "duration_ms": 9000, "duration_api_ms": 7000, "permission_denials": [],
             "usage": {"input_tokens": 12, "cache_read_input_tokens": 3000, "cache_creation_input_tokens": 900,
                       "output_tokens": 210}},
        ]
        got = runner.summarize(events)
        self.assertEqual((got["round_trips"], got["tool_use_total"], got["cost_usd"]), (3, 3, 0.0421))
        self.assertEqual(got["tool_uses"], {"mcp__airk__gather_context": 1, "Read": 2})
        self.assertEqual(got["tokens"], {"input": 12, "cache_read": 3000, "cache_write": 900, "output": 210})
        self.assertEqual(got["tool_result_bytes"], {"mcp__airk__gather_context": 30, "Read": 21})
        self.assertEqual(got["own_read_bytes"], 21)
        self.assertEqual((got["completed"], got["final_message"], got["mcp_servers"]), (True, "Done: a.rs:4", ["airk"]))

    def test_a_session_without_a_result_is_not_completed(self):
        got = runner.summarize([assistant("m1", {"type": "text", "text": "partial"})])
        self.assertEqual((got["completed"], got["round_trips"], got["cost_usd"]), (False, 1, None))

    def test_the_plain_arm_is_offered_no_gather_context_tool(self):
        plain = runner.command("claude", "m", "plain", Path("c.json"), 5)
        tool = runner.command("claude", "m", "tool", Path("c.json"), 5)
        self.assertEqual(plain[plain.index("--tools") + 1], "Read,Grep,Glob,Edit,Write")
        self.assertEqual(tool[tool.index("--tools") + 1], "Read,Grep,Glob,Edit,Write,mcp__airk__gather_context")
        self.assertIn("Bash", plain[plain.index("--disallowedTools") + 1].split(","))


    def test_skill_offers_only_the_named_skill_permission_and_keeps_shell_blocked(self):
        config = Path("c.json")
        control = runner.command("claude", "m", "live", config, 5)
        treatment = runner.command("claude", "m", "live", config, 5, skill=True)
        self.assertIn("--disable-slash-commands", control)
        self.assertNotIn("--plugin-dir", control)
        self.assertEqual(set(treatment[treatment.index("--tools") + 1].split(",")),
                         {"Read", "Grep", "Glob", "Edit", "Write", "Skill", "mcp__airk__gather_context"})
        allowed = treatment[treatment.index("--allowedTools") + 1].split(",")
        self.assertIn("Skill(airk-eval:gather-evidence)", allowed)
        self.assertNotIn("Skill", allowed)
        denied = treatment[treatment.index("--disallowedTools") + 1].split(",")
        self.assertTrue({"Bash", "PowerShell", "Agent", "WebFetch"}.issubset(denied))


class ChangesTest(unittest.TestCase):
    def test_changed_added_and_removed_files_are_reported_with_snapshot_lines(self):
        with tempfile.TemporaryDirectory() as folder:
            snapshot, work = Path(folder) / "s", Path(folder) / "w"
            for root in (snapshot, work):
                (root / "src").mkdir(parents=True)
                (root / "src" / "a.rs").write_text("one\ntwo\nthree\nfour\n", encoding="utf-8", newline="\n")
                (root / "gone.md").write_text("old\n", encoding="utf-8", newline="\n")
            (work / "src" / "a.rs").write_text("one\nTWO\nthree\nfour\n", encoding="utf-8", newline="\n")
            (work / "gone.md").unlink()
            (work / "new.rs").write_text("fn new() {}\n", encoding="utf-8", newline="\n")
            patch, rows = runner.changes(snapshot, work)
        self.assertEqual([(row["path"], row["state"]) for row in rows],
                         [("gone.md", "removed"), ("new.rs", "added"), ("src/a.rs", "modified")])
        self.assertEqual(rows[2]["snapshot_lines"], [[2, 2]])
        self.assertIn("-two\n+TWO\n", patch)


class ServerTest(unittest.TestCase):
    def test_the_tool_is_served_as_advertised_and_each_call_is_logged(self):
        seen = []

        def backend(native, repo, arguments):
            seen.append((native, repo, arguments))
            return "reply text", False, b'{"raw": true}'

        tool = {"name": "gather_context", "description": "as the build says", "inputSchema": {"type": "object"},
                "listed_name": "gather_context"}
        with tempfile.TemporaryDirectory() as folder:
            mcp = server.Server(tool=tool, repo="munarium", log_dir=Path(folder), backend=backend,
                                instructions="guidance", max_calls=1)
            start = mcp.handle_message({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}})
            listed = mcp.handle_message({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})
            first = mcp.handle_message({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
                                        "params": {"name": "gather_context", "arguments": {"task": "t"}}})
            second = mcp.handle_message({"jsonrpc": "2.0", "id": 4, "method": "tools/call",
                                         "params": {"name": "gather_context", "arguments": {"task": "t"}}})
            other = mcp.handle_message({"jsonrpc": "2.0", "id": 5, "method": "tools/call",
                                        "params": {"name": "search", "arguments": {}}})
            logged = [json.loads(line) for line in (Path(folder) / "calls.jsonl").read_text(encoding="utf-8").splitlines()]
            raw = (Path(folder) / "call-001.reply.json").read_bytes()
        self.assertEqual(start["result"]["instructions"], "guidance")
        self.assertEqual(listed["result"]["tools"], [{"name": "gather_context", "description": "as the build says",
                                                     "inputSchema": {"type": "object"}}])
        self.assertEqual(seen, [("airk_answer", "munarium", {"task": "t"})])
        self.assertEqual(first["result"], {"content": [{"type": "text", "text": "reply text"}], "isError": False})
        self.assertTrue(second["result"]["isError"] and other["result"]["isError"])
        self.assertEqual((len(logged), logged[0]["reply_bytes"], logged[0]["arguments"], raw),
                         (1, 10, {"task": "t"}, b'{"raw": true}'))

    def test_with_a_dose_the_model_chooses_the_passages_and_a_fault_keeps_the_service_reply(self):
        brief = {"schema": "airk.gather-context.brief/1", "needs": [{"need": 1, "text": "first"}],
                 "passages": [{"at": "a.rs:1-2", "needs": [1], "text": "one"}]}
        full = {"schema": "airk.arbiter.context/3", "delivery": {"reused": True},
                "parts": [{"id": 1, "sub_needs": [{"id": 1}]}],
                "records": [{"id": "r", "canonical_result": {"spans": [
                    {"path": "a.rs", "start_line": 1, "end_line": 2, "text": "one"},
                    {"path": "b.rs", "start_line": 7, "end_line": 9, "text": "two"}]}}],
                "record_uses": [{"part": 1, "need": 1, "record": "r"}]}
        modes = []

        def backend(native, repo, arguments):
            modes.append(arguments.get("response_mode"))
            body = full if arguments.get("response_mode") == "full" else brief
            return json.dumps(body), False, b"{}"

        tool = {"name": "gather_context", "description": "d", "inputSchema": {"type": "object"}}
        call = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "gather_context", "arguments": {"task": "t"}}}
        with tempfile.TemporaryDirectory() as folder:
            mcp = server.Server(tool=tool, repo="munarium", log_dir=Path(folder), backend=backend, dose=2,
                                score=lambda instruction, pairs: [0.9 if text == "two" else 0.2 for _, text in pairs])
            got = json.loads(mcp.handle_message(call)["result"]["content"][0]["text"])
            logged = json.loads((Path(folder) / "calls.jsonl").read_text(encoding="utf-8").splitlines()[0])

            def broken(instruction, pairs):
                raise OSError("judge is down")

            mcp = server.Server(tool=tool, repo="munarium", log_dir=Path(folder) / "second", backend=backend, dose=2, score=broken)
            kept = json.loads(mcp.handle_message(call)["result"]["content"][0]["text"])
        self.assertEqual(modes[:2], [None, "full"])
        self.assertEqual([item["at"] for item in got["passages"]], ["b.rs:7-9", "a.rs:1-2"])
        self.assertEqual((logged["dose"]["judgments"], logged["dose"]["applied"], logged["dose"]["full_reused"]), (2, True, True))
        self.assertEqual(kept, brief)


class HeronAdmissionTest(unittest.TestCase):
    def test_git_bash_hook_paths_use_ordinary_windows_paths_and_literal_argv(self):
        import shlex
        product = dict(airkctl=r"\\?\D:\AIRK tools\airkctl.exe", control=r"\\?\D:\private\$user's control")
        self.assertEqual(shlex.split(runner.product_hook_command(product)),
                         ["D:/AIRK tools/airkctl.exe", "--service-runtime-dir", "D:/private/$user's control", "hook", "claude-code"])
        self.assertEqual(runner.hook_path("//?/D:/private/control"), "D:/private/control")
        self.assertEqual(runner.hook_path(r"\\?\UNC\share\folder\control"), "//share/folder/control")
        with self.assertRaises(ValueError):
            runner.hook_path("//?/GLOBALROOT/device")

    def test_collection_label_keeps_native_grammar_and_case_sensitive_identity(self):
        name = "servicewire-T1.cover-only.r1"
        label = series.collection_label(name)
        self.assertRegex(label, r"^servicewire-t1-cover-only-r1-[0-9a-f]{20}$")
        self.assertEqual(label, series.collection_label(name))
        self.assertNotEqual(label, series.collection_label(name.lower()))
        prefix = "Task_" * 20
        self.assertLessEqual(len(series.collection_label(prefix + "a")), 64)
        self.assertNotEqual(series.collection_label(prefix + "a"), series.collection_label(prefix + "b"))

    def test_admit_exact_corrected_replay_only_after_known_draft_refusal(self):
        fixture = Path("fixture")
        name = "servicewire-T1.cover-only.r1"
        spec = dict(root="working", data="indexed", profile="cover-only", label=series.collection_label(name))
        original = dict(spec, label="servicewire-T1-cover-only-r1")
        replay = dict(spec, label="servicewire-t1-cover-only-r1")
        first, second = [fixture / "requests" / key for key in ("pilot.json", "replay.json")]
        result = fixture / "responses" / first.name
        documents = {first: original, second: replay, result: {"ok": False, "error":
                     'additional native IndexSetup draft refused: {"code":"invalid_registry_request","status":"failure"}'}}
        with (mock.patch.object(Path, "glob", return_value=[first, second]),
              mock.patch.object(Path, "is_file", lambda path: path in documents),
              mock.patch.object(Path, "read_text", lambda path, **kwargs: json.dumps(documents[path]))):
            self.assertEqual(series.request_identity(fixture, name, spec), (second, replay))
            del documents[result]
            with self.assertRaisesRegex(ValueError, "uncertain"):
                series.request_identity(fixture, name, spec)
            documents[result] = {"ok": True}
            with self.assertRaisesRegex(ValueError, "uncertain"):
                series.request_identity(fixture, name, spec)

    def test_native_publication_must_match_root_revision_and_each_treatment(self):
        work = Path.cwd()
        for arm, enabled, scale in [("cover-only", False, 1), ("edit-only", False, 1), ("small-map", True, 0.5), ("default-map", True, 1)]:
            row = dict(ok=True, profile=arm, root=str(work), binding="binding",
                       publication="airk-r1:token", revision="airk-r1:token", settings_digest="digest",
                       map_enabled=enabled, map_budget_scale=scale, covering_enabled=True, related_enabled=False, trace_level="summary",
                       covering_on_read=arm != "edit-only")
            series.checked_publication(row, work, arm)
            for key, value in [("ok", False), ("root", str(work.parent)), ("publication", "old"),
                               ("revision", "different"), ("settings_digest", ""), ("profile", "other"),
                               ("map_enabled", not enabled), ("map_budget_scale", 2), ("covering_enabled", False),
                               ("related_enabled", True), ("covering_on_read", arm == "edit-only")]:
                with self.subTest(arm=arm, field=key), self.assertRaises(ValueError):
                    series.checked_publication(dict(row, **{key: value}), work, arm)

    def test_delivery_is_observed_for_the_actor_and_summary_contains_no_source(self):
        events = [dict(type="system", subtype="init", session_id="actor"), dict(type="result", session_id="actor")]
        for name, enabled in [("cover-only", False), ("small-map", True), ("default-map", True)]:
            product = dict(profile=name, fixture_publication=dict(map_enabled=enabled, settings_digest="frozen"))
            row = dict(client="claude-code", session="actor", agent=None, event="session_start", bytes=40 if enabled else 0,
                       reason="added" if enabled else "disabled", elapsed_ms=8, shadow=False, profile=name, digest="frozen", label=name)
            other = dict(row, session="other", text="unrelated contents")
            delivery = runner.heron_delivery(events, [other, row], product)
            self.assertTrue(delivery["valid"])
            self.assertEqual(delivery["events"]["session_start"]["bytes"], 40 if enabled else 0)
            self.assertEqual(delivery["events"]["session_start"]["count"], 1)
            self.assertNotIn("unrelated contents", json.dumps(delivery))
            for invalid in [dict(session="other"), dict(agent="worker"), dict(shadow=True), dict(digest="other"),
                            dict(profile="wrong"), dict(text="full trace"), dict(bytes=1 if not enabled else 0)]:
                with self.subTest(profile=name, invalid=invalid), self.assertRaises(ValueError):
                    runner.heron_delivery(events, [dict(row, **invalid)], product)
            with self.assertRaises(ValueError):
                runner.heron_delivery([events[0], dict(events[1], session_id="different")], [row], product)

    def test_incomplete_delivery_is_refused_when_resuming_a_paid_session(self):
        row = {"completed": True, "exit_code": 0, "cost_usd": 0.19, "hook_delivery": {"valid": False}}
        with self.assertRaises(ValueError):
            series.checked_delivery(row, "small-map")

    def test_all_sessions_get_windows_controls_and_verification_replacement_is_external(self):
        tracing = dict(id="trace", repository="repo")
        self.assertEqual(series.actor_arguments([], None, tracing), ["--checked-windows"])
        task = dict(id="behavior", repository="ServiceWire", check={})
        args = ["--verification", "visible.json", "--checked-windows"]
        with self.assertRaises(ValueError):
            series.actor_arguments(args, None, task)
        folder = mock.MagicMock(spec=Path)
        folder.__truediv__.return_value = Path(__file__)
        expected = str(Path(__file__).resolve())
        self.assertEqual(series.actor_arguments(args, folder, task), ["--verification", expected, "--checked-windows"])
        folder.__truediv__.assert_called_once_with("behavior.json")

    def test_frozen_predecessor_and_active_settled_spend_are_both_charged(self):
        from decimal import Decimal

        base = Path.cwd()
        old, new = base / "old", base / "new"
        seal = base / "service" / "native-receipt.json"
        journal = old / "series.jsonl"
        bad = old / "invalid" / "session.json"
        good = new / "accepted" / "session.json"
        records = {
            old / "stop-after-pair": b"closed", seal: b"candidate",
            journal: b'{"session":"invalid"}',
            bad: b'{"completed":true,"hook_delivery":{"valid":false},"cost_usd":0.3004469}',
            good: b'{"cost_usd":0.01}', old / "invalid" / "stream.jsonl": b"actor",
        }
        args = argparse.Namespace(heron_part=1, ceiling=Decimal(25), series=new, heron_fixture=seal.parent / "fixture",
                                  frozen_predecessor=[old, old])
        def glob(path, pattern):
            return [p for p in records if p.parent.parent == path and p.match(pattern)]
        def publish(path, doc, checked):
            self.assertTrue(checked)
            encoded = json.dumps(doc).encode()
            if path in records and records[path] != encoded:
                raise ValueError("frozen scope changed")
            records[path] = encoded
        with (mock.patch.object(series, "guard_receipt"), mock.patch.object(series, "publish", side_effect=publish),
              mock.patch.object(Path, "resolve", lambda path, **_: path),
              mock.patch.object(Path, "read_bytes", lambda path: records[path]),
              mock.patch.object(Path, "read_text", lambda path, **_: records[path].decode()),
              mock.patch.object(Path, "glob", glob), mock.patch.object(Path, "exists", lambda path: path in records),
              mock.patch.object(Path, "is_file", lambda path: path in records)):
            self.assertEqual(series.phase_spend(args), Decimal("0.3104469"))
            self.assertEqual(series.phase_spend(args), Decimal("0.3104469"))
            args.frozen_predecessor = []
            with self.assertRaises(ValueError):
                series.phase_spend(args)
            args.frozen_predecessor = [old]
            records[bad] = b'{"cost_usd":0.1}'
            with self.assertRaises(ValueError):
                series.phase_spend(args)
            del records[bad]
            with self.assertRaisesRegex(ValueError, "unsettled"):
                series.phase_spend(args)

    def test_timing_pair_requires_two_successful_contrasting_profiles_from_the_pinned_fixture(self):
        checks = dict.fromkeys(("distinct_native_profile", "silent_session_start", "early_before_targeted_grep",
                                "no_repeated_known_relationship", "no_incidental_dispose_clue", "command_scope", "repeat_silent"), True)
        ready = {"profiles": {"cover-only": {"settings_digest": "early"}, "edit-only": {"settings_digest": "late"}}}
        proof = {"profiles": {"cover-only": {"settings_digest": "early", "covering_on_read": True},
                              "edit-only": {"settings_digest": "late", "covering_on_read": False}},
                 "assessment": {profile: {"checks": dict(checks)} for profile in ("cover-only", "edit-only")}}
        series.check_timing_profiles(proof, ready)
        proof["assessment"]["edit-only"]["checks"]["command_scope"] = False
        with self.assertRaises(ValueError):
            series.check_timing_profiles(proof, ready)
        proof["assessment"]["edit-only"]["checks"]["command_scope"] = True
        proof["profiles"]["edit-only"]["covering_on_read"] = True
        with self.assertRaises(ValueError):
            series.check_timing_profiles(proof, ready)
        proof["profiles"]["edit-only"]["covering_on_read"] = False
        proof["profiles"]["cover-only"]["settings_digest"] = "stale"
        with self.assertRaises(ValueError):
            series.check_timing_profiles(proof, ready)

    def test_unsettled_spend_blocks_later_model_invocations(self):
        folder = mock.MagicMock(spec=Path)
        folder.resolve.return_value = folder
        stream = mock.MagicMock(spec=Path)
        (stream.parent / "session.json").is_file.return_value = False
        folder.glob.return_value = [stream]
        with self.assertRaisesRegex(ValueError, "unsettled model spend"):
            series.spent([folder])

    def test_grade_requires_complete_receipt_but_preserves_incorrect_actor_result(self):
        task = dict(id="x", check={})
        result = dict(task="x", task_sha256="hash", graded=True, passed=False)
        series.check_grade(result, task, "hash")
        for updated in [dict(task_sha256="stale"), dict(passed=None), dict(graded=False)]:
            with self.assertRaises(ValueError):
                series.check_grade(dict(result, **updated), task, "hash")
        with self.assertRaises(ValueError):
            series.check_grade(dict(result, kind="research", answer=""), dict(id="x"), "hash")

    def test_actor_rejects_missing_or_nonpositive_dollar_cap(self):
        self.assertEqual(runner.positive_dollars("0.1234"), "0.1234")
        for value in ["invalid", "-1", "0", "NaN", "Infinity"]:
            with self.assertRaises(argparse.ArgumentTypeError):
                runner.positive_dollars(value)


if __name__ == "__main__":
    unittest.main()
