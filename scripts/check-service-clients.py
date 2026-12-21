# SPDX-License-Identifier: Apache-2.0
"""Exercise an approved native runtime in private, disposable project scopes.

Loopback MCP and the JSON API find their endpoint in `airk mcp status --json`,
cross-checked with the owner-private `<control>/http-1/endpoint.json`. They serve
Help and refuse evidence. Evidence is read as the owner: by `airk search --json`
and by native requests on the same-user pipe, each naming the fixture index.
The report has no credential fields.

On Windows, AIRK_PRIVATE_CENSUS_EXPECTED_SID opts an explicit
AIRK_PRIVATE_CENSUS_BASE into inherited permissions for a fresh fixture.
The directory must already be private and pass the checked execution guard.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing, contextmanager, nullcontext
import errno
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import queue
import re
import shutil
import sqlite3
import subprocess
import tempfile
import threading
import time
import uuid
import sys

# U93 (split plan §5.1): a split `airk` is service-only. The pre-split operations it
# still serves (runtime …, the private workers) sit behind this private-role selector;
# every user command belongs to `airk`.
INTERIM_SELECTOR = ("__airk_role", "setup-interim")

TOOLS = {"airk_" + name for name in (
    "capabilities", "changes", "code_facts", "context", "document_facts", "file_info", "help", "imports",
    "list_files", "outline", "parse", "query_scope", "read_file", "references", "relationships", "search", "status", "diagnostics", "symbols")}
# The shared harness reads the native-to-public name mapping from the Rust-emitted table.
_TOOL_NAMES_SPEC = importlib.util.spec_from_file_location(
    "airk_tool_names", Path(__file__).resolve().parent / "arbiter-answer-eval" / "tool_names.py")
tool_names = importlib.util.module_from_spec(_TOOL_NAMES_SPEC)
_TOOL_NAMES_SPEC.loader.exec_module(tool_names)
# Fixture waits scale with AIRK_TEST_TIME_SCALE (decision 102); product deadlines do not.
_TEST_TIME_SPEC = importlib.util.spec_from_file_location("airk_fixture_test_time", Path(__file__).with_name("test_time.py"))
test_time = importlib.util.module_from_spec(_TEST_TIME_SPEC)
_TEST_TIME_SPEC.loader.exec_module(test_time)


WINDOWS_CLIENT_FIXTURE_CHECK = r"""
$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [Text.UTF8Encoding]::new($false, $true)
$request = [Console]::In.ReadToEnd() | ConvertFrom-Json
. $request.guard
$identity = Assert-AirkHumanExecution -ExpectedSid $request.sid
$check = Assert-AirkOutputPathObservation -Path $request.path -Root $request.base -Identity $identity
$allowed = @($identity.UserSid, 'S-1-5-18', 'S-1-5-32-544')
$directories = @($check.Parent)
if ($request.created) {
    if (-not (Test-Path -LiteralPath $check.Path -PathType Container)) { throw 'Created fixture directory is absent' }
    # Also check the new directory as the parent of future native fixture files.
    $null = Assert-AirkOutputPathObservation -Path (Join-Path $check.Path 'future-output') -Root $request.base -Identity $identity
    $directories += $check.Path
} elseif (Test-Path -LiteralPath $check.Path) {
    throw 'Random fixture directory already exists'
}
function Assert-PrivateFixtureDirectory($directory) {
    $acl = Get-Acl -LiteralPath $directory
    $rules = $acl.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier])
    if (@($rules | Where-Object { $_.AccessControlType -eq 'Allow' -and $_.IdentityReference.Value -notin $allowed }).Count) {
        throw 'Windows client fixture directories must grant access only to the human, SYSTEM, and Administrators'
    }
}
foreach ($directory in $directories) { Assert-PrivateFixtureDirectory $directory }

if ($request.prepare_git) {
    $directory = $check.Path
    foreach ($name in @('fixture-git-config', 'xdg')) {
        $path = Join-Path $directory $name
        $next = Assert-AirkOutputPathObservation -Path $path -Root $check.Path -Identity $identity
        if (Test-Path -LiteralPath $next.Path) { throw "Fresh Git configuration directory already exists: $($next.Path)" }
        $null = [IO.Directory]::CreateDirectory($next.Path)
        $null = Assert-AirkOutputPathObservation -Path (Join-Path $next.Path 'future-output') -Root $check.Path -Identity $identity
        Assert-PrivateFixtureDirectory $next.Path
        $directory = $next.Path
    }
}

if ($request.audit_tree) {
    # Writers have exited. Enumerate without following links, then audit every
    # enumerated object with fresh identity, ancestor and ACL observations.
    $pending = [Collections.Generic.Stack[string]]::new()
    $entries = [Collections.Generic.List[object]]::new()
    $pending.Push($check.Path)
    while ($pending.Count -gt 0) {
        $directory = $pending.Pop()
        $null = Get-AirkCheckedPath -Path $directory -Root $check.Path
        foreach ($item in (Get-ChildItem -LiteralPath $directory -Force -ErrorAction Stop)) {
            if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
                throw "Windows client fixture output contains a reparse point: $($item.FullName)"
            }
            $entries.Add([pscustomobject]@{ path=$item.FullName; root=$check.Path; created=$true })
            if ($item.PSIsContainer) { $pending.Push($item.FullName) }
        }
    }
    $batches = [Collections.Generic.List[object]]::new()
    for ($start = 0; $start -lt $entries.Count; $start += 20) {
        $count = [Math]::Min(20, $entries.Count - $start)
        $batches.Add([pscustomobject]@{start=$start; entries=$entries.GetRange($start, $count).ToArray()})
    }
    $guard = $request.guard
    $sid = $request.sid
    $observations = @($batches | ForEach-Object -ThrottleLimit 6 -Parallel {
        $ErrorActionPreference = 'Stop'
        . $using:guard
        $batch = $_
        $audit = Assert-AirkOutputBatch -Entries $batch.entries -ExpectedSid $using:sid -BudgetSeconds 10
        if ($audit.schema -ne 'airk.human-output-audit/1' -or $audit.expired -or $audit.results.Count -ne $batch.entries.Count) {
            throw 'Incomplete or expired Windows client fixture output audit'
        }
        for ($i = 0; $i -lt $batch.entries.Count; $i++) {
            $result = $audit.results[$i]
            if ($result.index -ne $i -or -not $result.passed) {
                throw "Windows client fixture output refused: $($batch.entries[$i].path): $($result.error)"
            }
            $batch.start + $i
        }
    })
    # A worker error, dropped result or duplicate ordinal prevents cleanup.
    $seen = [Collections.Generic.HashSet[int]]::new()
    foreach ($ordinal in $observations) {
        if ($ordinal -lt 0 -or $ordinal -ge $entries.Count -or -not $seen.Add($ordinal)) {
            throw 'Unexpected Windows client fixture output audit ordinal'
        }
    }
    if ($seen.Count -ne $entries.Count) { throw 'Windows client fixture output audit omitted entries' }
    [pscustomobject]@{objects=$seen.Count; directories=@($entries | Where-Object { [IO.Directory]::Exists($_.path) }).Count} | ConvertTo-Json -Compress
}
"""


def check_windows_client_fixture(parent, child, expected_sid, *, created, prepare_git=False, audit_tree=False):
    guard = Path(__file__).resolve().parent / "dev" / "assert-human-execution.ps1"
    request = {
        "guard": str(guard), "base": str(parent), "path": str(child), "sid": expected_sid,
        "created": created, "prepare_git": prepare_git, "audit_tree": audit_tree,
    }
    result = subprocess.run(
        ["pwsh", "-NoProfile", "-NonInteractive", "-Command", WINDOWS_CLIENT_FIXTURE_CHECK],
        input=json.dumps(request), capture_output=True, encoding="utf-8", timeout=120 if audit_tree else 30,
        creationflags=subprocess.CREATE_NO_WINDOW,
    )
    if result.returncode != 0:
        raise RuntimeError("Windows client fixture check failed: " + result.stderr.strip())


@contextmanager
def checked_windows_client_fixture(parent, expected_sid):
    child = parent / ("airk-service-clients-" + uuid.uuid4().hex)
    check_windows_client_fixture(parent, child, expected_sid, created=False)
    # Avoid Python 3.13's special Windows mode 0700 DACL, which cannot
    # supply inheritable grants. The checked parent limits access first.
    child.mkdir(mode=0o777)
    try:
        # The shared Git setup keeps its private 0700 default for new dirs.
        # Pre-create its exact dirs with the audited private Windows inheritance.
        check_windows_client_fixture(parent, child, expected_sid, created=True, prepare_git=True)
        yield str(child)
        check_windows_client_fixture(parent, child, expected_sid, created=True, audit_tree=True)
    except BaseException:
        print("Preserving failed owned native client fixture: " + str(child), file=sys.stderr)
        raise
    else:
        shutil.rmtree(child)


@contextmanager
def owned_client_fixture():
    parent = None
    configured = os.environ.get("AIRK_PRIVATE_CENSUS_BASE")
    expected_sid = os.environ.get("AIRK_PRIVATE_CENSUS_EXPECTED_SID")
    if expected_sid is not None and (not expected_sid or not configured or os.name != "nt"):
        raise RuntimeError("AIRK_PRIVATE_CENSUS_EXPECTED_SID requires Windows and an explicit private base")
    if configured:
        selected = Path(configured)
        if not selected.is_absolute():
            raise RuntimeError("AIRK_PRIVATE_CENSUS_BASE must name an existing absolute directory")
        parent = selected.resolve(strict=True)
        if parent != selected.absolute() or not parent.is_dir():
            raise RuntimeError("AIRK_PRIVATE_CENSUS_BASE must be an unaliased existing directory")
        for component in (selected,*selected.parents):
            metadata = component.lstat()
            if component.is_symlink() or getattr(metadata,"st_file_attributes",0)&0x400:
                raise RuntimeError("AIRK_PRIVATE_CENSUS_BASE contains a redirected directory")
        if os.name != "nt":
            metadata = parent.stat()
            if metadata.st_uid != os.geteuid() or metadata.st_mode & 0o077:
                raise RuntimeError("AIRK_PRIVATE_CENSUS_BASE must remain private to its owner")
    if expected_sid is not None:
        with checked_windows_client_fixture(parent, expected_sid) as fixture:
            yield fixture
        return
    # Only a new random child is created. Existing base permissions/ACL stay intact.
    temporary = tempfile.TemporaryDirectory(prefix="airk-service-clients-",dir=parent)
    try:
        # The default temporary parent can sit behind a link (Darwin /var, a
        # Windows short name, a linked Linux home). Native readers refuse links
        # in every ancestor, so every caller receives the physical spelling.
        yield str(Path(temporary.name).resolve(strict=True))
    except BaseException:
        # Uncertain native lifecycle outcomes retain their exact owned state.
        temporary._finalizer.detach()
        print("Preserving failed owned native client fixture: " + temporary.name, file=sys.stderr)
        raise
    else:
        temporary.cleanup()

# Parse can already have partial work; never replay that finite execution here.
RETRYABLE_TOOLS = (TOOLS - {"airk_parse"}) | {"airk_find_code", "airk_related_code"}

# The public MCP catalog is distinct from the native CLI's compatible aliases.
MCP_TOOLS = {tool_names.public(name) for name in TOOLS} | {"projects"}
# U110: the HTTPS local agent session lists scopes instead of a bound project.
HTTPS_MCP_TOOLS = (MCP_TOOLS - {"projects"}) | {"list_scopes"}
HTTPS_API_READ_NAMES = {tool_names.public(name) for name in TOOLS} | {"list_scopes"}
# Workbench v2 decisions 8 and 64: an agent sees six tools. This roster is
# written out here so the expectation stays independent of the product catalog.
AGENT_TOOLS = {"find_code", "related_code", "airk_help", "trail_query", "read_work", "read_document"}
# The operator JSON API has no equivalent for the Workbench trail and record tools.
AGENT_ONLY_TOOLS = {"trail_query", "read_work"}
# Advertised tools that stay off until their agent setting is on. This check
# runs with default settings.
DEFAULT_OFF_AGENT_TOOLS = {"related_code": "tools.related.enabled"}
# The 1.9 operator API: `changes` retired with the old journal store, and
# `read_document` joined it (decision 64).
SPLIT_API_READ_NAMES = (HTTPS_API_READ_NAMES - {"changes"}) | {
    "covering_tests", "find_code", "read_document", "related_code"}
RETIRED_AGENT_TOOLS = ("search_passages", "find_definition", "find_identifier_occurrences",
                       "read_indexed_range", "read_around", "outline_file", "list_indexed_files",
                       "gather_context", "index_status", "parse", "list_scopes")
SCOPE_REQUIRED = "scope_required"


def http_transport():
    spec = importlib.util.spec_from_file_location("native_https_fixture", Path(__file__).with_name("http_fixture.py"))
    transport = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(transport)
    return transport


def assert_agent_projection(api_tools, agent_tools):
    """Compare full definitions after the documented connection-scope projection."""
    operator = {row["name"]: row for row in api_tools}
    hidden = {"project", "project_ids", "index_ids", "index_set_ids", "workspace",
              "member_availability", "origin_publication", "configured_scope"}
    assert sorted(row["name"] for row in agent_tools) == sorted(AGENT_TOOLS)
    for agent in agent_tools:
        name = agent["name"]
        if name in AGENT_ONLY_TOOLS:
            # No operator definition exists to project. The agent view must
            # still expose none of the connection-scope fields.
            assert name not in operator, f"Operator API unexpectedly lists the agent-only tool {name}"
            assert not hidden & set(agent["inputSchema"].get("properties", {})), f"Agent tool {name} exposes a connection field"
            continue
        projected = json.loads(json.dumps(operator["help" if name == "airk_help" else name]))
        projected["name"] = name
        schema = projected["inputSchema"]
        for field in hidden:
            schema["properties"].pop(field, None)
        if "required" in schema:
            schema["required"] = [field for field in schema["required"] if field not in hidden]
        if "dependentRequired" in schema:
            schema["dependentRequired"] = {k: v for k, v in schema["dependentRequired"].items() if k not in hidden}
            if not schema["dependentRequired"]:
                del schema["dependentRequired"]
        assert projected == agent, f"Complete MCP/API tool definition differs for {name}"


def assert_tool_disabled(envelope, tool, setting):
    """The typed refusal of an advertised tool whose agent setting is off."""
    assert isinstance(envelope, dict) and envelope.get("isError") is True, envelope
    body = tool_value(envelope)
    if "structuredContent" in envelope:
        assert envelope["structuredContent"] == body, "Disabled tool refusal text and structured result differ"
    error = body.get("error")
    assert (set(body) == {"error"} and isinstance(error, dict) and error.get("code") == "tool_disabled"
            and error.get("retryable") is False and isinstance(error.get("message"), str)
            and tool in error["message"] and setting in error["message"]), envelope


def read_agent_pair(mcp_read, api_read, tool, arguments):
    """Return both original wire results from a single scoped agent/operator comparison."""
    mcp, _ = read_envelope(mcp_read, time.monotonic() + 60)
    api_name = "help" if tool == "airk_help" else tool
    api, _ = read_envelope(lambda until: api_read(api_name, arguments), time.monotonic() + 60)
    return mcp, api


def assert_agent_pair(owner, tool, arguments, index_id, mcp, api):
    transport = http_transport()
    left, right = (transport.parity_value(tool_value(reply)) for reply in (mcp, api))
    expected_scope = {"source": "named", "index_ids": [index_id]}
    if tool in ("find_code", "related_code"):
        # find/2 and related/2 name each folder read, and its publication, in `context`.
        publications = [body.get("context", {}).get("publications") for body in (left, right)]
        same_inputs = (publications[0] == publications[1] and isinstance(publications[0], list)
                       and [row.get("index_id") for row in publications[0]] == [index_id]
                       and str(publications[0][0].get("revision")).startswith("airk-r1:"))
    else:
        same_inputs = (tool == "airk_help" or (all(body.get("read_scope") == expected_scope for body in (left, right))
                   and isinstance(left.get("revision"), str) and left["revision"].startswith("airk-r1:")
                   and left["revision"] == right.get("revision") and left.get("settings") == right.get("settings")))
    if not same_inputs or left != right:
        capture = owner / ("agent-parity-" + uuid.uuid4().hex + ".json")
        with capture.open("x", encoding="utf-8") as stream:
            json.dump({"tool": tool, "arguments": arguments, "expected_scope":expected_scope, "mcp": mcp, "json_api": api}, stream)
        fields = sorted(key for key in left.keys() | right.keys() if key not in left or key not in right or left[key] != right[key])
        raise AssertionError(f"{tool} MCP/JSON API differences in {fields}; matching inputs={same_inputs}; originals at {capture}")


def result_scope(envelope):
    """U110: an open read reports its scope in structuredContent (and its JSON text copy)."""
    structured = envelope.get("structuredContent") if isinstance(envelope, dict) else None
    return (structured if isinstance(structured, dict) else tool_value(envelope)).get("read_scope")


def scope_refusal(envelope, *, configured=True):
    """Require an unauthorised-scope error and actionable, surface-appropriate recovery."""
    assert isinstance(envelope, dict) and envelope.get("isError") is True, envelope
    body = tool_value(envelope)
    if "structuredContent" in envelope:
        assert envelope["structuredContent"] == body, "Scope refusal text and structured result differ"
    error = body.get("error")
    assert isinstance(error, dict) and error.get("code") == SCOPE_REQUIRED, envelope
    assert "read_scope" not in body and "hits" not in body, envelope
    message = error.get("message")
    assert isinstance(message, str), envelope
    recovery = (("airk mcp connect <client> --in", "airk group default --workspace", "pass --in") if configured
                else ("list_scopes",))
    assert all(action in message for action in recovery), envelope
    return error


def loopback_scope_refusal(envelope):
    """The public transport refuses this evidence before resolving the index, and says nothing else."""
    assert http_transport().is_read_refusal(envelope), envelope


def assert_evidence(tool, body, index_id, path=None):
    """The complete answer of a protected Find: its schema, its one folder and what it found."""
    assert tool == "find_code" and body.get("schema") == "airk.agent.find/2", body
    publications = body["context"]["publications"]
    assert [row["index_id"] for row in publications] == [index_id], body
    assert all(str(row.get("revision")).startswith("airk-r1:") for row in publications), body
    assert body["result"]["op"] == "search", body
    results = body["result"]["output"]["results"]
    assert isinstance(results, list), body
    if path is not None:
        assert any(row["path"] == path for row in results), body


def assert_legacy_query_scope(value):
    """The public discovery addition must never broaden a legacy connection."""
    assert value.get("schema") == "airk.query-scope/1", value
    assert value.get("mode") == "legacy" and value.get("status") == "configuration_required", value
    assert all(value.get(key) == [] for key in ("projects", "indexes", "sources")), value
    assert value.get("grant") is None and value.get("scope_revision") is None, value
    assert value.get("truncated") is False and value.get("continuation") is None, value


def assert_frozen_query_scope(value, selection, observation):
    """A single-index enrollment exposes its frozen authority, not catalog discovery."""
    assert value.get("schema") == "airk.query-scope/1", value
    assert value.get("mode") == "frozen_single_index" and value.get("status") == "configuration_required", value
    assert value.get("catalog_discovery") == "unavailable_on_this_connection", value
    assert all(value.get(key) == [] for key in ("projects", "indexes", "sources")), value
    assert "scope_revision" in value and "continuation" in value, value
    assert value["scope_revision"] is None and value["continuation"] is None and value.get("truncated") is False, value
    grant = {"id": selection["grant_id"], "revision": selection["expected_grant_revision"]}
    assert value.get("grant") == grant, value
    assert value.get("observed_selection") == {"project_ids": selection["project_ids"], "index_ids": [selection["index_id"]]}, value
    assert isinstance(observation, dict) and observation.get("schema") == 1, observation
    assert observation.get("qualifier") == "selected_subset" and observation.get("provenance") == "user_reviewed_project_grant", observation
    assert observation.get("grant") == grant, observation
    members = observation.get("members")
    assert isinstance(members, list) and len(members) == 1 and members[0]["index_id"] == selection["index_id"], observation
    assert members[0]["memberships"] == [{"project_id": project, "membership_revision": 1} for project in selection["project_ids"]], observation
    # Compare the complete independent search observation: source IDs/revision,
    # policy, fingerprint and future provenance fields cannot disappear or change.
    assert value.get("scope_observation") == observation, value
    assert isinstance(value.get("reason"), str) and value["reason"], value

def tool_value(envelope):
    assert isinstance(envelope, dict) and isinstance(envelope.get("content"), list), envelope
    assert len(envelope["content"]) == 1 and envelope["content"][0].get("type") == "text", "Invalid native text envelope"
    value = json.loads(envelope["content"][0]["text"])
    assert isinstance(value, dict), value
    return value


def public_command(arguments):
    """The `command` member of the reply to these public command words."""
    grouped = arguments[0] in ("folder", "group", "index", "job", "mcp", "service", "skills")
    return " ".join(map(str, arguments[:2 if grouped else 1]))


def public_document(result, command):
    """The one `airk.cli/1` line that this public command prints with --json."""
    assert not result.stderr, f"Public command wrote to stderr: {result.stderr[-4096:]}"
    document = json.loads(result.stdout)
    assert document["schema"] == "airk.cli/1" and document["ok"] is (result.returncode == 0), document
    assert document["ok"] is ("error" not in document), f"Public command contradicts itself: {document}"
    assert document["command"] == command, f"Expected the reply of {command!r}: {document}"
    return document


def public_data(result, command):
    """The `data` of a public command that must succeed. A reply without data proves nothing."""
    document = public_document(result, command)
    assert document["ok"] is True, f"Public command failed: exit {result.returncode}, {document}"
    assert isinstance(document["data"], dict) and document["data"], f"Public command returned no data: {document}"
    return document["data"]


def public_refusal(result, command, code, *, exit, retryable=False):
    """The `error` of a public command that must refuse in exactly this way and return no data."""
    document = public_document(result, command)
    error = document.get("error") or {}
    assert (result.returncode == exit and "data" not in document and error.get("code") == code
            and error.get("retryable") is retryable), (
        f"Expected {command!r} to refuse with {code}, exit {exit}, retryable {retryable}: "
        f"exit {result.returncode}, {document}")
    return error


def unsubmitted_busy(envelope):
    if not isinstance(envelope, dict) or envelope.get("isError") is not True:
        return False
    try:
        error = tool_value(envelope)["error"]
        if not isinstance(error, dict):
            return False
        code = error.get("code")
        return (code in ("direct_query_admission", "direct_query_setup") and error.get("reason") == "busy"
                and error.get("query_submitted") is False and error.get("retryable") is True
                and error.get("fresh_brokerage_required") is (code == "direct_query_setup"))
    except (AssertionError, AttributeError, IndexError, KeyError, TypeError, ValueError):
        return False


def read_retry_delay(envelope):
    if not isinstance(envelope, dict):
        return None
    if envelope.get("schema") == "airk.cli/1":
        # The public command's own document says whether this same read may repeat.
        error = envelope.get("error")
        if envelope.get("ok") is not False or not isinstance(error, dict) or error.get("retryable") is not True:
            return None
        delay = error.get("retry_after_ms", 250)
        return delay / 1000 if type(delay) is int and 1 <= delay <= 5000 else None
    if unsubmitted_busy(envelope):
        delay = tool_value(envelope)["error"].get("retry_after_ms")
        return delay / 1000 if type(delay) is int and 1 <= delay <= 1000 else None
    if envelope.get("isError") is not True:
        return None
    try:
        hint = tool_value(envelope)
        delay = hint.get("retry_after_ms")
        if (hint.get("status") == "retry" and hint.get("retryable") is True
                and hint.get("action") == "repeat_same_request"
                and hint.get("code") in ("publication_busy", "selection_busy")
                and type(delay) is int and 1 <= delay <= 1000):
            return delay / 1000
    except (AssertionError, AttributeError, IndexError, KeyError, TypeError, ValueError):
        pass
    return None


class ObservationTimeout(AssertionError):
    pass


def remaining(deadline, ceiling):
    budget = min(ceiling, deadline - time.monotonic())
    if budget <= 0:
        raise ObservationTimeout("Native observation deadline exhausted")
    return budget


REGISTRY_REPLY_UNKNOWN = {"status": "failure", "code": "registry_response_unknown_retry_with_key"}


def is_metadata_refusal(response):
    return response.get("status") in ("failure", "incompatible", "catalog_index_name_conflict")


def registry_settlements():
    """Read the fixture table generated from the exhaustive Rust classification."""
    table_path = Path(__file__).with_name("registry-settlements.json")
    return json.loads(table_path.read_text(encoding="utf-8"))

REGISTRY_SETTLEMENTS = registry_settlements()


def settle_registration(invoke, operation, inputs, deadline):
    after, revision = None, None
    while True:
        response = metadata_rpc(invoke, {"projects": {
            "after": after, "revision": revision, "limit": 32,
        }}, deadline)
        page = response["page"]
        for project in page["projects"]:
            if operation == "register" and project["registration"] == inputs["project"]:
                return {"status": "registered", "project": project}
            if (operation == "pause" and project["registration"]["binding"] == inputs["project"]
                    and project["paused"] is inputs["paused"]):
                return {"status": "registered", "project": project}
        after, revision = page["after"], page["revision"]
        if after is None:
            return REGISTRY_REPLY_UNKNOWN


def settle_catalog_write(invoke, operation, inputs, deadline):
    if operation == "catalog_apply":
        request = inputs["request"]
        preview_digest = inputs["preview_digest"]
        receipt_kind, outcome_kind = "catalog_receipt", "catalog_applied"
    else:
        request = inputs["draft"]["request"]
        receipt_kind, outcome_kind = "catalog_index_setup_receipt", "catalog_index_setup_applied"
    lookup = {field: request[field] for field in ("caller", "key")}
    while True:
        observed = metadata_rpc(invoke, {receipt_kind: lookup}, deadline)
        assert observed["status"] == receipt_kind, observed
        receipt = observed.get("receipt")
        if receipt is not None:
            if operation == "catalog_apply":
                assert receipt["caller"] == request["caller"] and receipt["key"] == request["key"], observed
                assert receipt["catalog_revision"] == request["expected_catalog_revision"] + 1, observed
                fence = observed.get("fence")
                if not receipt["authority_fence_required"]:
                    return {"status": outcome_kind, "receipt": receipt}
                if fence and fence["state"] == "applied":
                    full = fence["value"]
                    assert full["request"] == request and full["metadata"] == receipt, observed
                    assert full["preview_digest"] == preview_digest, observed
                    return {"status": outcome_kind, "receipt": receipt, "fenced_receipt": full}
            else:
                assert receipt["request"] == request, observed
                if receipt["stage"] == "ready":
                    return {"status": outcome_kind, "receipt": receipt}
        time.sleep(min(0.025, remaining(deadline, 90)))


def metadata_rpc(invoke, method, deadline=None, *, expected_failure=None):
    """Settle the typed unknown reply of a fixture's exact read, key or saved nonce."""
    deadline = min(deadline if deadline is not None else float("inf"), time.monotonic() + 90)
    operation, inputs = ((method, None) if isinstance(method, str)
                         else next(iter(method.items()), (None, None)))
    exact = json.dumps(method)
    rule = REGISTRY_SETTLEMENTS.get(operation)
    while True:
        remaining(deadline, 90)
        value = invoke(exact, deadline)
        remaining(deadline, 90)
        if value != REGISTRY_REPLY_UNKNOWN or expected_failure is not None:
            break
        if rule in {"Observe", "Keyed", "Idempotent"}:
            time.sleep(min(0.025, remaining(deadline, 90)))
            continue
        if rule == "Status":
            if operation == "configure_watch":
                observed = metadata_rpc(invoke, {"watch": {"project": inputs["project"]}}, deadline)
                if (observed["status"] == "watch" and observed["project"] == inputs["project"]
                        and observed["observation"]["enabled"] is inputs["enabled"]):
                    value = observed
            elif operation in {"register", "pause"}:
                value = settle_registration(invoke, operation, inputs, deadline)
            elif operation in {"catalog_apply", "catalog_index_setup_apply"}:
                value = settle_catalog_write(invoke, operation, inputs, deadline)
        # Payload-dependent operations use the private pipe. The CLI metadata
        # relay refuses those methods and cannot settle their native replies.
        break
    if value == REGISTRY_REPLY_UNKNOWN:
        raise AssertionError(f"Native metadata outcome unknown for {operation}: {value['code']}")
    if (is_metadata_refusal(value)
            and (expected_failure is None or value != {"status": "failure", "code": expected_failure})):
        raise AssertionError(f"Native metadata refused: {value}")
    return value


def read_envelope(read, deadline, attempts=41, admission_only=False, *, accept_refusal=None):
    """Only complete typed rejection authorizes exact read replay; never transport errors."""
    for attempt in range(attempts):
        remaining(deadline, 120)
        envelope = read(deadline)
        remaining(deadline, 120)
        assert isinstance(envelope, dict), "Native read returned no object"
        if envelope.get("isError") is True and accept_refusal and accept_refusal(envelope):
            return envelope, attempt
        delay = read_retry_delay(envelope)
        if admission_only and not unsubmitted_busy(envelope):
            delay = None
        if delay is None or attempt + 1 == attempts or time.monotonic() + delay >= deadline:
            if envelope.get("schema") == "airk.cli/1" and envelope.get("ok") is not True:
                raise AssertionError("Public read refused; no further safe replay within budget: code="
                                     + str((envelope.get("error") or {}).get("code")))
            if envelope.get("isError") is True:
                # Contract codes only; arbitrary error text can contain source paths.
                # A plain identifier is a code and can hold no path, so the log
                # names the refusal (for example tool_disabled) instead of hiding it.
                code = "unknown"
                try:
                    value = tool_value(envelope)
                    candidate = value.get("code") if value.get("status") == "retry" else value.get("error", {}).get("code")
                    if isinstance(candidate, str) and re.fullmatch(r"[A-Za-z_]{1,64}", candidate):
                        code = candidate
                except (AssertionError, AttributeError, KeyError, TypeError, ValueError):
                    pass
                raise AssertionError(f"Native read rejected; no further safe replay within budget: code={code}")
            return envelope, attempt
        time.sleep(delay)
    raise AssertionError("Native read attempt budget exhausted")


def status_summary(value):
    """Content-free diagnostics: never print source/error messages or process paths."""
    obj = lambda item: item if isinstance(item, dict) else {}
    work, runtime = obj(value.get("work")), obj(value.get("runtime"))
    worker, service = obj(work.get("worker")), obj(runtime.get("service"))
    state, code = value.get("index_state"), obj(value.get("index_error")).get("code")
    flag = lambda item: item if type(item) is bool else None
    return {"index_state": state if state in ("available", "unavailable") else "invalid",
            "code": code if code in ("index_status_unavailable", "index_worker_unavailable") else "unknown",
            "service_responsive": flag(service.get("responsive")), "service_accepting": flag(service.get("accepting")),
            "service_observation_available": bool(service) and "service_error" in runtime and runtime["service_error"] is None,
            "worker_observed": worker.get("identity") is not None,
            "automatic_start_blocked": flag(worker.get("automatic_start_blocked")),
            "metadata_samples_complete": work.get("failed_observations") == []}


def publication_pending(value, collection, project):
    """Validate observations, not retry hints. Unavailable can conceal a permanent cause."""
    assert isinstance(value, dict), "Native status is not an object"
    summary = status_summary(value)
    if value.get("index_state") == "available":
        assert (value.get("collection") == collection and isinstance(value.get("publication"), dict)
                and value["publication"].get("collection") == collection
                and isinstance(value["publication"].get("token"), str) and value["publication"]["token"]
                and type(value.get("files")) is int and value["files"] >= 0), summary
        return False
    error = value.get("index_error")
    assert (value.get("index_state") == "unavailable" and isinstance(error, dict)
            and isinstance(error.get("message"), str)
            and all(key in value and value[key] is None for key in ("publication", "files", "chunks"))), summary
    runtime, work = value.get("runtime"), value.get("work")
    assert isinstance(runtime, dict) and isinstance(work, dict), summary
    service, worker = runtime.get("service"), work.get("worker")
    assert isinstance(service, dict) and isinstance(worker, dict), summary
    if error.get("code") == "index_status_unavailable":
        assert value.get("collection") == collection, summary
    else:
        assert error.get("code") == "index_worker_unavailable" and value.get("project") == project, summary
        assert work.get("serving_worker_unavailable") is True, summary
        assert isinstance(runtime.get("index_worker"), dict) and runtime["index_worker"].get("process") is None, summary
    assert ("service_error" in runtime and runtime["service_error"] is None and service.get("responsive") is True
            and service.get("accepting") is True and work.get("basis") == "instance_bound_service_metadata"
            and work.get("failed_observations") == [] and worker.get("automatic_start_blocked") is False), summary
    identity = worker.get("identity")
    assert identity is None or (isinstance(identity, dict) and identity.get("project") == project
                                and isinstance(service.get("instance"), str) and identity.get("service") == service["instance"]), summary
    return True


def observe_publication(read, collection, project, deadline):
    last = None
    announced = False
    while time.monotonic() < deadline:
        try:
            value = read(deadline)
            remaining(deadline, 120)
        except (ObservationTimeout, subprocess.TimeoutExpired, queue.Empty):
            raise ObservationTimeout(f"Publication observation deadline exhausted; cause remains unknown: {last}") from None
        if not publication_pending(value, collection, project):
            return value
        last = status_summary(value)
        if not announced:
            print("Waiting for a publication observation: " + json.dumps(last), file=sys.stderr, flush=True)
            announced = True
        time.sleep(min(0.025, max(0, deadline - time.monotonic())))
    raise ObservationTimeout(f"Publication observation deadline exhausted; cause remains unknown: {last}")


def unsettled_native_work(rpc):
    """Accepted work that has not settled, for every registered project.

    Owner management observations only: each project's pending, queued and
    running jobs, and a watcher whose requested revision is not complete yet.
    The summary holds job kinds and states, never paths or source text.
    """
    unsettled, after, revision = [], None, None
    while True:
        page = rpc({"projects": {"after": after, "revision": revision, "limit": 32}})["page"]
        for entry in page["projects"]:
            binding = entry["registration"]["binding"]
            progress = rpc({"progress": {"project": binding}})
            assert progress["status"] == "progress" and progress["project"] == binding, progress
            jobs = [job for job in (progress["pending_job"], *progress["queued_jobs"]) if job is not None]
            sample = progress["observation"]
            if sample is not None and sample["job"]["state"] in ("pending", "running"):
                jobs.append(sample["job"])
            # The pending job is also the head of the queue: count each job once.
            distinct = {job.get("id", number): job for number, job in enumerate(jobs)}
            unsettled += [{"kind": job.get("kind"), "state": job.get("state")} for job in distinct.values()]
            if progress["queue_truncated"] is not False:
                unsettled.append({"kind": "queue_truncated", "state": None})
            watch = rpc({"watch": {"project": binding}})
            assert watch["status"] == "watch" and watch["project"] == binding, watch
            observed = watch["observation"]
            if observed["enabled"] is True and observed["completed_revision"] != observed["requested_revision"]:
                unsettled.append({"kind": "watch", "state": "requested"})
        after, revision = page["after"], page["revision"]
        if after is None:
            return unsettled


def wait_native_work_settled(rpc, reason, budget=180):
    """Wait until no accepted native work is pending, then let the caller act.

    Activation, rollback, retirement, uninstall and Stop take a native
    checkpoint, and the service refuses it with native_checkpoint_pending
    while a job it accepted is unfinished. The refusal is correct, so a
    fixture never issues the operation early, never repeats a refused one and
    never takes the refusal as success. It observes the documented progress
    and watch state first, under one scaled fixture deadline.
    """
    started = time.monotonic()
    deadline = started + test_time.scaled_wait(budget)
    seen = []
    while True:
        unsettled = unsettled_native_work(rpc)
        if not unsettled:
            return {"before": reason, "waited_seconds": round(time.monotonic() - started, 3), "waited_on": seen}
        if unsettled not in seen and len(seen) < 16:
            seen.append(unsettled)
        if time.monotonic() >= deadline:
            raise AssertionError(f"Accepted native work did not settle before {reason}: {unsettled}")
        time.sleep(0.1)


def runtime_root(directory):
    root = directory.resolve(strict=True)
    if root.parts[-3:] == ("AIRK.app", "Contents", "MacOS"):
        root = root.parents[2]
    if not root.is_dir():
        raise ValueError("Expected a native runtime directory")
    return root


# Exact retained artifacts whose source contracts were reviewed. Runtime schema
# describes executable packaging; it never identifies registry authority.
# The 1.5.12 schema-8 startup bridge has an authentic historical-DDL regression;
# audited_imported_legacy admits its producer preflight, not a passing migration.
REVIEWED_RUNTIME_CONTRACTS = {
    ("1ec0c84311eab5362e6404205c0ba8aa65b7bf92f7f0b278c76c35d4c80e4651",
     "b98e439b8eab96b8825f0786af68a6d6d6a01f349ae7a6ace101d95d3718c20b"):
        {"version": "1.5.12", "authority": "legacy", "input_owner": "legacy_cli", "migration_path": "audited_imported_legacy", "historical_contract_review_revision": "d3b80ddf1c9af3acf97eb8f2f97960a7c2d6c3b7", "compiled_source_revision": "d3b80ddf1c9af3acf97eb8f2f97960a7c2d6c3b7"},
    ("be73a42fb700d058dd4b2719a672d82c7a82ad9e0e5eb527529c2f23ac4ae30a",
     "51536a705cf9cbabe4947cacddf43a8cb29b0af8bad4e23ca7f293aa6dd347fa"):
        {"version": "1.8.12", "authority": "catalog", "input_owner": "native_administrative", "migration_path": "reviewed_catalog", "historical_contract_review_revision": "3c6e81cf5911751aac8dbe6767ea77abab11d206"},
}


def reviewed_runtime_contract(manifest_sha256, source_sha256, version):
    """Exact source/artifact admission to a preflight, never an acceptance result."""
    contract = REVIEWED_RUNTIME_CONTRACTS.get((manifest_sha256, source_sha256))
    if contract is None or contract["version"] != version:
        raise ValueError("Unreviewed managed predecessor contract; no service may start")
    return contract


def runtime_builder():
    specification = importlib.util.spec_from_file_location("client_fixture_runtime_builder", Path(__file__).with_name("build-service-runtime.py"))
    builder = importlib.util.module_from_spec(specification)
    specification.loader.exec_module(builder)
    return builder


def file_sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def paired_images(runtime):
    """(airk, airk) of a classified split pair, named by split_receipts.IMAGES for its own OS."""
    metadata = json.loads((runtime / "airk-runtime.json").read_bytes())
    images = runtime_builder().split_receipts().IMAGES[metadata["os"]]
    service, cli = runtime / images["airk"], runtime / images["airkctl"]
    for image in (service, cli):
        if image.is_symlink() or not image.is_file():
            raise ValueError("Split pair image is missing or linked: " + image.name)
    return service, cli


def split_cli(binary, cli=None):
    """The split pair's airk beside `binary` (its airk service image), else None.

    A pre-split runtime has one image for user commands and the service. An
    explicit `cli` must be exactly the pair's own airk; it never selects another.
    """
    root = runtime_root(binary.parent)
    metadata = root / "airk-runtime.json"
    value = json.loads(metadata.read_bytes()) if metadata.is_file() else None
    if not (isinstance(value, dict) and value.get("schema") == runtime_builder().split_receipts().PAIR_METADATA):
        if cli is not None:
            raise ValueError("A pre-split runtime has no separate airk image")
        return None
    if classify_runtime(root)["topology"] != "split_pair":
        raise ValueError("Unsupported split pair runtime")
    service, paired = paired_images(root)
    if not service.samefile(binary):
        raise ValueError("--binary must name the split pair's airk service image")
    if cli is not None and not Path(cli).resolve(strict=True).samefile(paired):
        raise ValueError("--airkctl must name the split pair's own airk image")
    return paired


def original_pair_json(raw):
    """Reject duplicate raw fields before the existing C7 object validator."""
    def unique(pairs):
        result = {}
        for key, value in pairs:
            if key in result:
                raise ValueError("Duplicate original pair metadata field: " + key)
            result[key] = value
        return result
    return json.loads(raw, object_pairs_hook=unique)


def original_pair_metadata(path, maximum):
    """A bounded read before parsing/hashing original fixture metadata."""
    if path.is_symlink() or not path.is_file() or path.stat().st_size > maximum:
        raise ValueError("Original metadata exceeds its native bound or is redirected: " + path.name)
    with path.open("rb") as source:
        raw = source.read(maximum + 1)
    if len(raw) > maximum:
        raise ValueError("Original metadata grew beyond its native bound: " + path.name)
    return raw


def original_pair_inputs(runtime):
    return {name: original_pair_metadata(runtime / name, maximum) for name, maximum in (
        ("airk-runtime.json", 4096), ("airk-install.json", 512 * 1024), ("airk-build.json", 16384))}


def original_split_pair_payload(runtime):
    """Verify and stage the original C7 pair unchanged for private lifecycle checks.

    This is an isolated legacy lifecycle fixture, never modern I4 setup.
    The default split_fixture_payload adapter remains historical and unchanged.
    """
    runtime = runtime_root(runtime)
    inputs = original_pair_inputs(runtime)
    raw_metadata, raw_manifest, receipt_raw = (inputs[name] for name in
        ("airk-runtime.json", "airk-install.json", "airk-build.json"))
    metadata = original_pair_json(raw_metadata)
    runtime_builder().split_receipts().validate_pair_metadata(metadata)
    if not runtime_builder().split_pair_version(metadata["version"]):
        raise ValueError("Original metadata fixture requires a complete current split pair")
    manifest = original_pair_json(raw_manifest)
    identity = {key: metadata[key] for key in ("version", "os", "arch")}
    files = manifest.get("files") if isinstance(manifest, dict) else None
    if (set(manifest) != {"schema", "version", "os", "arch", "files"}
            or manifest["schema"] != runtime_builder().split_receipts().INSTALL_MANIFEST or {key: manifest[key] for key in identity} != identity
            or not isinstance(files, dict) or not 4 <= len(files) <= 2048):
        raise ValueError("Original pair inventory does not match full metadata")
    images = runtime_builder().split_receipts().IMAGES[metadata["os"]]
    if (any(files.get(images[role]) != metadata[role + "_sha256"] for role in ("airk", "airkctl"))
            or not {"airk-runtime.json", "airk-build.json"} <= set(files)):
        raise ValueError("Original pair inventory omits image/build authority")
    for name, expected in files.items():
        parts = name.split("/")
        if (not name or "\\" in name or ":" in name or Path(name).is_absolute()
                or any(part in ("", ".", "..") for part in parts)):
            raise ValueError("Unsafe original pair inventory path")
        path = runtime.joinpath(*parts)
        if path.is_symlink() or not path.is_file() or not path.resolve(strict=True).is_relative_to(runtime):
            raise ValueError("Original pair inventory input redirected or missing")
        if file_sha256(path) != expected:
            raise ValueError("Original pair differs from sealed inventory: " + name)
    receipt = original_pair_json(receipt_raw)
    runtime_builder().split_receipts().validate_build_receipt(receipt)
    if receipt["runtime"] != metadata:
        raise ValueError("Original build receipt differs from complete pair metadata")
    return runtime


def split_fixture_payload(pair, destination):
    """U93 interim fixture payload for a split pair (schema 3); the source pair is never changed.

    The interim `runtime stage` decodes only the schema-1/2 executable receipts.
    Exactly as the Rust reviewed fixture does (crates/airk-cli/tests/common/
    reviewed.rs `payload`), the pair's files are copied under a schema-2
    single-image receipt that names the same `airk` digest, with a fixture
    provenance notice. Every copied file is verified against the pair's sealed
    inventory. Installing the real pair belongs to the setup role and the split
    installers (§9.5), not to this fixture.
    """
    pair = runtime_root(pair)
    if classify_runtime(pair)["topology"] != "split_pair":
        raise ValueError("Expected a split pair runtime")
    metadata = json.loads((pair / "airk-runtime.json").read_bytes())
    manifest = json.loads((pair / "airk-install.json").read_bytes())
    files = manifest.get("files") if isinstance(manifest, dict) else None
    identity = {key: metadata[key] for key in ("version", "os", "arch")}
    if (set(manifest) != {"schema", "version", "os", "arch", "files"} or manifest["schema"] != runtime_builder().split_receipts().INSTALL_MANIFEST
            or {key: manifest[key] for key in identity} != identity
            or not isinstance(files, dict) or not 4 <= len(files) <= 2048):
        raise ValueError("Split pair inventory does not match its pair metadata")
    images = runtime_builder().split_receipts().IMAGES[metadata["os"]]
    if any(files.get(images[role]) != metadata[role + "_sha256"] for role in ("airk", "airkctl")):
        raise ValueError("Split pair inventory does not seal its two images")
    destination.mkdir()
    copied = {}
    for name, expected in sorted(files.items()):
        parts = name.split("/")
        if "\\" in name or any(part in ("", ".", "..") for part in parts) or Path(name).is_absolute():
            raise ValueError("Unsafe split pair inventory path")
        if name in ("airk-runtime.json", "airk-build.json"):
            continue  # Replaced by the schema-2 fixture receipt; reviewed.rs writes no build receipt.
        source = pair.joinpath(*parts)
        if source.is_symlink() or not source.is_file():
            raise ValueError("Split pair inventory file is missing or linked: " + name)
        target = destination.joinpath(*parts)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, target)
        if file_sha256(target) != expected:
            raise ValueError("Split pair file differs from its sealed inventory: " + name)
        copied[name] = expected
    def write(name, value):
        path = destination.joinpath(*name.split("/"))
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("xb") as stream:
            stream.write(json.dumps(value, separators=(",", ":")).encode("utf-8"))
        copied[name] = file_sha256(path)
    write("airk-runtime.json", {"schema": 2, **identity, "airk_sha256": metadata["airk_sha256"]})
    write("notices/fixture-provenance.json", {
        "schema": 1, "purpose": "private split-pair harness fixture (U93 interim staging)",
        "approval": "explicit local organization digest", "source_pair_airkctl_sha256": metadata["airkctl_sha256"],
        "release_qualified": False, "signature_qualified": False, "linked_dependency_notice_qualified": False})
    with (destination / "airk-install.json").open("x", encoding="utf-8") as stream:
        json.dump({"schema": 1, **identity, "files": dict(sorted(copied.items()))}, stream, indent=2)
        stream.write("\n")
    return destination


def split_fixture_source(pair, destination, *, preserve_pair_metadata=False):
    if preserve_pair_metadata:
        return original_split_pair_payload(pair)
    metadata = original_pair_json(original_pair_metadata(pair / "airk-runtime.json", 4096))
    builder = runtime_builder()
    # In a current pair the legacy single-image path names the CLI on every
    # platform (airk.exe, airk, AIRK.app/Contents/MacOS/airk). The schema-2
    # adapter would bind the service digest to that CLI file, and native staging
    # refuses the pair. Retain the complete pair so native staging resolves the
    # service and CLI separately.
    legacy_main = builder.runtime_names(metadata["os"])[0]
    if legacy_main == builder.split_receipts().IMAGES[metadata["os"]]["airkctl"]:
        return original_split_pair_payload(pair)
    return split_fixture_payload(pair, destination)


def classify_runtime(runtime):
    metadata_bytes = (runtime / "airk-runtime.json").read_bytes()
    metadata = json.loads(metadata_bytes)
    if not isinstance(metadata, dict):
        raise ValueError("Fixture runtime metadata must be an object")
    builder = runtime_builder()
    pair_schema = builder.split_receipts().PAIR_METADATA
    topologies = {1: "paired", 2: "single_image", pair_schema: "split_pair"}
    schema = metadata.get("schema")
    if type(schema) is not int or schema not in topologies:
        raise ValueError("Unsupported fixture executable topology")
    if schema == pair_schema:
        # split_receipts owns the exact pair metadata contract; the pair gate
        # owns which versions are split products. Neither approves state.
        try:
            builder.split_receipts().validate_pair_metadata(metadata)
            split = builder.split_pair_version(metadata["version"])
        except (ValueError, TypeError, KeyError) as error:
            raise ValueError("Unsupported split pair runtime metadata") from error
        if not split:
            raise ValueError("Unsupported split pair runtime version")
        authority = "catalog"
        input_owner = "native_administrative"
        migration_path = "reviewed_catalog"
        evidence = {"kind": "current_schema_4_pair_contract"}
    elif schema == 2:
        version = metadata.get("version")
        if (not isinstance(version, str)
                or not re.fullmatch(r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)", version)):
            raise ValueError("Unsupported single-image runtime version")
        # The builder owns executable topology. This classification does not
        # approve persisted state, an upgrade or the payload's authenticity;
        # native stage/activation still validates those independent contracts.
        main_digest = metadata.get("airk_sha256")
        if (set(metadata) != {"schema", "version", "os", "arch", "airk_sha256"}
                or not builder.single_image_version(version)
                or metadata.get("os") not in ("windows", "macos", "linux")
                or metadata.get("arch") not in ("x86_64", "aarch64")
                or not isinstance(main_digest, str) or len(main_digest) != 64
                or any(character not in "0123456789abcdef" for character in main_digest)):
            raise ValueError("Unsupported single-image runtime metadata")
        authority = "catalog"
        input_owner = "native_administrative"
        migration_path = "reviewed_catalog"
        evidence = {"kind": "current_schema_2_contract"}
    else:
        manifest_bytes = (runtime / "airk-install.json").read_bytes()
        manifest = json.loads(manifest_bytes)
        build_bytes = (runtime / "airk-build.json").read_bytes()
        build = json.loads(build_bytes)
        digest = lambda value: hashlib.sha256(value).hexdigest()
        if (manifest["files"].get("airk-runtime.json") != digest(metadata_bytes)
                or manifest["files"].get("airk-build.json") != digest(build_bytes)
                or build.get("runtime") != metadata):
            raise ValueError("Fixture source/metadata receipt is not sealed by its manifest")
        key = (digest(manifest_bytes), build["source"]["sha256"])
        contract = reviewed_runtime_contract(*key, metadata.get("version"))
        authority = contract["authority"]
        input_owner = contract["input_owner"]
        migration_path = contract["migration_path"]
        evidence = {"kind": "reviewed_artifact_source_contract", "manifest_sha256": key[0],
                    "source_sha256": key[1], "historical_contract_review_revision": contract["historical_contract_review_revision"]}
        if "compiled_source_revision" in contract:
            evidence["compiled_source_revision"] = contract["compiled_source_revision"]
    if authority not in ("legacy", "catalog") or schema >= 2 and authority != "catalog":
        raise ValueError("Unsupported fixture authority/topology combination")
    catalog = authority == "catalog"
    return {"topology": topologies[schema],
            "transport": "https" if schema >= 2 else "stdio", "authority": authority,
            "setup_owner": "reviewed_catalog_setup" if catalog else "raw_registration",
            "input_owner": input_owner, "original_scope": "catalog_session" if catalog else "service_project",
            "migration_provenance": "user_reviewed_project_grant" if catalog else "imported_legacy_snapshot",
            "migration_path": migration_path,
            "startup": "managed_install" if catalog else "foreground_service",
            "evidence": evidence}


runtime_compatibility = classify_runtime


def insert_settings_fragment(document, path, value):
    """Place one JSON fragment returned by the native settings page."""
    assert len(path) <= 32, path
    if not path:
        assert document is None, "Overlapping fixture settings records"
        return value
    part, *rest = path
    if "key" in part:
        document = {} if document is None else document
        assert isinstance(document, dict), part
        key = part["key"]
        document[key] = insert_settings_fragment(document.get(key), rest, value)
    elif "index" in part:
        document = [] if document is None else document
        index = part["index"]
        assert type(index) is int and 0 <= index < 4096 and isinstance(document, list), part
        if index >= len(document):
            document.extend([None] * (index + 1 - len(document)))
        document[index] = insert_settings_fragment(document[index], rest, value)
    else:
        assert "string_chunk" in part and not rest and isinstance(value, str), part
        document = "" if document is None else document
        assert isinstance(document, str) and len(document.encode("utf-8")) == part["string_chunk"]["offset"], part
        document += value
    return document


class Fixture:
    # A pre-split runtime has one image for user commands and the service.
    cli = None

    def __init__(self, runtime, owner, command_timeout=120, job_timeout=180, cli=None,
                 *, preserve_pair_metadata=False):
        self.runtime = runtime_root(runtime)
        # Every native path below derives from the resolved owner, never from
        # the caller's spelling, which may pass through a link.
        self.owner = owner = owner.resolve(strict=True)
        self.binary = self.runtime / ("airk.exe" if os.name == "nt" else "airk")
        if not self.binary.is_file():
            self.binary = self.runtime / "AIRK.app/Contents/MacOS/airk"
        self.control = owner / "control"
        self.projects = {}
        self.scopes = {}
        if type(preserve_pair_metadata) is not bool:
            raise ValueError("Original pair metadata requires explicit split fixture opt-in")
        if preserve_pair_metadata:
            original_pair_inputs(self.runtime)  # Before the existing initial classifier.
        self.compatibility = classify_runtime(self.runtime)
        if preserve_pair_metadata and self.compatibility["topology"] != "split_pair":
            raise ValueError("Original pair metadata requires explicit split fixture opt-in")
        self.preserve_pair_metadata = preserve_pair_metadata
        # A split pair's airk is the same single service image; HTTPS only.
        self.single_image = self.compatibility["topology"] in ("single_image", "split_pair")
        if self.compatibility["topology"] == "split_pair":
            # User commands run on the pair's airk; service start/exit
            # observations, private roles and U93 operations stay on airk.
            self.binary, self.cli = paired_images(self.runtime)
        if cli is not None and (self.cli is None or not Path(cli).resolve(strict=True).samefile(self.cli)):
            raise ValueError("--airkctl must name this split pair's own airk image")
        self.install = owner / "install"
        if self.managed_installation:
            self.control = owner / "state" / "control"
        self.managed_started, self.managed_stop = False, None
        self.managed_health = None
        retired_inputs = {"AIRK_BUNDLED_MODEL_DIR", "AIRK_TEST_MODEL_DIR", "AIRK_TEST_GTE_PAYLOAD"}
        self.environment = {name: value for name, value in os.environ.items() if name not in retired_inputs}
        self.environment["AIRK_MCP_RESPONSE_MODE"] = "full"
        specification = importlib.util.spec_from_file_location("client_fixture_git_config", Path(__file__).with_name("check-runtime-upgrade.py"))
        fixture_config = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(fixture_config)
        self.environment.update(fixture_config.isolated_git_environment(self.owner))
        self.log = (owner / "service.stderr").open("wb")
        self.child = None
        self.command_timeout = command_timeout
        self.job_timeout = job_timeout

    def __enter__(self):
        try:
            self.start()
        except BaseException:
            self.close()
            raise
        return self

    def __exit__(self, error_type, primary, traceback):
        try:
            self.close()
        except BaseException as cleanup:
            # A pending checkpoint can truthfully refuse ordinary Stop. Retain
            # both failures and the exact owned state; never clear a fence or
            # kill a discovered PID merely to make fixture teardown pass.
            def failure(error):
                message = str(error)
                return {"type": type(error).__name__, "message": message[:4096],
                        "message_truncated": len(message) > 4096}
            record = {"schema": 1, "fixture": str(self.owner), "fixture_preserved": True,
                      "primary_error": failure(primary) if primary is not None else None,
                      "cleanup_error": failure(cleanup)}
            self.cleanup_failure = record
            note = "Owned fixture cleanup also failed; preserve and recover its native operation: " + str(self.owner)
            try:
                evidence = self.owner / ("managed-cleanup-error-" + uuid.uuid4().hex + ".json")
                with evidence.open("x", encoding="utf-8") as output:
                    json.dump(record, output, ensure_ascii=False, indent=2)
                    output.write("\n")
                note += "; evidence: " + str(evidence)
            except Exception as recording:
                note += "; cleanup evidence could not be written (" + type(recording).__name__ + ")"
            if primary is None:
                cleanup.add_note(note)
                raise
            primary.add_note(note)
            # Returning false preserves the original exception and traceback.
        return False

    def user_command(self, *args):
        """A user command: the split pair's airk, else the pre-split image's own CLI."""
        return [str(self.cli or self.binary), *map(str, args)]

    def service_command(self, *args, selector=True):
        """The airk service image. On a split pair, U93 pre-split operations go behind
        the interim selector; selector=False passes exact arguments (private roles,
        apply the role selector when invoking the service image."""
        prefix = INTERIM_SELECTOR if selector and self.cli is not None else ()
        return [str(self.binary), *prefix, *map(str, args)]

    def execute(self, command, *, input=None, check=True, timeout=None):
        result = subprocess.run(command, input=input, capture_output=True,
                                text=True, encoding="utf-8", timeout=min(self.command_timeout, timeout) if timeout is not None else self.command_timeout, cwd=self.runtime, env=self.environment,
                                creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0)
        if check and result.returncode:
            raise AssertionError(f"Native client failed ({result.returncode}): {result.stderr[-4096:]} {result.stdout[-4096:]}")
        return result

    def run(self, *args, input=None, check=True, timeout=None):
        return self.execute(self.user_command(*args), input=input, check=check, timeout=timeout)

    def service_run(self, *args, input=None, check=True, timeout=None, selector=True):
        return self.execute(self.service_command(*args, selector=selector), input=input, check=check, timeout=timeout)

    def start(self):
        if self.managed_installation:
            source = self.runtime
            if self.cli is not None:
                source = split_fixture_source(self.runtime, self.owner / "pair-fixture-payload",
                                              preserve_pair_metadata=self.preserve_pair_metadata)
            identity = hashlib.sha256((source / "airk-install.json").read_bytes()).hexdigest()
            staged = json.loads(self.service_run("runtime", "stage", "--source", source, "--install-dir", self.install,
                "--state-dir", self.owner / "state", "--approved-sha256", identity,
                "--verification-basis", "organization-digest").stdout)
            self.managed_started = True  # Activation may start before an uncertain response.
            activated = json.loads(self.service_run("runtime", "activate", "--install-dir", self.install, "--runtime-sha256", identity).stdout)
            if not self.single_image:
                self.service_run("runtime", "ensure", "--install-dir", self.install)
            inspection = json.loads(self.service_run("runtime", "inspect", "--install-dir", self.install).stdout)
            expected_main = self.install / "runtimes" / identity / self.binary.relative_to(self.runtime)
            assert Path(inspection["control_dir"]).samefile(self.control)
            assert Path(inspection["executable"]).samefile(expected_main)
            assert hashlib.sha256(expected_main.read_bytes()).hexdigest() == hashlib.sha256(self.binary.read_bytes()).hexdigest()
            self.binary = expected_main
            self.managed_health = self.rpc("health")["observation"]
            assert self.managed_health["runtime_sha256"] == identity
            assert self.managed_health["executable_sha256"] == hashlib.sha256(self.binary.read_bytes()).hexdigest()
            (self.owner / "managed-start.json").write_text(json.dumps({"stage":staged,"activation":activated,"inspect":inspection,"health":self.managed_health},indent=2)+"\n")
            return
        self.child = subprocess.Popen([str(self.binary), "serve", "--runtime-dir", str(self.control)],
                                      stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=self.log,
                                      cwd=self.runtime, env=self.environment,
                                      creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0)
        deadline = time.monotonic() + 90
        while time.monotonic() < deadline:
            if self.run("service", "health", "--runtime-dir", self.control, check=False).returncode == 0:
                return
            if self.child.poll() is not None:
                raise AssertionError("Owned native fixture exited during startup")
            time.sleep(0.05)
        raise AssertionError("Owned native service did not become healthy")

    def assert_alive(self):
        if self.managed_installation:
            actual = self.rpc("health")["observation"]
            assert actual["instance"] == self.managed_health["instance"]
            assert actual["runtime_sha256"] == self.managed_health["runtime_sha256"]
            assert actual["executable_sha256"] == self.managed_health["executable_sha256"]
        else:
            assert self.child.poll() is None, "Owned shared service disappeared"

    def close(self):
        try:
            if self.managed_installation and self.managed_started and self.managed_stop is None:
                actual = self.rpc("health")["observation"]
                if self.managed_health is not None:
                    self.assert_alive()
                # A current pair refuses Stop while accepted work is pending.
                # After a failure the original error stays first: no extra wait.
                if self.cli is not None and sys.exc_info()[1] is None:
                    self.settled_before_stop = wait_native_work_settled(self.rpc, "the managed stop")
                inspection = json.loads(self.service_run("runtime","inspect","--install-dir",self.install).stdout)
                assert inspection["selection"]["active"] == actual["runtime_sha256"]
                assert actual["executable_sha256"] == hashlib.sha256(self.binary.read_bytes()).hexdigest()
                epoch = self.rpc("request_epoch")
                request = {"caller":uuid.uuid4().hex,"key":{"namespace":epoch["namespace"],"epoch":epoch["epoch"],"nonce":uuid.uuid4().hex},
                           "action":"stop","expected_instance":actual["instance"],"runtime":actual["runtime_sha256"],"force":False}
                (self.owner / "managed-stop-request.json").write_text(json.dumps(request,indent=2)+"\n")
                response = json.loads(self.service_run("runtime","lifecycle","--install-dir",self.install,input=json.dumps(request)).stdout)
                (self.owner / "managed-stop-result.json").write_text(json.dumps(response,indent=2)+"\n")
                expected = {key:value for key,value in request.items() if key != "force"}
                expected["manager"] = False
                assert response["status"] == "lifecycle" and response["record"]["phase"] == "complete"
                assert response["record"]["request"] == expected
                assert self.run("service","health","--runtime-dir",self.control,check=False).returncode != 0
                self.managed_stop = response
                return
            if self.child is not None:
                if self.child.poll() is None:
                    self.run("service", "shutdown", "--runtime-dir", self.control, check=False)
                try:
                    self.child.wait(timeout=45)
                    assert self.child.returncode == 0, "Owned native service failed during graceful shutdown"
                except subprocess.TimeoutExpired:
                    # Only this Popen child can be terminated; never discover/kill a PID.
                    self.child.kill()
                    self.child.wait(timeout=15)
                    raise AssertionError("Owned service failed to drain")
        finally:
            self.log.close()

    def rpc(self, method, *, deadline=None):
        def invoke(exact, until):
            return json.loads(self.run("service", "rpc", "--runtime-dir", self.control, "--stdin",
                                       input=exact, timeout=remaining(until, 90)).stdout)
        return metadata_rpc(invoke, method, deadline)

    @property
    def managed_installation(self):
        return self.compatibility["startup"] == "managed_install"

    @property
    def catalog_authority(self):
        return self.compatibility["authority"] == "catalog"

    @property
    def named_index_scope(self):
        return getattr(self, "compatibility", {}).get("topology") == "split_pair"

    def public(self, *arguments, timeout=None):
        """The `data` of one public command that is submitted once."""
        return public_data(self.run(*self.open_service(), *arguments, "--json", timeout=timeout, check=False),
                           public_command(arguments))

    def public_read(self, *arguments, deadline=None):
        """The `data` of one public read, repeated only while its refusal is retryable."""
        deadline = min(deadline if deadline is not None else float("inf"), time.monotonic() + 90)
        while True:
            result = self.run(*self.open_service(), *arguments, "--json", check=False,
                              timeout=remaining(deadline, 90))
            error = public_document(result, public_command(arguments)).get("error") or {}
            delay = (error.get("retry_after_ms") or 250) / 1000
            if error.get("retryable") is not True or time.monotonic() + delay >= deadline:
                return public_data(result, public_command(arguments))
            time.sleep(delay)

    def register_named_index(self, name, root, data):
        # An accepted setup that still waits is finished by the same command and
        # the same request. Every other failure stops the fixture.
        deadline = time.monotonic() + self.job_timeout
        command = ("folder", "add", root, "--name", name, "--storage", data, "--watch", "off")
        preview = self.public(*command, "--preview", timeout=remaining(deadline, 90))
        request = preview["draft"]["request"]
        while True:
            result = self.run(*self.open_service(), *command, "--apply", preview["request_id"], "--json",
                              check=False, timeout=remaining(deadline, 90))
            if result.returncode == 0:
                break
            pending = public_refusal(result, "folder add", "change_pending", exit=6, retryable=True)
            assert pending["request_id"] == preview["request_id"], pending
            time.sleep(min(0.25, remaining(deadline, 90)))
        receipt = public_data(result, "folder add")["receipt"]
        assert receipt["stage"] == "ready", receipt
        assert receipt["request"] == request, "Native setup receipt names another draft"
        registration = request["registration"]
        assert Path(registration["root"]).samefile(root) and Path(registration["data_root"]).samefile(data), (
            "Native setup registration changed the fixture's source or data directory")
        self.projects[name] = registration
        self.scopes[name] = {"index_id": receipt["index_id"]}

    def register(self, name, root, data):
        if self.named_index_scope:
            self.register_named_index(name, root, data / name)
            return
        if self.catalog_authority:
            spec = importlib.util.spec_from_file_location("runtime_reviewed_fixture", Path(__file__).with_name("check-runtime-upgrade.py"))
            reviewed = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(reviewed)
            # Each Index has its exact owned storage leaf; no ambient machine grant.
            registration, selection = reviewed.reviewed_fixture(self.rpc, root, data / name, collection=name)
            self.projects[name], self.scopes[name] = registration, selection
            return
        prepared = json.loads(self.run("--root", root, "--data-dir", data, "--collection", name,
                                       "service", "prepare-registration").stdout)
        observed = self.rpc({"register": {"project": prepared}})
        assert observed["project"]["registration"] == prepared
        self.projects[name] = prepared

    def arguments(self, name):
        assert not self.named_index_scope, "Current tool calls must name their index per call"
        if self.catalog_authority:
            selected = self.scopes[name].copy()
            descriptor = self.rpc({"catalog_host_context": {"key": selected["context_key"], "expected_catalog_revision": None}})["descriptor"]
            assert descriptor["namespace"] == selected["namespace"]
            selected["expected_catalog_revision"] = descriptor["catalog_revision"]
            return ["--service-runtime-dir", str(self.control), "--catalog-session", json.dumps(selected)]
        return self.management_arguments(name)

    def management_arguments(self, name):
        """Owned fixture accounting/admin path; never derived from an evidence grant.

        Only a registration returned by this fixture's native setup is accepted.
        Evidence queries must keep using arguments()/query()/tool() instead.
        """
        project = self.projects[name]
        return ["--service-runtime-dir", str(self.control), "--service-project", project["binding"],
                "--root", project["root"], "--data-dir", project["data_root"], "--collection", project["collection"]]

    def project_setting(self, project, view):
        quota = view in ("quota_policy", "quota_status")
        assert quota or view in ("extraction_policy", "roots", "scan_limits"), \
            "Unsupported fixture settings view"
        if self.named_index_scope:
            binding = self.projects[project]["binding"]
            cursor, document, expected = None, None, None
            seen = set()
            for _ in range(256):
                response = self.owner_control({"native_read": {
                    "project": binding, "request": {"settings": {
                        "view": view, "cursor": cursor, "max_bytes": 20 << 10}}}})
                assert response["status"] == "native_read", response
                page = response["result"]
                identity = (page["digest"], page["total_items"])
                assert (expected is None or expected == identity) and 0 < identity[1] <= 4096, page
                expected = identity
                assert page["items"], page
                for item in page["items"]:
                    path = json.dumps(item["path"], sort_keys=True)
                    assert path not in seen, item
                    seen.add(path)
                    document = insert_settings_fragment(document, item["path"], item["value"])
                assert len(seen) <= identity[1], page
                cursor = page["cursor"]
                if cursor is None:
                    assert len(seen) == identity[1] and document["project"] == binding, page
                    return document["value"]
            raise AssertionError("Fixture settings exceeded the native page bound")
        scope = self.management_arguments(project) if quota else self.arguments(project)
        return json.loads(self.run(*scope, "settings", view).stdout)

    def owner_control(self, method, *, deadline=None):
        """One native request on the same-user owner pipe."""
        with owner_session(self, deadline=deadline) as (exchange, _, _):
            reply = exchange({"control": {"method": method}})
        assert reply["status"] == "control", reply
        return reply["response"]

    def tool(self, project, tool, arguments=None):
        return self.query(project, "tools", "call", tool, "--args",
                          json.dumps(arguments or {"response_mode": "full"}))

    def published_status(self, project, deadline=None):
        deadline = min(deadline if deadline is not None else float("inf"), time.monotonic() + 90)
        registration = self.projects[project]
        return observe_publication(lambda until: self.query(project, "tools", "call", "airk_diagnostics", "--args",
                                                           '{"response_mode":"full"}', deadline=until),
                                   registration["collection"], registration["binding"], deadline)

    def source_job_progress(self, project, receipt):
        """Return a work observation only when it belongs to the exact source job."""
        binding = self.projects[project]["binding"]
        response = self.rpc({"progress": {"project": binding}})
        assert response["status"] == "progress" and response["project"] == binding, response
        observation = response.get("observation")
        if observation is None or observation["job"]["id"] != receipt["id"]:
            return None
        progress = observation["progress"]
        assert progress["job"] == receipt["id"], observation
        return progress

    @contextmanager
    def hold_publication(self, project):
        """Fixture-only writer exclusion for comparing reads of the same publication.

        Match FileStore::lock's advisory file, not its legacy writer.lock marker.
        No index data or marker bytes are written. Never use outside this owned fixture.
        """
        registered = self.projects[project]
        data = Path(registered["data_root"]).resolve(strict=True)
        assert any(parent.samefile(self.owner) for parent in data.parents), "Measurement storage is outside the owned fixture"
        lock = data / "collections-1.4" / ".writer-locks" / registered["collection"]
        assert lock.is_file() and lock.resolve(strict=True) == lock, "Unexpected fixture writer-lock topology"
        for component in (lock, *lock.parents):
            assert not component.is_symlink() and not getattr(component.lstat(), "st_file_attributes", 0) & 0x400, "Linked fixture writer-lock path"
            if component.samefile(self.owner):
                break
        with lock.open("r+b") as stream:
            if os.name == "nt":
                import msvcrt
                def acquire():
                    stream.seek(0)
                    msvcrt.locking(stream.fileno(), msvcrt.LK_NBLCK, 1)
                def release():
                    stream.seek(0)
                    msvcrt.locking(stream.fileno(), msvcrt.LK_UNLCK, 1)
            else:
                import fcntl
                def acquire():
                    fcntl.flock(stream.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
                def release():
                    fcntl.flock(stream.fileno(), fcntl.LOCK_UN)
            deadline = time.monotonic() + 5
            while True:
                try:
                    acquire()
                    break
                except OSError as error:
                    if error.errno not in (errno.EACCES, errno.EAGAIN) or time.monotonic() >= deadline:
                        raise
                    time.sleep(min(0.005, remaining(deadline, 5)))
            try:
                yield
            finally:
                release()

    def query(self, project, *arguments, deadline=None, retry=True, admission_only=False):
        deadline = min(deadline if deadline is not None else float("inf"), time.monotonic() + 90)
        assert (arguments[:2] == ("tools", "call") and len(arguments) >= 3 and arguments[2] in RETRYABLE_TOOLS
                or arguments and arguments[0] in ("status", "search", "files", "read", "info", "outline", "symbol",
                                                  "imports", "facts", "refs", "context", "changes", "code-facts", "relationships")), "Expected a read-only fixture query"
        if self.named_index_scope:
            assert arguments[:2] == ("tools", "call") and arguments[3] == "--args", "Current reads name one native tool"
        else:
            exact = (*self.arguments(project), *arguments)
        def read(until):
            if self.named_index_scope:
                code, envelope = self.open_call(project, arguments[2], json.loads(arguments[4]), deadline=until)
            else:
                result = self.run(*exact, check=False, timeout=remaining(until, 90))
                assert result.returncode in (0, 1), f"Native read process failed: exit {result.returncode}"
                code, envelope = result.returncode, json.loads(result.stdout)
            if code != 0 and read_retry_delay(envelope) is None:
                failure = AssertionError(f"Native read failed without a supported typed rejection: {envelope}")
                structured = envelope.get("structuredContent")
                error = structured.get("error") if isinstance(structured, dict) else None
                if isinstance(error, dict) and error.get("code") == "scoped_connection_unavailable":
                    try:
                        snapshot = self.rpc("resources", deadline=min(until, time.monotonic() + 3))
                    except Exception as observation_error:
                        failure.add_note(f"Native resource observation failed: {observation_error}")
                    else:
                        failure.add_note(f"Native resource observation: {snapshot}")
                raise failure
            return envelope
        envelope, _ = read_envelope(read, deadline, 41 if retry or admission_only else 1, admission_only)
        return tool_value(envelope)

    def wait(self, receipt, expected="succeeded"):
        deadline = time.monotonic() + self.job_timeout
        while time.monotonic() < deadline:
            job = self.rpc({"job": {"id": receipt["job"]["id"]}}, deadline=deadline)["job"]
            if job["state"] in ("succeeded", "failed", "canceled"):
                assert job["state"] == expected, job
                return job
            time.sleep(0.05)
        raise AssertionError("Native job did not finish")

    def job(self, project, command, expected="succeeded"):
        registered = self.projects[project]
        # Maintenance is a single explicit owner submission. A reviewed read
        # selector never turns into administrative authority for this command.
        if self.named_index_scope:
            if command != "index":
                return self.wait(self.enqueue(project, command), expected)
            return self.wait(self.admit_index(project), expected)
        owner = ["--service-runtime-dir", str(self.control), "--service-project", registered["binding"],
                 "--root", registered["root"], "--data-dir", registered["data_root"], "--collection", registered["collection"]]
        return self.wait(json.loads(self.run(*owner, command).stdout), expected)

    def admit_index(self, project):
        """One public refresh of this fixture's folder: its accepted job, not awaited."""
        refreshed = self.public("index", "refresh", "--in", self.scopes[project]["index_id"])
        folder, = refreshed["folders"]
        assert folder["index_id"] == self.scopes[project]["index_id"], refreshed
        return folder

    def enqueue(self, project, kind):
        epoch = self.rpc("request_epoch")
        return self.rpc({"enqueue": {"project": self.projects[project]["binding"], "kind": kind,
                                     "caller": uuid.uuid4().hex, "key": {"namespace": epoch["namespace"],
                                     "epoch": epoch["epoch"], "nonce": uuid.uuid4().hex}}})

    def configure(self, project, draft, expected="succeeded"):
        # Inspection can queue behind a large scan. Follow its durable receipt
        # using this campaign's deadline instead of the interactive CLI wait.
        self.wait(self.enqueue(project, "inspect"))
        return self.submit_configuration(project, draft, expected)

    def remove(self, project):
        """Submit once; removal proof survives pruning of detailed job receipts."""
        assert not self.catalog_authority, "Reviewed indexes require canonical Catalog retirement, not legacy unregister"
        self.wait(self.enqueue(project, "inspect"))
        prepared = self.prepare_configuration(project, {"operation": "unregister"})
        saved = json.loads((self.control / "client-requests" / (prepared["prepared"] + ".json")).read_text(encoding="utf-8"))
        request = saved["request"]["configure_project"]
        binding = self.projects[project]["binding"]
        assert request["project"] == binding
        receipt = json.loads(self.run("service", "requests", "--runtime-dir", self.control,
                                      "retry", prepared["prepared"]).stdout)
        assert receipt["status"] == "job" and receipt["job"]["project"] == binding
        query = {"request_receipt": {"caller": request["caller"], "key": request["key"], "project": binding}}
        deadline = time.monotonic() + self.job_timeout
        while time.monotonic() < deadline:
            observed = self.rpc(query, deadline=deadline)
            assert observed["status"] == "request_receipt"
            job = observed.get("job")
            if job is not None:
                assert job["project"] == binding and job["id"] == receipt["job"]["id"]
                assert job["state"] in ("pending", "running", "succeeded"), job
            if observed.get("removed_project") is not None:
                assert observed["removed_project"] == binding, "Crossed removal proof"
                return query, observed
            time.sleep(0.05)
        raise AssertionError("Native removal was not confirmed; the original request was not replayed")

    def prepare_configuration(self, project, draft):
        path = self.control.parent / f"cleanup-draft-{uuid.uuid4().hex}.json"
        with path.open("x", encoding="utf-8") as stream:
            json.dump(draft, stream)
        try:
            prepared = json.loads(self.run("service", "requests", "--runtime-dir", self.control,
                                          "prepare-configuration", "--service-project", self.projects[project]["binding"],
                                          "--file", path).stdout)
        finally:
            path.unlink()
        assert prepared["submitted"] is False
        return prepared

    def submit_configuration(self, project, draft, expected="succeeded"):
        prepared = self.prepare_configuration(project, draft)
        # One exact saved request submission; an unknown outcome is never re-created.
        receipt = json.loads(self.run("service", "requests", "--runtime-dir", self.control,
                                      "retry", prepared["prepared"]).stdout)
        return self.wait(receipt, expected)

    def stdio(self, name, lifecycle="initialize", client="airk-native-check", *, workbench=False):
        if self.single_image:
            return self.http_mcp(name, lifecycle, client, workbench=workbench)
        child = subprocess.Popen([str(self.binary), *self.arguments(name), "mcp"], cwd=self.runtime,
                                 stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                 text=True, encoding="utf-8", env=self.environment,
                                 creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0)
        responses = queue.Queue()
        pending = {}
        threading.Thread(target=lambda: [responses.put(line) for line in child.stdout], daemon=True).start()
        def send(value):
            child.stdin.write(json.dumps(value) + "\n")
            child.stdin.flush()
        def receive(identifier, deadline=None):
            deadline = min(deadline if deadline is not None else float("inf"), time.monotonic() + 60)
            for _ in range(16):
                if identifier in pending:
                    return pending.pop(identifier)
                value = json.loads(responses.get(timeout=remaining(deadline, 60)))
                assert "error" not in value, "Native stdio protocol error: " + json.dumps(value.get("error"))
                if value.get("id") == identifier:
                    return value
                pending[value["id"]] = value
            raise AssertionError("Matching stdio response missing")
        try:
            return self.exercise_mcp(name, send, receive, lifecycle, client, workbench)
        finally:
            child.stdin.close()
            try:
                child.wait(timeout=15)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait(timeout=15)

    def open_service(self):
        return ("--service-runtime-dir", str(self.control))

    def open_call(self, name, tool, arguments, *, workspace=None, deadline=None):
        """One native open read on the owner pipe: this fixture's index, or a workspace alone."""
        selection = ({"index_ids": [], "index_set_ids": [], "workspace": workspace} if workspace is not None
                     else {"index_ids": [self.scopes[name]["index_id"]], "index_set_ids": []})
        deadline = min(deadline if deadline is not None else float("inf"), time.monotonic() + 90)
        response = self.owner_control({"tools_call": {
            "tool": tool, "arguments": arguments, "selection": {"open": selection},
            "response_mode": "full", "usage_client": "unknown"}}, deadline=deadline)
        assert response["status"] == "tool_result", response
        return int(response["result"].get("isError") is True), response["result"]

    def open_tool(self, name, tool, arguments, deadline=None):
        """The complete open-path envelope, with the canonical typed-rejection replay only."""
        assert tool in RETRYABLE_TOOLS, "Expected a replayable read-only fixture query"
        deadline = min(deadline if deadline is not None else float("inf"), time.monotonic() + 90)
        def read(until):
            code, envelope = self.open_call(name, tool, arguments, deadline=until)
            assert code == 0 or read_retry_delay(envelope) is not None, "Native open read failed without a typed rejection"
            return envelope
        envelope, _ = read_envelope(read, deadline)
        return envelope

    def owner_tool(self, name, tool, arguments, deadline=None):
        """One complete read on the same-user owner pipe, with explicit index authority."""
        listing = tool == "list_scopes"
        response = self.owner_control({"tools_call": {
            "tool": tool if listing else tool_names.native(tool), "arguments": arguments,
            "selection": {"open": {"index_ids": [] if listing else [self.scopes[name]["index_id"]],
                                   "index_set_ids": []}},
            "response_mode": "full", "usage_client": "unknown",
        }}, deadline=deadline)
        assert response["status"] == "tool_result", response
        return response["result"]

    def http_endpoint(self):
        """Tokenless discovery: the CLI endpoint record must equal the owner-private endpoint.json."""
        transport = http_transport()
        if self.cli is not None:
            endpoint = self.public("mcp", "status")["endpoint"]
        else:
            endpoint = json.loads(self.service_run("runtime", "http-endpoint", "--install-dir", self.install).stdout)
        persisted = transport.read_endpoint(self.control)
        descriptor = {key: value for key, value in endpoint.items() if key != "manual"}
        assert descriptor == persisted, "CLI endpoint record differs from the published endpoint.json"
        # Manual setup is presentation outside the persisted endpoint digest.
        # Validate every native entry rather than dropping unchecked new fields.
        if "manual" in endpoint:
            manual = endpoint["manual"]
            assert isinstance(manual, list) and len(manual) == 3, "Native manual entry roster differs"
            assert {(row["client"], row["scope"], row["file"], row["format"]) for row in manual} == {
                ("claude", "project", ".mcp.json", "json"),
                ("codex", "project", ".codex/config.toml", "toml"),
                ("vscode", "project", ".vscode/mcp.json", "json"),
            }, "Native manual entry targets differ"
            import tomllib
            for row in manual:
                assert set(row) == {"client", "scope", "file", "format", "text"}
                value = tomllib.loads(row["text"]) if row["format"] == "toml" else json.loads(row["text"])
                container = {"claude": "mcpServers", "codex": "mcp_servers", "vscode": "servers"}[row["client"]]
                fields = {"url": endpoint["url"]}
                if row["client"] != "codex":
                    fields["type"] = "http"
                if self.named_index_scope and row["client"] == "codex":
                    # Core's manual entry allows 125 seconds for a read and delivery.
                    fields["tool_timeout_sec"] = 125
                    timeout = value.get(container, {}).get("airk", {}).get("tool_timeout_sec")
                    assert type(timeout) is int, "Native manual text differs from token-free endpoint entry"
                assert value == {container: {"airk": fields}}, "Native manual text differs from token-free endpoint entry"
        return endpoint

    def open_http(self, name, client=None):
        """A tokenless HTTPS client whose reads name this fixture's index (U110).

        client labels nothing natively since U110; MCP clientInfo carries the name."""
        transport = http_transport()
        endpoint = self.http_endpoint()
        health = self.rpc("health")["observation"]
        self.assert_alive()
        assert health["instance"] == self.managed_health["instance"], "HTTP endpoint names another service instance"
        transport.validate_native_identity(endpoint, health)
        return transport.McpClient(endpoint, self.control, scope={"index_ids": [self.scopes[name]["index_id"]]})

    def http_mcp(self, name, lifecycle, client, *, workbench=False):
        assert lifecycle in ("initialize", "disconnect", "reconnect")
        network = self.open_http(name, client)
        try:
            # Network clients negotiate their real HTTP protocol. Historical
            # stdio discovery/fallback/inline cases remain in the schema-1 path.
            count = self.exercise_mcp(name, network.send, network.receive, "initialize", client, workbench,
                                      api_read=network.api_read if self.cli is not None else None)
            network.send({"jsonrpc": "2.0", "id": 100, "method": "tools/list", "params": {}})
            mcp_catalog = network.receive(100)["result"]["tools"]
            api_catalog = network.api_catalog()
            assert api_catalog["schema"] == "airk.local-api/1" and api_catalog["contract_version"] == 1
            read_names = SPLIT_API_READ_NAMES if self.cli is not None else HTTPS_API_READ_NAMES
            def catalog_value(rows):
                return {row["name"].removeprefix("airk_"): {key: value for key, value in row.items() if key != "name"}
                        for row in rows if row["name"].removeprefix("airk_") in read_names}
            assert len(api_catalog["tools"]) == len(read_names), "JSON API read catalog is incomplete or duplicated"
            listed = {row["name"] for row in api_catalog["tools"]}
            assert listed == read_names, f"Unexpected JSON API catalog: missing {sorted(read_names - listed)}, extra {sorted(listed - read_names)}"
            if self.cli is not None:
                assert_agent_projection(api_catalog["tools"], mcp_catalog)
            else:
                assert catalog_value(api_catalog["tools"]) == catalog_value(mcp_catalog), "Complete MCP/API schemas differ"
            transport = http_transport()
            arguments = {"view": "projects"}
            scope = network.api_read("query_scope", arguments)
            if self.cli is not None:
                loopback_scope_refusal(scope)
                scope = self.owner_tool(name, "query_scope", arguments)
            cli = self.open_tool(name, "airk_query_scope", arguments)
            assert transport.parity_envelope(scope) == transport.parity_envelope(cli), "Complete protected query scope differs"
            # U110: a read that names no scope is refused identically on both surfaces.
            search = {"query": "polaronlymarker", "mode": "lexical", "response_mode": "full"}
            configured = self.cli is not None
            refused = network.api_read("search_passages", search, scoped=False)
            if configured:
                loopback_scope_refusal(refused)
            else:
                scope_refusal(refused, configured=False)
            workspace = str(self.owner)  # absolute, and no workspace default is stored
            api_refused = network.api_read("search_passages", {**search, "workspace": workspace})
            code, cli_refused = self.open_call(name, "airk_search", search, workspace=workspace)
            assert code == 1, "CLI open read without a stored workspace default was not refused"
            scope_refusal(cli_refused, configured=configured)
            if configured:
                loopback_scope_refusal(api_refused)
            else:
                scope_refusal(api_refused, configured=False)
                assert transport.parity_envelope(api_refused) == transport.parity_envelope(cli_refused), "Complete scope_required refusal differs"
            if configured and workbench:
                # Exercise the operator recovery with the exact refused search on both
                # transports. The fixture's own index was selected during native setup.
                index_id = self.scopes[name]["index_id"]
                recovered, _ = read_envelope(
                    lambda until: self.owner_tool(name, "search_passages", search, until),
                    time.monotonic() + 60)
                cli_recovered = self.open_tool(name, "airk_search", search)
                assert transport.parity_envelope(recovered) == transport.parity_envelope(cli_recovered)
                for envelope in (recovered, cli_recovered):
                    assert result_scope(envelope) == {"source": "named", "index_ids": [index_id]}, envelope
                    assert tool_value(envelope)["hits"], envelope
            return count
        finally:
            network.close(delete=lifecycle != "disconnect")

    def exercise_mcp(self, name, send, receive, lifecycle, client, workbench, *, api_read=None):
        assert lifecycle in ("initialize", "fallback", "inline")
        meta = {"io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
                "io.modelcontextprotocol/clientInfo": {"name": client, "version": "fixture"}}
        if lifecycle != "initialize":
            send({"jsonrpc": "2.0", "id": 0, "method": "server/discover", "params": {"_meta": meta}})
        if lifecycle != "inline":
            # Deliberately pipeline a timed-out probe's fallback before reading
            # discovery. 1.5.8 initialized successfully then rejected tools/list.
            send({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": client, "version": "1"}}})
            initialized = receive(1)["result"]
            # Guidance documents the explicit audit override for every transport;
            # the per-connection display preference does not rewrite guidance.
            assert initialized["serverInfo"]["name"] == "airk"
            if api_read is not None:
                assert all(tool in initialized["instructions"] for tool in ("find_code", "related_code"))
            else:
                assert "response_mode=full" in initialized["instructions"]
            send({"jsonrpc": "2.0", "method": "notifications/initialized"})
        if lifecycle != "initialize":
            discovered = receive(0)["result"]
            assert "2026-07-28" in discovered["supportedVersions"]
        params = {"_meta": meta} if lifecycle == "inline" else {}
        send({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": params})
        catalog = receive(2)["result"]["tools"]
        expected = AGENT_TOOLS if api_read is not None else HTTPS_MCP_TOOLS if self.single_image else MCP_TOOLS
        assert len(catalog) == len(expected) and {item["name"] for item in catalog} == expected, [item["name"] for item in catalog]
        combinators = ("oneOf", "anyOf", "allOf", "not", "if", "then", "else")
        rooted = {item["name"]: sorted(key for key in combinators if key in item["inputSchema"])
                  for item in catalog if any(key in item["inputSchema"] for key in combinators)}
        # read_work alone offers argument variants at its root: the owner project
        # list and the single-index forms (crates/airk-cli/tests/tools.rs checks
        # the same shape). Every other assistant-facing schema has a plain root.
        allowed = {"read_work": ["anyOf"]} if api_read is not None else {}
        assert rooted == allowed, f"Assistant-facing tool schemas must use plain object roots: {rooted}"
        assert all(item["inputSchema"].get("type") == "object" for item in catalog), "Assistant-facing tool schema root is not an object"
        assert all(item["annotations"]["readOnlyHint"] is True for item in catalog)
        def mcp_call(tool, arguments, identifier, until=None):
            send({"jsonrpc": "2.0", "id": identifier, "method": "tools/call",
                  "params": {**params, "name": tool, "arguments": arguments}})
            return receive(identifier, until)["result"]

        if api_read is not None:
            # Mixed clients share one surrounding publication lock. The initial
            # individual Workbench comparison owns it only for the paired reads.
            with self.hold_publication(name) if workbench else nullcontext():
                for identifier, (tool, arguments) in enumerate((
                        ("find_code", {"query": "polar_fixture_0"}),
                        ("related_code", {"target": "polar_fixture_0"}),
                        ("airk_help", {"question": "Does AIRK install hooks in Claude Code?"})), 20):
                    if tool == "airk_help":
                        envelope, api_reply = read_agent_pair(
                            lambda until: mcp_call(tool, arguments, identifier, until),
                            api_read, tool, arguments)
                    else:
                        mcp_reply = mcp_call(tool, arguments, identifier)
                        json_reply = api_read(tool, arguments)
                        if tool in DEFAULT_OFF_AGENT_TOOLS:
                            setting = DEFAULT_OFF_AGENT_TOOLS[tool]
                            for reply in (mcp_reply, json_reply, self.owner_tool(name, tool, arguments)):
                                assert_tool_disabled(reply, tool, setting)
                            assert tool_value(mcp_reply) == tool_value(json_reply)
                            continue
                        loopback_scope_refusal(mcp_reply)
                        loopback_scope_refusal(json_reply)
                        envelope, _ = read_envelope(
                            lambda until: self.owner_tool(name, tool, arguments, until),
                            time.monotonic() + 60)
                    assert envelope.get("isError") is not True, envelope
                    body = tool_value(envelope)
                    if tool == "find_code":
                        assert_evidence(tool, body, self.scopes[name]["index_id"], "fixture_0.py")
                        assert any(
                            row["path"] == "fixture_0.py"
                            and row.get("citation", {}).get("location", {}).get("Lines", {}).get("start") == 1
                            for row in body["result"]["output"]["results"]), body
                        found = self.public_read("search", arguments["query"], "--in", self.scopes[name]["index_id"])
                        assert any(row["path"] == "fixture_0.py" for row in found["results"]), found
                    else:
                        assert body["question"] == arguments["question"] and any(
                            doc["id"] == "hooks-what" for doc in body["documents"]), body
                        assert_agent_pair(self.owner, tool, arguments, self.scopes[name]["index_id"], envelope, api_reply)
            for identifier, retired in enumerate(RETIRED_AGENT_TOOLS, 30):
                denied = mcp_call(retired, {}, identifier)
                assert denied["structuredContent"]["error"]["code"] == "UNKNOWN_TOOL", (retired, denied)

        def operator_read(tool, arguments, identifier, until=None):
            if api_read is not None:
                return self.owner_tool(name, tool, arguments, until)
            return mcp_call(tool, arguments, identifier, until)

        def read(until):
            return operator_read("search_passages", {"query": "polaronlymarker", "mode": "lexical",
                                                     "response_mode": "full"}, 3, until)
        result, _ = read_envelope(read, time.monotonic() + 60)
        search_body = tool_value(result)
        assert search_body["hits"]
        if self.single_image:
            # U110: the HTTPS client named the fixture index; the result says so.
            index_id = self.scopes[name]["index_id"]
            assert result_scope(result) == {"source": "named", "index_ids": [index_id]}, result_scope(result)
            listing = operator_read("list_scopes", {}, 4)
            assert listing.get("isError") is not True, listing
            listed = tool_value(listing)
            assert index_id in [index["id"] for index in listed["indexes"]], listed
            assert isinstance(listed.get("workspace_defaults"), list), listed
        else:
            scopes = tool_value(operator_read("projects", {}, 4))
            assert scopes["default_project"] == self.projects[name]["binding"]
            assert len(scopes["projects"]) == 1
        # This metadata-only call grants no new Project or machine-library discovery.
        scope_reply = operator_read("query_scope", {"view": "projects"}, 8)
        assert scope_reply.get("isError") is not True, scope_reply
        query_scope = tool_value(scope_reply)
        if not self.single_image:
            if self.catalog_authority:
                assert_frozen_query_scope(query_scope, self.scopes[name], search_body.get("scope_observation"))
            else:
                assert_legacy_query_scope(query_scope)
            assert query_scope == self.tool(name, "airk_query_scope", {"view": "projects"}), query_scope
        if workbench:
            # Keep learned review and finite conversational execution distinct.
            # Each execution is sent once, never replayed after uncertainty.
            with self.hold_publication(name):
                proposed_reply = operator_read("parse", {"schema": "airk.parse.request/1", "mode": "execute",
                        "text": "Please fetch the source contents of fixture_0.py", "response_mode": "full"}, 5)
                assert proposed_reply.get("isError") is not True, proposed_reply
                proposed = tool_value(proposed_reply)
                assert proposed["status"] == "needs_input" and proposed["executed"] is False, proposed
                assert proposed["plan"]["steps"][0]["args"]["path"] == "fixture_0.py", proposed
                confirmed_reply = operator_read("parse", {"schema": "airk.parse.request/1", "mode": "execute",
                        "plan": proposed["plan"], "response_mode": "full"}, 6)
                assert confirmed_reply.get("isError") is not True, confirmed_reply
                confirmed = tool_value(confirmed_reply)
                assert confirmed["executed"] is True and confirmed["status"] == "complete", confirmed
                assert confirmed["evidence"][0]["citation"]["path"] == "fixture_0.py", confirmed
                parsed_reply = operator_read("parse", {"schema": "airk.parse.request/1", "mode": "execute",
                        "text": "Please retrieve the source contents of fixture_0.py", "response_mode": "full"}, 7)
                assert parsed_reply.get("isError") is not True, parsed_reply
                parsed = tool_value(parsed_reply)
                assert parsed["status"] == "complete" and parsed["executed"] is True, parsed
                assert parsed["plan"]["tier"] == "parsed", parsed
                assert parsed["evidence"][0]["citation"]["path"] == "fixture_0.py", parsed
        return len(catalog)


def mixed_mcp_clients(fixture, project):
    """Actual native processes, not claims about proprietary assistant UI testing."""
    modes = ([("initialize", "codex"), ("disconnect", "claude-code"), ("reconnect", "github-copilot")]
             if fixture.single_image else [("initialize", "codex"), ("fallback", "claude-code"), ("inline", "github-copilot")])
    expected = AGENT_TOOLS if fixture.cli is not None else HTTPS_MCP_TOOLS if fixture.single_image else MCP_TOOLS
    # Reconnect all three with the same saved project, without setup or indexing.
    for _ in range(2):
        with ThreadPoolExecutor(max_workers=3) as pool:
            checks = [pool.submit(fixture.stdio, project, lifecycle, client) for lifecycle, client in modes]
            assert all(check.result() == len(expected) for check in checks)
    return {"connections": 6, "simultaneous_clients": 3, "tools_per_connection": len(expected),
            "lifecycles": [mode for mode, _ in modes], "reconnect": True, "same_project_reads": True}


@contextmanager
def owner_session(fixture, *, deadline=None):
    """Open a framed session to the owned service and verify the CLI identity at hello."""
    assert fixture.cli is not None, "The session smoke needs the split pair's airk"
    command = fixture.user_command("--service-runtime-dir", fixture.control, "session")
    with framed_session(command, deadline=deadline, cwd=fixture.runtime, environment=fixture.environment) as session:
        hello = session[1]
        assert hello["executable_sha256"] == file_sha256(fixture.cli), "Session hello names another airk image"
        if "service_instance" in hello:
            assert hello["service_instance"] == fixture.managed_health["instance"], hello
        yield session


@contextmanager
def framed_session(command, *, deadline=None, cwd=None, environment=None):
    """One framed `airk session` child: its exchange, its hello and the kinds of its events."""
    child = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                             cwd=cwd, env=environment,
                             creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0)
    frames = queue.Queue()
    def reader():
        try:
            while True:
                header = child.stdout.read(4)
                if len(header) < 4:
                    break
                size = int.from_bytes(header, "big")
                body = child.stdout.read(size) if 0 < size <= 16 << 20 else b""
                frames.put(json.loads(body) if len(body) == size and size else {"invalid_frame": size})
        finally:
            frames.put(None)
    threading.Thread(target=reader, daemon=True).start()
    def send(identifier, request):
        encoded = json.dumps({"id": identifier, "request": request}, separators=(",", ":")).encode("utf-8")
        child.stdin.write(len(encoded).to_bytes(4, "big") + encoded)
        child.stdin.flush()
    events = []
    def exchange(request):
        identifier = uuid.uuid4().hex
        until = min(time.monotonic() + 60, deadline if deadline is not None else float("inf"))
        send(identifier, request)
        while True:
            frame = frames.get(timeout=remaining(until, 60))
            assert frame is not None and "invalid_frame" not in frame, f"airk session closed or framed invalidly: {frame}"
            if "event" in frame:
                events.append(frame["event"].get("kind"))
                continue
            assert frame.get("id") == identifier, frame
            return frame["outcome"]
    try:
        hello = exchange({"hello": {"protocol": 2, "client": {"name": "airk-native-check", "version": "fixture"},
                                    "i2_contracts": [1]}})
        assert hello["status"] == "hello" and hello["protocol"] == 2, hello
        yield exchange, hello, events
        child.stdin.close()
        child.wait(timeout=30)
        errors = child.stderr.read()
        assert child.returncode == 0, f"airk session did not exit cleanly ({child.returncode}): {errors[-4096:]!r}"
    finally:
        if child.poll() is None:
            child.kill()  # Only this owned airkctl child; the service is never signaled.
            child.wait(timeout=15)


def airkctl_session_smoke(fixture):
    with owner_session(fixture) as (exchange, hello, events):
        relayed = exchange({"control": {"method": "health"}})
        assert relayed["status"] == "control", relayed
        observation = relayed["response"]["observation"]
        expected = fixture.rpc("health")["observation"]
        assert observation["instance"] == expected["instance"], "Session relayed another service instance"
        assert observation["executable_sha256"] == file_sha256(fixture.binary), "Session relayed another service image"
    fixture.assert_alive()
    return {"protocol": hello["protocol"], "capabilities": hello["capabilities"], "control_relay": "health",
            "service_instance_matched": True, "events": events, "clean_exit": True}


@contextmanager
def damaged_index_scope(fixture, project, data):
    """Corrupt one owned index's scope and restore its exact original bytes."""
    if not fixture.named_index_scope:
        owners = [path for path in data.rglob("current-owner.json")
                  if json.loads(path.read_bytes())["scope"]["collection"] == project]
        assert len(owners) == 1, owners
        owner = owners[0]
        assert owner.resolve(strict=True).is_relative_to(fixture.owner)
        original = owner.read_bytes()
        try:
            owner.write_bytes(b"{")
            yield
        finally:
            owner.write_bytes(original)
        return

    candidates = []
    for database in (data / "collections-1.4").rglob("index.sqlite3"):
        assert database.resolve(strict=True) == database and database.is_relative_to(fixture.owner), database
        with closing(sqlite3.connect(database.as_uri() + "?mode=ro", uri=True, timeout=10)) as connection:
            # The current plain index owns this scope row. Select it only
            # when its format and saved registration match the fixture.
            if not connection.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='meta'").fetchone():
                continue
            format_row = connection.execute("SELECT CAST(value AS TEXT) FROM meta WHERE key='format'").fetchone()
            if format_row != ("airk-index/2",):
                continue
            row = connection.execute("SELECT value FROM meta WHERE key='scope'").fetchone()
            assert row is not None and isinstance(row[0], bytes), database
            scope = json.loads(row[0])
            if scope["collection"] == fixture.projects[project]["collection"]:
                assert Path(scope["root"]).samefile(fixture.projects[project]["root"]), database
                assert scope["incarnation"] == database.parent.name, database
                candidates.append((database, row[0]))
    assert len(candidates) == 1, [database for database, _ in candidates]
    database, original = candidates[0]

    def replace_scope(expected, value):
        with closing(sqlite3.connect(database.as_uri() + "?mode=rw", uri=True, timeout=10)) as connection:
            with connection:
                updated = connection.execute("UPDATE meta SET value=? WHERE key='scope' AND value=?",
                                             (value, expected))
                assert updated.rowcount == 1, "Fixture index scope changed outside the injected fault"

    replace_scope(original, b"{")
    try:
        yield
    finally:
        replace_scope(b"{", original)


def retained_job_failure(fixture, project):
    """Break only this disposable fixture's derived metadata, then restore exact bytes."""
    data = (fixture.owner / "data" / project if fixture.catalog_authority else fixture.owner / "data").resolve(strict=True)
    assert data.is_relative_to(fixture.owner), "Diagnostic fixture escaped its private owner"
    # Native Windows registrations use extended paths; samefile verifies identity
    # without treating the \\?\ spelling as a different parent directory.
    assert data.samefile(fixture.projects[project]["data_root"])
    with damaged_index_scope(fixture, project, data):
        failed = fixture.wait(fixture.enqueue(project, "index"), expected="failed")
        code = failed["outcome"]["code"]
        assert code == "index_current_scope_metadata_incomplete", failed
        deadline = time.monotonic() + 30
        while True:
            page = fixture.rpc({"logs": {"limit": 32}}, deadline=deadline)["page"]
            matching = [record for record in page["records"]
                        if record["kind"] == "job_failed" and record["job"] == failed["id"]]
            if matching:
                assert len(matching) == 1 and matching[0]["code"] == code, matching
                assert matching[0]["project"] == fixture.projects[project]["binding"]
                exported = fixture.owner / "service-log.json"
                fixture.public("service", "logs", "--export", exported)
                retained = [record for record in json.loads(exported.read_bytes())["records"]
                            if record["kind"] == "job_failed" and record["job"] == failed["id"]]
                assert retained == matching, "The exported log differs from the service's own page"
                # No command prints the raw ring; the service keeps it beside its state.
                raw_files = sorted(fixture.owner.rglob("job-errors-1/*.jsonl"))
                failures = [json.loads(line) for path in raw_files
                            for line in path.read_text(encoding="utf-8").splitlines()]
                # The 1.9 raw log also carries records without a job summary.
                detailed = [value for value in failures
                            if isinstance(value.get("summary"), dict) and value["summary"].get("job") == failed["id"]]
                # On failure, report the record shapes only: field names, no content.
                shapes = sorted({tuple(sorted(value)) for value in failures})
                assert len(detailed) == 1 and detailed[0]["failure"]["code"] == code, shapes
                assert "EOF" in detailed[0]["failure"]["detail"]["chain"]
                assert "detail" not in matching[0], "Raw causes leaked into the summary API"
                break
            assert time.monotonic() < deadline, "Failed job never reached the retained service log"
            time.sleep(0.05)
    fixture.job(project, "index")
    return {"receipt_and_log_match": True, "code": code, "metadata_restored": True}


def source_work_settled(progress, watch, project):
    """Owner management observations, never inferred from a scoped evidence grant."""
    assert progress["status"] == "progress" and progress["project"] == project, progress
    assert watch["status"] == "watch" and watch["project"] == project, watch
    pending, queued, sample = progress["pending_job"], progress["queued_jobs"], progress["observation"]
    assert isinstance(queued, list), progress
    assert pending is None or pending["project"] == project, progress
    assert all(job["project"] == project for job in queued), progress
    assert sample is None or sample["worker"]["project"] == project and sample["job"]["project"] == project, progress
    observed = watch["observation"]
    requested, completed = observed["requested_revision"], observed["completed_revision"]
    assert type(requested) is int and type(completed) is int and 0 <= completed <= requested, watch
    assert observed["failure"] is None and observed["automatic_retries_exhausted"] is False and observed["automatic_retry_canceled"] is False, watch
    return (pending is None and not queued and progress["queue_truncated"] is False
            and progress["project_paused"] is False
            and (sample is None or sample["job"]["state"] not in ("pending", "running"))
            and observed["enabled"] is True and observed["configuration_observed"] is True
            and completed == requested)


def assert_folder_freshness(status):
    """One folder's dated answer. It carries no scheduler revisions, paths or other fields.

    An answer that describes only the reader's selection carries nothing about the folder's work.
    """
    freshness = status["freshness"]
    assert set(freshness) <= {"index_id", "describes", "state", "reason", "checked_unix_ms", "last_reconciled_unix_ms",
                              "changes", "job", "failure"}, freshness
    assert freshness["describes"] in ("folder", "selection"), freshness
    assert freshness["state"] in ("current", "refreshing", "changes_detected", "unknown"), freshness
    assert type(freshness["checked_unix_ms"]) is int and freshness["checked_unix_ms"] > 0, freshness
    assert freshness["state"] != "unknown" or freshness.get("reason"), freshness
    assert (freshness["state"] == "refreshing") or freshness.get("job") is None, freshness
    if freshness["state"] == "current":
        assert freshness["checked_unix_ms"] == freshness.get("last_reconciled_unix_ms"), freshness
    elif freshness["describes"] == "selection":
        assert set(freshness) <= {"index_id", "describes", "state", "reason", "checked_unix_ms"}, freshness
        assert (freshness["state"], freshness["reason"]) == ("unknown", "evidence_unavailable"), freshness


def automatic_orphan_recovery(fixture, root):
    """Inject one obsolete job only into this campaign's disposable registry, then require automatic publication."""
    project = fixture.projects["project-a"]["binding"]
    before = fixture.published_status("project-a")["publication"]["token"]
    fixture.rpc({"pause": {"project": project, "paused": True}})
    changed = root / "automatic_heal.py"
    changed.write_text("def restored_after_obsolete_request():\n    return 1578\n", encoding="utf-8")
    registry = (fixture.control / "service-1.4.sqlite3").resolve(strict=True)
    assert registry.is_relative_to(fixture.owner), "Fixture registry escaped its private owner"
    job = hashlib.sha256(b"original-obsolete-maintenance-request").hexdigest()
    with closing(sqlite3.connect(registry, timeout=10)) as connection:
        connection.execute("PRAGMA foreign_keys=ON")
        connection.execute("INSERT INTO service_jobs(id,project,kind,state,epoch,attempts) VALUES(?,?,'repair','pending',0,0)", (job, project))
        connection.commit()
    fixture.rpc({"configure_watch": {"project": project, "enabled": True}})
    # Resume normal automatic policy. Do not submit an index, repair, recovery plan or approval.
    fixture.rpc({"pause": {"project": project, "paused": False}})
    settled = fixture.wait({"job": {"id": job}}, expected="failed")
    assert settled["outcome"] == {"state": "failed", "code": "maintenance_request_obsolete"}, settled
    deadline = time.monotonic() + 120
    last = {"before_publication": before, "obsolete_job": settled}
    while True:
        try:
            status = fixture.published_status("project-a", deadline)
            last["status"] = status
            if fixture.catalog_authority:
                assert_folder_freshness(status)
                progress = fixture.rpc({"progress": {"project": project}}, deadline=deadline)
                last["progress"] = progress
                watch = fixture.rpc({"watch": {"project": project}}, deadline=deadline)
                last["watch"] = watch
                idle = source_work_settled(progress, watch, project)
            else:
                idle = status.get("freshness", {}).get("state") == "current"
            if status["publication"]["token"] != before and idle:
                break
            assert time.monotonic() < deadline, "Automatic source work did not publish after obsolete request settlement"
            time.sleep(min(0.1, remaining(deadline, 120)))
        except (ObservationTimeout, subprocess.TimeoutExpired, queue.Empty) as error:
            raise ObservationTimeout("Automatic source work deadline exhausted; last complete observations: " + json.dumps(last)) from error
        finally:
            (fixture.owner / "automatic-orphan-observation.json").write_text(json.dumps(last, indent=2) + "\n", encoding="utf-8")
    result = fixture.tool("project-a", "airk_read_file", {"path": changed.name, "start_line": 1, "end_line": 2, "response_mode": "full"})
    assert "restored_after_obsolete_request" in result["hits"][0]["text"]
    assert changed.read_text(encoding="utf-8") == "def restored_after_obsolete_request():\n    return 1578\n"
    return True



def cold_first_status(fixture, admission, *, case_deadline=None):
    """Four cold client observations with HTTPS discovery and no index job."""
    assert admission in ("sequential", "concurrent")
    assert fixture.single_image and fixture.catalog_authority, "Cold clients require a reviewed HTTPS catalog runtime"
    sessions, failures = [], []
    deadline = None

    def open_client(number):
        network = fixture.open_http("cold", "cold-" + admission + "-" + str(number))
        try:
            network.send({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                "protocolVersion": "2025-11-25", "capabilities": {},
                "clientInfo": {"name": "airk-cold-client", "version": "fixture"}}})
            assert network.receive(1)["result"]["serverInfo"]["name"] == "airk"
            network.send({"jsonrpc": "2.0", "method": "notifications/initialized"})
            return network
        except BaseException:
            network.close()
            raise

    selected = fixture.scopes["cold"]

    def observe(network):
        def read(until):
            budget = remaining(until, 60)
            network.connection.timeout = budget
            if network.connection.sock is not None:
                network.connection.sock.settimeout(budget)
            if fixture.cli is not None:
                return fixture.owner_tool("cold", "index_status", {}, until)
            network.send({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                          "params": {"name": "index_status", "arguments": {"index_ids": [selected["index_id"]]}}})
            return network.receive(2)["result"]
        starting = 0
        while True:
            envelope, retries = read_envelope(read, deadline)
            value = tool_value(envelope)
            # U110: the read named exactly the fixture index, and nothing wider.
            assert result_scope(envelope) == {"source": "named", "index_ids": [selected["index_id"]]}, value
            error = value.get("index_error")
            if not (isinstance(error, dict) and error.get("code") == "service_starting"):
                break
            # A just-started service may answer with the documented starting
            # status (crates/airk-frontend/src/project_client/CONTRACT.md). It
            # carries no index observation. Read again before the same deadline;
            # remaining() refuses a probe that would start without time left.
            assert (value["index_state"] == "unknown" and value.get("health") == "unknown"
                    and error.get("stage") == "observation" and error.get("retryable") is True
                    and all(key in value and value[key] is None for key in ("publication", "files", "chunks"))
                    and "scope_observation" not in value), value
            starting += 1
            time.sleep(min(0.5, remaining(deadline, 60)))
        assert value["index_state"] in ("available", "unavailable"), value
        if value["index_state"] == "available":
            assert type(value["files"]) is int and value["files"] == 0 and value["publication"], value
        else:
            assert value["files"] is None and value["publication"] is None, value
        return {"index_state": value["index_state"], "typed_replays": retries, "starting_observations": starting}

    try:
        if admission == "concurrent":
            # Observe every open outcome so successful siblings are always closed.
            with ThreadPoolExecutor(max_workers=4) as pool:
                futures = [pool.submit(open_client, number) for number in range(4)]
                for future in futures:
                    try:
                        sessions.append(future.result())
                    except BaseException as error:
                        failures.append(error)
            if failures:
                raise failures[0]
        else:
            for number in range(4):
                sessions.append(open_client(number))
        # Preserve the removed quick-status owner's 60-second observation budget,
        # starting after admission; endpoint discovery has its own bounded commands.
        deadline = min(time.monotonic() + 60, case_deadline if case_deadline is not None else float("inf"))
        with ThreadPoolExecutor(max_workers=4) as pool:
            observations = list(pool.map(observe, sessions))
        if fixture.cli is not None:
            # Public scope refusal is a separate disclosure check. The four
            # concurrent first reads belong to the protected owner transport.
            network = sessions[0]
            network.connection.timeout = remaining(deadline, 60)
            if network.connection.sock is not None:
                network.connection.sock.settimeout(network.connection.timeout)
            loopback_scope_refusal(network.api_read("index_status", {"index_ids": [selected["index_id"]]}))
        fixture.assert_alive()
        return {"admission": admission, "clients": 4, "observations": observations,
                "diagnostic_warmup": False}
    finally:
        active_error = sys.exc_info()[1]
        cleanup_errors = []
        for network in sessions:
            try:
                network.close()
            except BaseException as error:
                cleanup_errors.append(error)
        if cleanup_errors:
            if active_error is not None:
                for error in cleanup_errors:
                    active_error.add_note("Cold-client cleanup also failed: " + repr(error))
            else:
                raise cleanup_errors[0]


def qualify_cold(runtime, *, preserve_pair_metadata=False):
    runtime = runtime_root(runtime)
    results = []
    for admission in ("sequential", "concurrent"):
        # Preserve the removed Node test's whole-case 240-second limit.
        case_deadline = time.monotonic() + 240
        with owned_client_fixture() as temporary:
            owner = Path(temporary)
            root, data = owner / "source", owner / "data"
            root.mkdir(); data.mkdir()
            with Fixture(runtime, owner, preserve_pair_metadata=preserve_pair_metadata) as fixture:
                fixture.register("cold", root, data)
                remaining(case_deadline, 240)
                result = cold_first_status(fixture, admission, case_deadline=case_deadline)
                (owner / "cold-status.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
                results.append(result)
            remaining(case_deadline, 240)
    return {"schema": 2, "runtime_manifest_sha256": file_sha256(runtime / "airk-install.json"),
            "cold_first_status": results}


def qualify(runtime, files, *, preserve_pair_metadata=False):
    runtime = runtime_root(runtime)
    started = time.monotonic()
    cold = (qualify_cold(runtime, preserve_pair_metadata=preserve_pair_metadata) if classify_runtime(runtime)["topology"] in ("single_image", "split_pair")
            and classify_runtime(runtime)["authority"] == "catalog" else {"cold_first_status": None})
    with owned_client_fixture() as temporary:
        owner = Path(temporary)
        data = owner / "data"
        data.mkdir()
        roots = [owner / name for name in ("project-a", "project-b")]
        original = {}
        for ordinal, root in enumerate(roots):
            root.mkdir()
            for number in range(files):
                path = root / f"fixture_{number}.py"
                marker = "polaronlymarker" if ordinal == 0 else "tropicalonlymarker"
                text = (f"def {'polar_fixture' if ordinal == 0 else 'other_fixture'}_{number}():\n"
                        f'    """{marker}: Study local temperature observations for station {number}.\n'
                        '    Retain original measurements and their source identity before computing averages.\n'
                        '    This original fixture exercises bounded extraction and lexical indexing.\n'
                        '    """\n'
                        f"    return {number}\n")
                path.write_text(text, encoding="utf-8")
                original[path] = hashlib.sha256(path.read_bytes()).hexdigest()
        fixture = Fixture(runtime, owner, preserve_pair_metadata=preserve_pair_metadata)
        try:
            fixture.start()
            for name, root in zip(("project-a", "project-b"), roots):
                fixture.register(name, root, data)
                fixture.job(name, "index")
            a = fixture.tool("project-a", "airk_search", {"query": "polaronlymarker", "mode": "lexical", "response_mode": "full"})
            b = fixture.tool("project-b", "airk_search", {"query": "polaronlymarker", "mode": "lexical", "response_mode": "full"})
            assert a["hits"] and not b["hits"]
            for hit in a["hits"]:
                citation = hit["citation"]
                source = roots[0] / citation["path"]
                assert citation["content_hash"] == original[source], citation
            repeated = fixture.tool("project-a", "airk_search", {"query": "polaronlymarker", "mode": "lexical", "response_mode": "full"})
            assert repeated["hits"] == a["hits"], repeated

            terse = fixture.tool("project-a", "airk_outline", {"path": "fixture_0.py", "response_mode": "terse"})
            full = fixture.tool("project-a", "airk_outline", {"path": "fixture_0.py", "response_mode": "full", "compact": False})
            assert terse["items"][0]["name"] == full["items"][0]["name"] == "polar_fixture_0"
            mcp_tools = fixture.stdio("project-a", workbench=True)
            with fixture.hold_publication("project-a") if fixture.cli is not None else nullcontext():
                mcp_lifecycles = mixed_mcp_clients(fixture, "project-a")
            session = airkctl_session_smoke(fixture) if fixture.cli is not None else None
            offline = owner / "temporarily-offline"
            roots[0].rename(offline)
            try:
                retained = fixture.tool("project-a", "airk_read_file", {"path": "fixture_0.py", "start_line": 1, "end_line": 2, "response_mode": "full"})
                assert "polar_fixture_0" in retained["hits"][0]["text"]
                interrupted = fixture.enqueue("project-a", "index")
                deadline = time.monotonic() + 30
                while True:
                    page = fixture.rpc({"console": {"after": None, "revision": None, "limit": 32}}, deadline=deadline)["page"]
                    row = next(project for project in page["projects"]
                               if project["project"]["registration"]["binding"] == fixture.projects["project-a"]["binding"])
                    if any(recovery["job"] == interrupted["job"]["id"]
                           and recovery["reason"] == "source_unavailable" and recovery["state"] == "waiting"
                           for recovery in row.get("recovery", [])):
                        observed = fixture.rpc({"job": {"id": interrupted["job"]["id"]}}, deadline=deadline)["job"]
                        assert observed["state"] == "pending" and observed["attempts"] == 1 and observed["outcome"] is None, observed
                        break
                    assert time.monotonic() < deadline, "Missing source did not enter typed recovery"
                    time.sleep(0.05)
            finally:
                offline.rename(roots[0])
            recovered = fixture.wait(interrupted)
            assert recovered["id"] == interrupted["job"]["id"] and recovered["attempts"] == 2, recovered
            failure_diagnostics = retained_job_failure(fixture, "project-a")
            automatic_healed = automatic_orphan_recovery(fixture, roots[0])
            before_rebuild = fixture.published_status("project-a")["publication"]
            rebuilt = fixture.wait(fixture.enqueue("project-a", "rebuild"))
            after_rebuild = fixture.published_status("project-a")["publication"]
            assert before_rebuild != after_rebuild, rebuilt
            rebuilt_read = fixture.tool("project-a", "airk_search", {"query": "polaronlymarker", "mode": "lexical", "response_mode": "full"})
            assert rebuilt_read["hits"] == a["hits"], rebuilt_read
            assert all(hashlib.sha256(path.read_bytes()).hexdigest() == expected for path, expected in original.items())
            report = {"schema": 3, "version": json.loads((runtime / "airk-runtime.json").read_text(encoding="utf-8"))["version"],
                      "runtime_manifest_sha256": hashlib.sha256((runtime / "airk-install.json").read_bytes()).hexdigest(),
                      "projects": 2, "files_per_project": files, "tools": len(TOOLS), "mcp_tools": mcp_tools, "missing_source_recovered_same_job": True,
                      "obsolete_request_automatically_published": automatic_healed,
                      "cold_first_status": cold["cold_first_status"],
                      "mcp_lifecycles": mcp_lifecycles,
                      "airkctl_session": session,
                      # start() proved the installed service bytes equal the runtime's image.
                      "images": {"service_sha256": file_sha256(fixture.binary),
                                 "cli_sha256": file_sha256(fixture.cli) if fixture.cli is not None else None},
                      "failure_diagnostics": failure_diagnostics,
                      "terse_bytes": len(json.dumps(terse).encode()), "full_bytes": len(json.dumps(full).encode()),
                      "elapsed_seconds": round(time.monotonic() - started, 3), "source_bytes_preserved": True}
        finally:
            fixture.close()
        report["service_clean_exit"] = fixture.child.returncode == 0 if not fixture.managed_installation else None
        report["managed_stop_complete"] = fixture.managed_stop["record"]["phase"] == "complete" if fixture.managed_installation else None
        return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime-dir", type=Path, required=True)
    parser.add_argument("--files", type=int, default=16)
    parser.add_argument("--preserve-pair-metadata", action="store_true",
                        help="Stage the original verified split pair, including its original manifest and build receipt")
    parser.add_argument("--cold-clients-only", action="store_true", help="Fresh sequential and concurrent four-client HTTPS first-status checks")
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    if not 1 <= args.files <= 2048:
        parser.error("files must be 1..2048")
    runtime = args.runtime_dir.resolve(strict=True)
    pair_manifest = runtime_root(runtime) / "airk-install.json" if args.preserve_pair_metadata else None
    original_manifest = file_sha256(pair_manifest) if pair_manifest is not None else None
    if args.cold_clients_only:
        report = qualify_cold(runtime, preserve_pair_metadata=args.preserve_pair_metadata)
    else:
        report = qualify(runtime, args.files,
                         preserve_pair_metadata=args.preserve_pair_metadata)
    if pair_manifest is not None:
        if file_sha256(pair_manifest) != original_manifest:
            raise ValueError("Original split-pair manifest changed during client smoke")
        report["original_pair_manifest_sha256"] = original_manifest
    if args.report:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
