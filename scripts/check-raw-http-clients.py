# SPDX-License-Identifier: Apache-2.0
"""Qualify the actual standard-runtime JSON examples against one sealed runtime.

This is a T2 campaign. It starts only a private native fixture; the endpoint is
plain loopback HTTP (local trust plan C), so nothing is trusted or enrolled.
MCP GET/SSE coverage remains in native transport tests; this receipt qualifies
the two raw API routes and explicitly selected reads.

U110 (split-plan §2.1, contracts §2.11): the endpoint takes no credential.
The examples read `<control>/http-1/endpoint.json` alone
(`--control-dir`/`-ControlDir`) and name the fixture index per tool call
(`--index`/`-Index`); raw, MCP and CLI (`tools call --index`) take the same open
read path. The receipt keeps its schema; the credential fields of `endpoints`
(connection_id, selection, credential_sha256, credential) are gone, and it adds
`read_scope` and one `scope_required` refusal per phase.
"""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import time
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[1]


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), ROOT / "scripts" / (name + ".py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


clients, transport = load("check-service-clients"), load("http_fixture")
# Same complete raw read catalog as Fixture.http_mcp; assistance mutations are
# intentionally absent from the API's documented read-only catalog.
READ_NAMES = clients.HTTPS_API_READ_NAMES
NONREAD_MCP_NAMES = {"draft_search", "draft_strategy", "draft_plan", "suggest_view"}
# Every case names the fixture index (U110); the escape stays refused inside it.
SCOPE_CASE = ("search_passages", {"query": "rawexamplemarker", "mode": "lexical", "response_mode": "full"})
CASES = (
    ("query_scope", {"view": "projects"}, False),
    ("list_indexed_files", {"response_mode": "full"}, False),
    ("search_passages", {"query": "rawexamplemarker", "mode": "lexical", "response_mode": "full"}, False),
    ("read_indexed_range", {"path": "fixture.py", "start_line": 1, "end_line": 2, "response_mode": "full"}, False),
    ("read_indexed_range", {"path": "../other/secret.py", "start_line": 1, "end_line": 2, "response_mode": "full"}, True),
)


def commands():
    if os.name != "nt":
        raise RuntimeError("Three-client qualification requires Windows PowerShell protected-file support")
    node, pwsh = shutil.which("node"), shutil.which("pwsh")
    if not node or not pwsh:
        raise RuntimeError("All three actual clients are required; Node or PowerShell is missing")
    return {
        "python": ([sys.executable, str(ROOT / "examples/local_http_client.py")], ("--control-dir", "--tool", "--arguments", "--index", "--workspace")),
        "node": ([node, str(ROOT / "examples/local_http_client.cjs")], ("--control-dir", "--tool", "--arguments", "--index", "--workspace")),
        "powershell": ([pwsh, "-NoProfile", "-NonInteractive", "-File", str(ROOT / "examples/local_http_client.ps1")], ("-ControlDir", "-Tool", "-Arguments", "-Index", "-Workspace")),
    }


def invoke(command, flags, control, tool, arguments, environment, *, index=None, workspace=None):
    """One example process. Tool calls name their scope; the catalog call takes none (U110)."""
    argv = [*command, flags[0], str(control)]
    if tool is not None:
        argv += [flags[1], tool, flags[2], json.dumps(arguments, separators=(",", ":"))]
        if index is not None:
            argv += [flags[3], index]
        if workspace is not None:
            argv += [flags[4], workspace]
    elif index is not None or workspace is not None:
        raise ValueError("The example catalog call takes no scope")
    started = time.monotonic()
    result = subprocess.run(argv, capture_output=True, text=True, encoding="utf-8", timeout=135,
                            env=environment, creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0)
    if len(result.stdout.encode("utf-8")) > 2 << 20 or len(result.stderr.encode("utf-8")) > 65536:
        raise AssertionError("Example output exceeded evidence budget")
    body = json.loads(result.stdout)
    if result.returncode not in (0, 1):
        raise AssertionError("Example process failed outside its documented result contract")
    return {"exit_code": result.returncode, "elapsed_seconds": time.monotonic() - started,
            "body": body, "stderr": result.stderr, "dispatches": 1, "retries": 0}


def verify_result(observed, baseline, negative=False, *, expected_exit=None):
    expected_exit = (1 if negative else 0) if expected_exit is None else expected_exit
    if observed["exit_code"] != expected_exit:
        raise AssertionError("Example exit status disagrees with the native result")
    if transport.parity_envelope(observed["body"]) != transport.parity_envelope(baseline):
        raise AssertionError("Complete example/native result parity differs")



def verify_case_arguments(schema, arguments):
    """Check selected syntax against the actual native catalog, not a Python schema mirror."""
    properties = schema.get("properties")
    if not isinstance(properties, dict):
        raise AssertionError("Selected native input schema has no properties")
    if set(schema.get("required", [])) - set(arguments):
        raise AssertionError("Selected case omits required native arguments")
    if schema.get("additionalProperties") is False and set(arguments) - set(properties):
        raise AssertionError("Selected case supplies unsupported native arguments")


def native_body(value, *, require_envelope=False):
    if not isinstance(value, dict):
        raise AssertionError("Native result is not an object")
    if not isinstance(value.get("content"), list):
        if require_envelope:
            raise AssertionError("Native envelope has no complete text content")
        return value
    body = clients.tool_value(value)
    if "structuredContent" in value and transport.parity_value(body) != transport.parity_value(value["structuredContent"]):
        raise AssertionError("Complete native text and structured result copies differ")
    return body


def objects(value):
    if isinstance(value, dict):
        yield value
        for item in value.values():
            yield from objects(item)
    elif isinstance(value, list):
        for item in value:
            yield from objects(item)


def path_refusal(body):
    error = body.get("error")
    if not isinstance(error, dict) or error.get("retryable") is not False:
        raise AssertionError("Scope escape lacks a nonretryable native path refusal")
    scoped = error.get("code") == "scoped_read_unavailable"
    invalid_path = error.get("code") == "read_failed" and error.get("message") == "invalid indexed source path"
    if not (scoped or invalid_path):
        raise AssertionError("Scope escape failed for another reason instead of the native path fence")
    if any(isinstance(row.get(key), list) and row[key] for row in objects(body)
           for key in ("hits", "files", "records", "ranking")):
        raise AssertionError("Scope escape returned evidence")


def verify_case_reply(tool, arguments, negative, envelope, index, secret):
    """Inspect real success/member failure without replacing the complete parity result."""
    outer_error = envelope.get("isError", False)
    if type(outer_error) is not bool:
        raise AssertionError("Native isError is not boolean")
    body = native_body(envelope, require_envelope=True)
    combined = body.get("schema") == "airk.combined-read/1"
    if combined:
        members = body.get("members")
        if not isinstance(members, list) or len(members) != 1 or members[0].get("index_id") != index:
            raise AssertionError("Selected case changed the exact fixture member")
        if body.get("partial") is not negative or body.get("truncated") is not False:
            raise AssertionError("Unexpected native member readiness or truncation")
        member = members[0]
        if member.get("is_error") is not negative or member.get("outcome") != ("failed" if negative else "complete"):
            raise AssertionError("Unexpected native member readiness or failure")
        leaves = [native_body(member["result"])]
        aggregate = body.get("error")
        if negative:
            if body.get("ranking") != []:
                raise AssertionError("Scope escape returned ranked evidence")
            if aggregate is not None and aggregate != {"code":"member_unavailable","retryable":False,"failed_members":[index]}:
                raise AssertionError("Unexpected aggregate refusal for scope escape")
            if outer_error != (aggregate is not None):
                raise AssertionError("Outer and aggregate native refusal disagree")
    else:
        leaves = [body]
        if outer_error != negative:
            raise AssertionError("Native positive/negative fixture assumption differs")
    if secret in json.dumps(envelope, ensure_ascii=False):
        raise AssertionError("Outside-source bytes escaped the fixture scope")
    if negative:
        if tool != "read_indexed_range" or not arguments.get("path", "").startswith("../"):
            raise AssertionError("Unknown negative fixture intent")
        for leaf in leaves:
            path_refusal(leaf)
    else:
        if outer_error or any(leaf.get("error") is not None for leaf in leaves):
            raise AssertionError("Positive native fixture read failed")
        if tool == "query_scope":
            if any(leaf.get("schema") != "airk.query-scope/1" for leaf in leaves):
                raise AssertionError("Native query_scope body differs")
        elif tool == "list_indexed_files":
            if not any(row.get("path") == "fixture.py" or (isinstance(row.get("files"), list) and "fixture.py" in row["files"])
                       for leaf in leaves for row in objects(leaf)):
                raise AssertionError("Fixture inventory is not ready")
        else:
            hits = [row for leaf in leaves for row in objects(leaf)
                    if isinstance(row.get("citation"), dict) and row["citation"].get("path") == "fixture.py"
                    and isinstance(row.get("text"), str)]
            if not any("rawexamplemarker" in row["text"] and (tool != "read_indexed_range" or "return 42" in row["text"]) for row in hits):
                raise AssertionError("Fixture source evidence is not ready")
    return int(outer_error)


def catalog_tools(catalog):
    if catalog.get("schema") != "airk.local-api/1" or catalog.get("contract_version") != 1:
        raise AssertionError("Raw API schema/contract differs")
    tools = catalog["tools"]
    if len({tool["name"] for tool in tools}) != len(tools):
        raise AssertionError("Duplicate raw API tool schema")
    return {tool["name"]: tool for tool in tools}


def verify_catalog(catalog, mcp_catalog):
    schemas = catalog_tools(catalog)
    raw = {name.removeprefix("airk_"): schema for name, schema in schemas.items()}
    mcp = {name.removeprefix("airk_"): schema for name, schema in mcp_catalog.items()
           if name.removeprefix("airk_") in READ_NAMES}
    mcp_read_count = sum(name.removeprefix("airk_") in READ_NAMES for name in mcp_catalog)
    mcp_extra = {name.removeprefix("airk_") for name in mcp_catalog} - READ_NAMES
    if (len(schemas) != len(READ_NAMES) or set(raw) != READ_NAMES or set(mcp) != READ_NAMES
            or mcp_read_count != len(READ_NAMES) or not mcp_extra <= NONREAD_MCP_NAMES):
        raise AssertionError("Complete raw/MCP read catalog is incomplete or duplicated")
    def values(rows):
        return {name: {key: value for key, value in schema.items() if key != "name"}
                for name, schema in rows.items()}
    if values(raw) != values(mcp):
        raise AssertionError("Complete raw/MCP tool schemas differ")
    return raw



def verify_http_refusal(status, body):
    if (status != 404 or not isinstance(body, dict) or body.get("schema") != "airk.local-api-error/1"
            or not isinstance(body.get("error"), dict) or body["error"].get("code") != "read_tool_not_found"):
        raise AssertionError("Unknown/mutation route did not return the native read_tool_not_found refusal")


def verify_relocated(previous, current):
    """The endpoint moved and restarted under the same installation authority."""
    before, after = previous, current
    if (type(before.get("generation")) is not int or type(after.get("generation")) is not int
            or before["generation"] <= 0 or after["generation"] <= before["generation"]):
        raise AssertionError("Endpoint generation did not advance across restart")
    if before["url"] == after["url"] or before["service_instance"] == after["service_instance"]:
        raise AssertionError("Endpoint relocation did not restart/relocate")
    for field in ("schema", "installation", "user", "namespace", "executable_sha256"):
        if before[field] != after[field]:
            raise AssertionError("Endpoint relocation changed the native authority")


def harness_identity():
    paths = [ROOT / "examples" / ("local_http_client" + suffix) for suffix in (".py", ".cjs", ".ps1")]
    paths += [Path(__file__).resolve(), ROOT / "scripts/check-service-clients.py", ROOT / "scripts/http_fixture.py"]
    return {path.relative_to(ROOT).as_posix(): hashlib.sha256(path.read_bytes()).hexdigest() for path in paths}


def qualify(runtime, report):
    selected = commands()  # Fail before native setup if a client is missing.
    inputs = harness_identity()
    receipt = {"schema": "airk-raw-example-qualification/1", "passed": False,
               "selected_clients": list(selected), "selected_cases": list(CASES), "observations": [], "endpoints": [], "attempts": [],
               "routes": ["GET /api/v1/tools", "POST /api/v1/tools/{name}"],
               "separate_required_coverage": ["GET /mcp session SSE native transport regression"],
               "normalization": "scripts/http_fixture.py parity_envelope: documented transport identities/timing only",
               "harness_inputs": inputs}
    report = report.resolve()
    if report.exists():
        raise FileExistsError("Qualification report already exists")
    fixture = None
    source_file = outside_file = None
    original = outside_original = None
    def source_observation():
        rows = {}
        for label, path, before in (("indexed", source_file, original), ("outside", outside_file, outside_original)):
            if path is not None and before is not None:
                after = path.read_bytes()
                rows[label] = {"before_sha256":hashlib.sha256(before).hexdigest(),
                               "after_sha256":hashlib.sha256(after).hexdigest(), "unchanged":after == before}
        return rows
    def save():
        report.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    try:
        with clients.owned_client_fixture() as directory:
            owner = Path(directory)
            receipt["fixture"] = str(owner)
            source, data = owner / "source", owner / "data"
            source.mkdir(); data.mkdir()
            source_file = source / "fixture.py"
            source_file.write_text("def rawexamplemarker():\n    return 42\n", encoding="utf-8")
            original = source_file.read_bytes()
            outside = owner / "other"
            outside.mkdir()
            outside_file = outside / "secret.py"
            secret = "outside_raw_http_scope_sentinel"
            outside_file.write_text(secret + "\n", encoding="utf-8")
            outside_original = outside_file.read_bytes()
            fixture = clients.Fixture(runtime, owner)
            with fixture:
                if not fixture.single_image:
                    raise AssertionError("Raw qualification requires the modern single-image runtime")
                receipt["runtime_manifest_sha256"] = hashlib.sha256((fixture.runtime / "airk-install.json").read_bytes()).hexdigest()
                receipt["compiled_source"] = json.loads((fixture.runtime / "airk-build.json").read_text())["source"]
                fixture.register("raw-example", source, data)
                fixture.job("raw-example", "index")
                index = fixture.scopes["raw-example"]["index_id"]
                receipt["read_scope"] = {"index_ids": [index]}
                previous = None
                for phase in ("initial", "changed_endpoint"):
                    endpoint = fixture.http_endpoint()
                    transport.validate_native_identity(endpoint, fixture.rpc("health")["observation"])
                    if previous is not None:
                        verify_relocated(previous, endpoint)
                    receipt["endpoints"].append({"phase": phase, "endpoint": endpoint})
                    network = transport.McpClient(endpoint, fixture.control, scope={"index_ids": [index]})
                    try:
                        network.send({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                            "protocolVersion": "2025-11-25", "capabilities": {},
                            "clientInfo": {"name": "raw-examples-parity", "version": "1"}}})
                        network.receive(1)
                        network.send({"jsonrpc": "2.0", "method": "notifications/initialized"})
                        network.send({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
                        mcp_catalog = {tool["name"]: tool for tool in network.receive(2)["result"]["tools"]}
                        catalog = network.api_catalog()
                        catalog_attempt = {"phase":phase,"raw":catalog,"mcp":mcp_catalog,
                                           "expected_read_names":sorted(READ_NAMES),"examples":{}}
                        receipt.setdefault("catalog_attempts", []).append(catalog_attempt)
                        save()
                        schemas = verify_catalog(catalog, mcp_catalog)
                        for name, (command, flags) in selected.items():
                            observed = invoke(command, flags, fixture.control, None, None, fixture.environment)
                            catalog_attempt["examples"][name] = observed
                            save()
                            verify_result(observed, catalog)
                            receipt["observations"].append({"phase": phase, "client": name, "kind": "catalog", **observed})
                            save()
                        for ordinal, (tool, arguments, negative) in enumerate(CASES, 10):
                            wire = transport.scoped_arguments(tool, arguments, {"index_ids":[index]})
                            request = {"jsonrpc":"2.0","id":ordinal,"method":"tools/call",
                                       "params":{"name":tool,"arguments":wire}}
                            attempt = {"phase":phase,"ordinal":ordinal,"tool":tool,"arguments":arguments,
                                       "expected":{"intent":"scope_escape" if negative else "positive", "index_id":index},
                                       "requests":{"raw":{"method":"POST","path":"/api/v1/tools/"+tool,"body":wire},
                                                   "mcp":request,"cli":{"tool":tool,"arguments":arguments,"index":index}},
                                       "examples":{}}
                            receipt["attempts"].append(attempt)
                            save()  # The exact original request/intent survives even dispatch failure.
                            if tool not in schemas:
                                raise AssertionError("Selected read is absent from the advertised catalog")
                            attempt["native_input_schema"] = schemas[tool]["inputSchema"]
                            save()
                            verify_case_arguments(attempt["native_input_schema"], wire)
                            baseline = network.api_read(tool, arguments)
                            attempt["raw"] = baseline
                            save()  # Full original native baseline precedes every assumption assertion.
                            expected_exit = verify_case_reply(tool, arguments, negative, baseline, index, secret)
                            attempt["expected"]["exit_code"] = expected_exit
                            network.send(request)
                            mcp = network.receive(ordinal)["result"]
                            attempt["mcp"] = mcp
                            save()
                            cli_code, cli_envelope = fixture.open_call("raw-example", tool, arguments)
                            attempt["cli"] = {"exit_code":cli_code,"body":cli_envelope}
                            save()
                            if cli_code != expected_exit:
                                raise AssertionError("CLI exit disagrees with the verified native result")
                            if not (transport.parity_envelope(baseline) == transport.parity_envelope(mcp) == transport.parity_envelope(cli_envelope)):
                                raise AssertionError("Complete raw/MCP/CLI results differ")
                            receipt["observations"].append({"phase": phase, "kind": "canonical_parity", "tool": tool, "arguments": arguments,
                                                            "raw": baseline, "mcp": mcp, "cli": cli_envelope})
                            for name, (command, flags) in selected.items():
                                observed = invoke(command, flags, fixture.control, tool, arguments, fixture.environment, index=index)
                                attempt["examples"][name] = observed
                                save()
                                verify_result(observed, baseline, negative, expected_exit=expected_exit)
                                receipt["observations"].append({"phase": phase, "client": name, "tool": tool, "arguments": arguments, **observed})
                                save()
                        # U110: a workspace with no stored default is refused scope_required on every surface.
                        tool, arguments = SCOPE_CASE
                        workspace = str(owner)
                        scope_attempt = {"phase":phase,"tool":tool,"arguments":arguments,"workspace":workspace,
                                         "expected":"scope_required","examples":{}}
                        receipt.setdefault("scope_attempts", []).append(scope_attempt)
                        save()
                        baseline = network.api_read(tool, {**arguments, "workspace": workspace})
                        scope_attempt["raw"] = baseline
                        save()
                        network.send({"jsonrpc": "2.0", "id": 30, "method": "tools/call",
                                      "params": {"name": tool, "arguments": {**arguments, "workspace": workspace}}})
                        mcp = network.receive(30)["result"]
                        scope_attempt["mcp"] = mcp
                        save()
                        cli_code, cli_envelope = fixture.open_call("raw-example", tool, arguments, workspace=workspace)
                        scope_attempt["cli"] = {"exit_code":cli_code,"body":cli_envelope}
                        save()
                        if cli_code != 1:
                            raise AssertionError("CLI scope_required exit differs")
                        for envelope in (baseline, mcp, cli_envelope):
                            clients.scope_refusal(envelope)
                        if not (transport.parity_envelope(baseline) == transport.parity_envelope(mcp) == transport.parity_envelope(cli_envelope)):
                            raise AssertionError("Complete raw/MCP/CLI scope_required refusals differ")
                        receipt["observations"].append({"phase": phase, "kind": "scope_required", "tool": tool, "workspace": workspace,
                                                        "arguments": arguments, "raw": baseline, "mcp": mcp, "cli": cli_envelope})
                        for name, (command, flags) in selected.items():
                            observed = invoke(command, flags, fixture.control, tool, arguments, fixture.environment, workspace=workspace)
                            scope_attempt["examples"][name] = observed
                            save()
                            verify_result(observed, baseline, True)
                            receipt["observations"].append({"phase": phase, "client": name, "tool": tool, "arguments": arguments,
                                                            "workspace": workspace, **observed})
                            save()
                        for tool in ("missing_fixture_tool", "index"):
                            http_attempt = {"phase":phase,"tool":tool,"arguments":{},"expected":{"status":404,"schema":"airk.local-api-error/1","code":"read_tool_not_found"},"examples":{}}
                            receipt.setdefault("http_attempts", []).append(http_attempt)
                            save()
                            try:
                                network.api_read(tool, {})
                            except transport.HttpRefused as refused:
                                baseline = refused.body
                                http_attempt["evidence"] = refused.evidence()
                                save()
                                verify_http_refusal(refused.status, baseline)
                                receipt["observations"].append({"phase": phase, "kind": "http_refusal", "tool": tool,
                                                                "evidence": refused.evidence()})
                            else:
                                raise AssertionError("Unknown or mutation tool was admitted by the raw API")
                            for name, (command, flags) in selected.items():
                                observed = invoke(command, flags, fixture.control, tool, {}, fixture.environment, index=index)
                                http_attempt["examples"][name] = observed
                                save()
                                verify_result(observed, baseline, True)
                                receipt["observations"].append({"phase": phase, "client": name, "tool": tool, "arguments": {}, **observed})
                                save()
                    finally:
                        network.close()
                    if phase == "initial":
                        previous = endpoint
                        fixture.close()  # Canonical one-dispatch no-force Stop, retaining its native receipt.
                        receipt["intermediate_stop"] = fixture.managed_stop
                        with socket.socket() as occupant:
                            if os.name == "nt":
                                occupant.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
                            occupant.bind(("127.0.0.1", urlsplit(previous["url"]).port)); occupant.listen()
                            # Start can take effect before an uncertain reply. Invalidate
                            # the old Stop receipt before dispatch, so teardown cannot
                            # report an earlier process's cleanup as this one.
                            fixture.managed_stop = None
                            fixture.managed_health = None
                            # `runtime start` is a U93 interim operation of the service image.
                            started = fixture.service_run("runtime", "start", "--install-dir", fixture.install)
                            receipt["ordinary_start"] = json.loads(started.stdout)
                            fixture.managed_health = fixture.rpc("health")["observation"]
                            fresh = fixture.http_endpoint()
                            if fresh["url"] == previous["url"]:
                                raise AssertionError("Occupied saved endpoint was reused")
                            occupant.setblocking(False)
                            try:
                                peer, _ = occupant.accept()
                            except BlockingIOError:
                                receipt["occupant_contacted"] = False
                            else:
                                peer.close()
                                raise AssertionError("Native relocation contacted the foreign endpoint")
                receipt["source_observations"] = source_observation()
                if not all(row["unchanged"] for row in receipt["source_observations"].values()):
                    raise AssertionError("Raw client fixture source changed")
                receipt["source_preserved"] = True
            receipt["native_stop"] = fixture.managed_stop
            receipt["native_stop_complete"] = fixture.managed_stop is not None
            receipt["selected_observation_count"] = len(receipt["observations"])
            # Per phase: catalogs, each case, the scope_required refusal and two HTTP refusals.
            receipt["expected_observation_count"] = 2 * (len(selected) + (len(CASES) + 3) * (1 + len(selected)))
            if receipt["selected_observation_count"] != receipt["expected_observation_count"]:
                raise AssertionError("Raw example campaign did not execute every selected observation")
            receipt["harness_inputs_unchanged"] = inputs == harness_identity()
            if not receipt["harness_inputs_unchanged"]:
                raise AssertionError("Consumed raw example/harness inputs changed during qualification")
            receipt["passed"] = receipt["native_stop_complete"] and receipt["selected_observation_count"] > 0
    except BaseException as error:
        receipt["failure_type"] = type(error).__name__
        if isinstance(error, transport.HttpResponseError):
            receipt["failure_evidence"] = error.evidence()
        receipt["failure_message"] = str(error)[:4096]
        receipt["native_stop"] = fixture.managed_stop if fixture is not None else None
        receipt["native_stop_complete"] = fixture is not None and fixture.managed_stop is not None
        try:
            receipt["source_observations"] = source_observation()
            receipt["source_preserved"] = bool(receipt["source_observations"]) and all(row["unchanged"] for row in receipt["source_observations"].values())
        except OSError as source_error:
            receipt["source_observation_error"] = {"type":type(source_error).__name__,"message":str(source_error)}
        raise
    finally:
        save()
    return receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime-dir", type=Path, required=True)
    parser.add_argument("--report", type=Path, required=True)
    args = parser.parse_args()
    result = qualify(args.runtime_dir, args.report)
    print(json.dumps({"passed": result["passed"], "selected_observation_count": result["selected_observation_count"], "report": str(args.report)}))


if __name__ == "__main__":
    main()
