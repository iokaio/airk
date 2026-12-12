# SPDX-License-Identifier: Apache-2.0
"""Smoke-test one container, two collections and persistence using only public fixtures."""
import argparse
from copy import deepcopy
import hashlib
import re
import importlib.util
import json
import queue
from pathlib import Path, PurePosixPath
import subprocess
import sys
import threading
import time
import uuid


spec = importlib.util.spec_from_file_location("service_clients", Path(__file__).with_name("check-service-clients.py"))
clients = importlib.util.module_from_spec(spec)
spec.loader.exec_module(clients)
spec = importlib.util.spec_from_file_location("combined_evidence", Path(__file__).with_name("combined_evidence.py"))
combined = importlib.util.module_from_spec(spec)
spec.loader.exec_module(combined)
spec = importlib.util.spec_from_file_location("test_time", Path(__file__).with_name("test_time.py"))
test_time = importlib.util.module_from_spec(spec)
spec.loader.exec_module(test_time)


def identifier(value, prefix="", length=32):
    assert isinstance(value, str) and re.fullmatch(re.escape(prefix) + "[0-9a-f]{" + str(length) + "}", value), value
    return value


def reviewed_fixture(rpc, collection, *, open_read=False):
    """Review native setup and select a scoped read for the runtime contract."""
    source, data = "/workspaces/" + collection, "/data/indexes/" + collection
    def key():
        response = rpc("request_epoch")
        assert response["status"] == "request_epoch", response
        epoch = response["epoch"]
        # A fresh registry initializes its signed SQLite request epoch at zero.
        assert type(epoch) is int and 0 <= epoch <= (1 << 63) - 1, response
        return {"namespace": identifier(response["namespace"]), "epoch": epoch, "nonce": uuid.uuid4().hex}
    context = uuid.uuid4().hex + uuid.uuid4().hex
    descriptor = rpc({"catalog_host_context": {"key": context, "expected_catalog_revision": None}})["descriptor"]
    namespace = identifier(descriptor["namespace"])
    revision = descriptor["catalog_revision"]
    selection = {"key": key(), "expected_catalog_revision": revision, "name": "Container " + collection,
                 "primary_root": source, "data_root": data, "collection": collection,
                 "additional_roots": [], "setup_watch": False}
    assert selection["key"]["namespace"] == namespace
    review = rpc({"catalog_index_setup_draft": {"selection": selection}})
    assert review["status"] == "catalog_index_setup_draft", review
    draft = review["draft"]
    assert draft["schema"] == 1 and draft["request"]["key"] == selection["key"]
    request = draft["request"]
    assert request["expected_catalog_revision"] == revision and request["setup_watch"] is False
    registration = request["registration"]
    assert (registration["root"], registration["data_root"], registration["collection"]) == (source, data, collection)
    identifier(registration["binding"], length=64)
    assert request["sources"] == [{"canonical_path": source, "aliases": [], "owner": True}], request
    assert draft["storage_action"] in ("create_missing_leaf", "claim_existing_empty_storage"), draft
    identifier(draft["review_digest"], length=64)
    setup = rpc({"catalog_index_setup_apply": {"draft": draft}})
    assert setup["status"] == "catalog_index_setup_applied", setup
    receipt = setup["receipt"]
    assert receipt["schema"] == 1 and receipt["stage"] == "ready" and receipt["request"] == request, receipt
    identifier(receipt["request_digest"], length=64)
    index = identifier(receipt["index_id"], "idx_")
    assert len(receipt["source_ids"]) == 1
    source_id = identifier(receipt["source_ids"][0], "src_")
    revision = receipt["catalog_revision"]
    project = "prj_" + uuid.uuid4().hex
    def apply(operation):
        nonlocal revision
        intent = {"caller": uuid.uuid4().hex, "key": key(), "expected_catalog_revision": revision, "operation": operation}
        assert intent["key"]["namespace"] == namespace
        preview = rpc({"catalog_preview": {"request": intent}})
        assert preview["status"] == "catalog_preview", preview
        assert preview["preview"]["operation"] == intent["operation"] and preview["preview"]["catalog_revision"] == revision
        identifier(preview["preview"]["request_digest"], length=64)
        identifier(preview["preview_digest"], length=64)
        response = rpc({"catalog_apply": {"request": intent, "preview_digest": preview["preview_digest"]}})
        assert response["status"] == "catalog_applied", response
        applied = response["receipt"]
        assert (applied["caller"] == intent["caller"] and applied["key"] == intent["key"]
                and applied["request_digest"] == preview["preview"]["request_digest"]), response
        if applied["authority_fence_required"]:
            fenced = response["fenced_receipt"]
            assert fenced["request"] == intent and fenced["metadata"] == applied
            assert fenced["preview_digest"] == preview["preview_digest"]
            identifier(fenced["prepared_digest"], length=64)
            proof = fenced["proof"]
            identifier(proof["plan_digest"], length=64)
            identifier(proof["service"])
            assert type(proof["gate_generation"]) is int and proof["gate_generation"] > 0
            assert isinstance(proof["confirmations"], list)
            # Native admission authenticates acknowledgements/reaping. Preserve
            # that complete proof; a boolean flag alone is not a fenced receipt.
            assert all(item["method"] in ("native_scope_ack", "native_worker_reap") and isinstance(item["target"], dict)
                       for item in proof["confirmations"])
        revision = response["receipt"]["catalog_revision"]
        return response
    apply({"operation": "create_project", "id": project, "name": "Container " + collection + " set"})
    membership = {"project_id": project, "index_id": index, "revision": 1,
                  "scope": [{"source_root_id": source_id, "kind": "subtree", "path": ""}]}
    joined = apply({"operation": "set_membership", "membership": membership,
                   "expected_scope_revision": 1, "expected_membership_revision": None})
    assert joined["receipt"]["authority_fence_required"] is True, joined
    scope = {"collection": collection, "registration": registration, "source_id": source_id, "membership": membership}
    if open_read:
        # Schema 4 uses the current named-index read contract. Reviewed grants
        # belong to the retained predecessor runtime.
        scope.update(open_read=True, selection={"schema": 1, "context_key": context, "namespace": namespace,
                    "expected_catalog_revision": revision, "project_ids": [project], "index_ids": [index]})
        return scope
    descriptor = rpc({"catalog_host_context": {"key": context, "expected_catalog_revision": revision}})["descriptor"]
    assert descriptor["namespace"] == namespace and descriptor["catalog_revision"] == revision
    grant_review = rpc({"catalog_grant_draft": {"context_key": context, "selection": {"key": key(),
        "expected_catalog_revision": revision, "project_ids": [project], "index_ids": [index]}}})
    assert grant_review["status"] == "catalog_grant_draft", grant_review
    grant = grant_review["draft"]
    intent = grant["request"]
    assert intent["expected_catalog_revision"] == revision and intent["key"]["namespace"] == namespace
    frozen = intent["operation"]["grant"]
    grant_id = identifier(frozen["id"], "grt_")
    assert intent["operation"]["operation"] == "create_grant" and frozen["revision"] == 1 and frozen["revoked"] is False, frozen
    assert frozen["host"] == descriptor["host"]
    assert len(frozen["memberships"]) == 1 and frozen["memberships"][0]["membership"] == membership, frozen
    granted = rpc({"catalog_apply": {"request": intent, "preview_digest": grant["preview_digest"]}})
    assert granted["status"] == "catalog_applied", granted
    applied = granted["receipt"]
    assert (applied["caller"] == intent["caller"] and applied["key"] == intent["key"]
            and applied["request_digest"] == grant["preview"]["request_digest"]), granted
    selected = {"schema": 1, "context_key": context, "namespace": namespace,
                "expected_catalog_revision": granted["receipt"]["catalog_revision"], "grant_id": grant_id,
                "expected_grant_revision": frozen["revision"], "project_ids": [project], "index_ids": [index]}
    return {**scope, "selection": selected}


def catalog_snapshot(rpc, scope):
    selected = scope["selection"]
    descriptor = rpc({"catalog_host_context": {"key": selected["context_key"], "expected_catalog_revision": None}})["descriptor"]
    assert descriptor["namespace"] == selected["namespace"]
    revision = descriptor["catalog_revision"]
    entities = [("index", selected["index_ids"][0]), ("project", selected["project_ids"][0])]
    if not scope.get("open_read"):
        entities.append(("grant", selected["grant_id"]))
    result = {}
    for kind, identity in entities:
        detail = rpc({"catalog_detail": {"entity": {"kind": kind, "id": identity}, "expected_catalog_revision": revision}})["detail"]
        assert detail["namespace"] == selected["namespace"] and detail["revision"] == revision and detail["item"]["kind"] == kind, detail
        result[kind] = detail["item"]["value"]
    assert result["index"]["backing"] == scope["registration"]
    page = rpc({"catalog_page": {"request": {"kind": "memberships", "project_id": selected["project_ids"][0],
        "index_id": selected["index_ids"][0], "after": None, "expected_catalog_revision": revision, "limit": 16, "max_bytes": 48000}}})["page"]
    assert page["namespace"] == selected["namespace"] and page["revision"] == revision and page["continuation"] is None
    assert len(page["items"]) == 1 and page["items"][0]["value"] == scope["membership"], page
    result["memberships"] = page["items"]
    return result


def validate_delivery(value, scope):
    """Authenticate the full raw body before any derived assertion/normalization."""
    delivery = value["delivery_observation"]
    assert delivery["digest_basis"] == "canonical_body_without_delivery_observation", delivery
    receipt = delivery["receipt"]
    body = deepcopy(value)
    del body["delivery_observation"]
    assert receipt["result_digest"] == combined.framed_digest("airk/combined-delivery-result/1", body), receipt
    assert receipt["schema"] == 1 and receipt["namespace"] == scope["selection"]["namespace"]
    assert receipt["catalog_revision"] >= scope["selection"]["expected_catalog_revision"]
    identifier(receipt["service_instance"])
    identifier(receipt["scope_identity"], length=64)
    return receipt


def selected_scope(value, scope):
    selected = value["selection"]
    expected = scope["selection"]
    assert selected["project_ids"] == expected["project_ids"] and selected["index_ids"] == expected["index_ids"], selected
    assert selected["grant_id"] == expected["grant_id"] and selected["grant_revision"] == expected["expected_grant_revision"], selected
    identifier(selected["identity"], length=64)
    return selected


def member_result(value, scope, allow_unpublished=False):
    if scope.get("open_read"):
        assert value.get("read_scope") == {"source": "named", "index_ids": scope["selection"]["index_ids"]}, value
        assert value["collection"] == scope["collection"], value
        if value.get("publication") is not None or not allow_unpublished:
            token = value["publication"]["token"]
            assert re.fullmatch(r"airk-r1:[0-9a-f]{32}:[1-9][0-9]*:[0-9a-f]{64}", token), value
        return value
    assert value["schema"] == "airk.combined-read/1", value
    receipt = validate_delivery(value, scope)
    selected = selected_scope(value, scope)
    assert receipt["scope_identity"] == selected["identity"] == value["publication_vector"]["authority"]
    index = scope["selection"]["index_ids"][0]
    assert len(value["members"]) == 1 and len(value["publication_vector"]["members"]) == 1
    member = value["members"][0]
    assert member["index_id"] == index and member["outcome"] == "complete" and member["is_error"] is False, member
    assert value["publication_vector"]["members"][0]["index_id"] == index
    allocation = member["allocation"]
    assert allocation["index_id"] == index and 0 < allocation["limit"] <= 100 and 0 < allocation["max_bytes"] <= 65536
    assert 0 < allocation["deadline_ms"] <= 30000
    result = combined.member_result(value, index)
    assert result["collection"] == scope["collection"]
    if result.get("publication") is not None or not allow_unpublished:
        combined.publication(value, result["publication"], index)
    return result


def query_scope(value, scope, view):
    if scope.get("open_read"):
        assert value["schema"] == "airk.query-scope/1", value
        assert value.get("read_scope") == {"source": "named", "index_ids": scope["selection"]["index_ids"]}, value
        assert value["mode"] == "frozen_single_index", value
        assert value["observed_selection"] == {
            "project_ids": scope["selection"]["project_ids"],
            "index_ids": scope["selection"]["index_ids"],
        }, value
        return value
    assert value["schema"] == "airk.query-scope/1" and value["mode"] == "reviewed_grant" and value["view"] == view, value
    selected = selected_scope(value, scope)
    receipt = validate_delivery(value, scope)
    assert receipt["scope_identity"] == selected["identity"] == value["scope_identity"]
    assert value["grant"] == {"id": scope["selection"]["grant_id"], "revision": scope["selection"]["expected_grant_revision"]}
    assert value["truncated"] is False and value["cursor"] is None and value["count"] == len(value["items"]) == 1
    item = value["items"][0]
    if view != "indexes":
        assert item["project_id"] == scope["selection"]["project_ids"][0]
    if view == "projects":
        assert item["index_ids"] == scope["selection"]["index_ids"]
    elif view == "indexes":
        assert item["index_id"] == scope["selection"]["index_ids"][0] and item["membership"]["membership"] == scope["membership"]
    else:
        assert item["index_id"] == scope["selection"]["index_ids"][0] and item["source_root_id"] == scope["source_id"]
        assert item["original_root"] == scope["registration"]["root"] and item["scope"] == scope["membership"]["scope"]
    return value


# These are transport-generated request IDs, dated observations and elapsed
# allowances. No scope, revision, budget count/bytes, retry or evidence field is omitted.
TIMING_FIELDS = {"request_id", "observed_unix_ms", "observed_from_unix_ms", "observed_to_unix_ms", "cache_age_ms", "cached", "elapsed_ms"}

def parity_value(value):
    if isinstance(value, list):
        return [parity_value(item) for item in value]
    if not isinstance(value, dict):
        return value
    result = {key: parity_value(item) for key, item in value.items() if key not in TIMING_FIELDS}
    if isinstance(result.get("allocation"), dict):
        result["allocation"]["deadline_ms"] = 0
    if isinstance(result.get("delivery_observation"), dict):
        result["delivery_observation"]["receipt"].pop("result_digest", None)
    return result


def logical_result(raw, scope, refused=False):
    """A full logical comparison copy; complete original dictionaries/proofs are retained."""
    if scope.get("open_read"):
        if not refused:
            if raw.get("schema") == "airk.query-scope/1":
                query_scope(raw, scope, raw.get("view"))
            else:
                member_result(raw, scope)
        return parity_value(raw)
    if raw.get("schema") != "airk.combined-read/1":
        if not refused:
            query_scope(raw, scope, raw["view"])
        elif "delivery_observation" in raw:
            validate_delivery(raw, scope)
        return parity_value(raw)
    if refused:
        validate_delivery(raw, scope); selected_scope(raw, scope)
        assert len(raw["members"]) == 1 and raw["members"][0]["index_id"] == scope["selection"]["index_ids"][0]
        assert raw["members"][0]["is_error"] is True
    else:
        member_result(raw, scope)
    logical = deepcopy(raw)
    for member in logical["members"]:
        member["result"] = combined.member_result(raw, member["index_id"])
    for rank in logical.get("ranking", []):
        rank["origin"] = combined.ranked_origin(raw, rank)
    logical.pop("shared_values", None)
    return parity_value(logical)


def docker(*args, check=True, timeout=60, input=None):
    result = subprocess.run(["docker", *args], check=False, text=True, input=input,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=timeout)
    if check and result.returncode:
        print(result.stderr[-4096:], file=sys.stderr, flush=True)
        result.check_returncode()
    return result


def open_container_endpoint(name, control, records):
    """Read the protected endpoint inside its real container namespace; no enrollment."""
    path = str(PurePosixPath(control) / "http-1" / "endpoint.json")
    response = docker("exec", name, "cat", path)
    endpoint = json.loads(response.stdout)
    records.append({"transport": "tokenless_endpoint", "path": path, "endpoint": endpoint})
    return endpoint


def validate_predecessor_enrollment(connection, selection, connection_id):
    """The schema-2 predecessor enrollment names this exact connection and selection.

    Local trust plan C retired its credential and CA files: nothing here or in
    the test client reads them. A predecessor still publishes an `https`
    endpoint, which the plain-HTTP client refuses (fail closed)."""
    if connection.get("schema") != 1 or connection.get("connection_id") != connection_id:
        raise ValueError("native HTTP enrollment identity changed")
    def same(wanted, actual):
        if isinstance(wanted, dict):
            return isinstance(actual, dict) and wanted.keys() == actual.keys() and all(
                (type(wanted[key]) is int and type(actual[key]) is int and actual[key] >= wanted[key])
                if key == "expected_catalog_revision" else same(wanted[key], actual[key]) for key in wanted)
        if isinstance(wanted, list):
            return isinstance(actual, list) and len(wanted) == len(actual) and all(same(a, b) for a, b in zip(wanted, actual))
        return type(wanted) is type(actual) and wanted == actual
    if not same(selection, connection.get("selection")):
        raise ValueError("native HTTP enrollment changed immutable selection")
    return connection


def enroll_container_http(name, install, control, selection, identifier, records):
    """Submit the schema-2 predecessor's enrollment with an owned input file."""
    until = time.monotonic() + 60
    payload = json.dumps(selection, separators=(",", ":"))
    assert len(payload.encode()) <= 49152
    path = str(PurePosixPath(control) / "http-1" / ("fixture-selection-" + uuid.uuid4().hex + ".json"))
    writer = "import os,sys; f=os.open(sys.argv[1],os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600); s=os.fdopen(f,'wb'); s.write(sys.stdin.buffer.read(49153)); s.close()"
    command = ["docker", "exec", "-i", name, "python3", "-c", writer, path]
    record = {"transport":"native_http_setup_input", "command":command, "selection":selection,
              "connection_id":identifier, "client":"unknown", "install_dir":install, "selection_file":path}
    records.append(record)
    result = subprocess.run(command, input=payload, text=True, capture_output=True, timeout=clients.remaining(until,60))
    record.update(exit_code=result.returncode, stdout=result.stdout, stderr=result.stderr)
    result.check_returncode()
    try:
        native = ["airk", "runtime", "http-connection", "--install-dir", install,
                  "--selection-file", path, "--connection-id", identifier, "--client", "unknown"]
        record["native_command"] = native
        response = docker("exec", name, *native, timeout=clients.remaining(until,60))
        record["enrollment"] = {"exit_code":response.returncode,"stdout":response.stdout,"stderr":response.stderr}
        connection = json.loads(response.stdout)
        return validate_predecessor_enrollment(connection, selection, identifier)
    finally:
        cleanup = "import os,sys,hashlib; p=sys.argv[1]; f=os.open(p,os.O_RDONLY|os.O_NOFOLLOW); m=os.fstat(f); b=os.read(f,49153); n=os.stat(p,follow_symlinks=False); assert m.st_uid==os.getuid() and m.st_nlink==1 and (m.st_dev,m.st_ino)==(n.st_dev,n.st_ino) and hashlib.sha256(b).hexdigest()==sys.argv[2]; os.unlink(p); os.close(f)"
        docker("exec",name,"python3","-c",cleanup,path,hashlib.sha256(payload.encode()).hexdigest(),timeout=5)


def verify_image_health(health, pair, manifest_sha256, build):
    assert health["version"] == pair["version"], health
    assert health["protocol"] == pair["i1_protocol"], health
    assert health["executable_sha256"] == pair["airk_sha256"], health
    assert health["runtime_sha256"] == manifest_sha256, health
    assert health["build_error"] is None and health["build"] == build, health
    identifier(health["instance"])


def verify_split_image(name, install, pair, health):
    """Check the managed image pin through its sealed payload and live binaries."""
    manifest_path = "/usr/lib/airk/airk-install.json"
    notices_path = "/usr/lib/airk/notices/inventory.json"
    hashes = docker("exec", name, "sha256sum", manifest_path, notices_path).stdout.splitlines()
    digests = {}
    for path, line in zip((manifest_path, notices_path), hashes, strict=True):
        digest, observed_path = line.split("  ", 1)
        assert observed_path == path, line
        digests[path] = identifier(digest, length=64)

    manifest = json.loads(docker("exec", name, "cat", manifest_path).stdout)
    assert manifest["schema"] == 2 and pair["os"] == "linux", manifest
    assert all(manifest[key] == pair[key] for key in ("version", "os", "arch")), manifest
    assert manifest["files"]["airksvc"] == pair["airk_sha256"], pair
    assert manifest["files"]["airk"] == pair["airkctl_sha256"], pair
    assert pair["airk_sha256"] != pair["airkctl_sha256"], pair
    assert manifest["files"]["notices/inventory.json"] == digests[notices_path], manifest

    receipt = json.loads(docker("exec", name, "cat", "/usr/lib/airk/airk-build.json").stdout)
    assert receipt["schema"] == 3 and receipt["runtime"] == pair, receipt
    build = {"profile": receipt["profile"], "rustc": receipt["rustc"],
             "source_files": receipt["source"]["files"], "source_sha256": receipt["source"]["sha256"]}
    manifest_sha256 = digests[manifest_path]
    verify_image_health(health, pair, manifest_sha256, build)

    policy_path = str(PurePosixPath(install) / "managed-runtime.json")
    policy = json.loads(docker("exec", name, "cat", policy_path).stdout)
    assert policy["schema"] == 1 and policy["source"] == "/usr/lib/airk", policy
    assert policy["install"] == install and policy["lifecycle"] == "external", policy
    assert policy["approval"] == {"schema": 1, "manifest_sha256": manifest_sha256,
                                  "version": pair["version"], "verification_basis": "trusted_distribution"}, policy
    assert policy["executable_sha256"] == pair["airk_sha256"], policy

    cli = json.loads(docker("exec", name, "airk", "version", "--output", "json").stdout)
    assert cli["schema"] == "airkctl-version/1" and cli["version"] == pair["version"], cli
    assert cli["i1_protocol"] == pair["i1_protocol"] and cli["i2_contract"] == pair["i2_contract"], cli
    assert cli["executable_sha256"] == pair["airkctl_sha256"], cli
    return {"pair": pair, "manifest_sha256": manifest_sha256, "notices_sha256": digests[notices_path],
            "build": build, "managed_policy": policy, "health": health, "cli": cli}


def owned_container(name, token, *, timeout=60):
    observed = docker("inspect", name, check=False, timeout=timeout)
    if observed.returncode:
        if any(observed.stderr.strip().endswith(f"No such {kind}: {name}") for kind in ("container", "object")):
            return None
        observed.check_returncode()
    container = json.loads(observed.stdout)[0]
    if (container["Config"].get("Labels") or {}).get("io.airk.fixture") != token:
        raise RuntimeError("Container ownership changed; preserved foreign container")
    return container["Id"]


def report_container_failure(name, token, control=None, projects=()):
    """Collect bounded diagnostics from the verified public fixture before cleanup."""
    try:
        identity = owned_container(name, token, timeout=5)
    except Exception:
        print("Container diagnostics unavailable: could not verify fixture ownership.", file=sys.stderr, flush=True)
        return
    if identity is None:
        print("Container diagnostics unavailable: fixture container absent.", file=sys.stderr, flush=True)
        return

    state = "exit code unavailable"
    try:
        observed = docker("inspect", "--format", "{{.State.Running}} {{.State.ExitCode}}",
                          identity, check=False, timeout=5)
        status = re.fullmatch(r"(true|false) ([0-9]{1,10})", observed.stdout.strip())
        if observed.returncode == 0 and status:
            state = "exit code unavailable while running" if status[1] == "true" else f"exit code {status[2]}"
    except Exception:
        pass
    print(f"Container state ({state}).", file=sys.stderr, flush=True)

    diagnostic_tail("Container log tail", token, "logs", "--tail", "24", identity)
    if control is None:
        return
    service = ("exec", identity, "airk", "service")
    diagnostic_tail("AIRK service log tail", token, *service, "logs", "--runtime-dir",
                    control, "--limit", "24", "--format", "text")
    diagnostic_tail("AIRK service status", token, *service, "status", "--runtime-dir",
                    control, "--output", "json")
    rpc = ("exec", "-i", identity, "airk", "service", "rpc", "--runtime-dir", control, "--stdin")
    diagnostic_tail("AIRK resource admission", token, *rpc, input=json.dumps("resources"))
    if projects:
        diagnostic_tail("AIRK worker admission", token, *rpc,
                        input=json.dumps({"workers": {"projects": projects}}))


def diagnostic_tail(label, token, *command, input=None):
    try:
        result = docker(*command, check=False, timeout=5, input=input)
    except Exception:
        print(f"{label} unavailable.", file=sys.stderr, flush=True)
        return
    if result.returncode:
        print(f"{label} exited {result.returncode}.", file=sys.stderr, flush=True)

    # The fixture sends only public inputs and no credentials. Suppress
    # credential-bearing lines and prevent log text from issuing CI commands.
    sensitive = re.compile(
        r"\b(?:authorization|bearer|cookies?|credentials?|password|passwd|secret|"
        r"token|api[_ -]?key|private[_ -]?key)\b|://[^/\s]+@",
        re.IGNORECASE,
    )
    tail = []
    remaining = 4096
    for line in reversed((result.stdout + "\n" + result.stderr).splitlines()):
        if not line:
            continue
        line = "".join(char for char in line if char.isprintable())
        if sensitive.search(line) or token in line:
            line = "[credential-bearing line omitted]"
        if len(line) > 4090:
            line = "[overlong line omitted]"
        rendered = "  | " + line + "\n"
        remaining -= len(rendered.encode("utf-8"))
        if remaining < 0:
            break
        tail.append(rendered)
    print(f"{label}:", file=sys.stderr)
    print("".join(reversed(tail)) or "  | (empty)\n", end="", file=sys.stderr, flush=True)


def remove_owned_container(name, token):
    identity = owned_container(name, token)
    if identity is None:
        return
    result = docker("rm", "--force", identity, check=False)
    if result.returncode and not result.stderr.strip().endswith(f"No such container: {identity}"):
        result.check_returncode()


def shutdown_container(identity):
    # The image execs airksvc as PID 1, which drains on SIGINT.
    docker("kill", "--signal", "SIGINT", identity)
    code = int(docker("wait", identity).stdout.strip())
    assert code == 0, f"Container {identity} exited {code} after SIGINT"
    return {"container": identity, "signal": "SIGINT", "exit_code": code}


def check_stdio(name, install, scope, cli_tool, catalog, records):
    selector = json.dumps(scope["selection"])
    process = subprocess.Popen(["docker", "exec", "-i", name, "airk", "--service-install-dir", install,
                                "--combined-session", selector, "mcp"], stdin=subprocess.PIPE,
                               stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    responses = queue.Queue()
    threading.Thread(target=lambda: [responses.put(line) for line in process.stdout], daemon=True).start()
    serial = 0
    def exchange(method, params, timeout=60):
        nonlocal serial
        serial += 1
        message = {"jsonrpc": "2.0", "id": serial, "method": method, "params": params}
        record = {"transport": "stdio", "input": message}; records.append(record)
        process.stdin.write(json.dumps(message) + "\n"); process.stdin.flush()
        deadline = time.monotonic() + timeout
        for _ in range(10):
            reply = json.loads(responses.get(timeout=clients.remaining(deadline, timeout)))
            if reply.get("id") == serial:
                record["output"] = reply
                assert "error" not in reply, reply
                return reply["result"]
        raise AssertionError("No matching MCP response")
    try:
        def notify(message):
            process.stdin.write(json.dumps(message) + "\n"); process.stdin.flush()
        check_mcp(exchange, notify, scope, cli_tool, catalog, records)
    finally:
        process.stdin.close()
        try: process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill(); process.wait(timeout=10)


def mcp_catalog(exchange, notify):
    initialized = exchange("initialize", {"protocolVersion": "2025-11-25", "capabilities": {},
        "clientInfo": {"name": "airk-container-check", "version": "1"}})
    assert initialized["serverInfo"]["name"] == "airk"
    notify({"jsonrpc": "2.0", "method": "notifications/initialized"})
    return exchange("tools/list", {})["tools"]


def check_mcp(exchange, notify, scope, cli_tool, catalog, records):
    tools = mcp_catalog(exchange, notify)
    names = [tool["name"] for tool in tools]
    assert len(names) == len(clients.MCP_TOOLS) and set(names) == clients.MCP_TOOLS, names
    native = {tool["name"].removeprefix("airk_"): tool for tool in catalog}
    assert len(catalog) == len(clients.TOOLS), "Native catalog contains duplicate or extra entries"
    assert set(native) == {name.removeprefix("airk_") for name in clients.TOOLS}
    for tool in tools:
        if tool["name"] in native:
            assert tool["inputSchema"] == native[tool["name"]]["inputSchema"], tool["name"]
    for tool_name, arguments in evidence_requests(scope):
        expected = cli_tool(tool_name, arguments)
        def read(until):
            return exchange("tools/call", {"name": tool_name.removeprefix("airk_"),
                "arguments": named_read_arguments(scope, tool_name, arguments)}, clients.remaining(until, 60))
        envelope, _ = clients.read_envelope(read, time.monotonic() + 60)
        assert envelope.get("isError") is not True, envelope
        actual = clients.tool_value(envelope)
        assert logical_result(actual, scope) == logical_result(expected, scope), tool_name
    # Deliberately refused exact input: no retry, even if an envelope looks transient.
    expected_denial = cli_tool("airk_read_file", OUTSIDE_READ)
    denied = exchange("tools/call", {"name": "read_file", "arguments": OUTSIDE_READ})
    compare_read_refusal(denied, expected_denial, scope)


OUTSIDE_READ = {"path": "../project-b/README.md", "start_line": 1, "end_line": 2, "response_mode": "full"}


def compare_read_refusal(denied, expected_denial, scope):
    assert denied.get("isError") is True, denied
    def no_evidence(value):
        if isinstance(value, dict):
            assert not any(value.get(key) for key in ("hits", "items", "text", "lines")), value
            for entry in value.values(): no_evidence(entry)
        elif isinstance(value, list):
            for entry in value: no_evidence(entry)
    actual_denial = clients.tool_value(denied)
    no_evidence(actual_denial); no_evidence(expected_denial)
    for value in (actual_denial, expected_denial):
        if "delivery_observation" in value: validate_delivery(value, scope)
    assert logical_result(actual_denial, scope, refused=True) == logical_result(expected_denial, scope, refused=True), "CLI/transport refusal data differs"


def schema_without_selectors(tool, fields):
    schema = deepcopy(tool["inputSchema"])
    branches = (schema.get("$defs", {}).get(branch["$ref"].removeprefix("#/$defs/"))
                for branch in schema.get("anyOf", []) if "$ref" in branch)
    for part in (schema, *branches):
        if part is None:
            continue
        for field in fields:
            part.get("properties", {}).pop(field, None)
        if "required" in part:
            part["required"] = [field for field in part["required"] if field not in fields]
        if "dependentRequired" in part:
            part["dependentRequired"] = {key: value for key, value in part["dependentRequired"].items()
                                         if key not in fields}
            if not part["dependentRequired"]:
                del part["dependentRequired"]
    return schema


def check_open_http(exchange, notify, raw, scope, cli_tool, catalog):
    agent_rows = mcp_catalog(exchange, notify)
    agent = {row["name"]: row for row in agent_rows}
    assert len(agent_rows) == len(agent) and set(agent) == set(clients.tool_names.mcp_tools()), agent
    assert all(row["annotations"]["readOnlyHint"] is True for row in agent.values()), agent

    api_catalog = raw({"fixture_api": "catalog"})
    assert api_catalog["schema"] == "airk.local-api/1" and api_catalog["contract_version"] == 1
    native = {row["name"]: row for row in catalog}
    api = {row["name"]: row for row in api_catalog["tools"]}
    # The operator API replaces legacy projects with list_scopes. Its read
    # allowlist excludes the Workbench-specific trail and record tools.
    assert len(native) == len(catalog) and len(api) == len(api_catalog["tools"])
    assert set(api) == (set(native) - {"projects", "trail_query", "read_work"}) | {"list_scopes"}, api
    for name in set(api) & set(native):
        assert schema_without_selectors(api[name], {"index_ids", "index_set_ids", "workspace", "limit_per_index"}) == \
            schema_without_selectors(native[name], {"project"}), name
    connection_fields = {"project", "project_ids", "index_ids", "index_set_ids", "workspace",
                         "member_availability", "origin_publication", "configured_scope"}
    for name, row in agent.items():
        assert schema_without_selectors(row, connection_fields) == row["inputSchema"], name
        operator = api.get("help" if name == "airk_help" else name)
        if operator is not None:
            assert schema_without_selectors(operator, connection_fields) == row["inputSchema"], name

    def api_read(tool, arguments):
        return raw({"fixture_api": "read", "tool": clients.tool_names.public(tool),
                    "arguments": named_read_arguments(scope, tool, arguments)})

    for tool, arguments in evidence_requests(scope):
        expected = cli_tool(tool, arguments)
        envelope = api_read(tool, arguments)
        assert envelope.get("isError") is not True, envelope
        assert logical_result(clients.tool_value(envelope), scope) == logical_result(expected, scope), tool
    compare_read_refusal(api_read("airk_read_file", OUTSIDE_READ), cli_tool("airk_read_file", OUTSIDE_READ), scope)

    arguments = {"query": "authenticate", "response_mode": "full"}
    # MCP advertises the agent read. The HTTP fixture scopes it to this
    # collection, just as it scopes the equivalent CLI and API probes.
    def find(until):
        return exchange("tools/call", {"name": "find_code", "arguments": arguments}, clients.remaining(until, 60))
    mcp, _ = clients.read_envelope(find, time.monotonic() + 60)
    operator = api_read("airk_find_code", arguments)
    assert operator.get("isError") is not True, operator
    actual = clients.tool_value(mcp)
    assert actual["schema"] == "airk.agent.find/1", actual
    assert actual["read_scope"] == {"source": "named", "index_ids": scope["selection"]["index_ids"]}, actual
    assert any(row["path"] == "auth.py" for row in actual["results"]) is (scope["collection"] == "project-a"), actual
    assert parity_value(actual) == parity_value(clients.tool_value(operator)) == \
        parity_value(cli_tool("airk_find_code", arguments)), "CLI/MCP/API Find differs"
    retired = exchange("tools/call", {"name": "search_passages", "arguments": {"query": "authenticate"}})
    assert retired.get("isError") is True and clients.tool_value(retired)["error"]["code"] == "UNKNOWN_TOOL", retired


def check_http(name, control, connection, scope, cli_tool, catalog, records):
    """Run the actual test client in the service's loopback namespace.

    Python exists only in Docker's explicit smoke stage. No AIRK frontend,
    launcher, bridge or additional installed runtime executable is involved.
    """
    script = Path(__file__).with_name("http_fixture.py").read_text(encoding="utf-8") + '''
import sys
configuration = json.loads(sys.stdin.readline())
client = McpClient(configuration["connection"], configuration["control"], scope=configuration.get("scope"))
try:
    for line in sys.stdin:
        value = json.loads(line)
        if value.get("fixture_api") == "catalog":
            reply = client.api_catalog()
        elif value.get("fixture_api") == "read":
            reply = client.api_read(value["tool"], value["arguments"])
        else:
            client.send(value)
            if "id" not in value:
                continue
            reply = client.receive(value["id"])
        print(json.dumps(reply), flush=True)
finally:
    client.close()
'''
    process = subprocess.Popen(["docker", "exec", "-i", name, "python3", "-u", "-c", script],
                               stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                               text=True, encoding="utf-8")
    responses = queue.Queue()
    def receive_lines():
        try:
            for line in process.stdout:
                responses.put(line)
        finally:
            responses.put(None)
    threading.Thread(target=receive_lines, daemon=True).start()
    serial = 0
    def notify(message):
        process.stdin.write(json.dumps(message) + "\n"); process.stdin.flush()
    def raw(message, timeout=60):
        record = {"transport": "http", "input": message}; records.append(record)
        notify(message)
        line = responses.get(timeout=timeout)
        assert line is not None, "Owned container HTTP test client exited before its reply"
        reply = json.loads(line)
        record["output"] = reply
        return reply
    def exchange(method, params, timeout=60):
        nonlocal serial
        serial += 1
        reply = raw({"jsonrpc": "2.0", "id": serial, "method": method, "params": params}, timeout)
        assert reply.get("id") == serial and "error" not in reply
        return reply["result"]
    try:
        notify({"connection": connection, "control": control,
                "scope": {"index_ids": scope["selection"]["index_ids"]} if scope.get("open_read") else None})
        if scope.get("open_read"):
            check_open_http(exchange, notify, raw, scope, cli_tool, catalog)
            return
        check_mcp(exchange, notify, scope, cli_tool, catalog, records)
        api_catalog = raw({"fixture_api": "catalog"})
        assert api_catalog["schema"] == "airk.local-api/1" and api_catalog["contract_version"] == 1
        native = {tool["name"].removeprefix("airk_"): tool for tool in catalog}
        actual = {tool["name"].removeprefix("airk_"): tool for tool in api_catalog["tools"]}
        assert len(actual) == len(api_catalog["tools"]) and set(native).issubset(actual)
        for tool, expected in native.items():
            assert actual[tool]["inputSchema"] == expected["inputSchema"], tool
        for tool, arguments in evidence_requests(scope):
            expected = cli_tool(tool, arguments)
            envelope = raw({"fixture_api": "read", "tool": tool.removeprefix("airk_"),
                            "arguments": named_read_arguments(scope, tool, arguments)})
            assert envelope.get("isError") is not True
            actual = clients.tool_value(envelope)
            assert logical_result(actual, scope) == logical_result(expected, scope), "CLI/JSON API full result differs: " + tool
    finally:
        process.stdin.close()
        try:
            process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            process.kill(); process.wait(timeout=10)
            raise AssertionError("Owned container HTTP test client failed to exit") from None
        errors = process.stderr.read(65_537)
        records.append({"transport": "http-client-exit", "exit_code": process.returncode, "stderr": errors})
        assert len(errors) <= 65_536 and process.returncode == 0, "Owned container HTTP test client failed"


def named_read_selector(scope, tool):
    # Discovery names a set in its arguments. A direct index selection has
    # whole-index authority with no membership in that set.
    if tool == "airk_query_scope":
        return "--set", "index_set_ids", scope["selection"]["project_ids"]
    return "--index", "index_ids", scope["selection"]["index_ids"]


def named_read_arguments(scope, tool, arguments):
    if not scope.get("open_read"):
        return arguments
    _, key, identifiers = named_read_selector(scope, tool)
    return {**arguments, key: identifiers}


def wait_project_ready(read, scope, deadline):
    while True:
        raw = read(deadline)
        remaining = clients.remaining(deadline, 60)
        error = raw.get("index_error")
        waiting_for_memory = (
            scope.get("open_read") and raw.get("index_state") == "unknown"
            and isinstance(error, dict) and error.get("code") == "memory_budget"
            and error.get("stage") == "setup" and error.get("retryable") is True
            and raw.get("requested_scope", {}).get("confirmed") is False
            and all(key in raw and raw[key] is None for key in ("publication", "files", "chunks"))
        )
        if not waiting_for_memory:
            status = member_result(raw, scope)
            assert status["index_state"] == "available", status
            discovery = status["discovery_readiness"]["state"]
            if discovery == "ready":
                return status
            assert discovery in ("pending", "partial"), status
        time.sleep(min(0.2, remaining))


def wait_settled_publication(read_status, read_published, scope, deadline):
    # See docs/product/interfaces/mcp.md and docs/product/indexing/index-management.md.
    # Scoped status reports discovery and semantic readiness. Source freshness
    # is intentionally unavailable on scoped reads. The full diagnostic adds
    # the vector policy and the complete publication envelope.
    def can_capture(status, *, full=False):
        discovery = status["discovery_readiness"]["state"]
        semantic = clients.semantic_readiness(status)["state"]
        assert discovery in ("ready", "pending", "partial"), status
        assert semantic != "failed", status
        if semantic == "disabled" and full:
            enabled = status.get("vectors_enabled")
            assert type(enabled) is bool, status
            if enabled:
                return False
        return discovery == "ready" and semantic in ("ready", "disabled")

    last = {}
    try:
        while True:
            last = wait_project_ready(read_status, scope, deadline)
            if can_capture(last):
                last = read_published(deadline)
                clients.remaining(deadline, 60)
                if can_capture(last, full=True):
                    return last["publication"]
            time.sleep(min(0.2, clients.remaining(deadline, 60)))
    except clients.ObservationTimeout as error:
        observed = {field: last.get(field, {}).get("state")
                    for field in ("discovery_readiness", "semantic_readiness")}
        observed["vectors_enabled"] = last.get("vectors_enabled")
        raise clients.ObservationTimeout(
            f"Publication did not settle for {scope['collection']} within the observation deadline {observed}"
        ) from error


def evidence_requests(scope):
    full = {"response_mode": "full", "verification": "off"}
    yield "airk_symbols", {"name": "authenticate", "limit": 5, "max_bytes": 16384, **full}
    yield "airk_search", {"query": "authenticate", "mode": "lexical", "limit": 5, "max_bytes": 16384, **full}
    yield "airk_query_scope", {"view": "projects"}
    yield "airk_query_scope", {"view": "indexes", "project_id": scope["selection"]["project_ids"][0]}
    yield "airk_query_scope", {"view": "sources", "project_id": scope["selection"]["project_ids"][0], "index_id": scope["selection"]["index_ids"][0]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", default="airk:dev")
    parser.add_argument("--report", type=Path, help="Complete raw native fixture observations (default: ignored artifacts directory)")
    args = parser.parse_args()
    token = uuid.uuid4().hex
    name = "airk-service-check-" + token[:12]
    volume = name + "-data"
    fixtures = Path(__file__).resolve().parent.parent / "examples/workspaces"
    volume_created = False
    scopes = {}
    split = False
    control = None
    report = args.report or Path("artifacts/container-check-" + token + ".json")
    evidence = {"schema": "airk-container-check/2", "image": args.image, "records": [], "scopes": scopes, "status": "running"}
    records = evidence["records"]
    original_hashes = {str(file.relative_to(fixtures)): hashlib.sha256(file.read_bytes()).hexdigest()
                       for file in fixtures.rglob("*") if file.is_file()}
    evidence["source_hashes_before"] = original_hashes

    def start():
        docker("run", "--detach", "--name", name, "--label", f"io.airk.fixture={token}", "--network", "none",
               "--read-only", "--cap-drop", "ALL", "--security-opt", "no-new-privileges",
               "--tmpfs", "/tmp", "--mount", f"type=bind,source={fixtures},target=/workspaces,readonly",
               "--mount", f"type=volume,source={volume},target=/data", args.image)

    def command(collection, *command_args, check=True, timeout=60):
        selected = scopes[collection]["selection"]
        selected_client = ("airk", "--service-runtime-dir", control) if split else ("airk", "--service-install-dir", install)
        if split:
            selectors = ()
            if command_args[:2] == ("tools", "call"):
                flag, _, identifiers = named_read_selector(scopes[collection], command_args[2])
                selectors = (flag, identifiers[0])
            exact = ("exec", name, *selected_client, *command_args, *selectors)
        else:
            exact = ("exec", name, *selected_client, "--combined-session", json.dumps(selected), *command_args)
        record = {"transport": "cli", "input": exact}; records.append(record)
        response = docker(*exact, check=check, timeout=timeout)
        record.update({"stdout": response.stdout, "stderr": response.stderr, "exit_code": response.returncode})
        return response

    def rpc(method, deadline=None):
        def invoke(exact, until):
            arguments = ["docker", "exec", "-i", name, "airk", "service", "rpc", "--runtime-dir", control, "--stdin"]
            record = {"transport": "metadata", "command": arguments, "input": exact}; records.append(record)
            response = subprocess.run(arguments, input=exact, text=True, capture_output=True,
                                      check=False, timeout=clients.remaining(until, 60))
            record.update({"stdout": response.stdout, "stderr": response.stderr, "exit_code": response.returncode})
            if response.returncode:
                label = method if isinstance(method, str) else next(iter(method))
                print(f"Container RPC {label} exited {response.returncode}. stderr tail:",
                      response.stderr[-8192:].rstrip(), file=sys.stderr, flush=True)
                response.check_returncode()
            return json.loads(response.stdout)
        return clients.metadata_rpc(invoke, method, deadline)

    def ready():
        deadline = time.monotonic() + test_time.scaled_wait(120)
        while time.monotonic() < deadline:
            location = docker("exec", name, "/usr/lib/airk/airksvc" if split else "airk", *(["__airk_role", "setup-interim"] if split else []), "runtime", "location", check=False, timeout=clients.remaining(deadline, 60))
            if location.returncode == 0:
                control = json.loads(location.stdout)["user_paths"]["state"] + "/control"
                health = docker("exec", name, "airk", "service", "health", "--runtime-dir", control, check=False, timeout=clients.remaining(deadline, 60))
                if health.returncode == 0:
                    return control
            time.sleep(0.2)
        raise AssertionError("Container service did not become healthy")

    def wait_job(control, accepted):
        job_id = accepted["job"]["id"]
        deadline = time.monotonic() + test_time.scaled_wait(180)
        while time.monotonic() < deadline:
            job = rpc({"job": {"id": job_id}}, deadline)["job"]
            assert job["id"] == job_id
            if job["state"] == "succeeded":
                return job
            assert job["state"] not in ("failed", "canceled"), job
            time.sleep(0.2)
        raise AssertionError("Native container job did not finish")

    def tool(collection, name, arguments=None, deadline=None, allow_error=False):
        deadline = min(deadline if deadline is not None else float("inf"), time.monotonic() + 60)
        exact = ("tools", "call", name, "--args", json.dumps(arguments or {"response_mode": "full"}))
        def read(until):
            result = command(collection, *exact, check=False, timeout=clients.remaining(until, 60))
            assert result.returncode in (0, 1), f"Container read process failed: exit {result.returncode}"
            envelope = json.loads(result.stdout)
            assert (
                result.returncode == 0
                or (allow_error and envelope.get("isError") is True)
                or clients.read_retry_delay(envelope) is not None
            ), f"Container read failed without typed rejection for {collection}/{name} (exit {result.returncode}): {json.dumps(envelope)}"
            return envelope
        if allow_error:
            envelope = read(deadline)  # Deliberate negative probe executes exactly once.
            assert envelope.get("isError") is True, envelope
        else:
            envelope, _ = clients.read_envelope(read, deadline)
            assert envelope.get("isError") is not True, envelope
        return clients.tool_value(envelope)

    def wait_index_ready(collection):
        wait_project_ready(lambda until: tool(collection, "airk_status", deadline=until),
                           scopes[collection], time.monotonic() + test_time.scaled_wait(60))

    def published_status(collection, deadline=None):
        if deadline is None:
            deadline = time.monotonic() + test_time.scaled_wait(60)
        return clients.observe_publication(lambda until: member_result(tool(collection, "airk_diagnostics", deadline=until), scopes[collection], allow_unpublished=True),
                                           collection, scopes[collection]["registration"]["binding"], deadline)

    def settled_publication(collection):
        return wait_settled_publication(lambda until: tool(collection, "airk_status", deadline=until),
                                        lambda until: published_status(collection, until),
                                        scopes[collection], time.monotonic() + test_time.scaled_wait(60))

    def report_failure():
        projects = [scope["registration"]["binding"] for scope in scopes.values()]
        report_container_failure(name, token, control, projects)

    try:
        docker("volume", "create", "--label", f"io.airk.fixture={token}", volume)
        assert json.loads(docker("volume", "inspect", volume).stdout)[0]["Labels"].get("io.airk.fixture") == token
        volume_created = True
        start()
        image_runtime = json.loads(docker("exec", name, "cat", "/usr/lib/airk/airk-runtime.json").stdout)
        assert image_runtime["schema"] in (1, 2, 4), "Unknown container runtime format"
        split = image_runtime["schema"] == 4
        control = ready()
        print("Native container service is healthy.", flush=True)
        docker("exec", name, "mkdir", "-p", "/data/indexes")
        install = json.loads(docker("exec", name, "/usr/lib/airk/airksvc" if split else "airk", *(["__airk_role", "setup-interim"] if split else []), "runtime", "location").stdout)["install_dir"]
        modern = image_runtime["schema"] in (2, 4)
        for collection in ("project-a", "project-b"):
            scopes[collection] = reviewed_fixture(rpc, collection, open_read=split)
            binding = scopes[collection]["registration"]["binding"]
            accepted_command = ("exec", name, "airk", "--service-runtime-dir", control, "--service-project", binding, "index")
            indexed = docker(*accepted_command)
            records.append({"transport": "administrative_cli", "input": accepted_command, "stdout": indexed.stdout, "stderr": indexed.stderr})
            accepted = json.loads(indexed.stdout)
            wait_job(control, accepted)
            print(f"Indexed isolated collection {collection}.", flush=True)
            wait_index_ready(collection)
        snapshots = {collection: catalog_snapshot(rpc, scope) for collection, scope in scopes.items()}
        evidence["catalog_before_restart"] = snapshots
        def assertions(collection):
            scope = scopes[collection]
            for tool_name, arguments in evidence_requests(scope):
                raw = tool(collection, tool_name, arguments)
                if tool_name == "airk_query_scope":
                    query_scope(raw, scope, arguments["view"])
                else:
                    result = member_result(raw, scope)
                    if not scope.get("open_read"):
                        allocation = raw["members"][0]["allocation"]
                        assert allocation["limit"] <= arguments["limit"] and allocation["max_bytes"] <= arguments["max_bytes"]
                    else:
                        # Single-index delivery has no combined member allocation/ranking wrapper.
                        assert len(result.get("hits", result.get("items", []))) <= arguments["limit"]
                    if tool_name == "airk_symbols":
                        assert bool(result["items"]) is (collection == "project-a")
                    else:
                        assert bool(result["hits"]) is (collection == "project-a"), result
                        if not scope.get("open_read"):
                            assert len(raw["ranking"]) == len(result["hits"]), raw
                        for rank in raw.get("ranking", []):
                            origin = combined.ranked_origin(raw, rank)
                            assert origin["index_id"] == scope["selection"]["index_ids"][0]
                            assert origin["project_ids"] == scope["selection"]["project_ids"] and origin["source_root_id"] == scope["source_id"]
                            assert origin["source_relative_path"] in {hit["citation"]["path"] for hit in result["hits"]}
                        for hit in result["hits"]:
                            citation = hit["citation"]
                            relative = Path(citation["path"])
                            assert not relative.is_absolute() and ".." not in relative.parts
                            original = fixtures / collection / relative
                            assert citation["content_hash"] == hashlib.sha256(original.read_bytes()).hexdigest(), citation
            catalog_args = ("tools", "list", "--output", "json") if split else ("tools", "list", "--json")
            catalog = json.loads(command(collection, *catalog_args).stdout)["tools"]
            cli_read = lambda name, args: tool(collection, name, args, allow_error=name == "airk_read_file")
            if modern:
                if split:
                    connection = open_container_endpoint(name, control, records)
                else:
                    # Exact pre-U110 schema-2 predecessor compatibility only.
                    connection = enroll_container_http(name, install, control,
                        {"kind":"combined","selection":scope["selection"]}, uuid.uuid4().hex, records)
                    assert connection["selection"] == {"kind": "combined", "selection": scope["selection"]}, "HTTP scope changed during enrollment"
                helper_spec = importlib.util.spec_from_file_location("container_http_identity", Path(__file__).with_name("http_fixture.py"))
                helper = importlib.util.module_from_spec(helper_spec); helper_spec.loader.exec_module(helper)
                helper.validate_native_identity(connection, rpc("health")["observation"])
                check_http(name, control, connection, scope, cli_read, catalog, records)
            else:
                check_stdio(name, install, scope, cli_read, catalog, records)
        assertions("project-a"); assertions("project-b")
        if split:
            image_identity = verify_split_image(name, install, image_runtime, rpc("health")["observation"])
            evidence["image_identity"] = image_identity
        else:
            pin = json.loads(docker("exec", name, "airk", "runtime", "inspect", "--install-dir", install).stdout)
            assert pin["managed_policy"]["lifecycle"] == "external"
            if modern:
                assert docker("exec", name, "airk", "--version").stdout.strip() == "airk " + pin["approval"]["version"]
            else:
                client = json.loads(docker("exec", name, "airk", "runtime", "prepare-client", "--install-dir", install).stdout)
                assert client["launcher"] == install + "/airk-launcher" and client["service_lifecycle_changed"] is False
                assert pin["launcher"] == client["launcher"]
                assert docker("exec", name, client["launcher"], "--version").stdout.strip() == "airk " + pin["approval"]["version"]
            docker("exec", name, "test", "-f", "/usr/lib/airk/notices/inventory.json")
        if modern:
            for obsolete in ("/usr/lib/airk/airk-embed", install + "/airk-launcher"):
                assert docker("exec", name, "test", "!", "-e", obsolete, check=False).returncode == 0, "Modern container resurrected a retired executable"
        print("Read-only MCP and collection isolation passed.", flush=True)
        if not modern:
            docker("exec", name, "test", "-x", "/usr/lib/airk/airk-embed")
        observed = json.loads(docker("inspect", name).stdout)[0]
        evidence["container_properties"] = observed
        assert observed["HostConfig"]["NetworkMode"] == "none" and observed["HostConfig"]["ReadonlyRootfs"] is True
        assert observed["Config"]["User"].split(":")[0] not in ("", "0", "root")
        assert "ALL" in observed["HostConfig"]["CapDrop"] and "no-new-privileges" in observed["HostConfig"]["SecurityOpt"]
        mount = next(item for item in observed["Mounts"] if item["Destination"] == "/workspaces")
        assert mount["RW"] is False
        publications = {collection: settled_publication(collection) for collection in scopes}
        evidence["publications_before_restart"] = publications
        identity = owned_container(name, token)
        assert identity is not None, "Owned container disappeared before restart"
        if split:
            evidence["restart_shutdown"] = shutdown_container(identity)
        else:
            docker("stop", identity)
        remove_owned_container(name, token)
        start()
        assert ready() == control
        if split:
            health = rpc("health")["observation"]
            verify_image_health(health, image_runtime, image_identity["manifest_sha256"], image_identity["build"])
            assert health["instance"] != image_identity["health"]["instance"], health
            evidence["reopened_health"] = health
        reopened_publications = {collection: settled_publication(collection) for collection in scopes}
        evidence["publications_after_restart"] = reopened_publications
        assert {collection: catalog_snapshot(rpc, scope) for collection, scope in scopes.items()} == snapshots
        # RevisionEnvelope (crates/airk-core/src/evidence.rs) is the durable
        # publication identity. member_result separately verifies the index ID.
        assert reopened_publications == publications, (
            "Published index identities changed across container restart\n"
            f"Before restart {json.dumps(publications, sort_keys=True)}\n"
            f"After restart {json.dumps(reopened_publications, sort_keys=True)}"
        )
        assertions("project-a"); assertions("project-b")
        assert published_status("project-a")["files"] == 2
        # Retired direct-store deletion cannot remove either service-owned collection.
        retired_command = ("collections", "remove", "project-b")
        if split:
            refused = command("project-a", *retired_command, "--output", "json", check=False)
            assert refused.returncode == 5 and json.loads(refused.stderr)["code"] == "not_yet_served"
        else:
            assert command("project-a", *retired_command, check=False).returncode != 0
        assert (fixtures / "project-b/README.md").is_file()
        assert published_status("project-b")["files"] > 0
        assert published_status("project-a")["files"] == 2
        if split:
            identity = owned_container(name, token)
            assert identity is not None, "Owned container disappeared before final shutdown"
            evidence["final_shutdown"] = shutdown_container(identity)
    except BaseException as error:
        evidence["failure"] = {"type": type(error).__name__, "message": str(error)}
        report_failure()
        raise
    finally:
        try:
            try:
                evidence["source_hashes_after"] = {str(file.relative_to(fixtures)): hashlib.sha256(file.read_bytes()).hexdigest()
                                                   for file in fixtures.rglob("*") if file.is_file()}
                assert evidence["source_hashes_after"] == original_hashes, "Container fixture sources changed"
            finally:
                if volume_created:
                    # Remove only label-verified identities and wait for their mounts.
                    remove_owned_container(name, token)
                    assert json.loads(docker("volume", "inspect", volume).stdout)[0]["Labels"].get("io.airk.fixture") == token
                    docker("volume", "rm", volume)
        except BaseException as error:
            evidence["cleanup_failure"] = {"type": type(error).__name__, "message": str(error)}
            if not evidence.get("failure"):
                report_failure()
            raise
        finally:
            evidence["status"] = "failed" if evidence.get("failure") or evidence.get("cleanup_failure") else "passed"
            report.parent.mkdir(parents=True, exist_ok=True)
            report.write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf-8")
    print("Container smoke passed: exact native/MCP evidence, two isolated collections, offline/read-only runtime, persistent restart, versioned executable inventory, notices and refusal of retired direct writers.")


if __name__ == "__main__":
    main()
