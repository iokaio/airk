# SPDX-License-Identifier: Apache-2.0
"""Focused controls for the integrated section 6A verdicts."""
import base64
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from agent_turn_suite import (
    EDIT_LINE, FIXTURE, ProductFailure, Suite, auth_refusal, case_plan, check_live, check_trail_view, client_skip,
    cited_mcp_tools, connection_timing, file_tree, fixture_permission,
    project_acp_observations, turn_mode, usage_from,
)


class GuidanceTests(unittest.TestCase):
    def test_fixture_restores_effective_and_stored_capture_after_a_failed_turn(self):
        from unittest.mock import Mock

        key = "workbench.records.activity.capture"
        for stored in (False, True):
            with self.subTest(stored=stored):
                original = {"revision": "a", "entries": [{"key": key, "value": "outline", "stored": stored}]}
                changed = {"revision": "b", "entries": [{"key": key, "value": "full_text", "stored": True}]}
                suite = Suite.__new__(Suite)
                suite.native = Mock(side_effect=[original, changed, changed, original])
                with self.assertRaisesRegex(RuntimeError, "fixture turn"):
                    with suite.full_activity_capture():
                        raise RuntimeError("fixture turn")
                restored = suite.native.call_args.kwargs["payload"]
                expected_change = {"key": key, "value": "outline"} if stored else {"key": key}
                self.assertEqual(restored["changes"], [expected_change])
                self.assertEqual(restored["expected_revision"], "b")

    def test_binds_redacted_url_to_the_denied_prompt(self):
        from agent_turn_suite import GUIDANCE_CANARY, GUIDANCE_URL, check_decision_guidance

        from agent_turn_suite import GUIDANCE_ACTION

        root = Path("fixture")
        permission = {"kind": "permission_request", "permission_id": "a" * 32, "child_id": None,
                      "outside_write_root": False, "target_root": str(root),
                      "target_path": str(root / "payout_export.py"), "action": GUIDANCE_ACTION,
                      "options": [{"choice_id": "allow", "label": "Allow once"},
                                  {"choice_id": "deny", "label": "Deny"}]}
        stream = [{"events": [permission]}]
        denied = fixture_permission(stream, root, "copilot", deny=True)
        self.assertEqual(denied, permission["permission_id"])
        self.assertIsNone(fixture_permission(stream, root / "other", "copilot", deny=True))
        no_deny = dict(permission, options=[{"choice_id": "allow", "label": "Allow"}], action="Edit")
        self.assertIsNone(fixture_permission([{"events": [no_deny]}], root, "copilot", deny=True))
        stream.append({"events": [{"kind": "permission_resolved", "permission_id": denied,
                                     "choice_id": "deny", "resolution": "answered"}]})
        result = {"denied_permission": denied, "stream": stream}
        prompt = {"kind": "agent_decision", "decision_id": denied, "decision": {
            "stage": "prompt", "text": GUIDANCE_URL + "?token=[redacted]&next=review"}}
        resolved = {"kind": "agent_decision", "decision_id": denied, "decision": {
            "stage": "resolved", "answer": "deny", "outcome": "answered"}}
        reply = {"structuredContent": {"result": {"events": [{"row": {"event": event}} for event in (prompt, resolved)]}}}
        self.assertEqual(check_decision_guidance(result, reply), ("PASS", []))
        self.assertEqual(check_decision_guidance({**result, "stream": []}, reply)[0], "BLOCKED")
        prompt["decision_id"] = "unrelated"
        self.assertEqual(check_decision_guidance(result, reply)[0], "PRODUCT_FAIL")
        prompt["decision"]["text"] = GUIDANCE_CANARY
        self.assertEqual(check_decision_guidance(result, reply)[1], ["decision_secret_retained"])
        self.assertEqual(check_decision_guidance({}, {})[0], "BLOCKED")


class FixtureCleanupTests(unittest.TestCase):
    def fixture(self, *, delete_commits, delete_fails):
        suite = Suite(SimpleNamespace(directory=Path(".")))
        index = "idx_" + "a" * 32
        project = "prj_" + "b" * 32
        source = "src_" + "c" * 32
        namespace = "d" * 32
        suite.fixture_project = project
        suite.fixture_source = source
        suite.fixture_namespace = namespace
        suite.fixture_entry = {"id": index, "name": suite.fixture_name, "backing": {},
                               "definition_revision": 1, "tombstone": False}
        project_row = {"id": project, "name": suite.fixture_name,
                       "definition_revision": 1, "scope_revision": 2, "defaults_revision": 1}
        link = {"index_id": index, "project_id": project,
                "rules": [{"id": "rule_" + "e" * 32, "mode": "subtree", "reviewed_root": "f" * 64,
                           "at": {"index_id": index, "source_root_id": source, "path": ""}}]}
        history = []
        deleted = retired = False

        def page(kind, value):
            return {"status": "catalog_list", "pages": [{"status": "catalog_page", "page": {
                "namespace": namespace, "revision": 4, "continuation": None,
                "items": [{"kind": kind, "value": value}] if value else [],
            }}]}

        def native(label, *args, **kwargs):
            nonlocal deleted
            history.append(label)
            if label in ("fixture-index-before", "fixture-index-after"):
                return page("index", {**suite.fixture_entry, "tombstone": retired})
            if label in ("fixture-set-before", "fixture-set-after"):
                return page("project", None if deleted else project_row)
            if label in ("fixture-set-members", "fixture-members-after"):
                return page("membership", None if deleted else link)
            if label == "fixture-set-delete":
                deleted = delete_commits
                if delete_fails:
                    raise ProductFailure("fixture-set-delete returned 1")
                return {}
            self.fail(f"Unexpected command {label}")

        def retire(index_id, current):
            nonlocal retired
            self.assertTrue(deleted)
            self.assertEqual(index_id, index)
            self.assertEqual(current, suite.fixture_entry)
            history.append("retire")
            retired = True

        suite.native = native
        suite.retire_index = retire
        return suite, history

    def test_failed_delete_reply_reconciles_absence_before_retiring(self):
        suite, history = self.fixture(delete_commits=True, delete_fails=True)
        suite.retire_fixture()
        self.assertLess(history.index("fixture-set-after"), history.index("retire"))
        self.assertLess(history.index("retire"), history.index("fixture-index-after"))
        cleanup = suite.state["fixture_cleanup"]
        self.assertEqual((cleanup["set_state"], cleanup["index_state"]), ("absent", "retired"))
        self.assertIn("returned 1", cleanup["set_delete_error"])

    def test_successful_reply_with_live_set_leaves_the_index_and_reports_it(self):
        suite, history = self.fixture(delete_commits=False, delete_fails=False)
        with self.assertRaisesRegex(ProductFailure, "Fixture set is still listed"):
            suite.retire_fixture()
        self.assertNotIn("retire", history)
        cleanup = suite.state["fixture_cleanup"]
        self.assertEqual((cleanup["set_state"], cleanup["index_state"]), ("live", "live"))


class AgentTurnSuiteTests(unittest.TestCase):
    def test_inventory_admits_available_unverified_client(self):
        label = "Sign-in unverified. Ask before editing"
        self.assertIsNone(client_skip({"available": True, "status_label": label}))
        self.assertEqual(client_skip({"available": False, "status_label": label}), label)

    def test_each_advertised_mode_needs_its_selected_result(self):
        from agent_turn_suite import missing_mode_results
        client = {"adapter_id": "codex", "edit_modes": ["automatic", "full_access"]}
        rows = [{"agent": "codex", "mode": "full-access", "case": "6A.3-edit", "status": "PASS"}]
        self.assertEqual(missing_mode_results(client, ["6A.3-edit"], rows), ["codex automatic 6A.3-edit"])
        for verdict in ["SKIPPED", "KNOWN", "UNSUPPORTED"]:
            self.assertTrue(missing_mode_results(client, ["6A.3-edit"], rows + [dict(rows[0], mode="automatic", status=verdict)]))
        self.assertFalse(missing_mode_results(client, ["6A.3-edit"], rows + [dict(rows[0], mode="automatic")]))

    def test_unavailable_requires_an_explicit_native_reason(self):
        from agent_turn_suite import unavailable_status
        for label, expected in [(None, "PRODUCT_FAIL"), ("Client executable unavailable", "PRODUCT_FAIL"),
                                ("Sign-in unverified.", "PRODUCT_FAIL"), ("Unsupported", "UNSUPPORTED"),
                                ("Not signed in. Run vendor login.", "NOT_SIGNED_IN")]:
            self.assertEqual(unavailable_status({"status_label": label}), expected)
        self.assertIsNone(auth_refusal({"refusal": {"code": "workbench_client_auth_unavailable"}}))

    def test_decision_80_uses_full_access_for_observation_and_edit(self):
        for adapter in ("grok", "agy"):
            with self.subTest(adapter=adapter):
                row = {"adapter_id": adapter, "available": True, "edit_modes": ["full_access"],
                       "executable": f"{adapter}.exe", "status_label": "Full access only"}
                self.assertIsNone(client_skip(row))
                self.assertEqual(turn_mode(row), "full-access")
        self.assertEqual(turn_mode({"adapter_id": "copilot"}), "read-only")

    def test_authentication_skip_requires_a_native_refusal(self):
        self.assertIsNone(auth_refusal({"refusal": {"code": "workbench_start_failed", "message": "Sign-in unverified"}}))
        self.assertEqual(auth_refusal({"refusal": {"code": "workbench_client_not_signed_in", "message": "Run vendor login."}}),
                         "Run vendor login.")

    def test_edit_approval_is_once_for_the_exact_fixture_target(self):
        root = Path("C:/fixture")
        event = {"kind": "permission_request", "child_id": None, "action": "Edit",
                 "target_root": str(root), "target_path": str(root / "payout_export.py"),
                 "outside_write_root": False, "permission_id": "a" * 32,
                 "options": [{"choice_id": "allow", "label": "Allow once"}]}
        events = [{"events": [event]}]
        self.assertEqual(fixture_permission(events, root), "a" * 32)
        event["target_path"] = str(root / "payout-spec.md")
        self.assertIsNone(fixture_permission(events, root))
        event["target_path"] = str(root / "payout_export.py")
        event["outside_write_root"] = True
        self.assertIsNone(fixture_permission(events, root))

    def test_copilot_patch_approval_uses_the_typed_once_choice_and_exact_target(self):
        root = Path("C:/fixture")
        event = {"kind": "permission_request", "child_id": None, "action": "Update file",
                 "target_root": str(root), "target_path": str(root / "payout_export.py"),
                 "outside_write_root": False, "permission_id": "b" * 32,
                 "options": [{"choice_id": "allow", "label": "Allow this time"}]}
        events = [{"events": [event]}]
        self.assertEqual(fixture_permission(events, root, "copilot"), "b" * 32)
        self.assertIsNone(fixture_permission(events, root, "claude"))

        event["options"] = [{"choice_id": "deny", "label": "Allow once"}]
        self.assertIsNone(fixture_permission(events, root, "copilot"))
        event["options"] = [{"choice_id": "allow", "label": "Allow this time"}]
        event["target_path"] = str(root / "payout-spec.md")
        self.assertIsNone(fixture_permission(events, root, "copilot"))

    def test_web_switch_selects_the_live_browser_case(self):
        self.assertEqual(case_plan(["codex"], ["6A.3", "6A.7"], False), [
            {"agent": "codex", "case": "6A.3", "status": "PLANNED"},
        ])
        self.assertEqual(case_plan(["codex"], ["6A.7"], True)[0]["status"], "PLANNED")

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
        address = result["turn"].pop("recording_address")
        self.assertEqual(check_live(*args), ("PRODUCT_FAIL", [
            "The settled turn omitted its recording address",
        ]))
        result["turn"]["recording_address"] = {"index_id": "foreign"}
        self.assertEqual(check_live(*args), ("PRODUCT_FAIL", [
            "The native recording address did not bind the selected index",
        ]))
        result["turn"]["recording_address"] = address
        result["processes"]["survivors"].append({"pid": 102})
        self.assertEqual(check_live(*args)[0], "PRODUCT_FAIL")
        result["harness_error"] = "Console assertions unavailable"
        self.assertEqual(check_live(*args)[0], "HARNESS_FAIL")

    def test_read_only_recognizes_the_streamed_copilot_refusal(self):
        exe = r"C:\fixture\copilot.exe"
        client = {"adapter_id": "copilot", "executable": exe}
        result = {
            "turn": {
                "receipt": {"intended_write_folder": None, "adapter_id": "copilot",
                            "executable": exe, "effective_edit_mode": "read_only"},
                "recording_address": {"index_id": "isolated-index"},
                "terminal_kind": "completed", "stop_status": "stopped",
            },
            "processes": {"turn_roots": [{"pid": 101}], "survivors": []},
            "stream": [{"events": [{"kind": "output", "text": chunk} for chunk in
                                  ("Info: Disabled tools: apply_patch, powershell, write_agent",
                                   "Editing", " is", " unavailable", " in this environment.")]}],
        }
        args = ("6A.3-read-only", result, client, r"C:\fixture", "isolated-index", "read-only")
        self.assertEqual(check_live(*args), ("PASS", []))

        result["stream"][0]["events"][3]["text"] = " available"
        self.assertEqual(check_live(*args), ("PRODUCT_FAIL", [
            "The read-only turn supplied neither refusal nor a permission request",
        ]))

    def test_read_only_copilot_refusal_does_not_hide_fixture_changes(self):
        with tempfile.TemporaryDirectory() as path:
            root = Path(path)
            suite = Suite(SimpleNamespace(directory=root))
            suite.fixture.mkdir()
            target = suite.fixture / "payout_export.py"
            target.write_bytes(b"original\n")
            exe = r"C:\fixture\copilot.exe"
            client = {"adapter_id": "copilot", "executable": exe, "edit_modes": ["read_only"]}
            result = {
                "turn": {
                    "receipt": {"intended_write_folder": None, "adapter_id": "copilot",
                                "executable": exe, "effective_edit_mode": "read_only"},
                    "recording_address": {"index_id": "fixture-index"},
                    "terminal_kind": "completed",
                },
                "processes": {"turn_roots": [{"pid": 101}], "survivors": []},
                "stream": [{"kind": "output", "text": "Info: Disabled tools: apply_patch, write_agent"},
                           {"kind": "output", "text": "Editing is unavailable in this environment."}],
            }
            args = ("6A.3-read-only", client)
            with patch.object(suite, "trail", return_value=None):
                with patch.object(suite, "launch", return_value=result):
                    _, status, findings, _ = suite.live(*args, root / "unchanged", "fixture-index", "answer", "edit")
                self.assertEqual((status, findings), ("PASS", []))

                def launch(*args, **kwargs):
                    target.write_bytes(b"changed\n")
                    return result

                with patch.object(suite, "launch", side_effect=launch):
                    _, status, findings, _ = suite.live(*args, root / "changed", "fixture-index", "answer", "edit")
                self.assertEqual((status, findings), ("PRODUCT_FAIL", [
                    "Files changed during a case whose prompt authorized no edits",
                ]))

    def test_edit_case_restores_fixture_after_observing_exact_append(self):
        with tempfile.TemporaryDirectory() as path:
            directory = Path(path)
            suite = Suite(SimpleNamespace(directory=directory, pwsh="pwsh", wrapper="wrapper.ps1",
                                         airk="fixture/airk.exe", disposable_install_id="a" * 32))
            suite.fixture.mkdir()
            target = suite.fixture / "payout_export.py"
            original = FIXTURE["payout_export.py"].encode()
            target.write_bytes(original)
            receipt = directory / "edit"

            def live(case, client, folder, index, action, prompt, *, mode):
                self.assertEqual(mode, "automatic")
                self.assertEqual(folder, receipt)
                folder.mkdir()
                target.write_bytes(original + EDIT_LINE.encode() + b"\n")
                return {}, "PASS", [], None

            def restore(command, **options):
                self.assertEqual(command[-2:], ["-RestoreFixtureFile", str(target)])
                self.assertEqual(base64.b64decode(options["input"]), original)
                target.write_bytes(original)

            with patch.object(suite, "live", side_effect=live), patch("agent_turn_suite.subprocess.run", side_effect=restore):
                status, details = suite.fixture_edit({"edit_modes": ["automatic"]}, "fixture-index", receipt)
            self.assertEqual((status, details), ("PASS", []))
            self.assertEqual(target.read_bytes(), original)
            self.assertTrue((receipt / "restored.json").is_file())

    def test_edit_requires_the_decision_88_change_row(self):
        exe = r"C:\fixture\claude.exe"
        client = {"adapter_id": "claude", "executable": exe}
        result = {
            "turn": {
                "receipt": {"intended_write_folder": r"C:\fixture", "adapter_id": "claude",
                            "executable": exe, "effective_edit_mode": "automatic"},
                "recording_address": {"index_id": "isolated-index"},
                "terminal_kind": "completed", "stop_status": "stopped",
            },
            "processes": {"console_pid": 100, "turn_roots": [{"pid": 101, "parent": 100, "image": exe}],
                          "survivors": []},
            "activity": {"events": [{"row": {"event": {"kind": "command_exit"}}}]},
        }
        args = ("6A.3-edit", result, client, r"C:\fixture", "isolated-index", "automatic")
        # Fixed in 1.9: a missing change row is a product failure, not KNOWN.
        self.assertEqual(check_live(*args),
                         ("PRODUCT_FAIL", ["The edit to the payout module was absent from recorded activity"]))
        change = {"kind": "workspace_change", "source_root_id": "src_1", "path": "payout_export.py",
                  "change": "modified", "sensitive": False, "before_sha256": "a" * 64,
                  "before_unavailable": None, "after_sha256": "b" * 64, "lines": {"added": 1, "removed": 0}}
        result["activity"]["events"].append({"row": {"event": change}})
        self.assertEqual(check_live(*args), ("PASS", []))
        # Another file's change, or an unchanged hash, does not witness the edit.
        change["path"] = "other.py"
        self.assertEqual(check_live(*args)[0], "PRODUCT_FAIL")
        change["path"], change["after_sha256"] = "payout_export.py", "a" * 64
        self.assertEqual(check_live(*args)[0], "PRODUCT_FAIL")
    def test_claude_children_are_known_only_for_the_typed_refusal(self):
        refused = {"adapter_id": "claude", "children_available": False, "edit_modes": ["automatic"]}
        typed = {"code": "workbench_claude_children_unavailable", "message": "Claude Code cannot start"}

        def run(client, result):
            with tempfile.TemporaryDirectory() as path:
                suite = Suite(SimpleNamespace(directory=Path(path)))
                suite.fixture.mkdir()
                launches = []

                def launch(_client, _directory, _index, action, prompt="", **_):
                    launches.append(action)
                    return result

                with patch.object(suite, "launch", side_effect=launch):
                    status, details = suite.children(client, Path(path) / "6A.5", "index")
                return status, details, launches

        status, details, launches = run(refused, {"refusal": typed})
        self.assertEqual((status, launches), ("PASS", ["children"]))
        self.assertIn("workbench_claude_children_unavailable", details[0])
        # Any other refusal, a sent turn or no refusal at all is a failure.
        other = {"code": "workbench_subagents_off", "message": "generic"}
        self.assertEqual(run(refused, {"refusal": other})[0], "PRODUCT_FAIL")
        self.assertEqual(run(refused, {"refusal": None})[0], "PRODUCT_FAIL")
        self.assertEqual(run(refused, {"refusal": typed, "confirmed": True})[0], "PRODUCT_FAIL")
        self.assertEqual(run(refused, {"harness_error": "TimeoutError: x"})[0], "HARNESS_FAIL")
        # Advertised Claude children fail without launching.
        status, _, launches = run(dict(refused, children_available=True), {"refusal": typed})
        self.assertEqual((status, launches), ("PRODUCT_FAIL", []))
        other_client = {"adapter_id": "codex", "children_available": False, "edit_modes": ["automatic"]}
        self.assertEqual(run(other_client, {})[0], "UNSUPPORTED")

    def test_empty_painted_trail_is_a_product_failure(self):
        result = {"trail_view": {"status": "no_session", "events": [], "session_id": None}}
        self.assertEqual(check_trail_view(result, "recorded-session"),
                         ("PRODUCT_FAIL", "Trail rendered status no_session with 0 events"))
        self.assertEqual(check_trail_view({"harness_error": "TimeoutError"}, "recorded-session")[0], "HARNESS_FAIL")

    def test_trail_outline_requires_citation_and_matching_exit_in_the_paged_console(self):
        events = [
            {"kind": "command_launch", "execution_id": "launch"},
            {"kind": "mcp_read", "citations": [{"source_relative_path": "payout_export.py"}]},
            {"kind": "agent_statement", "statement_text": None},
            {"kind": "command_exit", "execution_id": "launch", "termination": {"kind": "exit", "code": 1}},
        ]
        pages = ["First Trail frame", '"source_relative_path": "payout_export.py"',
                 '"kind": "agent_statement"', '"kind": "command_exit"']
        result = {"trail_view": {"status": "found", "session_id": "recorded-session",
                                 "events": [{"row": {"event": event}} for event in events]},
                  "trail_frames": pages}
        self.assertEqual(check_trail_view(result, "recorded-session"), ("PASS", ""))
        change = {"kind": "workspace_change", "change": "modified", "path": "payout_export.py",
                  "sensitive": False, "before_sha256": "a" * 64, "after_sha256": "b" * 64}
        result["trail_view"]["events"].append({"row": {"event": change}})
        self.assertEqual(check_trail_view(result, "recorded-session", "full-access")[0], "PRODUCT_FAIL")
        self.assertEqual(check_trail_view(result, "recorded-session", "full-access",
                                          ["Changed during this turn · Modified · payout_export.py · +1"])[0], "PASS")
        missing_exit_page = {**result, "trail_frames": pages[:-1]}
        self.assertEqual(check_trail_view(missing_exit_page, "recorded-session")[0], "PRODUCT_FAIL")
        events[-1]["execution_id"] = "another-launch"
        self.assertEqual(check_trail_view(result, "recorded-session")[0], "PRODUCT_FAIL")

    def test_connection_upper_bound_uses_the_first_witness_for_this_turn(self):
        result = {"send_submitted_at_ms": 1000, "turn": {
            "receipt": {"click_id": "click-a"},
            "recording_address": {"index_id": "index-a", "session_id": "session-a"},
        }}

        def event(at, *, kind="mcp_read", outcome="completed", click="click-a", witness="workbench_host"):
            return {"row": {"observed_at_ms": at, "index_id": "index-a", "session_id": "session-a",
                            "turn_id": click, "status": "observed", "witness": {"kind": witness},
                            "event": {"kind": kind, "outcome": {"kind": outcome}}}}

        events = [
            event(1010, kind="command_launch"),
            event(1015, click="click-b"),
            event(1020, witness="agent"),
            event(1053, outcome="refused"),
            event(1090),
            event(1130, kind="command_exit"),
        ]
        page = {"status": "found", "index_id": "index-a", "session_id": "session-a", "events": events}
        trail = {"isError": False, "structuredContent": {"schema": "airk.workbench.trail-query/1", "result": page}}
        self.assertEqual(connection_timing(result, trail), {"connection_setup_upper_bound_ms": 53})
        with self.subTest("mismatched session"):
            self.assertEqual(connection_timing(result, {**trail, "structuredContent": {
                **trail["structuredContent"], "result": {**page, "session_id": "session-b"},
            }}), {})
        with self.subTest("no witness"):
            page["events"] = [events[0], events[-1]]
            self.assertEqual(connection_timing(result, trail), {})
        with self.subTest("clock went backward before first witness"):
            page["events"] = [event(999), events[4]]
            self.assertEqual(connection_timing(result, trail), {})
        self.assertEqual(connection_timing(result, None), {})

    def test_acp_observations_retain_only_fixed_metadata(self):
        self.assertEqual(project_acp_observations([
            {"kind": "bridge_served_list", "env": {"vendor": "private"}},
            {"kind": "empty_mcp_sent", "cwd": "private"},
            {"kind": "prompt_tool_progress", "rawInput": "private"},
            {"kind": "prompt_sent", "text": "private"},
            {"kind": "prompt_error", "code": -32603, "class": "quota",
             "message": "private vendor text"},
            {"kind": "prompt_error", "code": "profile", "class": {"profile": "private"}},
            {"kind": "unrecognized", "config": "private"},
            {"kind": "frame", "direction": "received", "method": "session/new",
             "elapsed_ms": 917, "result": {"vendor_configuration": "private"}},
            {"kind": "frame", "direction": "received", "method": "private", "elapsed_ms": 922},
            {"kind": "frame", "direction": "sent", "method": "initialize", "elapsed_ms": True},
            {"kind": "prompt_stop", "reason": "refusal", "config": "private"},
            {"kind": "prompt_stop", "reason": "vendor message"},
        ]), [
            {"kind": "bridge_served_list"},
            {"kind": "empty_mcp_sent"},
            {"kind": "prompt_tool_progress"},
            {"kind": "prompt_sent"},
            {"kind": "prompt_error", "code": -32603, "class": "quota"},
            {"kind": "prompt_error", "code": None, "class": "unknown"},
            {"kind": "frame", "direction": "received", "method": "session/new", "elapsed_ms": 917},
            {"kind": "prompt_stop", "reason": "refusal"},
        ])

    def test_live_airk_requires_a_typed_cited_read(self):
        observation = {
            "kind": "mcp_read", "tool": "find_code",
            "arguments_sha256": "a" * 64, "scope_identity": "b" * 64,
            "result_sha256": "c" * 64, "catalog_revision": 2,
            "publications": {"members": [{"index_id": "fixture-index"}]},
            "citations": [{"source_relative_path": "payout_export.py"}],
        }
        trail = {"structuredContent": {"result": {"events": [
            {"row": {"event": {"kind": "assistant_message", "text": "read_document"}}},
            {"row": {"event": observation}},
        ]}}}
        self.assertEqual(cited_mcp_tools(trail), {"find_code"})
        observation["outcome"] = {"kind": "refused", "reason": "read_refused"}
        self.assertEqual(cited_mcp_tools(trail), set())
        observation["outcome"] = {"kind": "completed"}
        self.assertEqual(cited_mcp_tools(trail), {"find_code"})
        observation["citations"] = []
        self.assertEqual(cited_mcp_tools(trail), set())
        observation["citations"] = [{"source_relative_path": "payout_export.py"}]
        observation["scope_identity"] = ""
        self.assertEqual(cited_mcp_tools(trail), set())

    def test_usage_never_infers_model_from_text(self):
        self.assertEqual(usage_from([
            {"usage": {"output_tokens": 2}},
            {"modelId": "reported-model"},
            {"text": "model saved in untrusted prose"},
        ]), [{"usage": {"output_tokens": 2}}, {"modelId": "reported-model"}])


if __name__ == "__main__":
    unittest.main()
