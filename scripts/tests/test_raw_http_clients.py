# SPDX-License-Identifier: Apache-2.0
"""Cheap campaign contracts; mocked child outputs do not qualify a native host."""
import copy
from contextlib import contextmanager
import importlib.util
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("raw_clients_campaign", ROOT / "scripts/check-raw-http-clients.py")
CAMPAIGN = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CAMPAIGN)


class RawHttpClientContracts(unittest.TestCase):
    def test_full_envelope_retains_future_fields_and_documented_timing_normalization(self):
        body = {"content": [{"type": "text", "text": '{"request_id":"old","future":{"kept":true}}'}],
                "structuredContent": {"future": {"kept": True}}, "isError": False,
                "future_envelope": {"not_reduced": [1, 2]}}
        actual = copy.deepcopy(body)
        actual["content"][0]["text"] = '{"request_id":"new","future":{"kept":true}}'
        CAMPAIGN.verify_result({"exit_code": 0, "body": actual}, body)
        actual["future_envelope"]["not_reduced"].pop()
        with self.assertRaisesRegex(AssertionError, "Complete"):
            CAMPAIGN.verify_result({"exit_code": 0, "body": actual}, body)

    def test_negative_outcome_requires_nonzero_exit_and_complete_native_body(self):
        body = {"isError": True, "structuredContent": {"error": "scope_denied", "retry": False}}
        CAMPAIGN.verify_result({"exit_code": 1, "body": body}, body, True)
        with self.assertRaisesRegex(AssertionError, "exit status"):
            CAMPAIGN.verify_result({"exit_code": 0, "body": body}, body, True)

    def test_catalog_checks_contract_and_duplicate_schema_names(self):
        catalog = {"schema": "airk.local-api/1", "contract_version": 2,
                   "tools": [{"name": "read_source", "inputSchema": {"future": True}}]}
        self.assertEqual(CAMPAIGN.catalog_tools(catalog)["read_source"]["inputSchema"], {"future": True})
        catalog["tools"] *= 2
        with self.assertRaisesRegex(AssertionError, "Duplicate"):
            CAMPAIGN.catalog_tools(catalog)

    def test_missing_client_fails_before_native_work(self):
        with patch.object(CAMPAIGN.os, "name", "nt"), patch.object(CAMPAIGN.shutil, "which", return_value=None):
            with self.assertRaisesRegex(RuntimeError, "All three"):
                CAMPAIGN.commands()

    def test_catalog_parity_requires_every_supported_read_and_complete_schema(self):
        names = {"project_overview", "search", "read_source", "map_change", "related_code", "airk_help"}
        mcp = {name: {"name": name, "inputSchema": {"type": "object"}, "future_field": True} for name in names}
        catalog = {"schema": "airk.local-api/1", "contract_version": 2, "tools": list(mcp.values())}
        CAMPAIGN.verify_catalog(catalog, mcp)
        missing = copy.deepcopy(catalog)
        missing["tools"].pop()
        with self.assertRaisesRegex(AssertionError, "catalog|schemas"):
            CAMPAIGN.verify_catalog(missing, mcp)
        missing_mcp = copy.deepcopy(mcp)
        missing_mcp.pop(next(iter(missing_mcp)))
        with self.assertRaisesRegex(AssertionError, "catalog"):
            CAMPAIGN.verify_catalog(catalog, missing_mcp)
        extra_mcp = copy.deepcopy(mcp)
        extra_mcp["unknown_future_read"] = {"name": "unknown_future_read"}
        with self.assertRaisesRegex(AssertionError, "catalog"):
            CAMPAIGN.verify_catalog(catalog, extra_mcp)
        drift = copy.deepcopy(mcp)
        drift[next(iter(drift))]["inputSchema"]["future_schema"] = True
        with self.assertRaisesRegex(AssertionError, "schemas"):
            CAMPAIGN.verify_catalog(catalog, drift)

    def test_actual_example_process_receives_one_exact_argument_object_no_retry(self):
        output = {"content": [], "structuredContent": {"future": "retained"}, "isError": False}
        result = subprocess.CompletedProcess([], 0, json.dumps(output), "")
        flags = ("--control-dir", "--tool", "--arguments", "--scope")
        with patch.object(CAMPAIGN.subprocess, "run", return_value=result) as run:
            observed = CAMPAIGN.invoke(["python", "example.py"], flags, "C:/owned/control", "read_source",
                                       {"path": "fixture.py"}, {}, scope="idx_fixture")
        self.assertEqual(run.call_count, 1)
        self.assertEqual(run.call_args.args[0], ["python", "example.py", "--control-dir", "C:/owned/control", "--tool", "read_source",
                                                 "--arguments", '{"path":"fixture.py"}', "--scope", "idx_fixture"])
        self.assertEqual(observed["body"], output)
        self.assertEqual((observed["dispatches"], observed["retries"]), (1, 0))

    def test_examples_take_the_control_directory_and_scope_flags_without_a_token(self):
        with patch.object(CAMPAIGN.os, "name", "nt"), patch.object(CAMPAIGN.shutil, "which", side_effect=lambda name: name):
            selected = CAMPAIGN.commands()
        self.assertEqual(selected["python"][1], ("--control-dir", "--tool", "--arguments", "--scope"))
        self.assertEqual(selected["node"][1], ("--control-dir", "--tool", "--arguments", "--scope"))
        self.assertEqual(selected["powershell"][1], ("-ControlDir", "-Tool", "-Arguments", "-Scope"))
        result = subprocess.CompletedProcess([], 0, "{}", "")
        with patch.object(CAMPAIGN.subprocess, "run", return_value=result) as run:
            CAMPAIGN.invoke(["pwsh"], selected["powershell"][1], "C:/owned/control", None, None, {})
            self.assertEqual(run.call_args.args[0], ["pwsh", "-ControlDir", "C:/owned/control"])
            CAMPAIGN.invoke(["pwsh"], selected["powershell"][1], "C:/owned/control", "search", {}, {}, scope="idx_fixture")
            self.assertEqual(run.call_args.args[0][-2:], ["-Scope", "idx_fixture"])
        with self.assertRaisesRegex(ValueError, "catalog call takes no scope"):
            CAMPAIGN.invoke(["pwsh"], selected["powershell"][1], "C:/owned/control", None, None, {}, scope="idx")

    def test_selected_cases_include_full_reads_and_scope_escape(self):
        self.assertEqual([tool for tool, _, _ in CAMPAIGN.CASES],
                         ["project_overview", "search", "read_source", "read_source"])
        self.assertEqual(CAMPAIGN.CASES[2], ("read_source", {"path":"fixture.py","lines":"1:2"}, False))
        self.assertEqual(CAMPAIGN.CASES[3], ("read_source", {"path":"secret.py","lines":"1:1"}, True))
        self.assertEqual(CAMPAIGN.SCOPE_CASE, ("search", {"query":"rawexamplemarker"}))

    def endpoint(self, **changes):
        return {"schema": 1, "url": "http://127.0.0.1:1234/mcp", "service_instance": "before", "generation": 1,
                "installation": "install", "user": "owner", "namespace": "namespace",
                "executable_sha256": "exe", **changes}

    def test_relocation_keeps_installation_authority_and_changes_instance_and_url(self):
        previous = self.endpoint()
        current = self.endpoint(url="http://127.0.0.1:4321/mcp", service_instance="after", generation=2)
        CAMPAIGN.verify_relocated(previous, current)
        for field in ("url", "service_instance", "schema", "installation", "user", "namespace", "executable_sha256"):
            changed = copy.deepcopy(current)
            changed[field] = previous[field] if field in ("url", "service_instance") else "crossed"
            with self.subTest(field=field), self.assertRaises(AssertionError):
                CAMPAIGN.verify_relocated(previous, changed)

    def test_relocation_requires_monotonic_endpoint_generation(self):
        previous = self.endpoint(generation=2)
        current = self.endpoint(url="after", service_instance="after", generation=2)
        with self.assertRaisesRegex(AssertionError, "generation"):
            CAMPAIGN.verify_relocated(previous, current)
        current["generation"] = 1
        with self.assertRaisesRegex(AssertionError, "generation"):
            CAMPAIGN.verify_relocated(previous, current)

    def test_complete_mocked_campaign_executes_all_clients_before_and_after_relocation(self):
        unknown = RawCaseIntentControls.envelope(CAMPAIGN.transport.UNKNOWN_AGENT_TOOL, True)

        def result(tool, arguments, scope):
            if scope != "idx_fixture" or arguments.get("path") == "secret.py":
                return RawCaseIntentControls.envelope(CAMPAIGN.transport.AGENT_UNAVAILABLE, True)
            if tool == "search":
                payload = {"op":"search","output":{"results":[{"path":"fixture.py","text":"rawexamplemarker"}]}}
            elif tool == "read_source":
                payload = {"op":"read","output":{"path":"fixture.py","text":"def rawexamplemarker():\n    return 42"}}
            else:
                payload = {"op":"overview","output":{}}
            body = {"result":payload,"status":{"members":[{"index_id":"idx_fixture","revision":"airk-r1:fixture"}]},
                    "tool":tool,"arguments":arguments,"future":{"retained":True}}
            return RawCaseIntentControls.envelope(body)

        def schema(tool):
            properties = {"path": {}, "lines": {}} if tool == "read_source" else {"query": {}} if tool == "search" else {}
            return {"type":"object","properties":properties,"additionalProperties":False}

        catalog = {"schema": "airk.local-api/1", "contract_version": 2,
                   "tools": [{"name": tool, "inputSchema": schema(tool)} for tool in sorted(CAMPAIGN.READ_NAMES)]}

        class Fixture:
            instances = []
            fail_start = False

            def __init__(self, runtime, owner):
                self.runtime, self.owner = runtime, owner
                self.control = owner / "control"
                (self.control / "http-1").mkdir(parents=True)
                self.single_image, self.managed_stop, self.environment = True, None, {}
                self.scopes, self.install, self.restarted, self.close_count = {}, owner / "install", False, 0
                self.instances.append(self)

            def __enter__(self):
                return self

            def __exit__(self, *_):
                self.close()

            def register(self, name, *_):
                self.scopes[name] = {"namespace": "namespace", "index_id": "idx_fixture"}

            def job(self, *_):
                pass

            def rpc(self, *_):
                return {"observation": {}}

            def open_service(self):
                return ("service-fixture",)

            def run(self, service, group, verb, tool, *arguments, input=None, check=True):
                assert (service, group, verb) == ("service-fixture", "mcp", "call") and check is False
                scope = arguments[-1] if "--in" in arguments else None
                reply = result(tool, json.loads(input), scope)
                status = int(reply["isError"])
                body = {"schema":"airk.cli/1","command":"mcp call","ok":not status}
                body.update(reply["structuredContent"] if status else {"data":reply["structuredContent"]})
                return subprocess.CompletedProcess([], status, json.dumps(body), "")

            def service_run(self, *arguments, **_):
                if arguments[:2] == ("runtime", "start"):
                    if self.managed_stop is not None or self.managed_health is not None:
                        raise AssertionError("Old Stop/health evidence survived restart dispatch")
                    self.restarted = True
                    if self.fail_start:
                        raise TimeoutError("uncertain start")
                    return subprocess.CompletedProcess([], 0, '{}', '')
                raise AssertionError("unexpected native command: " + repr(arguments))

            def close(self):
                self.close_count += 1
                self.managed_stop = {"complete": True, "ordinal": self.close_count}

            def enroll_http(self, *_):
                raise AssertionError("U110: no credential enrollment")

            def http_endpoint(self):
                return {"schema": 1, "url": "http://127.0.0.1:" + ("4321" if self.restarted else "1234") + "/mcp",
                        "service_instance": "after" if self.restarted else "before",
                        "generation": 2 if self.restarted else 1,
                        "installation": "install", "user": "owner", "namespace": "namespace",
                        "executable_sha256": "exe"}

        clients_seen = []

        class Network:
            bad_baseline = False
            mutate_source = False
            def __init__(self, endpoint, control, *, configured):
                assert "credential_file" not in endpoint and configured in ("", "idx_fixture")
                if configured:
                    clients_seen.append(endpoint["url"])
                self.pending, self.scope = {}, configured

            def send(self, request):
                if "id" in request:
                    value = {"tools": catalog["tools"]} if request["method"] == "tools/list" else (
                        result(request["params"]["name"], request["params"]["arguments"], self.scope)
                        if request["method"] == "tools/call" else {})
                    self.pending[request["id"]] = {"result": value}

            def receive(self, identifier):
                return self.pending.pop(identifier)

            def api_catalog(self):
                return catalog

            def api_read(self, tool, arguments):
                if self.bad_baseline and tool == "project_overview":
                    if self.mutate_source:
                        (Fixture.instances[-1].owner / "source/fixture.py").write_text("changed source")
                    body = {"error":{"code":"invalid_query_scope_arguments","retryable":False},"future":{"original":"retained"}}
                    return {"isError":True,"content":[{"type":"text","text":json.dumps(body)}],"structuredContent":body}
                if tool in ("index", "missing_fixture_tool"):
                    raise CAMPAIGN.transport.HttpRefused(404, unknown)
                return result(tool, arguments, self.scope)

            def close(self):
                pass

        class Occupant:
            def __enter__(self):
                return self

            def __exit__(self, *_):
                pass

            def bind(self, *_): pass
            def listen(self): pass
            def setsockopt(self, *_): pass
            def setblocking(self, *_): pass
            def accept(self): raise BlockingIOError()

        def invoke(_command, _flags, _control, tool, arguments, _environment, *, scope=None):
            body = catalog if tool is None else (unknown
                    if tool in ("index", "missing_fixture_tool") else result(tool, arguments, scope))
            return {"exit_code": int(body.get("isError", False)), "body": body}

        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            runtime, owner = base / "runtime", base / "owner"
            runtime.mkdir(); owner.mkdir()
            (runtime / "airk-install.json").write_text('{}')
            (runtime / "airk-build.json").write_text('{"source":{"sha256":"original"}}')
            @contextmanager
            def owned():
                yield str(owner)
            with patch.object(CAMPAIGN, "commands", return_value={name: ([], []) for name in ("python", "node", "powershell")}), \
                    patch.object(CAMPAIGN.clients, "owned_client_fixture", owned), \
                    patch.object(CAMPAIGN.clients, "Fixture", Fixture), \
                    patch.object(CAMPAIGN.transport, "McpClient", Network), \
                    patch.object(CAMPAIGN.transport, "validate_native_identity"), \
                    patch.object(CAMPAIGN.transport, "private_bytes", side_effect=AssertionError("no private credential read")), \
                    patch.object(CAMPAIGN.socket, "socket", Occupant), \
                    patch.object(CAMPAIGN, "invoke", invoke):
                receipt = CAMPAIGN.qualify(runtime, base / "report.json")
                owner = base / "failed-owner"
                owner.mkdir()
                Fixture.fail_start = True
                with self.assertRaisesRegex(TimeoutError, "uncertain start"):
                    CAMPAIGN.qualify(runtime, base / "failed-report.json")
                Fixture.fail_start = False
                Network.bad_baseline = True
                Network.mutate_source = True
                owner = base / "bad-baseline-owner"
                owner.mkdir()
                with self.assertRaisesRegex(AssertionError, "positive/negative"):
                    CAMPAIGN.qualify(runtime, base / "bad-baseline-report.json")
                bad = json.loads((base / "bad-baseline-report.json").read_text())
                attempt = bad["attempts"][0]
                self.assertEqual(attempt["tool"], "project_overview")
                self.assertEqual(attempt["requests"]["raw"]["body"], {})
                self.assertEqual(attempt["requests"]["raw"]["scope"], "idx_fixture")
                self.assertEqual(attempt["expected"], {"intent":"positive","index_id":"idx_fixture"})
                self.assertEqual(attempt["raw"]["structuredContent"]["future"], {"original":"retained"})
                self.assertFalse(bad["passed"])
                self.assertTrue(bad["native_stop_complete"])
                self.assertIsNotNone(bad["native_stop"])
                self.assertFalse(bad["source_preserved"])
                self.assertFalse(bad["source_observations"]["indexed"]["unchanged"])
                self.assertTrue(bad["source_observations"]["outside"]["unchanged"])
            self.assertTrue(receipt["passed"])
            self.assertEqual(receipt["selected_observation_count"], 62)
            self.assertEqual(Fixture.instances[0].close_count, 2)
            self.assertEqual(len(receipt["endpoints"]), 2)
            self.assertEqual(receipt["read_scope"], {"configured_scope": "idx_fixture"})
            self.assertEqual([sorted(row) for row in receipt["endpoints"]], [["endpoint", "phase"]] * 2)
            self.assertEqual(clients_seen[:2], ["http://127.0.0.1:1234/mcp", "http://127.0.0.1:4321/mcp"])  # then the failed-start run
            self.assertEqual(sum(row.get("kind") == "scope_required" for row in receipt["observations"]), 2)
            self.assertFalse(receipt["occupant_contacted"])
            failed = json.loads((base / "failed-report.json").read_text())
            self.assertFalse(failed["passed"])
            self.assertEqual(failed["failure_type"], "TimeoutError")
            self.assertEqual(Fixture.instances[1].close_count, 2)



class RawCaseIntentControls(unittest.TestCase):
    @staticmethod
    def envelope(body, failed=False):
        return {"content":[{"type":"text","text":json.dumps(body)}],"structuredContent":copy.deepcopy(body),"isError":failed}

    def test_schema_keeps_the_agent_selector_outside_arguments(self):
        schema = {"properties":{"query":{}},"required":["query"],"additionalProperties":False}
        CAMPAIGN.verify_case_arguments(schema, {"query":"rawexamplemarker"})
        with self.assertRaisesRegex(AssertionError, "unsupported"):
            CAMPAIGN.verify_case_arguments(schema, {"query":"rawexamplemarker","index_ids":["idx"]})

    def test_outside_selection_must_return_the_fixed_refusal(self):
        good = self.envelope(CAMPAIGN.transport.AGENT_UNAVAILABLE, True)
        self.assertEqual(CAMPAIGN.verify_case_reply("read_source", {"path":"secret.py"}, True, good, "idx", "outside-sentinel"), 1)
        for error in [{"code":"invalid_arguments","retryable":False},
                      {"code":"scoped_read_unavailable","retryable":True}]:
            with self.subTest(error=error), self.assertRaises(AssertionError):
                CAMPAIGN.verify_case_reply("read_source", {"path":"secret.py"}, True, self.envelope({"error":error}, True), "idx", "outside-sentinel")

    def test_unknown_route_refusal_cannot_be_substituted_with_service_or_auth_failure(self):
        unknown = {"error":{"code":"unknown_tool","message":"AIRK has these tools: project_overview, search, read_source, map_change, related_code, airk_help.","retryable":False}}
        CAMPAIGN.verify_http_refusal(404, self.envelope(unknown, True))
        for status, body in [(503,self.envelope(unknown, True)),(404,unknown),(404,self.envelope(unknown)),
                             (404,{"schema":"airk.local-api-error/1","error":{"code":"route_not_found"}}),
                             (404,self.envelope({"error":{"code":"scoped_read_unavailable","retryable":False}}, True))]:
            with self.subTest(status=status), self.assertRaises(AssertionError):
                CAMPAIGN.verify_http_refusal(status, body)

    def test_raw_refusal_expectation_is_bound_to_the_native_router_source(self):
        # Independent literal tripwire: mocked responses cannot invent the native error.
        source = (CAMPAIGN.ROOT / "crates/airk-core/src/agent_tools.rs").read_text(encoding="utf-8")
        self.assertIn('code: "unknown_tool".into()', source)
        self.assertIn('AIRK has these tools: {}.', source)

    def test_source_bytes_and_inconsistent_full_result_copies_are_not_accepted(self):
        body = {"error":{"code":"scoped_read_unavailable","retryable":False},"future":"outside-sentinel"}
        with self.assertRaisesRegex(AssertionError, "Outside-source"):
            CAMPAIGN.verify_case_reply("read_source", {"path":"secret.py"}, True, self.envelope(body,True), "idx", "outside-sentinel")
        changed = self.envelope({"schema":"airk.query-scope/1"})
        changed["structuredContent"]["future"] = "dropped from text copy"
        with self.assertRaisesRegex(AssertionError, "copies differ"):
            CAMPAIGN.verify_case_reply("project_overview", {}, False, changed, "idx", "outside-sentinel")


if __name__ == "__main__":
    unittest.main()
