# SPDX-License-Identifier: Apache-2.0
"""Binary/source-bound retrieval receipts through native HTTPS (historical stdio).

Synthetic lexical cases and a separately supplied graded corpus exercise evidence retrieval.
Judgments stay outside indexed sources. Reports retain full native inputs/results,
including refusals, fallback/readiness/partial fields, and are private evidence.
Neither path proves general relevance or exact-vs-ANN task quality.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import functools
from copy import deepcopy
import importlib.util
import json
import math
import os
from pathlib import Path
import platform
import queue
import statistics
import subprocess
import socket
import uuid
from types import SimpleNamespace
import tempfile
import threading
import time

fixture_spec = importlib.util.spec_from_file_location("airk_service_fixture", Path(__file__).with_name("check-service-clients.py"))
clients = importlib.util.module_from_spec(fixture_spec)
fixture_spec.loader.exec_module(clients)
source_spec = importlib.util.spec_from_file_location("retrieval_reviewed_source", Path(__file__).with_name("reviewed-source-fixture.py"))
reviewed_source = importlib.util.module_from_spec(source_spec)
source_spec.loader.exec_module(reviewed_source)
judgments_spec = importlib.util.spec_from_file_location("retrieval_judgments", Path(__file__).with_name("retrieval_judgments.py"))
judgments = importlib.util.module_from_spec(judgments_spec)
judgments_spec.loader.exec_module(judgments)
evidence_spec = importlib.util.spec_from_file_location("combined_evidence", Path(__file__).with_name("combined_evidence.py"))
combined_evidence = importlib.util.module_from_spec(evidence_spec)
evidence_spec.loader.exec_module(combined_evidence)


http_spec = importlib.util.spec_from_file_location("retrieval_http", Path(__file__).with_name("http_fixture.py"))
http_fixture = importlib.util.module_from_spec(http_spec)
http_spec.loader.exec_module(http_fixture)
process_spec = importlib.util.spec_from_file_location("retrieval_processes", Path(__file__).with_name("owned-runtime-processes.py"))
processes = importlib.util.module_from_spec(process_spec)
process_spec.loader.exec_module(processes)


CASES = [
    {"name": "code", "query": "revoke_session", "mode": "lexical", "expected": "code/auth.rs"},
    {"name": "prose", "query": "recovery", "mode": "lexical", "path_prefix": "docs/", "expected": "docs/recovery.md"},
    {"name": "minified", "query": "compacttoken", "mode": "lexical", "expected": "code/minified.js"},
    {"name": "long-line", "query": "tailmarker", "mode": "lexical", "expected": "long.txt", "expected_text": "tailmarker"},
    {"name": "spanish", "query": "recuperar", "mode": "lexical", "path_prefix": "es/", "expected": "es/access.txt"},
    {"name": "french", "query": "connexion", "mode": "lexical", "path_prefix": "fr/", "expected": "fr/access.txt"},
    {"name": "alias", "query": "requirement", "mode": "lexical", "path_prefix": "@specs/", "expected": "@specs/limits.md"},
    {"name": "sparse-scope", "query": "needle", "mode": "lexical", "path_prefix": "wanted/", "expected": "wanted/only.txt"},
]


def digest(path):
    value = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            value.update(chunk)
    return value.hexdigest()


def source_identity():
    repository = Path(__file__).resolve().parents[1]
    command = ["git", "-c", f"safe.directory={repository.as_posix()}", "-C", str(repository)]
    commit = subprocess.check_output(command + ["rev-parse", "HEAD"], text=True).strip()
    names = subprocess.check_output(command + ["ls-files", "-co", "--exclude-standard", "-z"]).decode().split("\0")
    source = hashlib.sha256()
    for name in sorted(set(names)):
        if not name or name.startswith(("temp/", "artifacts/", "target/", ".airk/")):
            continue
        path = repository / name
        if path.is_file() and not path.is_symlink():
            source.update(name.encode() + b"\0" + bytes.fromhex(digest(path)))
    dirty = bool(subprocess.check_output(command + ["status", "--porcelain", "--untracked-files=normal"]))
    return {"commit": commit, "dirty": dirty, "public_tree_sha256": source.hexdigest()}



BUDGET_FIXTURE = Path(__file__).resolve().parents[1] / "fixtures/split/i2/transport_budget.json"


@functools.cache
def native_read_budget():
    """Rust owns the current deadline; refuse missing/malformed emitted inputs."""
    raw = BUDGET_FIXTURE.read_bytes()
    if len(raw) > 1 << 20:
        raise ValueError("native read budget fixture exceeds bound")
    value = json.loads(raw)
    operation, transport = value.get("operation_deadline_ms"), value.get("max_invoke_deadline_ms")
    if (value.get("schema") != "airk.i2-transport-budget/1" or value.get("protocol") != 2
            or type(operation) is not int or operation <= 0
            or type(transport) is not int or transport < operation):
        raise ValueError("invalid native read budget fixture")
    return {"fixture": "fixtures/split/i2/transport_budget.json", "sha256": hashlib.sha256(raw).hexdigest(),
            "operation_deadline_ms": operation, "transport_deadline_ms": transport}


def read_seconds():
    return native_read_budget()["operation_deadline_ms"] / 1000


def location_key(path):
    value = str(path).replace("\\", "/")
    if value.startswith("//?/UNC/"):
        value = "//" + value[8:]
    elif value.startswith("//?/"):
        value = value[4:]
    return os.path.normcase(os.path.normpath(value))


def freeze_source_oracle(service, name, roots):
    """Freeze native index/root/project identities before observing rankings."""
    if not service.catalog_authority:
        return None
    selected = deepcopy(service.scopes[name])
    index = selected["index_id"]
    if service.single_image:
        clock = service.rpc("health")["observation"]["catalog_clock"]
        namespace, revision = clock["namespace"], clock["revision"]
    else:
        descriptor = service.rpc({"catalog_host_context": {
            "key": selected["context_key"], "expected_catalog_revision": None}})["descriptor"]
        namespace, revision = descriptor["namespace"], descriptor["catalog_revision"]
        assert namespace == selected["namespace"], "source oracle namespace differs"
    response = service.rpc({"catalog_page": {"request": {"kind": "sources", "index_id": index,
        "project_id": None, "after": None, "expected_catalog_revision": revision,
        "limit": 32, "max_bytes": 48000}}})
    page = response["page"]
    assert (page["namespace"] == namespace and page["revision"] == revision
            and page["continuation"] is None), "source oracle catalog page incomplete or changed"
    # Current HTTPS is an explicit open IndexSet: Core resolve_open carries
    # no Project membership. Its management grant must not be borrowed here.
    projects = [] if service.single_image else selected["project_ids"]
    assert len(projects) == len(set(projects)), "source oracle Project selection differs"
    if not service.single_image:
        assert projects, "historical scoped fixture requires its native Projects"
    expected = {location_key(root.resolve(strict=True)): (root, prefix) for root, prefix in roots}
    assert len(expected) == len(roots), "duplicate fixture source root"
    sources, virtual, seen = {}, {}, set()
    for item in page["items"]:
        row = item["value"]
        assert item["kind"] == "source" and row["index_id"] == selected["index_id"] and row["enabled"] is True
        root_key = location_key(row["canonical_path"])
        assert root_key in expected and root_key not in seen, "source oracle root is foreign or duplicated"
        seen.add(root_key)
        root, prefix = expected[root_key]
        for file in sorted(root.rglob("*")):
            assert not file.is_symlink(), "source oracle refuses redirected input"
            if not file.is_file():
                continue
            relative = file.relative_to(root).as_posix()
            key = (selected["index_id"], row["id"], relative)
            spelling = prefix + relative
            assert spelling not in virtual, "ambiguous fixture source spelling"
            virtual[spelling] = key
            sources[key] = {"sha256": digest(file), "project_ids": sorted(projects), "virtual_path": spelling}
    assert seen == set(expected) and sources, "source oracle omitted a fixture root"
    return {"sources": sources, "virtual": virtual, "native_catalog": deepcopy(response), "selection": selected,
            "request_scope": ({"index_ids": [selected["index_id"]]} if service.single_image else
                              {"project_ids": projects, "index_ids": [selected["index_id"]]})}


def oracle_receipt(oracle):
    if oracle is None:
        return None
    return {"selection": oracle["selection"], "request_scope": oracle["request_scope"], "native_catalog": oracle["native_catalog"],
            "sources": [{"index_id": key[0], "source_root_id": key[1], "source_relative_path": key[2], **source}
                        for key, source in sorted(oracle["sources"].items())]}


def oracle_for_case(session, case):
    oracle = getattr(session, "source_oracle", None)
    if oracle is None:
        raise AssertionError("combined ranking requires a pre-query native source oracle")
    prefix = case.get("path_prefix", "")
    sources = {key: value for key, value in oracle["sources"].items() if value["virtual_path"].startswith(prefix)}
    grades = {oracle["virtual"][name]: grade for name, grade in case.get("grades", {}).items()}
    return oracle, sources, grades


def ranked_hit(value, rank):
    pointer = rank["result_pointer"]
    if not isinstance(pointer, str) or not pointer.startswith("/members/"):
        raise ValueError("combined ranking locator differs")
    record = value
    for token in pointer[1:].split("/"):
        token = token.replace("~1", "/").replace("~0", "~")
        record = record[int(token)] if isinstance(record, list) else record[token]
    return record


def judge_combined(value, sources, grades, *, expected_members=None):
    """Score an explicit index/root/path oracle without collapsing origins.

    `sources` maps (index_id, source_root_id, source_relative_path) to an exact
    source hash and its expected selected Project attribution. `grades` uses the
    same qualified keys. Callers freeze these judgments before candidate output.
    No canonical root is inferred from a virtual citation spelling.
    """
    if (value.get("schema") != "airk.combined-read/1" or not set(grades) <= set(sources)
            or any(type(grade) is not int or not 0 <= grade <= 3 for grade in grades.values())):
        raise AssertionError("qualified relevance oracle required")
    ranked = []
    members = value.get("members", [])
    member_ids = [member.get("index_id") for member in members]
    if len(member_ids) != len(set(member_ids)) or any(identity is None for identity in member_ids):
        raise AssertionError("qualified relevance member identity differs")
    vector = value.get("publication_vector", {}).get("members", [])
    if [member.get("index_id") for member in vector] != member_ids:
        raise AssertionError("qualified relevance publication vector differs")
    publications = {member["index_id"]: member.get("publication") if member.get("state", "published") == "published" else None
                    for member in vector}
    selected_members = {key[0] for key in sources} if expected_members is None else set(expected_members)
    if set(member_ids) != selected_members:
        raise AssertionError("qualified relevance selected member set differs")
    try:
        for index in member_ids:
            logical = combined_evidence.member_result(value, index)
            member = next(member for member in members if member["index_id"] == index)
            if member["result"].get("isError") or publications[index] is None or logical.get("error"):
                raise ValueError("native member unavailable")
    except (KeyError, TypeError, ValueError) as error:
        raise AssertionError("qualified relevance native metadata differs") from error
    for rank in value.get("ranking", []):
        try:
            origin = combined_evidence.ranked_origin(value, rank)
        except (KeyError, TypeError, ValueError) as error:
            raise AssertionError("qualified relevance citation source or scope differs") from error
        key = (origin.get("index_id"), origin.get("source_root_id"), origin.get("source_relative_path"))
        if (key not in sources or rank.get("index_id") != key[0] or key[0] not in member_ids
                or publications[key[0]] is None or origin.get("publication") != publications[key[0]]):
            raise AssertionError("qualified relevance citation source or scope differs")
        pointer = rank.get("result_pointer", "")
        if not isinstance(pointer, str) or not pointer.startswith("/members/"):
            raise AssertionError("qualified relevance citation locator differs")
        record = value
        try:
            parts = pointer[1:].split("/")
            if member_ids[int(parts[1])] != key[0]:
                raise AssertionError("qualified relevance citation member differs")
            for token in parts:
                token = token.replace("~1", "/").replace("~0", "~")
                record = record[int(token)] if isinstance(record, list) else record[token]
            source = sources[key]
            if (record["citation"]["content_hash"] != source["sha256"]
                    or origin.get("project_ids") != sorted(source["project_ids"])):
                raise AssertionError("qualified relevance citation source or scope differs")
        except (KeyError, TypeError, ValueError, IndexError) as error:
            raise AssertionError("qualified relevance citation locator differs") from error
        ranked.append(key)
    return {"ranking_units": "returned chunks; distinct index/root/path origins; repeated same-origin chunks consume rank",
            "partial": value.get("partial", False), "truncated": value.get("truncated", False),
            **judgments.score(ranked, grades)}


class Session:
    def __init__(self, command):
        environment = dict(os.environ)
        environment["AIRK_MCP_RESPONSE_MODE"] = "full"
        self.process = subprocess.Popen(command + ["mcp"], stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=environment)
        self.messages = queue.Queue(maxsize=64)
        self.sequence = 0
        self.publication = None
        def read():
            try:
                while True:
                    line = self.process.stdout.readline(1_048_577)
                    if not line or len(line) > 1_048_576:
                        raise RuntimeError("MCP closed or exceeded response bound")
                    self.messages.put(json.loads(line), timeout=1)
            except (OSError, ValueError, RuntimeError, queue.Full) as error:
                try:
                    self.messages.put(error, timeout=1)
                except queue.Full:
                    pass
        self.reader = threading.Thread(target=read, daemon=True)
        self.reader.start()
        try:
            self.request("initialize", {"protocolVersion": "2025-11-25", "capabilities": {},
                                       "clientInfo": {"name": "airk-qualification", "version": "1"}})
            self.send({"jsonrpc": "2.0", "method": "notifications/initialized"})
        except BaseException:
            self.close()
            raise

    def send(self, value):
        self.process.stdin.write(json.dumps(value).encode() + b"\n")
        self.process.stdin.flush()

    def request(self, method, arguments, deadline=None):
        deadline = min(deadline if deadline is not None else float("inf"), time.monotonic() + read_seconds())
        clients.remaining(deadline, read_seconds())
        self.sequence += 1
        self.send({"jsonrpc": "2.0", "id": self.sequence, "method": method, "params": arguments})
        while True:
            try:
                message = self.messages.get(timeout=clients.remaining(deadline, read_seconds()))
            except queue.Empty as error:
                raise TimeoutError("MCP qualification deadline") from error
            if isinstance(message, BaseException):
                raise RuntimeError("MCP response reader failed") from message
            if not isinstance(message, dict):
                raise RuntimeError("MCP response is not an object")
            if message.get("id") == self.sequence:
                if "error" in message:
                    raise RuntimeError(str(message["error"]))
                return message["result"]
            if time.monotonic() > deadline:
                raise TimeoutError("MCP qualification deadline")

    def query(self, case, limit):
        arguments = {key: case[key] for key in ("query", "mode", "path_prefix", "project_ids", "index_ids", "member_availability") if key in case}
        arguments.update(limit=limit, max_bytes=65536, response_mode="full")
        start = time.perf_counter_ns()
        retry_deadline = time.monotonic() + read_seconds()
        params = {"name": "airk_search", "arguments": arguments}
        self.last_attempt = {"request": deepcopy(params), "budget": deepcopy(native_read_budget()), "responses": []}
        def observe(until):
            response = self.request("tools/call", params, until)
            self.last_attempt["responses"].append(deepcopy(response))
            return response
        result, attempt = clients.read_envelope(observe, retry_deadline, 601)
        elapsed = (time.perf_counter_ns() - start) / 1_000_000
        if result.get("isError"):
            raise RuntimeError(str(result["content"]))
        value = json.loads(result["content"][0]["text"])
        self.last_attempt["native_result"] = deepcopy(value)
        if "structuredContent" in result and result["structuredContent"] != value:
            raise AssertionError("native text and structured results differ")
        if value.get("schema") == "airk.combined-read/1":
            vector = value["publication_vector"]
            selected = (json.dumps(vector["authority"], sort_keys=True), tuple(member["index_id"] for member in vector["members"]))
            identity = json.dumps({"authority": vector["authority"], "members": vector["members"]}, sort_keys=True)
            observations = getattr(self, "combined_publications", {})
            if selected in observations and observations[selected] != identity:
                raise AssertionError("fixed fixture member publication changed during session")
            self.combined_publications = {**observations, selected: identity}
            # Existing single-index controls compare the exact native token.
            # Complete member/vector identity remains in last_attempt/results.
            members = vector["members"]
            self.publication = (members[0]["publication"]["token"] if len(members) == 1
                                and isinstance(members[0].get("publication"), dict)
                                and "token" in members[0]["publication"] else identity)
            return value, elapsed, attempt
        publication = value["publication"]["token"]
        if self.publication is not None and publication != self.publication:
            raise AssertionError("fixed fixture publication changed during session")
        self.publication = publication
        return value, elapsed, attempt

    def search(self, case):
        value, elapsed, attempt = self.query(case, 5)
        publication = self.publication
        if value.get("schema") == "airk.combined-read/1":
            oracle, sources, _ = oracle_for_case(self, case)
            judge_combined(value, sources, {}, expected_members={key[0] for key in oracle["sources"]})
            expected = oracle["virtual"][case["expected"]]
            rank = None
            for offset, row in enumerate(value["ranking"]):
                origin = combined_evidence.ranked_origin(value, row)
                key = (origin["index_id"], origin["source_root_id"], origin["source_relative_path"])
                if key == expected and case.get("expected_text", "") in ranked_hit(value, row)["text"]:
                    rank = offset + 1
                    break
            if rank is None:
                raise AssertionError("fixed qualified retrieval judgment failed")
            assert sources[expected]["sha256"] == case["source_sha256"], "fixture source hash differs"
            return {"case": case["name"], "latency_ms": elapsed, "admission_retries": attempt,
                    "recall_at_5": 1, "reciprocal_rank_at_5": 1 / rank, "publication": publication,
                    "input": deepcopy(case), "native_result": deepcopy(value), "native_attempt": deepcopy(self.last_attempt)}
        if "result" in value:
            hits = value["result"]["output"]["results"]
            ranked = next(((offset, hit) for offset, hit in enumerate(hits, 1)
                           if hit["path"] == case["expected"] and self.has_expected_text(hit, case)), None)
            assert ranked is not None, f"fixed retrieval judgment failed: {case['name']}; returned {[hit['path'] for hit in hits]}"
            rank, hit = ranked
            assert hit["content_hash"] == case["source_sha256"], f"fixture citation hash differs: {case['name']}"
            return {"case": case["name"], "latency_ms": elapsed, "admission_retries": attempt, "recall_at_5": 1,
                    "reciprocal_rank_at_5": 1 / rank, "publication": publication,
                    "input": deepcopy(case), "native_result": deepcopy(value), "native_attempt": deepcopy(self.last_attempt)}
        paths = [hit["citation"]["path"] for hit in value["hits"]]
        rank = next((index + 1 for index, hit in enumerate(value["hits"])
                     if hit["citation"]["path"] == case["expected"]
                     and case.get("expected_text", "") in hit["text"]), None)
        if rank is None:
            raise AssertionError(f"fixed retrieval judgment failed: {case['name']}; returned {paths}")
        if value["hits"][rank - 1]["citation"]["content_hash"] != case["source_sha256"]:
            raise AssertionError(f"fixture citation hash differs: {case['name']}")
        return {"case": case["name"], "latency_ms": elapsed, "admission_retries": attempt, "recall_at_5": 1,
                "reciprocal_rank_at_5": 1 / rank, "publication": publication,
                "input": deepcopy(case), "native_result": deepcopy(value), "native_attempt": deepcopy(self.last_attempt)}

    def judged_search(self, case, source_hashes):
        value, elapsed, attempt = self.query(case, 10)
        if value.get("schema") == "airk.combined-read/1":
            oracle, sources, grades = oracle_for_case(self, case)
            return {"status": "ok", "latency_ms": elapsed, "admission_retries": attempt,
                    "response_json_bytes": len(json.dumps(value, separators=(",", ":"), ensure_ascii=False).encode()),
                    "native_result": deepcopy(value), **judge_combined(value, sources, grades,
                        expected_members={key[0] for key in oracle["sources"]})}
        if "result" in value:
            hits = value["result"]["output"]["results"]
            paths = [hit["path"] for hit in hits]
            for hit in hits:
                path = hit["path"]
                assert path.startswith(case.get("path_prefix", "")) and source_hashes.get(path) == hit["content_hash"], hit
            return {"status": "ok", "latency_ms": elapsed, "admission_retries": attempt,
                    "response_json_bytes": len(json.dumps(value, separators=(",", ":"), ensure_ascii=False).encode()),
                    "truncated": bool(value.get("continuation")), "partial": bool(value["status"].get("gaps")),
                    "native_result": deepcopy(value), **judgments.score(paths, case["grades"])}
        paths = []
        for hit in value["hits"]:
            citation = hit["citation"]
            path = citation["path"]
            if (path not in source_hashes or not path.startswith(case.get("path_prefix", ""))
                    or citation["content_hash"] != source_hashes[path]):
                raise AssertionError("relevance citation source or scope differs")
            paths.append(path)
        return {"status": "ok", "latency_ms": elapsed, "admission_retries": attempt,
                "response_json_bytes": len(json.dumps(value, separators=(",", ":"), ensure_ascii=False).encode()),
                "truncated": value.get("truncated", False), "partial": value.get("partial", False),
                "native_result": deepcopy(value), **judgments.score(paths, case["grades"])}

    def judged_combined_search(self, case, sources, grades):
        value, elapsed, attempt = self.query(case, 10)
        return {"status": "ok", "latency_ms": elapsed, "admission_retries": attempt,
                "response_json_bytes": len(json.dumps(value, separators=(",", ":"), ensure_ascii=False).encode()),
                "native_result": deepcopy(value), **judge_combined(value, sources, grades)}

    def compact_plan_probe(self, probe):
        """Retain the known compact/rich workflow comparison independently of rankings."""
        catalog = self.request("tools/list", {})
        parse = next(tool for tool in catalog["tools"] if tool["name"] in ("airk_parse", "parse"))
        probes = []
        for compact in (True, False):
            arguments = {"schema": "airk.parse.request/1", "mode": "execute", "response_mode": "full",
                         "plan": {"steps": [
                             {"id": "find", "tool": "symbols", "args": {
                                 "name": probe["name"], "path": probe["path"],
                                 "compact": compact, "limit": 5, "max_bytes": 8192}},
                             {"id": "structure", "tool": "file_info", "args": {}, "bind": [
                                 {"arg": "path", "from": "find", "select": "unique_definition_path"}]}]}}
            envelope, _ = clients.read_envelope(
                lambda until: self.request("tools/call", {"name": parse["name"], "arguments": arguments}, until),
                time.monotonic() + 15, 601)
            if envelope.get("isError"):
                probes.append({"compact": compact, "status": "error"})
                continue
            value = json.loads(envelope["content"][0]["text"])
            probes.append({"compact": compact, "status": value.get("status"),
                           "calls": value.get("calls"), "evidence_count": len(value.get("evidence", [])),
                           "steps": [{"id": step.get("id"), "status": step.get("status")}
                                     for step in value.get("steps", [])]})
        return {"plan_input_schema": parse["inputSchema"].get("properties", {}).get("plan"),
                "workflows": probes}

    def counters(self, metrics_module, binary):
        return metrics_module.process_metrics(self.process, binary)

    def close(self):
        try:
            if not self.process.stdin.closed:
                self.process.stdin.close()
            if self.process.wait(timeout=15) != 0:
                raise RuntimeError("MCP exited unsuccessfully during qualification shutdown")
        except (OSError, subprocess.TimeoutExpired) as error:
            self.process.kill()
            self.process.wait(timeout=15)
            raise RuntimeError("MCP did not shut down cleanly; child was terminated") from error
        finally:
            self.process.stdout.close()
            self.reader.join(timeout=2)



class HttpSession(Session):
    """Measure the public agent's configured folder over the loopback endpoint."""
    def __init__(self, service, name):
        self.service, self.sequence, self.publication = service, 0, None
        self.closed = False
        endpoint = service.http_endpoint()
        health = service.rpc("health")["observation"]
        http_fixture.validate_native_identity(endpoint, health)
        assert health["instance"] == service.managed_health["instance"], "Retrieval service owner changed"
        self.index_id = service.scopes[name]["index_id"]
        self.network = http_fixture.McpClient(endpoint, service.control, configured=self.index_id)
        try:
            self.request("initialize", {"protocolVersion": "2025-11-25", "capabilities": {},
                                       "clientInfo": {"name": "airk-qualification", "version": "1"}})
            self.network.send({"jsonrpc": "2.0", "method": "notifications/initialized"})
            assert self.network.session is not None, "Native retrieval MCP session missing"
        except BaseException:
            self.close()
            raise

    def request(self, method, arguments, deadline=None):
        deadline = min(deadline if deadline is not None else float("inf"), time.monotonic() + read_seconds())
        timeout = clients.remaining(deadline, read_seconds())
        assert not self.closed, "Retrieval HTTP session is closed"
        self.network.connection.timeout = timeout
        if self.network.connection.sock is not None:
            self.network.connection.sock.settimeout(timeout)
        expired = threading.Event()
        def interrupt():
            expired.set()
            sock = self.network.connection.sock
            if sock is not None:
                try:
                    sock.shutdown(socket.SHUT_RDWR)
                except OSError:
                    pass
        timer = threading.Timer(timeout, interrupt)
        timer.daemon = True
        timer.start()
        try:
            self.sequence += 1
            self.network.send({"jsonrpc": "2.0", "id": self.sequence, "method": method, "params": arguments})
            reply = self.network.receive(self.sequence)
            if expired.is_set() or time.monotonic() >= deadline:
                raise TimeoutError("Retrieval HTTP original deadline expired")
            assert reply.get("id") == self.sequence and "error" not in reply, "Native retrieval RPC refused"
            return reply["result"]
        finally:
            timer.cancel()
            timer.join()

    def query(self, case, limit):
        assert case.get("mode", "lexical") == "lexical", case
        assert all(key not in case for key in ("project_ids", "index_ids", "member_availability")), case
        arguments = {"query": case["query"], "limit": limit, "max_bytes": 65536}
        if case.get("path_prefix"):
            arguments["path"] = [case["path_prefix"].rstrip("/")]
        params = {"name": "search", "arguments": arguments}
        self.last_attempt = {"request": deepcopy(params), "configured_index": self.index_id,
                             "budget": deepcopy(native_read_budget()), "responses": []}
        def observe(until):
            response = self.request("tools/call", params, until)
            self.last_attempt["responses"].append(deepcopy(response))
            return response
        started = time.perf_counter_ns()
        self.read_deadline = time.monotonic() + read_seconds()
        reply, attempts = clients.read_envelope(observe, self.read_deadline, 601)
        elapsed = (time.perf_counter_ns() - started) / 1_000_000
        value = http_fixture.agent_reply(reply)
        clients.assert_agent_evidence(value, self.index_id)
        assert value["result"]["op"] == "search", value
        member, = value["status"]["members"]
        publication = member["revision"]
        if self.publication is not None:
            assert self.publication == publication, "fixed fixture publication changed during session"
        self.publication = publication
        self.last_attempt["native_result"] = deepcopy(value)
        if self.source_oracle is not None:
            for row in value["result"]["output"]["results"]:
                source = self.source_oracle["virtual"].get(row["path"])
                assert source and (row["at"]["index_id"], row["at"]["source_root_id"], row["at"]["path"]) == source, row
                assert row["content_hash"] == self.source_oracle["sources"][source]["sha256"]
                assert row["revision"] == publication, row
        return value, elapsed, attempts

    def has_expected_text(self, hit, case):
        expected = case.get("expected_text", "")
        if expected in hit.get("text", ""):
            return True
        # A search excerpt is bounded independently of the original line.
        # Keep the same path, rank, content hash and text witness by opening
        # the exact citation through the same configured agent session.
        params = {"name": "read_source", "arguments": {"ref": hit["ref"], "max_bytes": 65536}}
        witness = {"request": deepcopy(params), "responses": []}
        self.last_attempt.setdefault("cited_reads", []).append(witness)

        def observe(until):
            response = self.request("tools/call", params, until)
            witness["responses"].append(deepcopy(response))
            return response

        reply, _ = clients.read_envelope(observe, self.read_deadline, 601)
        value = http_fixture.agent_reply(reply)
        witness["native_result"] = deepcopy(value)
        clients.assert_agent_evidence(value, self.index_id)
        member, = value["status"]["members"]
        assert member["revision"] == self.publication, value
        assert value["result"]["op"] == "read", value
        read = value["result"]["output"]
        assert (read["path"], read["at"], read["citation"]) == (hit["path"], hit["at"], hit["citation"]), read
        assert read["truncated"] is False, read
        return expected in read["text"]

    def compact_plan_probe(self, probe):
        """The current service has a bounded evidence call in place of plan execution."""
        compact, rich = [], []
        for detail, observations in ((False, compact), (True, rich)):
            request = {"query": probe["name"], "path": [probe["path"]], "kind": "definition", "detail": detail}
            reply, _ = clients.read_envelope(
                lambda until: self.request("tools/call", {"name": "search", "arguments": request}, until),
                time.monotonic() + 15, 601)
            value = http_fixture.agent_reply(reply)
            clients.assert_agent_evidence(value, self.index_id)
            observations.append({"request": request, "reply": value})
        return {"operation": "search", "concise": compact[0], "detailed": rich[0]}

    def counters(self, metrics_module, binary):
        health = self.service.rpc("health")["observation"]
        assert health["instance"] == self.service.managed_health["instance"]
        assert health["executable_sha256"] == digest(binary) == digest(self.service.binary)
        binary = self.service.binary.resolve(strict=True)
        resources = self.service.rpc("resources")
        if platform.system() not in ("Windows", "Linux"):
            return {"counter_basis": "OS counters unavailable in this harness; native service resource observation retained", "native_resources": resources, "scope": "shared native service, no MCP child process"}
        backend = processes._backend()
        owner = backend.open(health["process_id"])
        try:
            before = owner.observation()
            assert not owner.gone() and before["user"] == backend.user and not before.get("image_deleted")
            assert processes._key(before["path"]) == processes._key(binary)
            handle = SimpleNamespace(pid=owner.pid, _handle=getattr(owner, "handle", None))
            result = metrics_module.process_metrics(handle, binary)
            assert not owner.gone() and owner.observation() == before, "Measured service process identity changed"
            return {**result, "native_resources": resources, "scope": "shared native service, no MCP child process", "identity": before}
        finally:
            owner.close()

    def close(self):
        if not self.closed:
            self.closed = True
            self.network.close()


def open_session(service, name):
    if service.single_image:
        return HttpSession(service, name)
    return Session([str(service.binary), *service.arguments(name)])


def stats(records):
    values = sorted(record["latency_ms"] for record in records)
    return {"samples": len(values), "p50_ms": statistics.median(values),
            "p95_ms": values[math.ceil(len(values) * 0.95) - 1],
            "recall_at_5": statistics.mean(record["recall_at_5"] for record in records),
            "mrr_at_5": statistics.mean(record["reciprocal_rank_at_5"] for record in records)}


def require_source_change_contract(service):
    if service.catalog_authority and not service.single_image:
        raise ValueError("Historical catalog source-root review protocol is unsupported by this fixture")


def add_fixture_root(service, name, alias, root):
    require_source_change_contract(service)
    change = {"operation": "add_root", "alias": alias, "path": str(root)}
    if service.catalog_authority:
        # A reviewed Index requires native source admission and a newly reviewed
        # grant over the resulting source roster; never widen the prior grant.
        return reviewed_source.SourceReview(service, name).source_change(change)
    return service.configure(name, change)


def static_measurement(count, trials):
    """Freeze every original query slot even if setup or an early check refuses."""
    records = []
    for sample in ("native_first", "native_second"):
        records.append({"stage": sample + "/cold", "trial": 0, "case": CASES[0]["name"],
                        "input": deepcopy(CASES[0]), "status": "not_run"})
        records.extend({"stage": sample + "/warm", "trial": trial, "case": case["name"],
                        "input": deepcopy(case), "status": "not_run"}
                       for trial in range(trials) for case in CASES)
    records.extend({"stage": "parallel", "trial": trial, "case": CASES[-1]["name"],
                    "input": deepcopy(CASES[-1]), "status": "not_run"} for trial in range(8))
    return {"distractors": count, "scheduled_attempts": len(records), "attempts": records, "complete": False}


def capture_static_search(session, case, record):
    session.last_attempt = None
    record["input"] = deepcopy(case)
    try:
        result = session.search(case)
        record.update(result, status="ok")
        return result
    except (AssertionError, RuntimeError, TimeoutError, OSError, ValueError, KeyError, TypeError) as error:
        record.update(status="error", failure_class=type(error).__name__)
        raise
    finally:
        if session.last_attempt is not None:
            record["native_attempt"] = deepcopy(session.last_attempt)


def fixture(binary, base, count, trials, metrics_module, detail="balanced", cli=None, measurement=None):
    measurement = static_measurement(count, trials) if measurement is None else measurement
    slots = {(row["stage"], row["trial"], row["case"]): row for row in measurement["attempts"]}
    def capture(session, case, stage, trial=0):
        return capture_static_search(session, case, slots[(stage, trial, case["name"])])
    # owner/state is reserved for native-created, owner-private service state.
    root, state, alias = (base / name for name in ("root", "index-data", "alias"))
    root.mkdir(parents=True)
    alias.mkdir()
    sources = {
        "code/auth.rs": "fn revoke_session() {} // authenticate\n",
        "docs/recovery.md": "# Account access\nUse a recovery link after forgetting a password.\n",
        "code/minified.js": "const compacttoken=()=>{return 'authenticate'};" * 250,
        "long.txt": "banana " * 1500 + "tailmarker authenticate",
        "es/access.txt": "Puede recuperar su cuenta con una clave temporal.\n",
        "fr/access.txt": "La connexion utilise un code temporaire.\n",
        "wanted/only.txt": "needle banana\n",
    }
    for name, text in sources.items():
        path = root / name
        path.parent.mkdir(exist_ok=True)
        path.write_text(text, encoding="utf-8")
    (alias / "limits.md").write_text("The requirement sets a timeout of 30 seconds.\n", encoding="utf-8")
    (root / "distractors").mkdir()
    for index in range(count):
        word = f"word{index}"
        (root / "distractors" / f"{index:05d}.txt").write_text(word + "\n", encoding="utf-8")
    state.mkdir()
    service = clients.Fixture(binary.parent, base, cli=cli)
    try:
        require_source_change_contract(service)
    except BaseException:
        service.log.close()
        raise
    assert service.binary == binary
    with service:
        service.register("qualification", root, state)
        if service.named_index_scope:
            # Folder setup starts its initial publication. Settle that work
            # before reviewing the source roster that the next index will use.
            service.job("qualification", "index")
        add_fixture_root(service, "qualification", "specs", alias)
        service.configure("qualification", {"operation": "detail", "level": detail})
        service.job("qualification", "index")
        service.make_available_to_agents("qualification")
        status = service.published_status("qualification")
        assert status["files"] == count + len(sources) + 1, status
        cases = [dict(case, source_sha256=digest(
            alias / case["expected"].removeprefix("@specs/")
            if case["expected"].startswith("@specs/") else root / case["expected"])) for case in CASES]
        oracle = freeze_source_oracle(service, "qualification", [(root, ""), (alias, "@specs/")])
        measurement.update(source_oracle=oracle_receipt(oracle), discovery_status=deepcopy(status))
        modes = {}
        publications = set()
        for sample in ("native_first", "native_second"):
            session = open_session(service, "qualification")
            session.source_oracle = oracle
            try:
                cold = [capture(session, cases[0], sample + "/cold")]
                warm = [capture(session, case, sample + "/warm", trial) for trial in range(trials) for case in cases]
                publications.add(session.publication)
                resources = session.counters(metrics_module, binary)
            finally:
                session.close()
            modes[sample] = {"cold": stats(cold), "warm": stats(warm),
                "process_counters": resources, "judgments": warm[:len(CASES)], "attempts": warm, "cold_attempts": cold}
        def concurrent(ordinal):
            session = open_session(service, "qualification")
            session.source_oracle = oracle
            try:
                return capture(session, cases[-1], "parallel", ordinal)
            finally:
                session.close()
        with ThreadPoolExecutor(max_workers=4) as pool:
            parallel = list(pool.map(concurrent, range(8)))
        publications.update(record["publication"] for record in parallel)
        if len(publications) != 1:
            raise AssertionError("native measurement sessions observed different fixture publications")
        modes["four_https_clients" if service.single_image else "four_processes"] = {**stats(parallel), "attempts": parallel}
        measurement.update(publication=publications.pop(),
                source_hashes={case["expected"]: case["source_sha256"] for case in cases},
                modes=modes,
                complete=all(row["status"] == "ok" for row in measurement["attempts"]))
        return measurement


def index_controls(service, root, source_hashes, publication, control):
    """Explicit owned-fixture jobs; never include this work in query latency."""
    def index():
        started = time.perf_counter_ns()
        job = service.job("relevance", "index")
        elapsed = (time.perf_counter_ns() - started) / 1_000_000
        page = service.rpc({"console": {"after": None, "revision": None, "limit": 32}})["page"]
        rows = [row for row in page["projects"]
                if row["project"]["registration"]["binding"] == service.projects["relevance"]["binding"]]
        progress = rows[0].get("progress") if len(rows) == 1 else None
        observed = progress.get("progress") if isinstance(progress, dict) else None
        if not isinstance(observed, dict) or observed.get("job") != job["id"]:
            observed = None
        return {"job_ms": elapsed, "publication": job["outcome"]["revision"],
                "source_progress": ({key: observed.get(key) for key in (
                    "captured_files", "extracted_files", "committed_changes", "publications", "phase_totals_ms")}
                    if observed is not None else None)}
    unchanged = index()
    assert unchanged["publication"] == publication, "No-op indexing changed the publication"
    if unchanged["source_progress"] is not None:
        assert unchanged["source_progress"]["extracted_files"] == 0, "No-op indexing repeated extraction"
        assert unchanged["source_progress"]["publications"] == 0, "No-op indexing repeated publication"
    # Change only generated fixture bytes and bind every expected post-edit hash.
    path = control["path"]
    original = (root / path).read_bytes()
    (root / path).write_bytes(original + control["append"].encode("utf-8"))
    expected = {**source_hashes, path: digest(root / path)}
    edited = index()
    assert edited["publication"] != publication, "Changed fixture failed to publish"
    if edited["source_progress"] is not None:
        assert edited["source_progress"]["extracted_files"] == 1, "One-file edit re-extracted unrelated sources"
    assert expected == {name: digest(root / name) for name in expected}, "Undeclared fixture source mutation"
    return {"unchanged": unchanged, "one_file_edit": edited, "edited_path": path,
            "before_hash": source_hashes[path], "after_hash": expected[path],
            "basis": "Explicit source-job elapsed time and exact-job native progress, after query samples. Semantic drain time is separate; no inference or physical-I/O claim."}


def representative_fixture(binary, base, corpus, corpus_hash, trials, detail, measurement=None, cli=None):
    """Measure lexical results; misses remain measurements, not test failures."""
    root, state = base / "root", base / "index-data"
    root.mkdir(parents=True)
    state.mkdir()
    for name, text in corpus["sources"].items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8", newline="\n")
    source_hashes = {name: digest(root / name) for name in corpus["sources"]}
    records = [{"case": case["id"], "mode": mode, "split": case["split"], "family": case["family"],
                "trial": trial, "input": deepcopy(case), "status": "not_run"}
               for trial in range(trials) for case in corpus.get("queries", []) for mode in case["modes"] if mode == "lexical"]
    measurement = measurement if measurement is not None else {}
    measurement.update(schema="airk.relevance-measurement/2", corpus_sha256=corpus_hash,
                       source_hashes=source_hashes, attempts=records, scheduled_attempts=len(records),
                       read_budget=deepcopy(native_read_budget()), complete=False)
    service = clients.Fixture(binary.parent, base, cli=cli)
    with service:
        service.register("relevance", root, state)
        service.configure("relevance", {"operation": "detail", "level": detail})
        service.job("relevance", "index")
        service.make_available_to_agents("relevance")
        status = service.published_status("relevance")
        assert status["files"] == len(source_hashes), status
        oracle = freeze_source_oracle(service, "relevance", [(root, "")])
        measurement["source_oracle"] = oracle_receipt(oracle)
        measurement["discovery_status"] = deepcopy(status)
        session = open_session(service, "relevance")
        session.source_oracle = oracle
        try:
            print("Relevance fixture: compact/rich plans and graded queries", flush=True)
            plan_probe = (session.compact_plan_probe(corpus["compact_plan_probe"])
                          if corpus.get("compact_plan_probe") else {"state": "not_configured"})
            for record in records:
                case, mode = record["input"], record["mode"]
                session.last_attempt = None
                try:
                    record.update(session.judged_search({**case, "mode": mode}, source_hashes))
                except (AssertionError, RuntimeError, TimeoutError, OSError, ValueError, KeyError, TypeError) as error:
                    record.update(status="error", failure_class=type(error).__name__)
                finally:
                    if session.last_attempt is not None:
                        record["native_attempt"] = deepcopy(session.last_attempt)
        finally:
            session.close()
        assert source_hashes == {name: digest(root / name) for name in source_hashes}, "Relevance sources changed"
        controls = (index_controls(service, root, source_hashes, session.publication, corpus["index_control"])
                    if corpus.get("index_control") else {"state": "not_configured"})
    measurement.update({"schema": "airk.relevance-measurement/2", "corpus_sha256": corpus_hash,
            "source_hashes": source_hashes, "publication": session.publication,
            "ranking_unit": corpus["ranking_unit"], "judgment_scope": corpus["judgment_scope"],
            "limit": 10, "max_bytes": 65536, "attempts": records,
            "compact_plan_probe": plan_probe,
            "index_controls": controls,
            "cache_conditions": "One reused frontend after indexing and the compact/rich probes; these are warm observations, not cold startup timings.",
            "scores": judgments.summarize(records),
            "complete": all(record["status"] == "ok" for record in records)})
    return measurement


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True, help="The runtime's airk service image")
    parser.add_argument("--airkctl", type=Path, help="A split pair's own airkctl (verified; derived from the pair when omitted)")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--trials", type=int, default=3)
    parser.add_argument("--detail", choices=("balanced", "agent_lean", "essential", "detailed"),
                        default="balanced", help="Explicit evidence mode under test")
    parser.add_argument("--corpus", type=Path, help="Original graded corpus; separate from synthetic lexical qualification")
    args = parser.parse_args()
    if not 2 <= args.trials <= 30:
        parser.error("trials must be 2..30")
    corpus, corpus_hash = judgments.load(args.corpus) if args.corpus else (None, None)
    binary = args.binary.resolve(strict=True)
    cli = clients.split_cli(binary, args.airkctl)
    spec = importlib.util.spec_from_file_location("scale_metrics", Path(__file__).with_name("benchmark-scale.py"))
    metrics = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(metrics)
    report = {"schema": "airk-retrieval-qualification/2", "source": source_identity(), "index_detail": args.detail,
        "binary_sha256": digest(binary), "binary_version": subprocess.check_output(
            [str(binary), *(clients.INTERIM_SELECTOR if cli else ()), "--version"], text=True, timeout=15).strip(),
        "airkctl_sha256": digest(cli) if cli else None,
        "platform": platform.platform(), "architecture": platform.machine(),
        "judgments_sha256": hashlib.sha256(json.dumps(CASES, sort_keys=True).encode()).hexdigest(),
        "cache_conditions": "cold means first query in a newly initialized MCP session; modern HTTPS shares the native service, historical stdio starts a frontend process; OS caches uncontrolled",
        "source_binding": "Observed checkout and binary digests must stay stable during this run. Local dirty-tree receipts do not prove binary build provenance; CI associates a clean checkout with its build.",
        "ranking_units": "Top five returned chunks, with each fixed judgment requiring its expected path and any expected text. Repeated paths retain their chunk rank.",
        "process_cleanup": "Modern HTTPS sessions send DELETE and close their sockets; historical MCP children must exit after EOF; each owned service must drain. No external provider or source deletion.",
        "scope": "Original synthetic lexical corpus and fixed judgments outside indexed sources. No general relevance, larger-than-memory, physical-I/O, installed-editor or power-loss qualification.",
        "read_budget": deepcopy(native_read_budget()), "workloads": []}
    if corpus:
        report.update(judgments_sha256=corpus_hash, ranking_units=corpus["ranking_unit"],
                      cache_conditions="Reused frontend after indexing and compact/rich plan probes; OS caches uncontrolled. No cold-start claim.")
    retained_fixture = None
    try:
        with clients.owned_client_fixture() as temporary:
            retained_fixture = Path(temporary).name
            base = Path(temporary).resolve()
            if corpus:
                report["scope"] = "Small original file-judged corpus with lexical retrieval. No installed-editor or general relevance claim."
                report["representative"] = {}
                representative_fixture(binary, base, corpus, corpus_hash, args.trials, args.detail, report["representative"], cli)
            else:
                report["workloads"] = [static_measurement(count, args.trials) for count in (32, 256)]
                for measurement in report["workloads"]:
                    count = measurement["distractors"]
                    workload = base / str(count)
                    # The outer audited fixture prepared only its own Git
                    # config. Each nested workload needs the same explicit
                    # Windows inheritance before the shared Git helper runs.
                    if expected_sid := os.environ.get("AIRK_PRIVATE_CENSUS_EXPECTED_SID"):
                        clients.check_windows_client_fixture(base, workload, expected_sid, created=False)
                        workload.mkdir()
                        clients.check_windows_client_fixture(base, workload, expected_sid, created=True, prepare_git=True)
                    fixture(binary, workload, count, args.trials, metrics, args.detail, cli, measurement=measurement)
    except (AssertionError, RuntimeError, TimeoutError, OSError, ValueError, KeyError, TypeError) as error:
        report["failure_class"] = type(error).__name__
        if retained_fixture is not None:
            report["retained_fixture"] = retained_fixture
        # Diagnose fixture/contract failures without serializing source lines,
        # exception text, absolute private paths or frame locals.
        frames, frame, stage_failure = [], error.__traceback__, False
        while frame is not None:
            frames.append({"file": Path(frame.tb_frame.f_code.co_filename).name, "line": frame.tb_lineno})
            frames = frames[-12:]
            if Path(frame.tb_frame.f_code.co_filename).name == "check-service-clients.py" and frame.tb_frame.f_code.co_name in ("run", "service_run"):
                stage_failure = tuple(frame.tb_frame.f_locals.get("args", ())[:2]) == ("runtime", "stage")
            frame = frame.tb_next
        report["failure_frames"] = frames
        if stage_failure and os.environ.get("AIRK_PRIVATE_CENSUS_BASE"):
            # Runtime staging precedes enrollment and carries no credentials.
            # Preserve its bounded native refusal only in the operator's private
            # fixture area; the public receipt exposes no error text or paths.
            try:
                private = Path(os.environ["AIRK_PRIVATE_CENSUS_BASE"]).resolve(strict=True)
                directory = Path(tempfile.mkdtemp(prefix="airk-retrieval-stage-diagnostic-", dir=private))
                with (directory / "stage-error.txt").open("x", encoding="utf-8") as output:
                    output.write(str(error).encode("utf-8", errors="replace")[-8192:].decode("utf-8", errors="ignore"))
                report["private_stage_diagnostic"] = directory.name
            except (OSError, ValueError) as diagnostic_error:
                # Supplemental evidence must not replace the original failure
                # or prevent its source/binary-bound failed receipt. Keep even
                # the diagnostic's own message/path out of the public report.
                report["private_stage_diagnostic_error"] = type(diagnostic_error).__name__
    report["source_after"] = source_identity()
    report["binary_sha256_after"] = digest(binary)
    report["passed"] = ("failure_class" not in report and report["source"] == report["source_after"]
                        and report["binary_sha256"] == report["binary_sha256_after"]
                        and (report["representative"]["complete"] if corpus else all(row["complete"] for row in report["workloads"])))
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({"passed": report["passed"], "receipt": str(args.output),
                      "workloads": 1 if corpus else len(report["workloads"]), "cases": len(corpus["queries"]) if corpus else len(CASES)}))
    if not report["passed"]:
        raise SystemExit("Retrieval qualification failed; inspect the retained source/binary identities and failure/attempt receipts")


if __name__ == "__main__":
    main()
