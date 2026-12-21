# SPDX-License-Identifier: Apache-2.0
"""Current reviewed container fixture contracts, without running Docker."""
import contextlib
from copy import deepcopy
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import MagicMock, patch

spec = importlib.util.spec_from_file_location("container_check", Path(__file__).parents[1] / "check-container.py")
smoke = importlib.util.module_from_spec(spec)
spec.loader.exec_module(smoke)


class NativeCatalog:
    """Closed current wire fixture; mutations must receive their exact preview."""
    def __init__(self):
        self.revision = 0
        self.namespace = "11" * 16
        self.calls = []
        self.scopes = {}
        self.preview = None
        self.fail = None

    def __call__(self, method):
        self.calls.append(deepcopy(method))
        if method == "request_epoch":
            return {"status": "request_epoch", "namespace": self.namespace, "epoch": 0}
        name, fields = next(iter(method.items()))
        if name == self.fail:
            return {"status": "outcome_unknown", "original": deepcopy(fields)}
        if name == "catalog_host_context":
            assert fields["expected_catalog_revision"] in (None, self.revision)
            return {"status": name, "descriptor": {"namespace": self.namespace, "catalog_revision": self.revision, "host": "12" * 32}}
        if name == "catalog_index_setup_draft":
            selected = fields["selection"]
            collection = selected["collection"]
            assert selected["key"]["epoch"] == 0
            assert selected["primary_root"] == "/workspaces/" + collection
            assert selected["data_root"] == "/data/indexes/" + collection
            assert selected["additional_roots"] == [] and selected["setup_watch"] is False
            registration = {"root": selected["primary_root"], "data_root": selected["data_root"], "collection": collection,
                            "binding": hashlib.sha256(collection.encode()).hexdigest()}
            request = {"caller": "22" * 16, "key": selected["key"], "expected_catalog_revision": self.revision,
                       "name": selected["name"], "registration": registration,
                       "sources": [{"canonical_path": selected["primary_root"], "aliases": [], "owner": True}], "setup_watch": False}
            self.draft = {"schema": 1, "request": request, "storage_action": "create_missing_leaf", "review_digest": "33" * 32}
            return {"status": name, "draft": deepcopy(self.draft)}
        if name == "catalog_index_setup_apply":
            assert fields["draft"] == self.draft
            request = fields["draft"]["request"]
            collection = request["registration"]["collection"]
            self.revision += 1
            digit = "a" if collection == "project-a" else "b"
            scope = {"registration": request["registration"], "index": "idx_" + digit * 32,
                     "source": "src_" + digit * 32, "project": None, "membership": None, "grant": None}
            self.scopes[collection] = scope
            return {"status": "catalog_index_setup_applied", "receipt": {"schema": 1, "request": request,
                "request_digest": "44" * 32, "stage": "ready", "catalog_revision": self.revision,
                "index_id": scope["index"], "source_ids": [scope["source"]]}}
        if name == "catalog_preview":
            request = fields["request"]
            assert request["expected_catalog_revision"] == self.revision
            self.preview = {"request_digest": hashlib.sha256(json.dumps(request).encode()).hexdigest(),
                            "catalog_revision": self.revision, "operation": deepcopy(request["operation"])}
            return {"status": name, "preview": deepcopy(self.preview), "preview_digest": "55" * 32}
        if name == "catalog_apply":
            request = fields["request"]
            assert fields["preview_digest"] == "55" * 32
            assert request["key"]["epoch"] == 0
            assert request["operation"] == self.preview["operation"] and request["expected_catalog_revision"] == self.revision
            operation = request["operation"]
            scope = list(self.scopes.values())[-1]
            kind = operation["operation"]
            if kind == "create_group":
                scope["project"] = operation["id"]
                draft = {"at": {"index_id": scope["index"], "source_root_id": scope["source"], "path": ""}, "mode": "subtree"}
                assert operation["rules"] == [draft]
                scope["membership"] = {"project_id": operation["id"], "index_id": scope["index"], "revision": 1, "rules": [
                    {"id": "rule_" + "59" * 16, **deepcopy(draft), "reviewed_root": "5a" * 32}]}
            elif kind == "create_grant":
                scope["grant"] = deepcopy(operation["grant"])
            else:
                raise AssertionError(kind)
            self.revision += 1
            response = {"status": "catalog_applied", "receipt": {"caller": request["caller"], "key": request["key"],
                    "request_digest": self.preview["request_digest"], "catalog_revision": self.revision,
                    "authority_fence_required": kind == "create_group"}}
            if kind == "create_group":
                response["fenced_receipt"] = {"request": deepcopy(request), "metadata": deepcopy(response["receipt"]),
                    "preview_digest": "55" * 32, "prepared_digest": "56" * 32,
                    "proof": {"plan_digest": "57" * 32, "service": "58" * 16, "gate_generation": 1, "confirmations": []}}
            return response
        if name == "catalog_grant_draft":
            selection = fields["selection"]
            scope = list(self.scopes.values())[-1]
            assert selection["project_ids"] == [scope["project"]] and selection["index_ids"] == [scope["index"]]
            grant = {"id": "grt_" + scope["index"][4:], "host": "12" * 32, "revision": 1, "revoked": False,
                     "memberships": [{"membership": scope["membership"], "source_revision": 1, "policy_epoch": 0, "policy_digest": None}]}
            request = {"caller": "66" * 16, "key": selection["key"], "expected_catalog_revision": self.revision,
                       "operation": {"operation": "create_grant", "grant": grant}}
            self.preview = {"request_digest": "77" * 32, "catalog_revision": self.revision, "operation": request["operation"]}
            return {"status": name, "draft": {"request": request, "preview": self.preview, "preview_digest": "55" * 32}}
        if name == "catalog_detail":
            entity = fields["entity"]
            kind, identity = entity["kind"], entity["id"]
            scope = next(s for s in self.scopes.values() if identity in (
                s["index"], s["project"], (s["grant"] or {}).get("id")
            ))
            value = {"index": {"id": scope["index"], "backing": scope["registration"]},
                     "project": {"id": scope["project"]}, "grant": scope["grant"]}[kind]
            return {"status": name, "detail": {"namespace": self.namespace, "revision": self.revision, "item": {"kind": kind, "value": deepcopy(value)}}}
        if name == "catalog_page":
            request = fields["request"]
            scope = next(s for s in self.scopes.values() if s["index"] == request["index_id"])
            return {"status": name, "page": {"namespace": self.namespace, "revision": self.revision, "continuation": None,
                    "items": [{"kind": "membership", "value": deepcopy(scope["membership"])}]}}
        if name == "job":
            return {"status": "job", "job": {"id": fields["id"], "state": "succeeded"}}
        raise AssertionError(method)


def fixture():
    native = NativeCatalog()
    scope = smoke.reviewed_fixture(native, "project-a")
    return native, scope


def delivered(body, scope):
    body = deepcopy(body)
    body["delivery_observation"] = {"digest_basis": "canonical_body_without_delivery_observation", "receipt": {
        "schema": 1, "namespace": scope["selection"]["namespace"], "catalog_revision": 99,
        "service_instance": "88" * 16, "scope_identity": "99" * 32,
        "result_digest": smoke.combined.framed_digest("airk/combined-delivery-result/1", body)}}
    return body


def native_body(scope, tool, arguments):
    selected = scope["selection"]
    selection = {"project_ids": selected["project_ids"], "index_ids": selected["index_ids"], "grant_id": selected["grant_id"],
                 "grant_revision": 1, "identity": "99" * 32, "member_availability": "report"}
    if tool == "airk_query_scope":
        view = arguments["view"]
        item = {"projects": {"project_id": selected["project_ids"][0], "index_ids": selected["index_ids"]},
                "indexes": {"index_id": selected["index_ids"][0], "membership": {"membership": scope["membership"], "source_revision": 1, "policy_epoch": 0, "policy_digest": None}},
                "sources": {"project_id": selected["project_ids"][0], "index_id": selected["index_ids"][0], "source_root_id": scope["source_id"],
                            "original_root": scope["registration"]["root"], "scope": scope["membership"]["rules"]}}[view]
        return delivered({"schema": "airk.query-scope/1", "mode": "reviewed_grant", "view": view, "selection": selection,
            "scope_identity": "99" * 32, "grant": {"id": selected["grant_id"], "revision": 1}, "items": [item],
            "count": 1, "truncated": False, "cursor": None}, scope)
    publication = {"token": "publication-" + scope["collection"], "collection": scope["collection"]}
    result = {"collection": scope["collection"], "publication": {"member": 0}}
    matches = scope["collection"] == "project-a"
    if tool == "airk_symbols":
        result["items"] = [{"name": "authenticate"}] if matches else []
    elif tool == "airk_search":
        path = Path(__file__).parents[2] / "examples/workspaces" / scope["collection"] / "README.md"
        result["hits"] = [{"citation": {"path": "README.md", "content_hash": hashlib.sha256(path.read_bytes()).hexdigest()}, "text": "authenticate"}] if matches else []
    else:
        result.update(index_state="available", files=2, discovery_readiness={"state": "ready"})
    ranking = [{"index_id": selected["index_ids"][0], "origin": {"index_id": selected["index_ids"][0], "source_root_id": scope["source_id"],
        "project_ids": selected["project_ids"], "source_relative_path": "README.md", "publication_ref": {"member": 0}}}] if tool == "airk_search" and matches else []
    return delivered({"schema": "airk.combined-read/1", "selection": selection, "members": [{"index_id": selected["index_ids"][0],
        "outcome": "complete", "is_error": False, "result": result,
        "allocation": {"index_id": selected["index_ids"][0], "limit": arguments.get("limit", 16), "max_bytes": arguments.get("max_bytes", 16384), "deadline_ms": 30000}}],
        "publication_vector": {"authority": "99" * 32, "members": [{"index_id": selected["index_ids"][0], "publication": publication}]}, "ranking": ranking}, scope)


def envelope(value):
    return {"content": [{"type": "text", "text": json.dumps(value)}]}


LEGACY_NATIVE_TOOLS = {
    "airk_capabilities", "airk_changes", "airk_code_facts", "airk_context", "airk_document_facts",
    "airk_file_info", "airk_help", "airk_imports", "airk_list_files", "airk_outline", "airk_parse",
    "airk_query_scope", "airk_read_file", "airk_references", "airk_relationships", "airk_search",
    "airk_status", "airk_diagnostics", "airk_symbols",
}
LEGACY_MCP_TOOLS = {
    "capabilities", "changes", "code_facts", "read_around", "document_facts", "file_info", "help",
    "imports", "list_indexed_files", "outline_file", "parse", "query_scope", "read_indexed_range",
    "find_identifier_occurrences", "relationships", "search_passages", "index_status", "diagnostics",
    "find_definition", "projects",
}
CLI_TOOLS = {
    "capabilities", "changes", "code_facts", "covering_tests", "diagnostics", "document_facts",
    "file_info", "find_code", "find_definition", "find_identifier_occurrences", "help", "imports",
    "index_status", "list_indexed_files", "outline_file", "parse", "projects", "query_scope",
    "read_around", "read_document", "read_indexed_range", "read_work", "related_code",
    "relationships", "search_passages", "session_map", "trail_query",
}
AGENT_TOOLS = {"find_code", "related_code", "airk_help", "trail_query", "read_work", "read_document"}


def tool_catalog(names):
    return [{"name": name, "inputSchema": {"type": "object", "properties": {"full": {"type": "boolean"}}}} for name in sorted(names)]


class ContainerCheckTests(unittest.TestCase):
    def test_reviewed_setup_preserves_exact_review_membership_and_grant(self):
        native, scope = fixture()
        assert smoke.catalog_snapshot(native, scope)["memberships"][0]["value"] == scope["membership"]
        names = [next(iter(call)) if isinstance(call, dict) else call for call in native.calls]
        self.assertEqual(names.count("catalog_index_setup_apply"), 1)
        applied = [call["catalog_apply"]["request"]["operation"]["operation"] for call in native.calls
                   if isinstance(call, dict) and "catalog_apply" in call]
        self.assertEqual(applied, ["create_group", "create_grant"])
        self.assertNotIn("register", names)
        self.assertEqual(scope["selection"]["index_ids"], ["idx_" + "a" * 32])
        self.assertEqual(scope["registration"]["data_root"], "/data/indexes/project-a")

    def test_uncertain_mutation_is_never_replayed_or_rekeyed(self):
        for stage in ("catalog_index_setup_apply", "catalog_apply"):
            native = NativeCatalog(); native.fail = stage
            with self.subTest(stage=stage), self.assertRaises((AssertionError, KeyError)):
                smoke.reviewed_fixture(native, "project-a")
            self.assertEqual(sum(isinstance(call, dict) and stage in call for call in native.calls), 1)

    def test_current_open_fixture_sets_up_membership_without_a_retired_grant(self):
        native = NativeCatalog()
        scope = smoke.reviewed_fixture(native, "project-a", open_read=True)

        self.assertIs(scope["open_read"], True)
        self.assertEqual(scope["selection"]["index_ids"], [scope["membership"]["index_id"]])
        self.assertEqual(scope["selection"]["project_ids"], [scope["membership"]["project_id"]])
        snapshot = smoke.catalog_snapshot(native, scope)
        self.assertEqual(set(snapshot), {"index", "project", "memberships"})
        self.assertEqual(snapshot["memberships"][0]["value"], scope["membership"])
        self.assertFalse(any(isinstance(call, dict) and "catalog_grant_draft" in call
                             for call in native.calls))

    def test_reviewed_fixture_rejects_crossed_setup_and_missing_fence_before_next_mutation(self):
        for mutation in ("setup_root", "setup_key", "fence", "receipt_key"):
            native = NativeCatalog()
            def crossed(method):
                value = native(method)
                if isinstance(method, dict) and "catalog_index_setup_draft" in method:
                    if mutation == "setup_root": value["draft"]["request"]["registration"]["root"] = "/foreign"
                    if mutation == "setup_key": value["draft"]["request"]["key"]["nonce"] = "ff" * 16
                if isinstance(method, dict) and "catalog_apply" in method and value["receipt"]["authority_fence_required"]:
                    if mutation == "fence": del value["fenced_receipt"]
                    if mutation == "receipt_key": value["receipt"]["key"] = {"namespace":"ff"*16,"epoch":1,"nonce":"ff"*16}
                return value
            with self.subTest(mutation=mutation), self.assertRaises((AssertionError, KeyError)):
                smoke.reviewed_fixture(crossed, "project-a")
            self.assertFalse(any(isinstance(method,dict) and "catalog_grant_draft" in method for method in native.calls))

    def test_raw_delivery_scope_allocation_and_full_parity_fail_closed(self):
        _, scope = fixture()
        raw = native_body(scope, "airk_symbols", {})
        original = deepcopy(raw)
        self.assertTrue(smoke.member_result(raw, scope)["items"])
        self.assertEqual(raw, original)
        changed = deepcopy(raw); changed["members"][0]["result"]["new_complete_field"] = {"original": 42}
        with self.assertRaises(AssertionError): smoke.member_result(changed, scope)
        changed = delivered({k:v for k,v in changed.items() if k != "delivery_observation"}, scope)
        self.assertNotEqual(smoke.logical_result(changed, scope), smoke.logical_result(raw, scope))
        for mutation in ("scope", "allocation", "publication", "member"):
            changed = deepcopy(raw); del changed["delivery_observation"]
            if mutation == "scope": changed["selection"]["index_ids"] = ["idx_" + "f" * 32]
            if mutation == "allocation": changed["members"][0]["allocation"]["deadline_ms"] = 30001
            if mutation == "publication": changed["publication_vector"]["members"][0]["index_id"] = "idx_" + "f" * 32
            if mutation == "member": changed["members"][0]["is_error"] = True
            with self.subTest(mutation=mutation), self.assertRaises((AssertionError, ValueError)):
                smoke.member_result(delivered(changed, scope), scope)

    def open_http(self, *, public_success=None, find_body=None, refused_with=None):
        """Run the open HTTP check, optionally with one public route that answers, another CLI Find or refusal."""
        scope = smoke.reviewed_fixture(NativeCatalog(), "project-a", open_read=True)
        index = scope["selection"]["index_ids"][0]
        project = scope["selection"]["project_ids"][0]
        read_scope = {"source": "named", "index_ids": [index]}
        result = {"collection": "project-a", "read_scope": read_scope,
                  "publication": {"token": "airk-r1:" + "a" * 32 + ":1:" + "b" * 64}}
        discovery = {"schema": "airk.query-scope/1", "mode": "frozen_single_index",
                     "read_scope": read_scope,
                     "observed_selection": {"project_ids": [project], "index_ids": [index]}}
        find = {"schema": "airk.agent.find/2", "context": {"publications": [{"index_id": index}]},
                "result": {"op": "search", "output": {"results": [{"path": "auth.py"}]}}}
        find["context"]["publications"][0]["revision"] = "airk-r1:" + "a" * 32
        if find_body is not None:
            find = find_body(find)
        refusal = {"error": {"code": "invalid_native_arguments", "retryable": False}}
        body = {"error": {"code": "scoped_read_unavailable",
                          "message": "Open read refused: scoped_read_unavailable."}}
        closed = {**envelope(body), "structuredContent": body, "isError": True}
        if refused_with is not None:
            closed = refused_with(closed)

        def public(route, name, body):
            return envelope(body) if public_success == (route, name) else closed
        requests = []

        def exchange(method, params, timeout=60):
            if method == "initialize":
                self.assertEqual(params["protocolVersion"], "2025-11-25")
                return {"serverInfo": {"name": "airk"}}
            if method == "tools/list":
                tools = tool_catalog(AGENT_TOOLS)
                for row in tools:
                    row["annotations"] = {"readOnlyHint": True}
                return {"tools": tools}
            self.assertEqual(method, "tools/call")
            requests.append(("mcp", params["name"]))
            if params == {"name": "find_code", "arguments": {"query": "authenticate", "response_mode": "full"}}:
                return public("mcp", "find_code", find)
            self.assertEqual(params, {"name": "search_passages", "arguments": {"query": "authenticate"}})
            return {**envelope({"error": {"code": "UNKNOWN_TOOL"}}), "isError": True}

        def raw(message):
            if message == {"fixture_api": "catalog"}:
                tools = tool_catalog((CLI_TOOLS - {"projects", "read_work", "trail_query"}) | {"list_scopes"})
                for row in tools:
                    if row["name"] != "help":
                        row["inputSchema"]["properties"]["index_ids"] = {"type": "array"}
                return {"schema": "airk.local-api/1", "contract_version": 1, "tools": tools}
            self.assertEqual(message["fixture_api"], "read")
            name, arguments = message["tool"], message["arguments"]
            requests.append(("api", name))
            if name == "query_scope":
                self.assertEqual(arguments["index_set_ids"], [project])
                self.assertNotIn("index_ids", arguments)
                return public("api", name, discovery)
            self.assertEqual(arguments["index_ids"], [index])
            if name == "read_indexed_range":
                self.assertEqual(arguments["path"], "../project-b/README.md")
                return public("api", name, result)
            if name == "find_code":
                return public("api", name, find)
            self.assertIn(name, ("find_definition", "search_passages"))
            return public("api", name, result)

        def cli_tool(name, arguments):
            requests.append(("cli", smoke.clients.tool_names.public(name)))
            if name == "airk_query_scope":
                return discovery
            if name == "airk_find_code":
                return find
            if name == "airk_read_file":
                return refusal
            self.assertIn(name, ("airk_symbols", "airk_search"))
            return result

        catalog = tool_catalog(CLI_TOOLS)
        for row in catalog:
            if row["name"] not in ("help", "projects"):
                row["inputSchema"]["properties"]["project"] = {"type": "string"}
        notify = MagicMock()
        smoke.check_open_http(exchange, notify, raw, scope, cli_tool, catalog)
        notify.assert_called_once_with({"jsonrpc": "2.0", "method": "notifications/initialized"})
        return requests

    def test_open_http_reads_evidence_on_the_cli_and_is_refused_on_loopback(self):
        self.assertEqual(self.open_http(), [
            ("cli", "find_definition"), ("api", "find_definition"),
            ("cli", "search_passages"), ("api", "search_passages"),
            ("cli", "query_scope"), ("api", "query_scope"),
            ("cli", "query_scope"), ("api", "query_scope"),
            ("cli", "query_scope"), ("api", "query_scope"),
            ("cli", "read_indexed_range"), ("api", "read_indexed_range"),
            ("mcp", "find_code"), ("api", "find_code"), ("cli", "find_code"),
            ("mcp", "search_passages"),
        ])

    def test_open_http_fails_when_a_loopback_route_returns_evidence(self):
        for route in (("api", "find_definition"), ("api", "search_passages"), ("api", "query_scope"),
                      ("api", "read_indexed_range"), ("mcp", "find_code"), ("api", "find_code")):
            with self.subTest(route=route), self.assertRaises(AssertionError):
                self.open_http(public_success=route)

    def test_open_http_fails_when_a_refusal_says_anything_else(self):
        evidence = {"hits": [{"path": "auth.py"}]}
        def text(closed): return {**closed, "content": envelope(evidence)["content"]}
        def structured(closed): return {**closed, "structuredContent": evidence}
        def code(closed):
            body = {"error": {**closed["structuredContent"]["error"], "code": "scope_required"}}
            return {**envelope(body), "structuredContent": body, "isError": True}
        def context(closed):
            body = {"error": {**closed["structuredContent"]["error"], "context": {"publications": []}}}
            return {**envelope(body), "structuredContent": body, "isError": True}
        def block(closed): return {**closed, "content": closed["content"] + envelope(evidence)["content"]}
        for change in (text, structured, code, context, block):
            with self.subTest(change=change.__name__), self.assertRaises(AssertionError):
                self.open_http(refused_with=change)

    def test_open_http_fails_when_the_protected_find_is_empty_foreign_or_of_another_schema(self):
        def empty(find): find["result"]["output"]["results"] = []; return find
        def schema(find): find["schema"] = "airk.agent.find/1"; return find
        def foreign(find): find["context"]["publications"][0]["index_id"] = "idx_" + "f" * 32; return find
        for change in (empty, schema, foreign):
            with self.subTest(change=change.__name__), self.assertRaises(AssertionError):
                self.open_http(find_body=change)

    def test_current_split_smoke_names_indexes_without_enrollment_or_credential_files(self):
        self.whole_smoke(True, split=True)

    def test_current_split_smoke_reports_and_rejects_a_changed_publication_after_restart(self):
        self.whole_smoke(True, split=True, publication_moved=True)

    def test_split_image_health_refuses_wrong_manifest_binary_or_build(self):
        pair = {"version": "1.9.0", "i1_protocol": 1, "airk_sha256": "55" * 32}
        build = {"profile": "release", "rustc": "rustc test",
                 "source_sha256": "aa" * 32, "source_files": 42}
        original = {"version": "1.9.0", "protocol": 1, "executable_sha256": "55" * 32,
                    "runtime_sha256": "bb" * 32, "build": build, "build_error": None,
                    "instance": "44" * 16}
        smoke.verify_image_health(original, pair, "bb" * 32, build)
        for key, wrong in (("runtime_sha256", "cc" * 32), ("executable_sha256", "dd" * 32),
                           ("build", {**build, "source_files": 43}), ("build_error", "unverified")):
            with self.subTest(key=key), self.assertRaises(AssertionError):
                smoke.verify_image_health({**original, key: wrong}, pair, "bb" * 32, build)

    def test_container_shutdown_requires_clean_docker_exit(self):
        def docker(*args, **kwargs):
            if args == ("kill", "--signal", "SIGINT", "verified-id"):
                return subprocess.CompletedProcess(args, 0, "verified-id\n", "")
            self.assertEqual(args, ("wait", "verified-id"))
            return subprocess.CompletedProcess(args, 0, "137\n", "")
        with patch.object(smoke, "docker", side_effect=docker), self.assertRaisesRegex(AssertionError, "exited 137"):
            smoke.shutdown_container("verified-id")

    def test_current_split_smoke_reports_and_rejects_untyped_read_failure(self):
        rejected = {**envelope({"message": "untyped read refusal"}), "isError": True}
        self.whole_smoke(True, split=True, rejected=rejected)

    def test_current_split_smoke_reports_and_rejects_permanent_scoped_refusal(self):
        rejected = {**envelope({"error": {"schema": 1, "code": "scoped_read_unavailable",
                                         "retryable": False}}), "isError": True}
        self.whole_smoke(True, split=True, rejected=rejected, reject_tool="airk_query_scope")

    def test_project_readiness_polls_only_documented_pending_observations(self):
        scope = smoke.reviewed_fixture(NativeCatalog(), "project-a", open_read=True)
        waiting = {"index_state": "unknown", "publication": None, "files": None, "chunks": None,
                   "requested_scope": {"confirmed": False},
                   "index_error": {"code": "memory_budget", "stage": "setup", "retryable": True}}
        available = {"index_state": "available", "collection": "project-a",
                     "read_scope": {"source": "named", "index_ids": scope["selection"]["index_ids"]},
                     "publication": {"token": "airk-r1:" + "a" * 32 + ":1:" + "b" * 64}}
        pending = {**available, "discovery_readiness": {"state": "pending"}}
        ready = {**available, "discovery_readiness": {"state": "ready"}}
        read = MagicMock(side_effect=[waiting, pending, ready])
        with patch.object(smoke.time, "sleep") as wait:
            smoke.wait_project_ready(read, scope, smoke.time.monotonic() + 3)
            self.assertEqual(read.call_count, 3)
            self.assertEqual(wait.call_count, 2)
        for refused in (
            {**waiting, "index_error": {"code": "memory_budget", "stage": "setup", "retryable": False}},
            {**available, "discovery_readiness": {"state": "failed"}},
        ):
            read = MagicMock(return_value=refused)
            with self.subTest(refused=refused), self.assertRaises(AssertionError):
                smoke.wait_project_ready(read, scope, smoke.time.monotonic() + 3)
            read.assert_called_once()

    def test_settled_publication_checks_discovery_on_the_full_status(self):
        scope = smoke.reviewed_fixture(NativeCatalog(), "project-a", open_read=True)
        initial = {"index_state": "available", "collection": "project-a",
                   "read_scope": {"source": "named", "index_ids": scope["selection"]["index_ids"]},
                   "publication": {"token": "airk-r1:" + "a" * 32 + ":1:" + "b" * 64},
                   "discovery_readiness": {"state": "ready"}, "freshness": {"state": "unknown", "reason": "evidence_unavailable", "checked_unix_ms": 1}}
        next_publication = {"collection": "project-a", "incarnation": "a" * 32, "generation": 2,
                            "revision": "c" * 64, "token": "airk-r1:" + "a" * 32 + ":2:" + "c" * 64}
        full = MagicMock(side_effect=[
            {**initial, "discovery_readiness": {"state": "pending"}},
            {**initial, "discovery_readiness": {"state": "partial"}},
            {**initial, "publication": next_publication},
        ])
        quick = MagicMock(return_value=initial)
        deadline = smoke.time.monotonic() + 3
        with patch.object(smoke.time, "sleep") as wait:
            self.assertEqual(smoke.wait_settled_publication(quick, full, scope, deadline), next_publication)
        self.assertEqual(quick.call_count, 3)
        self.assertEqual(full.call_count, 3)
        self.assertTrue(all(call.args == (deadline,) for call in quick.call_args_list + full.call_args_list))
        self.assertEqual(wait.call_count, 2)

    def test_settled_publication_rejects_failed_discovery_after_quick_readiness(self):
        scope = smoke.reviewed_fixture(NativeCatalog(), "project-a", open_read=True)
        status = {"index_state": "available", "collection": "project-a",
                  "read_scope": {"source": "named", "index_ids": scope["selection"]["index_ids"]},
                  "publication": {"token": "airk-r1:" + "a" * 32 + ":1:" + "b" * 64},
                  "discovery_readiness": {"state": "ready"}, "freshness": {"state": "unknown", "reason": "evidence_unavailable", "checked_unix_ms": 1}}
        quick = MagicMock(return_value=status)
        full = MagicMock(return_value={**status, "discovery_readiness": {"state": "failed"}})
        with self.assertRaises(AssertionError):
            smoke.wait_settled_publication(quick, full, scope, smoke.time.monotonic() + 3)
        quick.assert_called_once()
        full.assert_called_once()
    def test_named_query_scope_arguments_select_the_set_on_http_reads(self):
        scope = smoke.reviewed_fixture(NativeCatalog(), "project-a", open_read=True)
        for tool, arguments in smoke.evidence_requests(scope):
            scoped = smoke.named_read_arguments(scope, tool, arguments)
            key = "index_set_ids" if tool == "airk_query_scope" else "index_ids"
            selected = "project_ids" if tool == "airk_query_scope" else "index_ids"
            self.assertEqual(scoped, {**arguments, key: scope["selection"][selected]})

    def test_test_time_scale_defaults_multiplies_and_rejects_invalid_values(self):
        with patch.dict("os.environ", {}, clear=True):
            self.assertEqual(smoke.test_time.scaled_wait(60), 60)
        with patch.dict("os.environ", {"AIRK_TEST_TIME_SCALE": "4"}):
            self.assertEqual(smoke.test_time.scaled_wait(60), 240)
        for value in ("", "0", "-1", "+1", " 4", "1.5", "04", "4294967296"):
            with self.subTest(value=value), patch.dict("os.environ", {"AIRK_TEST_TIME_SCALE": value}), \
                 self.assertRaises(ValueError):
                smoke.test_time.scaled_wait(60)

    def whole_smoke(self, modern, split=False, *, rejected=None, reject_tool="airk_symbols", publication_moved=False):
        native = NativeCatalog()
        running = False
        stopping = False
        volume_removed = False
        starts = 0
        identity = None
        shutdowns = []
        token = None
        job_inputs = {}
        observed_mcp = []
        selection_inputs = {}
        readiness_seen = set()
        status_reads = {}
        native_diagnostics = []
        pair = {"schema": 4, "version": "1.9.0", "os": "linux", "arch": "x86_64",
                "airk_sha256": "55" * 32, "airkctl_sha256": "77" * 32,
                "i1_protocol": 1, "i2_contract": 1, "admin_inventory_sha256": "88" * 32}
        receipt = {"schema": 4, "runtime": pair, "profile": "release", "rustc": "rustc test",
                   "source": {"sha256": "aa" * 32, "files": 42}}
        manifest = {"schema": 2, "version": "1.9.0", "os": "linux", "arch": "x86_64",
                    "files": {"airksvc": "55" * 32, "airk": "77" * 32, "notices/inventory.json": "99" * 32}}
        manifest_digest = hashlib.sha256(json.dumps(manifest).encode()).hexdigest()
        managed = {"schema": 1, "source": "/usr/lib/airk", "install": "/data/.local/lib/airk/runtime",
                   "lifecycle": "external", "executable_sha256": "55" * 32,
                   "approval": {"schema": 1, "manifest_sha256": manifest_digest, "version": "1.9.0",
                                "verification_basis": "trusted_distribution"}}

        def instance():
            return f"{starts:02x}" * 16 if split else "44" * 16

        def public(command, data):
            return json.dumps({"schema": "airk.cli/1", "ok": True, "command": command, "data": data})

        def owner_control(name, control, method, deadline):
            self.assertEqual(control, "/data/state/control")
            if method == {"tools_catalog": {"detail": {"list": {"schemas": True}}}}:
                return {"status": "tools_catalog", "document": json.dumps({"tools": tool_catalog(CLI_TOOLS)})}
            call = method["tools_call"]
            self.assertEqual((call["response_mode"], call["usage_client"]), ("full", "unknown"))
            tool, arguments, selection = call["tool"], call["arguments"], call["selection"]["open"]
            if tool == "airk_query_scope":
                self.assertEqual(selection["index_ids"], [])
                project, = selection["index_set_ids"]
                record = next(scope for scope in native.scopes.values() if scope["project"] == project)
                if "project_id" in arguments:
                    self.assertEqual(arguments["project_id"], project)
                index = record["index"]
            else:
                self.assertEqual(selection["index_set_ids"], [])
                index, = selection["index_ids"]
                record = next(scope for scope in native.scopes.values() if scope["index"] == index)
            collection = record["registration"]["collection"]
            scope_read = (starts, collection)
            if tool == "airk_status":
                readiness_seen.add(collection)
                status_reads[scope_read] = status_reads.get(scope_read, 0) + 1
            else:
                self.assertIn(collection, readiness_seen)
            if rejected is not None and tool == reject_tool and arguments.get("view") != "projects":
                return {"status": "tool_result", "result": rejected}
            seen = status_reads[scope_read]
            discovery = ("pending", "partial", "partial", "ready")[min(seen, 4) - 1]
            moved = publication_moved and starts == 2 and collection == "project-b"
            incarnation = ("a" if collection == "project-a" else "c") * 32
            generation = (3 if moved else 2) if discovery == "ready" else 1
            revision = {1: "e", 2: "b", 3: "d"}[generation] * 64
            value = {"collection":collection, "read_scope":{"source":"named", "index_ids":[index]},
                "publication":{"collection":collection, "incarnation":incarnation,
                               "generation":generation, "revision":revision,
                               "token":f"airk-r1:{incarnation}:{generation}:{revision}"}}
            if tool == "airk_query_scope":
                value.update(schema="airk.query-scope/1", mode="frozen_single_index",
                             observed_selection={"project_ids": [project], "index_ids": [index]})
            elif tool == "airk_symbols":
                value["items"] = [{"name":"authenticate"}] if collection == "project-a" else []
            elif tool == "airk_search":
                original = Path(__file__).parents[2] / "examples/workspaces" / collection / "README.md"
                value["hits"] = [{"citation":{"path":"README.md", "content_hash":hashlib.sha256(original.read_bytes()).hexdigest()},"text":"authenticate"}] if collection == "project-a" else []
            else:
                value.update(index_state="available", files=2, discovery_readiness={"state": discovery},
                             freshness={"state": "unknown", "reason": "evidence_unavailable", "checked_unix_ms": 1})
            return {"status": "tool_result", "result": envelope(value)}

        def docker(*args, check=True, timeout=60, input=None):
            nonlocal running, stopping, volume_removed, starts, token, identity
            self.assertGreater(timeout, 0); self.assertLessEqual(timeout, 60)
            output = ""
            if args[:2] == ("volume", "create"):
                token = args[args.index("--label")+1].split("=",1)[1]
            elif args[:2] == ("volume", "inspect"):
                output = json.dumps([{"Labels":{"io.airk.fixture":token}}])
            elif args[:2] == ("volume", "rm"):
                self.assertFalse(running, "Container must release the volume first"); volume_removed = True
            elif args[0] == "run":
                self.assertFalse(running); running = True; starts += 1
                identity = f"owned-{starts}"
                readiness_seen.clear()
                self.assertIn("--read-only", args); self.assertIn("none", args); self.assertIn("ALL", args)
            elif args[0] == "stop":
                self.assertFalse(split)
                self.assertEqual(args[1], identity)
                running = False
            elif args == ("kill", "--signal", "SIGINT", identity):
                self.assertTrue(split and running and not stopping)
                stopping = True
                output = identity + "\n"
            elif args[0] == "wait":
                self.assertTrue(split and stopping)
                self.assertEqual(args[1], identity)
                self.assertTrue(all(status_reads[(starts, name)] >= 4 for name in ("project-a", "project-b")))
                running = stopping = False
                shutdowns.append(identity)
                output = "0\n"
            elif args[0] == "rm":
                self.assertEqual(args[-1], identity)
                if split and rejected is None and not (publication_moved and starts == 2):
                    self.assertFalse(running, "The fixture must observe service exit before removing a healthy container")
                running = False
            elif args[:2] == ("inspect", "--format"):
                output = "true 0"
            elif args[0] == "logs":
                output = "container output"
            elif args[:5] == ("exec", "-i", identity, "airk", "service"):
                self.assertEqual(timeout, 5)
                request = json.loads(input)
                if request == "resources":
                    native_diagnostics.append("resources")
                    output = '{"status":"resources","observation":{"resident_workers":2,"waiting_projects":0}}'
                else:
                    self.assertEqual(request, {"workers": {"projects": [
                        scope["registration"]["binding"] for scope in native.scopes.values()
                    ]}})
                    native_diagnostics.append("workers")
                    output = '{"status":"workers","observations":[]}'
            elif args[0] == "inspect":
                output = json.dumps([{"Id":identity,"Config":{"Labels":{"io.airk.fixture":token},"User":"10001:10001"},
                    "HostConfig":{"NetworkMode":"none","ReadonlyRootfs":True,"CapDrop":["ALL"],"SecurityOpt":["no-new-privileges"]},
                    "Mounts":[{"Destination":"/workspaces","RW":False}]}])
            elif args[0] == "exec" and args[2] in ("mkdir", "test"):
                pass
            elif args[0] == "exec" and args[2:] == ("sha256sum", "/usr/lib/airk/airk-install.json", "/usr/lib/airk/notices/inventory.json"):
                self.assertTrue(split)
                output = (manifest_digest + "  /usr/lib/airk/airk-install.json\n"
                          + "99" * 32 + "  /usr/lib/airk/notices/inventory.json\n")
            elif args[0] == "exec" and args[2:] == ("cat", "/usr/lib/airk/airk-runtime.json"):
                output = json.dumps(pair if split else {"schema": 2 if modern else 1})
            elif args[0] == "exec" and args[2:] == ("cat", "/usr/lib/airk/airk-install.json"):
                self.assertTrue(split)
                output = json.dumps(manifest)
            elif args[0] == "exec" and args[2:] == ("cat", "/usr/lib/airk/airk-build.json"):
                self.assertTrue(split)
                output = json.dumps(receipt)
            elif args[0] == "exec" and args[2:] == ("cat", "/data/.local/lib/airk/runtime/managed-runtime.json"):
                self.assertTrue(split)
                output = json.dumps(managed)
            elif args[0] == "exec" and args[2:] == ("cat", "/data/state/control/http-1/endpoint.json"):
                self.assertTrue(split)
                output = json.dumps({"schema":1, "url":"http://127.0.0.1:57421/mcp",
                    "service_instance":instance(), "user":"10001", "executable_sha256":"55"*32,
                    "namespace":native.namespace, "state":"ready", "generation":starts,
                    "installation":"66"*32, "predecessor_digest":None})
            elif args[0] == "exec" and args[2] == "/data/install/airk-launcher":
                output = "airk 1.8.12\n"
            elif args[0] == "exec" and args[2] == "python3":
                path, expected = args[-2:]
                self.assertEqual(hashlib.sha256(json.dumps(selection_inputs[path],separators=(",",":")).encode()).hexdigest(), expected)
                del selection_inputs[path]
            elif args[0] == "exec" and args[2] in ("airk", "/usr/lib/airk/airksvc"):
                command = args[3:]
                if command[:2] == ("__airk_role", "setup-interim"):
                    self.assertTrue(split)
                    self.assertEqual(args[2], "/usr/lib/airk/airksvc")
                    command = command[2:]
                if command == ("runtime", "location"):
                    output = json.dumps({"install_dir": "/data/.local/lib/airk/runtime" if split else "/data/install",
                                         "user_paths": {"state": "/data/state"}})
                elif command[:2] == ("runtime", "http-connection"):
                    self.assertTrue(modern)
                    path = command[command.index("--selection-file")+1]
                    selection = selection_inputs[path]
                    identifier = command[command.index("--connection-id")+1]
                    self.assertEqual(command[command.index("--client")+1], "unknown")
                    self.assertEqual(selection["kind"], "combined")
                    output = json.dumps({"schema":1,"connection_id":identifier,"selection":selection,
                        "endpoint":{"service_instance":"44"*16,"user":"10001","executable_sha256":"55"*32,"namespace":native.namespace}})
                elif command == ("service", "health", "--runtime-dir", "/data/state/control"):
                    output = "{}"
                elif command in (
                    ("--service-runtime-dir", "/data/state/control", "service", "logs", "--limit", "24"),
                    ("--service-runtime-dir", "/data/state/control", "service", "status", "--json"),
                ):
                    self.assertEqual(args[1], identity)
                    self.assertEqual(timeout, 5)
                    native_diagnostics.append(command[3])
                    output = "native " + command[3]
                elif command == ("runtime", "prepare-client", "--install-dir", "/data/install"):
                    self.assertFalse(modern)
                    output = json.dumps({"launcher":"/data/install/airk-launcher","service_lifecycle_changed":False})
                elif command == ("version", "--json"):
                    self.assertTrue(split)
                    self.assertEqual(args[2], "airk")
                    output = public("version", {"schema": "airkctl-version/1", "version": "1.9.0",
                                                "i1_protocol": 1, "i2_contract": 1, "executable_sha256": "77" * 32,
                                                "installation": {"state": "not_found"}})
                elif command == ("runtime", "inspect", "--install-dir", "/data/install"):
                    self.assertFalse(split)
                    output = json.dumps({"launcher":"/data/install/airk-launcher","managed_policy":{"lifecycle":"external"},"approval":{"version":"1.8.12"}})
                elif command == ("--version",) and modern:
                    self.assertFalse(split)
                    output = Path(args[2]).name + " 1.8.12\n"
                elif split and "--service-runtime-dir" in command:
                    self.assertEqual(args[2], "airk")
                    tail = command[command.index("--service-runtime-dir")+2:]
                    if tail[:2] in (("index", "refresh"), ("search", "authenticate")):
                        self.assertEqual((tail[2], tail[4:]), ("--in", ("--json",)))
                        record = next(scope for scope in native.scopes.values() if scope["index"] == tail[3])
                        if tail[0] == "index":
                            output = public("index refresh", {"folders": [{"index_id": tail[3], "name": "fixture",
                                "job": {"id": record["registration"]["binding"]}, "request_nonce": "fixture"}]})
                        else:
                            results = [{"path": "auth.py"}] if record["registration"]["collection"] == "project-a" else []
                            output = public("search", {"members": [{"index_id": tail[3]}], "results": results})
                    elif tail == ("collections", "remove", "project-b", "--json"):
                        self.assertFalse(check)
                        return subprocess.CompletedProcess(args, 2, json.dumps({"schema": "airk.cli/1", "ok": False,
                            "command": "airk", "error": {"code": "usage", "retryable": False, "message": "Unknown."}}), "")
                    else: self.fail(tail)
                elif "--combined-session" in command:
                    selected = json.loads(command[command.index("--combined-session")+1])
                    record = next(scope for scope in native.scopes.values() if scope["index"] == selected["index_ids"][0])
                    scope = {"selection":selected,"collection":record["registration"]["collection"],"registration":record["registration"],
                             "membership":record["membership"],"source_id":record["source"]}
                    tail = command[command.index("--combined-session")+2:]
                    if tail == ("tools", "list", "--json"):
                        # The retained predecessor has a subcommand-local --json flag.
                        output = json.dumps({"tools":tool_catalog(LEGACY_NATIVE_TOOLS)})
                    elif tail[:2] == ("tools","call"):
                        arguments = json.loads(tail[tail.index("--args")+1]); output = json.dumps(envelope(native_body(scope,tail[2],arguments)))
                    elif tail == ("collections","remove","project-b"):
                        self.assertFalse(check); return subprocess.CompletedProcess(args,2,"","retired writer")
                    else: self.fail(tail)
                else: self.fail(command)
            else: self.fail(args)
            return subprocess.CompletedProcess(args,0,output,"")
        def metadata(args, **kwargs):
            self.assertEqual(args[:3],["docker","exec","-i"])
            method = json.loads(kwargs["input"])
            if args[4] == "python3":
                self.assertIn("os.O_EXCL", args[-2])
                self.assertIn("0o600", args[-2])
                self.assertNotIn(args[-1], selection_inputs)
                selection_inputs[args[-1]] = method
                return subprocess.CompletedProcess(args, 0, "", "")
            self.assertEqual(args[4:], ["airk", "service", "rpc", "--runtime-dir", "/data/state/control", "--stdin"])
            self.assertFalse(isinstance(method,dict) and "http_enroll" in method)
            if method == "health":
                self.assertTrue(modern)
                health = {"instance": instance(), "user": "10001", "executable_sha256": "55" * 32,
                          "catalog_clock": {"namespace": native.namespace}}
                if split:
                    health.update(version="1.9.0", protocol=1, runtime_sha256=manifest_digest,
                                  build_error=None, build={"profile":"release", "rustc":"rustc test",
                                                            "source_sha256":"aa"*32, "source_files":42})
                return subprocess.CompletedProcess(args, 0, json.dumps({"status": "health", "observation": health}), "")
            if isinstance(method,dict) and "job" in method:
                job = method["job"]["id"]
                inputs = job_inputs.setdefault(job,[]); inputs.append(kwargs["input"])
                # This fake is the native subprocess boundary: its canonical
                # registry-busy retry budget has already completed internally.
                self.assertEqual(method, {"job": {"id": job}})
            return subprocess.CompletedProcess(args,0,json.dumps(native(method)),"")
        def mcp(name,install,scope,cli_tool,catalog,records):
            observed_mcp.append(deepcopy(scope["selection"]))
            self.assertTrue(smoke.member_result(cli_tool("airk_symbols",{"response_mode":"full","verification":"off"}),scope))
        def http_reads(name, control, connection, scope, cli_tool, catalog, records):
            self.assertTrue(modern)
            if split:
                self.assertNotIn("selection", connection)
                self.assertEqual(connection["url"], "http://127.0.0.1:57421/mcp")
                self.assertTrue(scope["open_read"])
            else:
                self.assertEqual(connection["selection"], {"kind": "combined", "selection": scope["selection"]})
            mcp(name, control, scope, cli_tool, catalog, records)
        with tempfile.TemporaryDirectory() as folder:
            report = Path(folder)/"report.json"
            with patch.object(smoke,"docker",side_effect=docker), patch.object(smoke.subprocess,"run",side_effect=metadata), \
                 patch.object(smoke,"check_http",side_effect=http_reads) as http, patch.object(smoke,"owner_control",side_effect=owner_control), \
                  patch("sys.argv",["check-container.py","--report",str(report)]), \
                 patch.object(smoke.time, "sleep"), contextlib.redirect_stdout(io.StringIO()), \
                 contextlib.redirect_stderr(io.StringIO()) as diagnostics:
                if rejected is not None:
                    with self.assertRaisesRegex(AssertionError, "Container read failed without typed rejection") as error:
                        smoke.main()
                    self.assertIn(f"project-a/{reject_tool}: ", str(error.exception))
                    self.assertIn(json.dumps(rejected), str(error.exception))
                    http.assert_not_called()
                    self.assertEqual(native_diagnostics, ["logs", "status", "resources", "workers"])
                    for expected in ("native logs", "native status", '"resident_workers":2', '"status":"workers"'):
                        self.assertIn(expected, diagnostics.getvalue())
                elif publication_moved:
                    with self.assertRaisesRegex(AssertionError, "Published index identities changed across container restart"):
                        smoke.main()
                    self.assertEqual(http.call_count, 2)
                    self.assertEqual(native_diagnostics, ["logs", "status", "resources", "workers"])
                else:
                    smoke.main()
                    self.assertEqual(http.call_count, 4)
            result = json.loads(report.read_text())
        self.assertEqual(result["source_hashes_before"],result["source_hashes_after"])
        if rejected is not None:
            self.assertEqual(result["status"], "failed")
            self.assertEqual(sum((item.get("reply") or {}).get("result") == rejected for item in result["records"]), 1)
            self.assertEqual(starts, 1)
            self.assertTrue(volume_removed)
            self.assertFalse(running)
            return
        self.assertEqual(starts,2); self.assertTrue(volume_removed); self.assertFalse(running)
        before = result["publications_before_restart"]
        after = result["publications_after_restart"]
        if split:
            self.assertEqual({key: value["generation"] for key, value in before.items()}, {"project-a": 2, "project-b": 2})
            self.assertEqual(status_reads, {(1, "project-a"): 5, (1, "project-b"): 5, (2, "project-a"): 4, (2, "project-b"): 4})
        if publication_moved:
            self.assertEqual(result["status"], "failed")
            self.assertEqual(before["project-b"]["token"], f"airk-r1:{'c' * 32}:2:{'b' * 64}")
            self.assertEqual(after["project-b"]["token"], f"airk-r1:{'c' * 32}:3:{'d' * 64}")
            self.assertEqual(after["project-a"], before["project-a"])
            self.assertIn("Before restart " + json.dumps(before, sort_keys=True), result["failure"]["message"])
            self.assertIn("After restart " + json.dumps(after, sort_keys=True), result["failure"]["message"])
            self.assertEqual(shutdowns, ["owned-1"])
            return
        self.assertEqual(result["status"],"passed")
        self.assertEqual(after, before)
        self.assertEqual(observed_mcp[:2],observed_mcp[2:])
        self.assertEqual(sum(isinstance(m,dict) and "catalog_index_setup_apply" in m for m in native.calls),2)
        self.assertTrue(job_inputs)
        self.assertTrue(all(len(attempts)==1 for attempts in job_inputs.values()), "Python must not repeat completed native observations")
        self.assertTrue(result["records"])
        if split:
            self.assertEqual(selection_inputs, {})
            self.assertFalse(any(record.get("transport") == "native_http_setup_input" for record in result["records"]))
            self.assertEqual(result["image_identity"]["manifest_sha256"], manifest_digest)
            self.assertEqual(result["image_identity"]["cli"]["installation"], {"state": "not_found"})
            self.assertEqual(result["image_identity"]["health"]["instance"], "01" * 16)
            self.assertEqual(result["reopened_health"]["instance"], "02" * 16)
            self.assertEqual(result["reopened_health"]["runtime_sha256"], manifest_digest)
            self.assertEqual(shutdowns, ["owned-1", "owned-2"])
            self.assertEqual(result["restart_shutdown"], {"container": "owned-1", "signal": "SIGINT", "exit_code": 0})
            self.assertEqual(result["final_shutdown"], {"container": "owned-2", "signal": "SIGINT", "exit_code": 0})

    def test_startup_failure_reports_bounded_logs_and_exit_before_cleanup(self):
        token = None
        events = []
        error = subprocess.CalledProcessError(1, ["docker", "exec"])

        def docker(*args, check=True, timeout=60, input=None):
            nonlocal token
            output = ""
            if args[:2] == ("volume", "create"):
                token = args[3].split("=", 1)[1]
            elif args[:2] == ("volume", "inspect"):
                output = json.dumps([{"Labels": {"io.airk.fixture": token}}])
            elif args[0] == "exec":
                raise error
            elif args[:2] == ("inspect", "--format"):
                self.assertEqual(args[2:], ("{{.State.Running}} {{.State.ExitCode}}", "owned-id"))
                self.assertEqual(timeout, 5)
                output = "false 37\n"
            elif args[0] == "inspect":
                output = json.dumps([{"Id": "owned-id", "Config": {"Labels": {"io.airk.fixture": token}}}])
            elif args[0] == "logs":
                self.assertEqual(args[1:], ("--tail", "24", "owned-id"))
                self.assertEqual(timeout, 5)
                events.append("logs")
                return subprocess.CompletedProcess(
                    args, 0, "old line\n" + ("x" * 300 + "\n") * 25,
                    "y" * 6000 + "\n" + token + "\nAuthorization: Bearer private-value\n"
                    "::error::terminal control\nError: incorrect service image\n",
                )
            elif args[0] == "rm":
                self.assertIn("exit code 37", diagnostics.getvalue())
                events.append("remove")
            return subprocess.CompletedProcess(args, 0, output, "")

        diagnostics = io.StringIO()
        with tempfile.TemporaryDirectory() as folder:
            report = Path(folder) / "report.json"
            with patch.object(smoke, "docker", side_effect=docker), \
                 patch("sys.argv", ["check-container.py", "--report", str(report)]), \
                 contextlib.redirect_stderr(diagnostics), self.assertRaises(subprocess.CalledProcessError) as caught:
                smoke.main()
            self.assertIs(caught.exception, error)
            self.assertEqual(json.loads(report.read_text())["status"], "failed")
        self.assertEqual(events, ["logs", "remove"])
        printed = diagnostics.getvalue()
        self.assertIn("  | Error: incorrect service image\n", printed)
        self.assertIn("  | ::error::terminal control\n", printed)
        self.assertIn("[overlong line omitted]", printed)
        self.assertIn("[credential-bearing line omitted]", printed)
        self.assertNotIn("private-value", printed)
        self.assertNotIn(token, printed)
        self.assertNotIn("old line", printed)
        self.assertLessEqual(len(printed.split("Container log tail:\n", 1)[1].encode()), 4096)

    def test_failure_diagnostics_never_read_a_foreign_container(self):
        observed = json.dumps([{"Id": "foreign-id", "Config": {"Labels": {"io.airk.fixture": "foreign"}}}])
        diagnostics = io.StringIO()
        with patch.object(smoke, "docker", return_value=subprocess.CompletedProcess([], 0, observed, "")) as docker, \
             contextlib.redirect_stderr(diagnostics):
            smoke.report_container_failure("fixture-name", "fixture-token")
        docker.assert_called_once_with("inspect", "fixture-name", check=False, timeout=5)
        self.assertIn("could not verify fixture ownership", diagnostics.getvalue())
        self.assertNotIn("foreign-id", diagnostics.getvalue())

    def test_cleanup_accepts_only_missing_owned_container(self):
        name = "airk-scaffold-check-fixture"
        for error, absent in (
                (f"Error response from daemon: No such container: {name}\n", True),
                ("Error response from daemon: No such container: another\n", False),
                (f"Error response from daemon: No such container: {name}-other\n", False),
                ("Cannot connect to the Docker daemon", False),
                ("permission denied", False)):
            with self.subTest(error=error):
                result = subprocess.CompletedProcess(["docker", "rm", name], 1, "", error)
                with patch.object(smoke, "docker", return_value=result):
                    if absent:
                        smoke.remove_owned_container(name, "fixture-token")
                    else:
                        with self.assertRaises(subprocess.CalledProcessError) as caught:
                            smoke.remove_owned_container(name, "fixture-token")
                        self.assertEqual(caught.exception.stderr, error)



if __name__ == "__main__":
    unittest.main()
