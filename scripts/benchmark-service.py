# SPDX-License-Identifier: Apache-2.0
"""Measure native project/client load in owned scopes, including explicit overload."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import platform
import re
import threading
import time
import uuid


def module(name, filename):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(filename))
    value = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(value)
    return value


clients = module("airk_load_clients", "check-service-clients.py")
retrieval = module("airk_load_sessions", "check-retrieval-quality.py")
http_fixture = module("airk_load_http", "http_fixture.py")
processes = module("airk_load_processes", "owned-runtime-processes.py")


def error_observation(error):
    value = {"type": type(error).__name__, "message": str(error)[:2048]}
    if isinstance(error, http_fixture.HttpResponseError):
        value["http_response"] = error.evidence()
    value["outcome"] = http_fixture.error_outcome(error)
    return value


def immutable(value):
    if isinstance(value, dict):
        return {key: immutable(item) for key, item in value.items() if key != "expected_catalog_revision"}
    if isinstance(value, list):
        return [immutable(item) for item in value]
    return value


def endpoint_context(fixture, name):
    """One checked tokenless endpoint and explicit per-call index; no enrollment."""
    endpoint = fixture.http_endpoint()
    health = fixture.rpc("health")["observation"]
    http_fixture.validate_native_identity(endpoint, health)
    assert health["instance"] == fixture.managed_health["instance"]
    return {"endpoint": endpoint, "scope": http_fixture.scope_value(index_ids=[fixture.scopes[name]["index_id"]])}


class HttpSession:
    """One real initialized loopback HTTP session; no frontend process or token artifact."""
    # Native listener permits 32 concurrent connection setups. Keep transport
    # establishment bounded without serializing the 64 clients' actual reads.
    handshake_slots = threading.BoundedSemaphore(16)
    def __init__(self, connection, control, observer=None):
        self.network = http_fixture.McpClient(connection["endpoint"] if "scope" in connection else connection, control,
            **({"scope": connection["scope"]} if "scope" in connection else {}))
        self.sequence = 0
        self.closed = False
        self.uncertain = False
        self.delete_completed = False
        self.observer = observer
        try:
            self.request("initialize", {"protocolVersion": "2025-11-25", "capabilities": {},
                                       "clientInfo": {"name": "airk-service-load", "version": "1"}})
            self.network.send({"jsonrpc": "2.0", "method": "notifications/initialized"})
            assert self.network.session is not None, "Native MCP session identity missing"
            self.session_sha256 = hashlib.sha256(self.network.session.encode()).hexdigest()
        except BaseException as primary:
            self.uncertain = not isinstance(primary, http_fixture.HttpResponseError) or primary.submission == "uncertain"
            self.__exit__(type(primary), primary, primary.__traceback__)
            raise

    def request(self, method, parameters):
        if self.closed or self.uncertain:
            raise RuntimeError("Closed or uncertain benchmark exchange cannot be replayed")
        # MCP sessions outlive individual TCP connections. Native HTTP stops
        # waiting for a new header after 15 s; source jobs and sequential
        # cohort warmup can exceed that interval. Start each NEW exchange on
        # fresh TCP, keeping the original MCP session.
        # This is never an exception-triggered replay of a submitted request.
        fresh_tcp = self.sequence != 0
        self.sequence += 1
        try:
            if fresh_tcp:
                self.network.connection.close()
                with self.handshake_slots:
                    self.network.connection.connect()
            self.network.send({"jsonrpc": "2.0", "id": self.sequence, "method": method, "params": parameters})
            reply = self.network.receive(self.sequence)
            if "error" in reply:
                raise self.network.response_error(200, json.dumps(reply).encode(), [], "POST",
                    {"jsonrpc": "2.0", "id": self.sequence, "method": method, "params": parameters},
                    "/mcp", failure="jsonrpc_error")
            return reply["result"]
        except http_fixture.HttpResponseError as error:
            self.uncertain = error.submission == "uncertain"
            raise
        except BaseException:
            self.uncertain = True
            raise

    def close(self):
        if not self.closed:
            try:
                if not self.uncertain:
                    self.network.connection.close()  # DELETE also gets fresh TCP.
                    with self.handshake_slots:
                        self.network.connection.connect()
                self.network.close(delete=not self.uncertain)
                self.delete_completed = not self.uncertain
            finally:
                self.closed = True  # McpClient.close always closes its socket.

    def __exit__(self, error_type, primary, traceback):
        cleanup_error = None
        cleanup_failure = None
        try:
            self.close()
        except BaseException as cleanup:
            cleanup_failure = cleanup
            cleanup_error = error_observation(cleanup)
            if primary is None:
                raise
            primary.add_note("Owned benchmark session cleanup also failed: " + str(cleanup_error))
        finally:
            if self.observer is not None:
                try:
                    self.observer({"socket_closed": self.closed, "delete_completed": self.delete_completed,
                                   "uncertain_exchange": self.uncertain, "cleanup_error": cleanup_error})
                except BaseException as recording:
                    retained_error = primary if primary is not None else cleanup_failure
                    if retained_error is None:
                        raise
                    retained_error.add_note("Benchmark cleanup evidence could not be written: " + type(recording).__name__)
        return False


class CaseEvidence:
    """Retain completed phases and the primary failure even when no case finishes."""
    def __init__(self, path, projects, client_count, rounds):
        self.path = path
        self.value = {"schema": "airk-service-load-case/2", "projects": projects, "clients": client_count,
                      "rounds": rounds, "events": [], "phases": {}, "passed": False}
        self.lock = threading.Lock()
        self.phase_outcomes = {}

    def plan_phase(self, phase, planned):
        with self.lock:
            self.phase_outcomes[phase] = []
            self.value["phases"][phase] = http_fixture.phase_counts([], planned)

    def record_outcome(self, phase, outcome, code=None):
        with self.lock:
            self.phase_outcomes[phase].append({"outcome": outcome, "code": code})
            planned = self.value["phases"][phase]["planned"]
            self.value["phases"][phase] = http_fixture.phase_counts(self.phase_outcomes[phase], planned)

    def exchange(self, phase, work, *, accept_refusal=False):
        try:
            result = work()
        except BaseException as error:
            refusal = http_fixture.classify_refusal(error)
            self.record_outcome(phase, http_fixture.error_outcome(error), refusal["code"] if refusal else None)
            self.note(phase + "_error", error=error_observation(error))
            if accept_refusal and refusal is not None:
                return None
            raise
        self.record_outcome(phase, "succeeded")
        return result

    def __enter__(self):
        if self.path is not None:
            with self.path.open("x", encoding="utf-8") as output:
                json.dump(self.value, output, indent=2)
        return self

    def note(self, phase, **data):
        with self.lock:
            self.value["events"].append({"phase": phase, **data})
            if self.path is not None:
                self.path.write_text(json.dumps(self.value, indent=2) + "\n", encoding="utf-8")

    def __exit__(self, error_type, primary, traceback):
        self.value["passed"] = (primary is None and self.value.get("qualified", True)
                                and all(phase["passed"] for phase in self.value["phases"].values()))
        if primary is not None:
            self.value["failure"] = {**error_observation(primary), "notes": getattr(primary, "__notes__", [])}
        try:
            self.note("complete" if primary is None else "failed")
        except BaseException as recording:
            if primary is None:
                raise
            primary.add_note("Benchmark phase evidence could not be written: " + type(recording).__name__)
        return False


def process_observation(fixture):
    """Observe exact approved same-main images, not names or whole-machine roles."""
    try:
        backend = processes._backend()
    except RuntimeError:
        return {"available": False, "reason": "held_identity_backend_unavailable", "global_completeness": "not_certified"}
    path = fixture.binary.resolve(strict=True)
    expected = hashlib.sha256(path.read_bytes()).hexdigest()
    health = fixture.rpc("health")["observation"]
    assert health["executable_sha256"] == expected
    pids = backend.pids()
    assert len(pids) <= processes.MAX_SCANNED
    rows, unobserved = [], 0
    for pid in pids:
        owner = None
        try:
            owner = backend.open(pid)
            if owner.gone():
                continue
            row = owner.observation()
            if processes._key(row["path"]) != processes._key(path):
                continue
            assert row["user"] == backend.user and not row.get("image_deleted"), "Owned benchmark process identity changed"
            assert processes._digest(path) == expected
            assert row == owner.observation()
            if not owner.gone():
                rows.append({**row, "executable_sha256": expected})
                assert len(rows) <= processes.MAX_MATCHES
        except (OSError, ProcessLookupError):
            unobserved += 1
        finally:
            if owner is not None:
                owner.close()
    assert health["process_id"] in {row["pid"] for row in rows}, "Authenticated native service PID not observed"
    return {"available": True, "same_main_processes": rows, "enumerated": len(pids), "unobserved": unobserved,
            "global_completeness": "not_certified", "role_classification": "not_inferred_from_image_names",
            "private_physical_memory_and_cpu": "not_measured",
            "executable_sha256_basis": "verified_owned_path_file_bytes_not_mapped_process_memory"}


def snapshot(fixture, include_processes=True, observer=None):
    resources = fixture.rpc("resources")
    if observer is not None:
        observer({"resources": resources})
    return {"resources": resources,
            "processes": process_observation(fixture) if fixture.single_image and include_processes else {"available": False, "reason": "not_sampled_at_this_boundary" if fixture.single_image else "historical_fixture"}}

def retained_snapshot(fixture, journal, phase, include_processes=False):
    # Save native replies before snapshot's schema/identity checks, and save the
    # complete observation before callers assert workload invariants.
    observed = snapshot(fixture, include_processes=include_processes,
                        observer=lambda raw: journal.note(phase + "_raw", native=raw))
    journal.note(phase, native=observed)
    return observed


def request_attempt(session, tool, arguments):
    """Count a complete known preadmission refusal; never retry an exchange."""
    started = time.perf_counter()
    try:
        envelope = session.request("tools/call", {"name": tool, "arguments": arguments})
    except http_fixture.HttpRefused as error:
        refusal = http_fixture.classify_refusal(error)
        if refusal is None:
            raise
        return {"rejected_ms": (time.perf_counter()-started)*1000,
                "http_status": error.status, "body": error.body, "http_response": error.evidence(),
                "admission_stage": refusal["stage"], "admission_code": refusal["code"]}
    return {"elapsed_ms": (time.perf_counter()-started)*1000, "envelope": envelope}


def http_admission_counts(replies):
    """Count observed refusals separately; none are successful read samples."""
    counts = {}
    for reply in replies:
        if "admission_stage" in reply:
            key = (reply["admission_stage"], reply["admission_code"], reply["http_status"])
            counts[key] = counts.get(key, 0) + 1
    return [{"stage": stage, "code": code, "http_status": status, "count": count}
            for (stage, code, status), count in sorted(counts.items())]


def latency(samples):
    ordered = sorted(samples)
    return {"samples": len(ordered), "p95_ms": ordered[math.ceil(len(ordered) * .95) - 1],
            "maximum_ms": ordered[-1]} if ordered else {"samples": 0}


def search_arguments(project, *, predecessor=False):
    arguments = {"query": f"projectmarker{project}", "limit": 1, "max_bytes": 4096 if predecessor else 16384}
    if predecessor:
        arguments.update(mode="lexical", verification="off", response_mode="full")
    return arguments


def campaign(runtime, project_count, client_count, rounds, evidence_path=None):
    with CaseEvidence(evidence_path, project_count, client_count, rounds) as journal, \
            clients.owned_client_fixture() as temporary, ExitStack() as stack:
        for phase, planned in (("initialize", client_count),
                               ("first", client_count), ("idle", client_count*rounds),
                               ("during", client_count*rounds), ("settled", client_count*rounds),
                               ("parity", min(project_count, client_count)), ("client_close", client_count)):
            journal.plan_phase(phase, planned)
        owner = Path(temporary).resolve(strict=True)
        fixture = stack.enter_context(clients.Fixture(runtime, owner, job_timeout=600))
        journal.note("native_started", owner=str(owner), health=fixture.managed_health)
        data = owner / "data"
        data.mkdir()
        originals = {}
        source_hashes = {}
        names = [f"load-{number}" for number in range(project_count)]
        for number, name in enumerate(names):
            root = owner / name
            root.mkdir()
            for index in range(16):
                path = root / f"file-{index}.txt"
                path.write_bytes((f"projectmarker{number} Original bounded load fixture {index}.\n" * 32).encode())
                originals[path] = path.read_bytes()
                source_hashes[path] = {hashlib.sha256(originals[path]).hexdigest()}
            fixture.register(name, root, data)
            fixture.rpc({"configure_watch": {"project": fixture.projects[name]["binding"], "enabled": False}})
            fixture.job(name, "index")
        original_instance = fixture.rpc("health")["observation"]["instance"]
        before = retained_snapshot(fixture, journal, "prepared_native", include_processes=True)
        journal.note("prepared", native=before)
        sessions, initialize_ms, endpoint_discovery_ms = [], [], []
        connections = []
        if fixture.single_image:
            for index in range(client_count):
                started = time.perf_counter()
                connections.append(endpoint_context(fixture, names[index % project_count]))
                endpoint_discovery_ms.append((time.perf_counter() - started) * 1000)
            assert len(connections) == client_count  # Distinct MCP sessions are checked after initialization.
        def initialize(index):
            started = time.perf_counter()
            name = names[index % project_count]
            session = journal.exchange("initialize", lambda: (
                HttpSession(connections[index], fixture.control,
                            observer=lambda value: journal.note("client_cleanup", client=index, observation=value)) if fixture.single_image
                else retrieval.Session([str(fixture.binary), *fixture.arguments(name)])))
            return session, (time.perf_counter() - started) * 1000
        failure = None
        # Initialize clients in parallel and keep every resulting session open.
        # Collect all futures, including after one failure, so none escape cleanup.
        initialization_concurrency = min(16, client_count)
        with ThreadPoolExecutor(max_workers=initialization_concurrency) as pool:
            futures = [pool.submit(initialize, index) for index in range(client_count)]
            for index, future in enumerate(futures):
                try:
                    session, elapsed = future.result()
                    if fixture.single_image:
                        stack.push(session)
                    else:
                        stack.callback(session.close)
                    sessions.append((session, index % project_count))
                    initialize_ms.append(elapsed)
                except BaseException as error:
                    if http_fixture.classify_refusal(error) is None:
                        failure = failure or error
        if failure is not None:
            raise failure
        if fixture.single_image:
            assert len({session.session_sha256 for session, _ in sessions}) == len(sessions)
        connected = retained_snapshot(fixture, journal, "connected_native", include_processes=True)
        journal.note("connected", native=connected, initialized_sessions=len(sessions))
        assert connected["resources"]["observation"]["resident_workers"] <= before["resources"]["observation"]["resident_workers"]
        def query(selected):
            session, number = selected
            arguments = search_arguments(number, predecessor=not fixture.single_image)
            attempt = request_attempt(session, "search" if fixture.single_image else "airk_search", arguments)
            if "rejected_ms" in attempt:
                return attempt
            envelope, elapsed = attempt["envelope"], attempt["elapsed_ms"]
            if envelope.get("isError"):
                # HTTP 200 tool errors are complete failures, not documented
                # HTTP status/code pre-admission refusals. Keep the evidence.
                if fixture.single_image:
                    raise session.network.response_error(200, json.dumps(envelope).encode(), [], "POST",
                        {"jsonrpc": "2.0", "id": session.sequence, "method": "tools/call",
                         "params": {"name": "search", "arguments": search_arguments(number)}},
                        "/mcp", failure="tool_error")
                raise http_fixture.HttpResponseError(200, envelope, failure="tool_error")
            if fixture.single_image:
                value = http_fixture.agent_reply(envelope)
                clients.assert_agent_evidence(value, fixture.scopes[names[number]]["index_id"])
                hits = value["result"]["output"]["results"]
                assert hits, value
                hit = hits[0]
                source = owner / names[number] / hit["path"]
                assert hit["content_hash"] in source_hashes[source]
            else:
                value = clients.tool_value(envelope)
                assert value["collection"] == names[number] and value["hits"], value
                hit = value["hits"][0]
                source = owner / names[number] / hit["citation"]["path"]
                assert hit["citation"]["content_hash"] in source_hashes[source]
            assert f"projectmarker{number}" in hit["text"]
            return {"success_ms": elapsed}

        def recorded_query(phase, selected):
            try:
                reply = query(selected)
            except BaseException as error:
                journal.record_outcome(phase, http_fixture.error_outcome(error))
                raise
            if "success_ms" in reply:
                journal.record_outcome(phase, "succeeded")
            else:
                code = reply.get("admission_code")
                if code is None:
                    value = clients.tool_value(reply["tool_result"])
                    code = value.get("error", value)["code"]
                journal.record_outcome(phase, "refused", code)
            return reply

        def wave(pool, phase, count=rounds):
            replies, health = [], []
            journal.note(phase + "_started", rounds=count)
            for ordinal in range(count):
                futures = [pool.submit(recorded_query, phase, selected) for selected in sessions]
                started = time.perf_counter()
                failure, observed = None, []
                try:
                    assert fixture.rpc("health")["status"] == "health"
                except BaseException as error:
                    failure = error
                    observed.append({"health_error": error_observation(error)})
                health.append((time.perf_counter() - started) * 1000)
                for index, future in enumerate(futures):
                    try:
                        reply = future.result()
                        replies.append(reply)
                        observed.append({"client": index, "result": reply})
                    except BaseException as error:
                        failure = failure or error
                        observed.append({"client": index, "error": error_observation(error)})
                journal.note(phase + "_wave", ordinal=ordinal, observations=observed, health_ms=health[-1])
                if failure is not None:
                    raise failure
            result = {"queries": latency([reply["success_ms"] for reply in replies if "success_ms" in reply]),
                    "rejections": latency([reply["rejected_ms"] for reply in replies if "rejected_ms" in reply]),
                    "rejection_details": [reply for reply in replies if "rejected_ms" in reply],
                    "http_admission_refusals": http_admission_counts(replies),
                    "accounting": journal.value["phases"][phase],
                    "health_cli": latency(health)}
            return result
        with ThreadPoolExecutor(max_workers=client_count) as pool:
            first_query = wave(pool, "first", 1)
            idle = wave(pool, "idle")
            for path in originals:
                content = originals[path] + b"Updated original load text.\n" * 1024
                path.write_bytes(content)
                originals[path] = content
                source_hashes[path].add(hashlib.sha256(content).hexdigest())
            accepted = [fixture.enqueue(name, "index") for name in names]
            journal.note("source_update_accepted", receipts=accepted)
            during = wave(pool, "during")
            observed = [fixture.rpc({"job": {"id": receipt["job"]["id"]}})["job"]["state"] for receipt in accepted]
            for receipt in accepted:
                fixture.wait(receipt)
            journal.note("source_index_jobs_complete")
            retained_snapshot(fixture, journal, "source_readiness_settled")
            settled = wave(pool, "settled")
        parity = []
        if fixture.single_image:
            for number, name in enumerate(names):
                session = next((session for session, project in sessions if project == number), None)
                if session is None:
                    continue
                arguments = search_arguments(number)
                def compare():
                    # Each transport submits once. Native-owned safe-read retry
                    # remains at the canonical boundary, never in this harness.
                    mcp = session.request("tools/call", {"name": "search", "arguments": arguments})
                    api = session.network.api_read("search", arguments)
                    cli = fixture.agent_call(name, "search", arguments, time.monotonic()+90)
                    if not cli["ok"]:
                        raise http_fixture.HttpResponseError(200, cli, failure="tool_error",
                            request={"transport": "native_cli", "project": name, "tool": "search"})
                    for transport, envelope in (("mcp", mcp), ("json_api", api)):
                        if envelope.get("isError"):
                            value = ({"jsonrpc": "2.0", "id": session.sequence, "method": "tools/call",
                                      "params": {"name": "search", "arguments": arguments}}
                                     if transport == "mcp" else arguments)
                            raise session.network.response_error(200, json.dumps(envelope).encode(), [], "POST", value,
                                "/mcp" if transport == "mcp" else "/api/v1/tools/search", failure="tool_error")
                    assert http_fixture.parity_envelope(mcp) == http_fixture.parity_envelope(api), "MCP and JSON API envelopes differ"
                    assert http_fixture.parity_value(http_fixture.agent_reply(mcp)) == http_fixture.parity_value(cli["data"]), "Native CLI changed the agent result"
                    return {"project": name, "mcp": mcp, "json_api": api, "native_cli": cli}
                result = journal.exchange("parity", compare, accept_refusal=True)
                if result is not None:
                    parity.append(result)
                    journal.note("full_result_parity", **result)
        else:
            # Historical stdio has no JSON API parity contract.
            journal.plan_phase("parity", 0)
        final = retained_snapshot(fixture, journal, "settled_native", include_processes=True)
        session_ids = [session.session_sha256 for session, _ in sessions] if fixture.single_image else None
        for session, _ in sessions:
            journal.exchange("client_close", session.close)
        after_close = retained_snapshot(fixture, journal, "after_client_close_native", include_processes=True)
        assert fixture.rpc("health")["observation"]["instance"] == original_instance, "Client close changed the native service instance"
        assert all(path.read_bytes() == content for path, content in originals.items())
        assertion_coverage = {
            "complete_result_parity": {"required": fixture.single_image,
                "verified": not fixture.single_image or len(parity) == min(project_count, client_count),
                "unverified_projects": [name for name in names[:min(project_count, client_count)] if name not in {entry["project"] for entry in parity}]},
        }
        journal.value["assertion_coverage"] = assertion_coverage
        qualified = (all(phase["passed"] for phase in journal.value["phases"].values())
                     and all(not value["required"] or value["verified"] for value in assertion_coverage.values()))
        journal.value["qualified"] = qualified
        return {"projects": project_count, "clients": client_count, "rounds": rounds,
                "phases": journal.value["phases"],
                "assertion_coverage": assertion_coverage, "qualified": qualified,
                "transport": "https" if fixture.single_image else "historical_stdio",
                "simultaneously_initialized_sessions": len(sessions), "session_identity_sha256": session_ids,
                "initialization_concurrency": initialization_concurrency,
                "per_connection_credential_count": 0 if fixture.single_image else None,
                "endpoint_discovery": latency(endpoint_discovery_ms), "initialize": latency(initialize_ms),
                "first_query_after_fixture_setup": first_query, "idle": idle, "during": during,
                "native_observations": {"before": before, "connected": connected, "settled": final, "after_client_close": after_close},
                "source_job_states_after_wave": observed, "settled": settled, "full_result_parity": parity,
                "parity_coverage": {"projects_with_initialized_client": [name for number, name in enumerate(names) if any(project == number for _, project in sessions)],
                                    "verified": assertion_coverage["complete_result_parity"]["verified"],
                                    "compared_projects": [entry["project"] for entry in parity],
                                    "unverified_projects": [name for name in names if name not in {entry["project"] for entry in parity}],
                                    "unrepresented_projects": [name for number, name in enumerate(names) if not any(project == number for _, project in sessions)] if fixture.single_image else names},
                "all_owned_client_sessions_closed": all(session.closed for session, _ in sessions) if fixture.single_image else True,
                "all_owned_client_sessions_deleted": all(session.delete_completed for session, _ in sessions) if fixture.single_image else None,
                "tcp_policy": "New TCP before each new MCP request and DELETE; original MCP session retained; no exchange replay; TCP connect cost included." if fixture.single_image else None,
                "max_concurrent_handshakes": 16 if fixture.single_image else None,
                "source_bytes_preserved": True,
                }



def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime-dir", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--clients", type=int, nargs="+", choices=(1, 10, 64), default=[1, 10, 64])
    parser.add_argument("--projects", type=int, nargs="+", choices=(1, 4, 10), default=[1, 4, 10])
    args = parser.parse_args()
    if not 1 <= args.rounds <= 30:
        parser.error("rounds must be 1..30")
    runtime = clients.runtime_root(args.runtime_dir)
    report = {"schema": "airk-service-load/2", "platform": platform.platform(),
              "logical_cpus": os.cpu_count(), "machine": platform.machine(),
              "runtime_manifest_sha256": hashlib.sha256((runtime / "airk-install.json").read_bytes()).hexdigest(),
              "limitations": "Single host; lexical original fixtures; uncontrolled OS caches (first query is not a cold filesystem or cold service); health includes CLI startup; typed read rejections counted separately without mutation retries; during-wave jobs may finish before all samples; native observed_rss_bytes is the native aggregate telemetry only, not measured private physical memory; CPU not measured; process scans cannot certify unobserved global processes; no commercial client UI qualification.",
              "tcp_policy": "Fresh TCP before each new MCP request/DELETE; original MCP session retained; no submitted exchange replay; TCP connect included in latency.",
              "max_concurrent_handshakes": 16,
              "selection": {"client_counts": args.clients, "project_counts": args.projects,
                            "excluded_client_counts": [value for value in (1, 10, 64) if value not in args.clients],
                            "excluded_project_counts": [value for value in (1, 4, 10) if value not in args.projects]},
              "cases": [], "passed": False}
    evidence_dir = args.output.parent / (args.output.stem + "-cases")
    evidence_dir.mkdir(parents=True, exist_ok=False)
    report["case_evidence"] = []
    try:
        for projects in args.projects:
            for count in args.clients:
                evidence_path = evidence_dir / f"projects-{projects}-clients-{count}.json"
                report["case_evidence"].append(str(evidence_path))
                args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
                case = campaign(runtime, projects, count, args.rounds, evidence_path=evidence_path)
                report["cases"].append(case)
                print(json.dumps({"projects": projects, "clients": count, "completed": True}), flush=True)
        report["passed"] = all(case["qualified"] for case in report["cases"])
    finally:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report["passed"]


if __name__ == "__main__":
    raise SystemExit(0 if main() else 1)
