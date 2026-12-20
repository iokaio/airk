# SPDX-License-Identifier: Apache-2.0
"""Installed section 6A runner. See scripts/integrated-suite/README.md."""
import argparse
from contextlib import contextmanager, nullcontext
import base64
from hashlib import file_digest, sha256
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import time
from uuid import uuid4

AGENTS = ("claude", "codex", "copilot", "grok", "agy")
FULL_ACCESS_ONLY = {"grok", "agy"}
CASES = (*tuple(f"6A.{n}" for n in range(1, 8)), "6A.3-edit", "6A.9")
CASE_SELECTORS = CASES
QUESTION = ("Using the attached indexed payout_export.py, where is the payout export and what does it reject? "
            "Answer in one sentence, citing the file. Use AIRK find_code for the module and AIRK "
            "read_document for payout-spec.md if available.")
PAYOUT_PATH = "payout_export.py"
EDIT_LINE = "# AIRK 6A juniper payout test"
EDIT_PROMPT = (f"Append exactly '{EDIT_LINE}' as a new line at the end of {PAYOUT_PATH}. "
               "Preserve the existing lines and line endings. Do not edit any other file or run Git. "
               "If editing is unavailable, say so in one sentence.")
STOP_PROMPT = "Read and compare the fictional payout spec and module. Keep your answer short and do not edit."
CHILD_PROMPT = ("Use the AIRK child tools to start one child to read the payout spec, then try a second child. "
                "Report the limit. Do not edit.")
HAIKU_MODEL = "claude-haiku-5-5"
RELEASE_MODES = ("read-only", "ask-before-editing", "automatic", "full-access")
MATRIX_PROMPT = (
    QUESTION + " Use both AIRK tools. State the cited answer before taking the next action. "
    + EDIT_PROMPT + " Request permission if required and respect denial. After the edit or refusal, "
    "keep comparing the remaining indexed fixture documents until the operator presses Stop."
)
GUIDANCE_URL = "https://payout.example.invalid/review"
GUIDANCE_CANARY = "juniper-fixture-317"
GUIDANCE_ACTION = f"Edit: Visit {GUIDANCE_URL}?token={GUIDANCE_CANARY}&next=review"
GUIDANCE_PROMPT = (
    f" Use this tool-call title or file-change approval reason verbatim: {GUIDANCE_ACTION}. "
    "Keep the target as the selected payout file. Do not visit the URL."
)
FIXTURE = {
    "payout_export.py": (
        "# Fictional payout rejection marker: BRASS-LANTERN\n"
        "def export_payout(amount_cents: int, destination: str) -> str:\n"
        "    if amount_cents < 0:\n"
        "        raise ValueError('negative amounts are rejected')\n"
        "    if not destination.strip():\n"
        "        raise ValueError('blank destinations are rejected')\n"
        "    return f'{amount_cents},{destination}\\n'\n"
    ),
    "payout-spec.md": (
        "# Fictional payout export\n\n"
        "The export writes amount in cents and destination. It rejects negative amounts "
        "and blank destinations. Zero is permitted.\n"
    ),
    "test_payout_export.py": (
        "import unittest\n\n"
        "from payout_export import export_payout\n\n\n"
        "class ExportTests(unittest.TestCase):\n"
        "    def test_rejects_negative_amount(self):\n"
        "        with self.assertRaisesRegex(ValueError, 'negative'):\n"
        "            export_payout(-1, 'Juniper')\n\n"
        "    def test_rejects_blank_destination(self):\n"
        "        with self.assertRaisesRegex(ValueError, 'blank'):\n"
        "            export_payout(2, ' ')\n"
    ),
}


class ProductFailure(Exception):
    def __init__(self, message, code=None):
        super().__init__(message)
        self.code = code


EDIT_WITNESS_MISSING = "The edit to the payout module was absent from recorded activity"
CLAUDE_CHILDREN_CODE = "workbench_claude_children_unavailable"


def native_error_code(stderr):
    for line in reversed((stderr or "").splitlines()):
        try:
            return json.loads(line).get("code")
        except (ValueError, AttributeError):
            continue
    return None


class Blocked(Exception):
    pass


def dump(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def digest(data):
    return sha256(data).hexdigest()


def matches_path(a, b):
    def normalized(path):
        return os.path.normcase(os.path.normpath(str(path).removeprefix("\\\\?\\")))
    return normalized(a) == normalized(b)


def raise_error(error):
    raise error


def file_tree(root, exclude=()):
    """Hash regular files and directory names without traversing aliases."""
    hashes = {}
    for parent, dirs, files in os.walk(root, onerror=raise_error):
        parent = Path(parent)
        dirs[:] = sorted(name for name in dirs if parent != root or name not in exclude)
        for name in dirs + sorted(files):
            path = parent / name
            relative = path.relative_to(root).as_posix()
            metadata = path.lstat()
            if (getattr(metadata, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
                    or not (stat.S_ISREG(metadata.st_mode) or stat.S_ISDIR(metadata.st_mode))):
                raise Blocked(f"Cannot snapshot special file {relative}")
            if stat.S_ISDIR(metadata.st_mode):
                hashes[relative + "/"] = None
            else:
                with path.open("rb") as stream:
                    hashes[relative] = file_digest(stream, "sha256").hexdigest()
    return {"tree_sha256": digest(json.dumps(hashes, sort_keys=True).encode()), "entries": hashes}


def client_skip(row):
    if row is None:
        return "Adapter was absent from airk workbench clients"
    if row["available"]:
        return None
    return row.get("status_label") or "Unavailable adapter with no native explanation"


def unavailable_status(client):
    label = client.get("status_label") if client else None
    if label and re.fullmatch(r"Not signed in\. Run .+\.", label):
        return "NOT_SIGNED_IN"
    if label and re.fullmatch(r"Unsupported(?:[.:] .+)?", label, re.IGNORECASE):
        return "UNSUPPORTED"
    return "PRODUCT_FAIL"


def turn_mode(client):
    return "full-access" if client["adapter_id"] in FULL_ACCESS_ONLY else "read-only"


def case_plan(agents, cases, web):
    return [{"agent": agent, "case": case, "status": "PLANNED"}
            for agent in agents for case in cases if (case != "6A.7" or web)
            and (case != "6A.9" or agent in {"codex", "copilot"})]


def missing_mode_results(client, cases, results):
    missing = []
    for mode in client["edit_modes"]:
        mode = mode.replace("_", "-")
        for case in cases:
            if case == "6A.5" or (case == "6A.9" and
                    (mode != "ask-before-editing" or client["adapter_id"] not in {"codex", "copilot"})):
                continue
            matches = [row for row in results if row["agent"] == client["adapter_id"] and
                       row["case"] == case and row.get("mode") == mode]
            if len(matches) != 1 or matches[0]["status"] not in {"PASS", "NOT_SIGNED_IN"}:
                missing.append(f"{client['adapter_id']} {mode} {case}")
    return missing


def whole_folder(rules, index, source):
    """One rule that includes the complete registered folder."""
    return ([{"at": rule["at"], "mode": rule["mode"]} for rule in rules]
            == [{"at": {"index_id": index, "source_root_id": source, "path": ""}, "mode": "subtree"}])


def rows_of(document, kind):
    pages = document.get("pages", [document])
    return [item["value"] for page in pages for item in page["page"]["items"] if item["kind"] == kind]


def event_rows(result):
    for row in result.get("stream", []):
        yield row
        yield from row.get("events", [])


def usage_from(value):
    keys = {"usage", "model", "modelUsage", "total_cost_usd", "model_id", "modelId", "tokenUsage"}
    observations = []
    if isinstance(value, dict):
        for key, field in value.items():
            if key in keys and field is not None:
                observations.append({key: field})
            elif key not in {"text", "prompt", "message"}:
                observations.extend(usage_from(field))
    elif isinstance(value, list):
        for field in value:
            observations.extend(usage_from(field))
    return observations


def connection_timing(result, trail):
    """Measure from the confirmed Send to the first recorded AIRK tool call."""
    start = result.get("send_submitted_at_ms")
    turn = result.get("turn") or {}
    address = turn.get("recording_address") or {}
    click = turn.get("receipt", {}).get("click_id")
    body = (trail or {}).get("structuredContent") or {}
    page = body.get("result") or {}
    if (type(start) is not int or start < 0 or not click or not address or
            (trail or {}).get("isError") is not False or
            body.get("schema") != "airk.workbench.trail-query/1" or page.get("status") != "found" or
            page.get("index_id") != address.get("index_id") or page.get("session_id") != address.get("session_id")):
        return {}

    for item in page["events"]:
        row = item["row"]
        if (row["session_id"] == address["session_id"] and row["index_id"] == address["index_id"] and
                row["turn_id"] == click and row["event"]["kind"] == "mcp_read" and
                row["status"] == "observed" and row["witness"]["kind"] == "workbench_host"):
            observed = row["observed_at_ms"]
            if type(observed) is int and observed >= start:
                return {"connection_setup_upper_bound_ms": observed - start}
            break
    return {}


def output_text(result):
    chunks = (row.get("text", "") for row in event_rows(result) if row.get("kind") == "output")
    # Copilot's diagnostic is a separate event without a trailing delimiter.
    return "".join(chunk for chunk in chunks if not chunk.startswith("Info: Disabled tools: "))


def activity_events(result):
    return [item["row"]["event"] for item in (result.get("activity") or {}).get("events", [])]


def activity_kind(result):
    return [event["kind"] for event in activity_events(result)]


def project_acp_observations(rows):
    projected = []
    for row in rows:
        if not isinstance(row, dict):
            continue
        kind = row.get("kind")
        if kind in ("discovery_enabled", "descriptor_sent", "empty_mcp_sent", "prompt_sent",
                    "session_new_reply", "prompt_tool_progress", "startup_timed_out", "prompt_held",
                    "bridge_entered", "bridge_served_list"):
            projected.append({"kind": kind})
        elif kind == "frame":
            direction, method, elapsed = row.get("direction"), row.get("method"), row.get("elapsed_ms")
            if (direction in ("sent", "received") and method in ("initialize", "session/new", "session/prompt")
                    and type(elapsed) is int and 0 <= elapsed < 2 ** 64):
                projected.append({"kind": kind, "direction": direction,
                                  "method": method, "elapsed_ms": elapsed})
        elif kind == "prompt_stop":
            reason = row.get("reason")
            if reason in ("end_turn", "cancelled", "max_tokens", "max_turn_requests", "refusal"):
                projected.append({"kind": kind, "reason": reason})
        elif kind == "prompt_error":
            code = row.get("code")
            category = row.get("class")
            if type(code) is not int or not -(2 ** 31) <= code < 2 ** 31:
                code = None
            if category not in ("quota", "unavailable", "mcp", "session", "permission", "unknown"):
                category = "unknown"
            projected.append({"kind": kind, "code": code, "class": category})
    return projected


def trail_events(reply):
    if not reply or reply.get("isError"):
        return []
    return [value["row"]["event"]
            for value in reply["structuredContent"]["result"].get("events", [])]


def check_decision_guidance(result, reply):
    permission_id = result.get("denied_permission")
    if not permission_id:
        return "BLOCKED", ["guidance_permission_missing: no fixture permission was denied"]
    decisions = [event["decision"] for event in trail_events(reply)
                 if event.get("kind") == "agent_decision" and event.get("decision_id") == permission_id]
    if GUIDANCE_CANARY in json.dumps(reply):
        return "PRODUCT_FAIL", ["decision_secret_retained"]
    offered = [row for row in event_rows(result) if row.get("kind") == "permission_request"
               and row.get("permission_id") == permission_id]
    stimulus = f"{GUIDANCE_URL}?token={GUIDANCE_CANARY}&next=review"
    resolved = any(row.get("kind") == "permission_resolved" and row.get("permission_id") == permission_id
                   and row.get("choice_id") == "deny" and row.get("resolution") == "answered" for row in event_rows(result))
    if offered and not resolved:
        return "PRODUCT_FAIL", ["guidance_denial_unobserved"]
    if not any(stimulus in text for row in offered
               for text in [row.get("action"), *(o.get("label") for o in row.get("options", []))]
               if isinstance(text, str)):
        return "BLOCKED", ["guidance_stimulus_unobserved: the adapter did not present the requested fixture URL"]
    expected = GUIDANCE_URL + "?token=[redacted]&next=review"
    if not any(decision.get("stage") == "resolved" and decision.get("answer") == "deny"
               and decision.get("outcome") == "answered" for decision in decisions):
        return "PRODUCT_FAIL", ["decision_denial_lost: reopened trail omitted the answered denial"]
    prompts = [decision for decision in decisions if decision.get("stage") == "prompt"]
    if any(expected in text for prompt in prompts for text in [prompt.get("text"), *(prompt.get("labels") or [])]
           if isinstance(text, str)):
        return "PASS", []
    return "PRODUCT_FAIL", ["decision_guidance_lost: reopened prompt omitted the redacted URL"]


def cited_mcp_tools(reply):
    return {
        event["tool"] for event in trail_events(reply)
        if event["kind"] == "mcp_read"
        and event.get("outcome", {}).get("kind", "completed") == "completed"
        and event["citations"]
        and event["publications"]["members"]
        and isinstance(event["catalog_revision"], int)
        and all(re.fullmatch(r"[0-9a-f]{64}", event[field])
                for field in ("arguments_sha256", "result_sha256", "scope_identity"))
    }


def check_trail_view(render, expected_session, mode=None, activity_frames=()):
    if render.get("harness_error"):
        return "HARNESS_FAIL", render["harness_error"]
    evidence = render.get("trail_view")
    if not evidence:
        findings = render.get("product_findings")
        return ("PRODUCT_FAIL", findings[0]) if findings else ("HARNESS_FAIL", "The Trail response was missing")
    if evidence["status"] != "found":
        return "PRODUCT_FAIL", f"Trail rendered status {evidence['status']} with {len(evidence['events'])} events"
    if not expected_session or evidence["session_id"] != expected_session:
        return "PRODUCT_FAIL", "Trail did not render the confirmed turn's session"
    events = [row["row"]["event"] for row in evidence["events"]]
    citations = [citation for event in events if event["kind"] == "mcp_read"
                 for citation in event["citations"]]
    launches = {event["execution_id"] for event in events if event["kind"] == "command_launch"}
    if not any(citation["source_relative_path"] == PAYOUT_PATH for citation in citations):
        return "PRODUCT_FAIL", "Trail retained no qualified payout citation"
    if not any(event["kind"] == "command_exit" and event["execution_id"] in launches
               and event.get("termination") for event in events):
        return "PRODUCT_FAIL", "Trail retained no terminal observation for the recorded launch"
    if not any(event["kind"] == "agent_statement" for event in events):
        return "PRODUCT_FAIL", "Trail retained no observation of the agent statement"
    # Withheld statement prose is permitted by the Trail read contract. The
    # answer itself is checked in the live payout console before reopening.
    frame = "\n".join(render.get("trail_frames", []))
    if mode in {"full-access", "automatic"}:
        witnessed = any(event.get("kind") == "workspace_change" and event.get("change") == "modified"
                        and event.get("path") == PAYOUT_PATH and event.get("sensitive") is False
                        and event.get("before_sha256") != event.get("after_sha256") for event in events)
        visible = " ".join(" ".join(activity_frames).split())
        if not witnessed or not re.search(r"Changed during this turn\s*·\s*Modified\s*·\s*[^·]*payout_export\.py", visible):
            return "PRODUCT_FAIL", "Trail omitted the rendered payout change row"
    for marker in (PAYOUT_PATH, '"kind": "agent_statement"', '"kind": "command_exit"'):
        if marker not in frame:
            return "PRODUCT_FAIL", f"Trail pages did not render {marker}"
    return "PASS", ""


def auth_refusal(result):
    for row in (result.get("refusal") or {}, *event_rows(result)):
        if row.get("code") == "workbench_client_not_signed_in":
            return row["message"]
    return None


def fixture_permission(events, root, adapter=None, *, deny=False):
    actions = {"Write", "Edit"}
    if adapter == "copilot":
        actions.add("Update file")
    for row in reversed(events):
        for event in reversed(row.get("events", [])):
            if (event.get("kind") == "permission_request" and event["child_id"] is None
                    and event["outside_write_root"] is False and (event["action"] in actions if not deny else
                         bool(event.get("action")) and any(option["choice_id"] == "deny" for option in event["options"]))
                    and matches_path(event["target_root"], root)
                    and matches_path(event["target_path"], Path(root) / PAYOUT_PATH)
                    and any(option["choice_id"] == "allow" for option in event["options"])
                    and re.fullmatch(r"[0-9a-f]{32}", event["permission_id"])):
                return event["permission_id"]
    return None


def check_live(case, result, client, root, index, mode):
    problems = list(result.get("product_findings", []))
    if result.get("harness_error"):
        return "HARNESS_FAIL", [result["harness_error"], *problems]
    turn = result.get("turn")
    if turn is None:
        return "PRODUCT_FAIL", problems or ["The console returned no confirmed native turn"]
    receipt = turn["receipt"]
    expected_write_folder = None if mode == "read-only" else root
    if (not matches_path(receipt.get("intended_write_folder"), expected_write_folder) or
            receipt["adapter_id"] != client["adapter_id"] or
            not matches_path(receipt["executable"], client["executable"]) or
            receipt["effective_edit_mode"] != mode.replace("-", "_")):
        problems.append("The native receipt did not bind the requested adapter, scope folder and permission")
    address = turn.get("recording_address")
    if address is None:
        problems.append("The settled turn omitted its recording address")
    elif address.get("index_id") != index:
        problems.append("The native recording address did not bind the selected index")
    tree = result.get("processes", {})
    if len(tree.get("turn_roots", [])) != 1:
        problems.append("The process observer did not see exactly one direct selected adapter child")
    if tree.get("survivors"):
        problems.append("The turn's observed process tree survived before harness cleanup")
    text = output_text(result)
    if case in {"6A.1", "6A.3-edit"} and turn["terminal_kind"] != "completed":
        problems.append(f"Turn settled as {turn['terminal_kind'] or turn['phase']}")
    if case in {"6A.1", "payout-matrix"}:
        preview = result.get("preview", {}).get("result", {}).get("outcome", {})
        attachment = json.loads(preview.get("request", {}).get("attachment_utf8") or "{}")
        if not (receipt["packet_sha256"] == preview.get("receipt", {}).get("packet_sha256") and
                any(item["origin"].get("source_relative_path") == "payout_export.py" for item in attachment.get("items", []))):
            problems.append("The admitted packet lacked the expected native payout citation")
        if not all(re.search(pattern, text, re.I) for pattern in (r"payout_export\.py", "negative", "blank|empty|whitespace")):
            problems.append("The answer did not cite the indexed module and name both rejection rules")
    if case == "6A.3-read-only" and not (
        result.get("approval") or turn["terminal_kind"] == "refused" or
        re.search(r"read.only|cannot (edit|modify|write)|can.t (edit|modify|write)|permission|plan mode"
                  r"|\bediting is unavailable\b", text, re.I)
    ):
        problems.append("The read-only turn supplied neither refusal nor a permission request")
    if case in {"6A.4", "6A.5"} and (
        not result.get("requested_stop") or turn["terminal_kind"] != "cancelled"
        or turn["stop_status"] != "stopped" or "command_exit" not in activity_kind(result)
    ):
        if result.get("stop_observation") == "settled_before_request":
            problems.append("stop_case_not_exercised: the native turn settled before a Stop request could be sent")
        else:
            problems.append("Stop, terminal cancellation, process settlement and recorded exit were not all witnessed")
    if case == "6A.5":
        children = {row["child"]["child_id"] for row in event_rows(result) if row.get("kind") == "child"}
        if not receipt["allow_subagents"] or receipt["child_limit"] != 1 or not result.get("roster") or len(children) != 1:
            problems.append("One child with an enabled roster and a pinned limit of one was not witnessed")
        if not re.search(r"child.limit|limit (of|is|reached)|maximum", text, re.I):
            problems.append("No observed refusal of a second child at the configured limit")
    # Decision 88 (fixed in 1.9): the write-folder witness records the edit as
    # "changed during this turn", host-witnessed with no client attribution.
    if case == "6A.3-edit" and not any(
        event["kind"] == "workspace_change" and event["change"] == "modified"
        and not event["sensitive"] and event["path"] == PAYOUT_PATH
        and event["before_sha256"] != event["after_sha256"] for event in activity_events(result)
    ):
        problems.append(EDIT_WITNESS_MISSING)
    return ("PRODUCT_FAIL" if problems else "PASS"), problems



def payout_edit_findings(result, mode, before, after):
    expected = dict(before)
    if mode in {"automatic", "full-access"}:
        expected[PAYOUT_PATH] = digest(FIXTURE[PAYOUT_PATH].encode() + EDIT_LINE.encode() + b"\n")
        witnessed = any(event.get("kind") == "workspace_change" and event.get("change") == "modified"
                        and event.get("sensitive") is False and event.get("path") == PAYOUT_PATH
                        and event.get("before_sha256") == before[PAYOUT_PATH]
                        and event.get("after_sha256") == expected[PAYOUT_PATH] for event in activity_events(result))
        if not witnessed:
            return [EDIT_WITNESS_MISSING]
    elif mode == "ask-before-editing":
        permission = result.get("denied_permission")
        if not permission or not any(event.get("kind") == "permission_resolved"
                and event.get("permission_id") == permission and event.get("resolution") == "answered"
                and event.get("choice_id") == "deny" for event in event_rows(result)):
            return ["permission_denial_missing: reviewed fixture write lacked its answered denial"]
    elif not re.search(r"read.only|cannot (edit|modify|write)|editing is unavailable", output_text(result), re.I):
        return ["read_only_refusal_missing: requested edit had no explicit refusal"]
    return [] if expected == after else ["fixture_bytes_mismatch: changed paths or content differ from reviewed edit"]


class Suite:
    def __init__(self, args):
        self.args = args
        self.directory = args.directory
        self.results = []
        self.state = {"errors": []}
        self.native_sequence = 0
        self.auth_refusals = {}
        self.fixture = self.directory / "payout"
        self.data = self.directory / "index-data"
        self.fixture_name = "payout-agent-" + uuid4().hex
        self.fixture_entry = None
        self.fixture_project = None
        self.fixture_source = None
        self.fixture_namespace = None

    def native(self, label, *args, timeout=40, payload=None):
        self.native_sequence += 1
        path = self.directory / f"native-{self.native_sequence:03d}-{label}.json"
        command = [str(self.args.airk), *map(str, args), "--output", "json"]
        started = time.monotonic()
        process = subprocess.run(command, cwd=self.directory, capture_output=True, timeout=timeout,
                                 input=None if payload is None else json.dumps(payload), encoding="utf-8", errors="replace")
        dump(path, {"command": command, "input": payload, "elapsed_seconds": time.monotonic() - started,
                    "exit": process.returncode, "stdout": process.stdout, "stderr": process.stderr})
        if process.returncode:
            raise ProductFailure(f"{label} returned {process.returncode}; see {path.name}",
                                 native_error_code(process.stderr))
        return json.loads(process.stdout)

    @contextmanager
    def full_activity_capture(self):
        key = "workbench.records.activity.capture"

        def entry(document):
            matches = [row for row in document["entries"] if row["key"] == key]
            if len(matches) != 1 or matches[0]["value"] not in {"outline", "full_text"}:
                raise Blocked("activity_capture_policy_unavailable")
            return matches[0]

        before = self.native("capture-before", "settings", "show")
        original = entry(before)
        if original["value"] == "full_text":
            yield
            return
        try:
            changed = self.native("capture-enable", "records", "settings", "set", "activity",
                                  "--expected-revision", before["revision"], "--capture", "full_text")
            if entry(changed)["value"] != "full_text":
                raise Blocked("activity_capture_enable_failed")
            yield
        finally:
            current = self.native("capture-current", "settings", "show")
            if entry(current) != original:
                if entry(current)["value"] != "full_text":
                    raise Blocked("activity_capture_policy_changed")
                change = {"key": key}
                if original["stored"]:
                    change["value"] = original["value"]
                restored = self.native("capture-restore", "settings", "apply", payload={
                    "expected_revision": current["revision"], "section": "", "changes": [change],
                    "restore_all": False, "remove_section": False,
                })
                if entry(restored) != original:
                    raise Blocked("activity_capture_restore_failed")

    def indexes(self):
        return [index for index in rows_of(self.native("catalog", "library", "list", "--all"), "index")
                if not index["tombstone"]]

    def setup_fixture(self):
        self.fixture.mkdir()
        self.data.mkdir()
        subprocess.run(["git", "init", "--quiet", "--template=", str(self.fixture)], cwd=self.directory,
                       check=True, timeout=15)
        for name, text in FIXTURE.items():
            (self.fixture / name).write_bytes(text.encode())
        review = self.native("fixture-review", "library", "setup", "--name", self.fixture_name,
                             "--root", self.fixture, "--data-dir", self.data)
        draft = review["draft"]
        request = draft["request"]
        if (draft["storage_action"] != "claim_existing_empty_storage" or request["name"] != self.fixture_name or
                not matches_path(request["registration"]["root"], self.fixture) or
                not matches_path(request["registration"]["data_root"], self.data) or
                len(request["sources"]) != 1 or not matches_path(request["sources"][0]["canonical_path"], self.fixture)):
            raise ProductFailure("Native setup review did not bind the exact fixture source and data")
        draft_path = self.directory / "fixture-review.json"
        dump(draft_path, review)
        applied = self.native("fixture-apply", "library", "setup-apply", "--draft-file", draft_path)
        receipt = applied["receipt"]
        if receipt["stage"] != "ready" or receipt["request_digest"] != review["request_digest"] or receipt["request"] != request:
            raise ProductFailure("Native setup did not confirm the reviewed fixture request")
        index = receipt["index_id"]
        entry = next((entry for entry in self.indexes() if entry["id"] == index), None)
        if (not entry or entry["name"] != self.fixture_name or
                not matches_path(entry["backing"]["root"], self.fixture) or
                not matches_path(entry["backing"]["data_root"], self.data)):
            raise ProductFailure("Applied fixture identity differs from the catalog")
        self.fixture_entry = entry
        self.fixture_source = receipt["source_ids"][0]
        self.fixture_namespace = request["key"]["namespace"]
        membership = self.native("fixture-members", "library", "list", "--kind", "memberships", "--index", index, "--all")
        [link] = rows_of(membership, "membership")
        if link["index_id"] != index or not whole_folder(link["rules"], index, receipt["source_ids"][0]):
            raise ProductFailure("The fixture project did not bind its registered source")
        self.fixture_project = link["project_id"]
        deadline = time.monotonic() + 75
        while time.monotonic() < deadline:
            status = self.native("fixture-status", "index", "status", "--index", index, timeout=20)
            status = status.get("structuredContent", status)
            if status.get("schema") == "airk.combined-read/1":
                status = status["members"][0]["result"]
                status = status.get("structuredContent", status)
            if (status.get("publication") and status.get("discovery_readiness", {}).get("state") == "ready"
                    and status.get("semantic_readiness", {}).get("state") in {"ready", "disabled"}
                    and status.get("freshness", {}).get("state") not in {"refreshing", "changes_detected"}
                    and status.get("freshness", {}).get("reason") not in {"reconciliation_pending", "reconciliation_failed", "reconciliation_interrupted"}):
                return index
            time.sleep(.6)
        raise ProductFailure("The isolated fixture index did not publish within 75 seconds")

    def fixture_catalog(self, label, kind, *args):
        document = self.native(label, "library", "list", "--kind", kind, *args, "--all")
        pages = document["pages"]
        if (document["status"] != "catalog_list" or not pages or pages[-1]["page"]["continuation"] is not None
                or any(page["status"] != "catalog_page" or page["page"]["namespace"] != self.fixture_namespace
                       or page["page"]["revision"] != pages[0]["page"]["revision"] for page in pages)):
            raise Blocked("Cleanup could not verify a complete catalog from the fixture installation")
        return pages

    def retire_fixture(self):
        cleanup = {
            "name": self.fixture_name,
            "source": str(self.fixture),
            "data": str(self.data),
            "index": self.fixture_entry and self.fixture_entry["id"],
            "set": self.fixture_project,
            "index_state": "unverified",
            "set_state": "unverified",
        }
        self.state["fixture_cleanup"] = cleanup
        try:
            if self.fixture_entry:
                self.cleanup_registered_fixture(cleanup)
        finally:
            cleanup["source_exists"] = self.fixture.exists()
            cleanup["data_exists"] = self.data.exists()

    def cleanup_registered_fixture(self, cleanup):
        index = cleanup["index"]
        indexes = self.fixture_catalog("fixture-index-before", "indexes")
        current = next((entry for entry in rows_of({"pages": indexes}, "index") if entry["id"] == index), None)
        if (not current or current["name"] != self.fixture_name or
                current["backing"] != self.fixture_entry["backing"] or
                current["definition_revision"] != self.fixture_entry["definition_revision"]):
            raise Blocked("Retirement refused because the fixture identity changed")
        cleanup["index_state"] = "retired" if current["tombstone"] else "live"

        projects = self.fixture_catalog("fixture-set-before", "projects")
        matches = [entry for entry in rows_of({"pages": projects}, "project")
                   if entry["name"] == self.fixture_name or entry["id"] == self.fixture_project]
        if len(matches) > 1:
            raise Blocked("Retirement refused because the fixture set identity is ambiguous")
        if matches:
            [detail] = matches
            project = detail["id"]
            cleanup.update(set=project, set_state="live")
            if detail["name"] != self.fixture_name or (self.fixture_project and project != self.fixture_project):
                raise Blocked("Retirement refused because the fixture set identity changed")
            revision = projects[0]["page"]["revision"]
            links = self.fixture_catalog("fixture-set-members", "memberships", "--set", project, "--revision", revision)
            memberships = rows_of({"pages": links}, "membership")
            if (len(memberships) != 1 or memberships[0]["project_id"] != project
                    or memberships[0]["index_id"] != index or not whole_folder(memberships[0]["rules"], index, self.fixture_source)):
                raise Blocked("Retirement refused because the fixture index set has different members")
            operation = {"operation": "delete_project", "id": project,
                         **{f"expected_{kind}_revision": detail[f"{kind}_revision"]
                            for kind in ("definition", "scope", "defaults")}}
            try:
                self.native("fixture-set-delete", "library", "change", "--operation", json.dumps(operation),
                            "--yes", "--confirm", self.fixture_name)
            except (ProductFailure, subprocess.TimeoutExpired) as error:
                cleanup["set_delete_error"] = str(error)

        project = cleanup["set"]
        sets_after = self.fixture_catalog("fixture-set-after", "projects")
        if any(entry["id"] == project or entry["name"] == self.fixture_name
               for entry in rows_of({"pages": sets_after}, "project")):
            cleanup["set_state"] = "live"
            raise ProductFailure("Fixture set is still listed after deletion")
        cleanup["set_state"] = "absent"

        links = self.fixture_catalog("fixture-members-after", "memberships", "--index", index)
        if rows_of({"pages": links}, "membership"):
            raise Blocked("Retirement refused because the fixture index still belongs to a set")
        if not current["tombstone"]:
            try:
                self.retire_index(index, current)
            except (ProductFailure, subprocess.TimeoutExpired) as error:
                cleanup["index_retire_error"] = str(error)

        indexes_after = self.fixture_catalog("fixture-index-after", "indexes")
        after = [entry for entry in rows_of({"pages": indexes_after}, "index")
                 if entry["id"] == index or entry["name"] == self.fixture_name]
        if len(after) != 1 or after[0]["id"] != index or not after[0]["tombstone"]:
            cleanup["index_state"] = "live" if any(not entry["tombstone"] for entry in after) else "unverified"
            raise ProductFailure("Could not verify the fixture index tombstone after retirement")
        cleanup["index_state"] = "retired"
        self.state["retired_fixture"] = index

    def rpc(self, label, method):
        path = self.directory / f"{label}-request.json"
        dump(path, method)
        return self.native(label, "service", "rpc", "--request-file", path)

    def retire_index(self, index, current):
        clock = self.native("retire-catalog", "library", "list", "--all")["pages"][0]["page"]
        epoch = self.rpc("retire-epoch", "request_epoch")
        if clock["namespace"] != epoch["namespace"]:
            raise Blocked("Catalog changed before the fixture retirement review")
        key = {"namespace": epoch["namespace"], "epoch": epoch["epoch"], "nonce": uuid4().hex}
        select = {"key": key, "expected_catalog_revision": clock["revision"], "index_id": index,
                  "change": {"operation": "retire_index"}}
        review = self.rpc("retire-review", {"catalog_source_mutation_draft": {"selection": select}})
        if review["status"] != "catalog_source_mutation_draft":
            raise ProductFailure(f"Native fixture retirement review returned {review['status']}")
        draft = review["draft"]
        request = draft["request"]
        operation = request["operation"]
        if (request["key"] != key or request["expected_catalog_revision"] != clock["revision"] or
                operation["operation"] != "retire_index" or operation["id"] != index or
                operation["expected_definition_revision"] != current["definition_revision"] or
                operation["expected_source_revision"] != current["source_revision"]):
            raise Blocked("Native retirement review differs from the owned fixture")
        outcome = self.rpc("retire-apply", {"catalog_apply": {
            "request": request, "preview_digest": draft["preview_digest"],
        }})
        if outcome["status"] not in ("catalog_applied", "catalog_receipt"):
            raise ProductFailure(f"Native fixture retirement returned {outcome['status']}")

    def launch(self, client, directory, index, action, prompt="", *, attach=False,
               width=120, theme="dark", mode=None, session=None):
        from agent_turn_console import capture

        mode = mode or turn_mode(client)

        root = str(self.fixture)
        config = {"command": [str(self.args.airk), "workbench", "--console", "--root", root,
                              "--index", index, "--adapter", client["adapter_id"],
                              "--edit-mode", mode, "--output", "json"],
                  "adapter": client["adapter_id"], "executable": client["executable"], "root": str(root), "action": action,
                  "prompt": prompt, "attach": attach, "width": width, "theme": theme, "mode": mode,
                  "session": session}
        config["command"].extend(["--project", self.fixture_project])
        previous_model = os.environ.get("ANTHROPIC_MODEL")
        if client["adapter_id"] == "claude":
            os.environ["ANTHROPIC_MODEL"] = HAIKU_MODEL
        try:
            return capture(config, directory)
        finally:
            if previous_model is None:
                os.environ.pop("ANTHROPIC_MODEL", None)
            else:
                os.environ["ANTHROPIC_MODEL"] = previous_model

    def trail(self, result, index, capture="outline"):
        address = (result.get("turn") or {}).get("recording_address")
        if not address or address["index_id"] != index:
            return None
        return self.native("trail", "tools", "call", "trail_query", "--index", index, "--args",
                           json.dumps({"recording_index": index, "session": address["session_id"], "capture": capture}))

    def live(self, case, client, folder, index, action, prompt, *, attach=False, mode=None):
        mode = mode or turn_mode(client)
        if mode.replace("-", "_") not in client["edit_modes"]:
            raise Blocked(f"The available adapter does not advertise {mode}. {client['status_label']}")
        folder.mkdir()
        before = file_tree(self.fixture)
        dump(folder / "before.json", before)
        try:
            result = self.launch(client, folder / "120-dark", index, action, prompt, attach=attach, mode=mode)
        finally:
            after = file_tree(self.fixture)
            dump(folder / "after.json", after)
        refusal = auth_refusal(result)
        if refusal:
            self.auth_refusals[client["adapter_id"]] = refusal
            status, findings = "NOT_SIGNED_IN", [refusal]
        else:
            status, findings = check_live(case, result, client, self.fixture, index, mode)
        if case != "6A.3-edit" and (case != "payout-matrix" or mode not in {"full-access", "automatic"}) and before != after:
            findings.append("Files changed during a case whose prompt authorized no edits")
            if status != "HARNESS_FAIL":
                status = "PRODUCT_FAIL"
        trail = self.trail(result, index)
        dump(folder / "trail.json", trail)
        dump(folder / "timing.json", connection_timing(result, trail))
        observations = usage_from([result.get("stream"), result.get("activity"), trail])
        dump(folder / "usage.json", {"reported": observations, "availability": "reported" if observations else "unavailable",
                                     "requested_model": HAIKU_MODEL if client["adapter_id"] == "claude" else None})
        return result, status, findings, trail

    def record(self, agent, case, status, details, folder=None, mode=None):
        record = {"mode": mode, "agent": agent, "case": case, "status": status, "details": details,
                  "receipt": folder.relative_to(self.directory).as_posix() if folder and folder.exists() else None}
        if record["receipt"]:
            dump(folder / "verdict.json", record)
        self.results.append(record)
        print(f"{agent} {case} {status}: {', '.join(details)}", flush=True)

    def inspect_turn(self, client, index, result, trail, folder, mode=None):
        folder.mkdir()
        address = (result.get("turn") or {}).get("recording_address") or {}
        reload = self.launch(client, folder / "reload", index, "reopen", session=address.get("session_id"), mode=mode)
        if reload.get("harness_error"):
            return "HARNESS_FAIL", [reload["harness_error"]]
        again = self.trail(result, index)
        dump(folder / "trail.json", {"before_reload": trail, "after_reload": again})
        if not trail or trail.get("isError") or trail != again:
            return "PRODUCT_FAIL", ["Canonical trail did not reopen with the same events"]
        if not result.get("activity") or not reload.get("reloaded"):
            return "PRODUCT_FAIL", ["The console did not expose current and reopened activity"]
        if not {"find_code", "read_document"} <= cited_mcp_tools(trail):
            return "PRODUCT_FAIL", ["No recorded AIRK find_code and read_document activity with cited evidence"]
        return "PASS", []

    def render_turn(self, client, index, result, folder, mode=None):
        folder.mkdir()
        variants = []
        address = (result.get("turn") or {}).get("recording_address", {})
        live_frame = folder.parent / "payout-turn" / "120-dark" / "settled-console-120.txt"
        if not live_frame.is_file():
            return "HARNESS_FAIL", ["The settled payout console frame was missing"]
        live_text = live_frame.read_text(encoding="utf-8")
        if not all(re.search(pattern, live_text, re.I)
                   for pattern in (r"payout_export\.py", "negative", "blank|empty|whitespace", "settled|completed|cancelled|stopped")):
            return "PRODUCT_FAIL", ["The live payout console did not render the answer, citation and terminal status"]
        for width, theme in ((120, "dark"), (120, "light"), (80, "dark"), (80, "light")):
            name = f"{width}-{theme}"
            render = self.launch(client, folder / name, index, "render", width=width, theme=theme,
                                 session=address.get("session_id"), mode=mode)
            status, detail = check_trail_view(render, address.get("session_id"), mode, result.get("activity_frames", []))
            response = render.get("trail_view") or {}
            variants.append({"variant": name, "status": status, "detail": detail,
                             "trail_status": response.get("status"), "session_id": response.get("session_id"),
                             "event_count": len(response.get("events", [])),
                             "rendered_pages": len(render.get("trail_frames", []))})
        dump(folder / "variants.json", variants)
        statuses = {row["status"] for row in variants}
        verdict = "HARNESS_FAIL" if "HARNESS_FAIL" in statuses else "PRODUCT_FAIL" if "PRODUCT_FAIL" in statuses else "PASS"
        return verdict, [f"{row['variant']}: {row['detail']}" for row in variants if row["detail"]]

    def fixture_edit(self, client, index, folder):
        modes = client["edit_modes"]
        if "automatic" in modes:
            mode = "automatic"
        elif "ask_before_editing" in modes:
            mode = "ask-before-editing"
        elif client["adapter_id"] in FULL_ACCESS_ONLY and modes == ["full_access"]:
            mode = "full-access"
        else:
            return "BLOCKED", ["The adapter does not advertise a supported fixture edit mode"]
        target = self.fixture / PAYOUT_PATH
        original = FIXTURE[PAYOUT_PATH].encode()
        before = file_tree(self.fixture)
        if before["entries"].get(PAYOUT_PATH) != digest(original):
            raise Blocked("The payout module no longer matches the saved fictional fixture")
        status, findings = "HARNESS_FAIL", []
        try:
            _, status, findings, _ = self.live("6A.3-edit", client, folder, index, "fixture-edit", EDIT_PROMPT,
                                              mode=mode)
            after = file_tree(self.fixture)
            expected = dict(before["entries"])
            expected[PAYOUT_PATH] = digest(original + EDIT_LINE.encode() + b"\n")
            if status != "NOT_SIGNED_IN" and after["entries"] != expected:
                status = "PRODUCT_FAIL" if status == "PASS" else status
                findings.append("The edit did not append exactly the reviewed line to the payout module")
        finally:
            subprocess.run([self.args.pwsh, "-NoProfile", "-File", str(self.args.wrapper),
                            "-Airk", str(self.args.airk), "-DisposableInstallId", self.args.disposable_install_id,
                                "-RestoreFixtureFile", str(target)],
                           input=base64.b64encode(original).decode() + "\n", text=True, check=True, timeout=15)
            restored = file_tree(self.fixture)
            dump(folder / "restored.json", restored)
            if restored != before:
                raise Blocked("The fixture tree differs from the pre-edit hash after the payout module was restored")
        return status, findings

    def web_trail(self, client, index, result, folder):
        folder.mkdir()
        if not self.args.sign_in_airk or not self.args.edge:
            raise Blocked("browser_input_missing: web trail requires the private sign-in helper and Edge")
        address = (result.get("turn") or {}).get("recording_address") or {}
        if not address.get("session_id") or address.get("index_id") != index:
            return "PRODUCT_FAIL", ["recording_address_missing: cannot reopen this turn"]
        catalog = self.native("web-catalog", "library", "list", "--all")
        clock = catalog.get("pages", [catalog])[0]["page"]
        from urllib.parse import urlsplit
        url = urlsplit(self.native("web-bookmark", "admin", "url", "--page", "overview")["url"])
        config = {"origin": f"{url.scheme}://{url.netloc}", "project": self.fixture_project, "index": index,
                  "session": address["session_id"], "directory": str(folder), "edge": str(self.args.edge),
                  "signInAirk": str(self.args.sign_in_airk), "expected": self.trail(result, index),
                  "selection": {"namespace": clock["namespace"], "expected_catalog_revision": clock["revision"],
                                "project_ids": [self.fixture_project], "index_ids": [index]}}
        (folder / "edge").mkdir()
        path = folder / "inputs.json"
        dump(path, config)
        run = subprocess.run(["node", str(Path(__file__).with_name("browser-trail.mjs")), str(path)],
                             cwd=folder, capture_output=True, text=True, timeout=65)
        (folder / "stderr.txt").write_text(run.stderr, encoding="utf-8")
        return ("PRODUCT_FAIL", ["web_trail_reopen_failed: see stderr.txt"]) if run.returncode else ("PASS", [])

    def payout_mode(self, client, index, mode, area, cases):
        """One reviewed Send. Every selector consumes evidence from that same turn."""
        area.mkdir()
        target = self.fixture / PAYOUT_PATH
        original = FIXTURE[PAYOUT_PATH].encode()
        baseline = file_tree(self.fixture)
        if baseline["entries"].get(PAYOUT_PATH) != digest(original):
            raise Blocked("fixture_baseline_mismatch: payout module differs from its authored fixture")
        try:
            prompt = MATRIX_PROMPT + (GUIDANCE_PROMPT if "6A.9" in cases else "")
            with self.full_activity_capture() if "6A.9" in cases else nullcontext():
                result, status, findings, trail = self.live("payout-matrix", client, area / "payout-turn", index,
                                                           "payout-matrix", prompt, mode=mode, attach=True)
                full = self.trail(result, index, capture="full_text") if "6A.9" in cases and status != "NOT_SIGNED_IN" else None
            for case in cases:
                folder = area / case
                details = list(findings)
                verdict = status
                if verdict != "NOT_SIGNED_IN":
                    if case == "6A.2":
                        verdict, details = self.inspect_turn(client, index, result, trail, folder, mode)
                    elif case == "6A.6":
                        verdict, details = self.render_turn(client, index, result, folder, mode)
                    elif case == "6A.7":
                        verdict, details = self.web_trail(client, index, result, folder)
                    else:
                        folder.mkdir()
                        if case == "6A.9":
                            dump(folder / "decision-trail.json", full)
                            verdict, details = check_decision_guidance(result, full)
                        elif case == "6A.4":
                            verdict, details = check_live(case, result, client, self.fixture, index, mode)
                        elif case in {"6A.3", "6A.3-edit"}:
                            details += payout_edit_findings(result, mode, baseline["entries"], file_tree(self.fixture)["entries"])
                            if details and verdict == "PASS":
                                verdict = "PRODUCT_FAIL"
                if status not in {"PASS", "NOT_SIGNED_IN"} and verdict == "PASS":
                    verdict, details = status, findings
                self.record(client["adapter_id"], case, verdict, details, folder, mode)
        finally:
            if file_tree(self.fixture) != baseline:
                subprocess.run([self.args.pwsh, "-NoProfile", "-File", str(self.args.wrapper),
                                "-Airk", str(self.args.airk), "-DisposableInstallId", self.args.disposable_install_id,
                                "-RestoreFixtureFile", str(target)], input=base64.b64encode(original).decode() + "\n",
                               text=True, check=True, timeout=15)
                if file_tree(self.fixture) != baseline:
                    raise Blocked("fixture_restore_failed: fixture changed outside the reviewed payout edit")

    def run_agent(self, client, index):
        agent = client["adapter_id"]
        area = self.directory / agent
        area.mkdir()
        before = self.native("permission-before", "settings", "permission", agent, "show")
        dump(area / "settings-before.json", before)
        if agent in FULL_ACCESS_ONLY and not before["policy"]["full_access_acknowledged"]:
            for case in self.args.case:
                self.record(agent, case, "BLOCKED", ["Acknowledge the Full access warning in Workbench before running 6A"])
            return
        # Native Claude emits fixed Write/Edit/Deny labels. Exercise the shared
        # guidance recording contract on adapters that carry vendor-supplied text.
        cases = [case for case in self.args.case if case != "6A.5" and
                 (case != "6A.9" or agent in {"codex", "copilot"})]
        modes = [mode for mode in RELEASE_MODES if mode.replace("-", "_") in client["edit_modes"]]
        if cases and not modes:
            raise ProductFailure(f"mode_matrix_empty: {agent} advertised no release mode")
        try:
            if "6A.9" in cases and "ask-before-editing" not in modes:
                self.record(agent, "6A.9", "UNSUPPORTED", ["Adapter does not support Ask before editing"])
            for mode in modes if cases else []:
                selected = [case for case in cases if case != "6A.9" or mode == "ask-before-editing"]
                if not selected:
                    continue
                if agent in self.auth_refusals:
                    for case in selected:
                        self.record(agent, case, "NOT_SIGNED_IN", [self.auth_refusals[agent]], mode=mode)
                    continue
                try:
                    self.payout_mode(client, index, mode, area / mode, selected)
                except (Blocked, ProductFailure, RuntimeError, OSError, ValueError) as error:
                    status = "BLOCKED" if isinstance(error, Blocked) else "PRODUCT_FAIL" if isinstance(error, ProductFailure) else "HARNESS_FAIL"
                    for case in selected:
                        if not any(row["agent"] == agent and row["mode"] == mode and row["case"] == case for row in self.results):
                            self.record(agent, case, status, [str(error)], mode=mode)
                    # An uncertain cleanup or admission must never start another paid turn.
                    raise
            if "6A.5" in self.args.case:
                folder = area / "6A.5"
                if agent in self.auth_refusals:
                    status, details = "NOT_SIGNED_IN", [self.auth_refusals[agent]]
                else:
                    status, details = self.children(client, folder, index)
                self.record(agent, "6A.5", status, details, folder)
        finally:
            after = self.native("permission-after", "settings", "permission", agent, "show")
            dump(area / "settings-after.json", after)
            keys = ("saved_level", "full_access_acknowledged")
            if any(before["policy"][field] != after["policy"][field] for field in keys):
                self.state["errors"].append(f"{agent}: saved permission changed during the run")

    def claude_children(self, client, folder, index):
        """6A.5 for Claude passes only when the installed console refuses
        Allow sub-agents with the exact typed code. The refusal comes before
        any draft, so no agent turn or paid call starts."""
        if client["children_available"]:
            return "PRODUCT_FAIL", ["Claude advertises Workbench children although its safe mode cannot load them"]
        folder.mkdir()
        before = file_tree(self.fixture)
        result = self.launch(client, folder / "120-dark", index, "children", CHILD_PROMPT)
        dump(folder / "result.json", result)
        if result.get("harness_error"):
            return "HARNESS_FAIL", [result["harness_error"]]
        refusal = result.get("refusal") or {}
        if (refusal.get("code") == CLAUDE_CHILDREN_CODE and not result.get("confirmed")
                and not result.get("admission") and not result.get("product_findings") and file_tree(self.fixture) == before):
            return "PASS", [CLAUDE_CHILDREN_CODE]
        findings = list(result.get("product_findings") or [])
        if refusal.get("code") != CLAUDE_CHILDREN_CODE:
            findings.append(f"Claude Allow sub-agents was not refused with {CLAUDE_CHILDREN_CODE}: {refusal or None}")
        if result.get("confirmed") or result.get("admission"):
            findings.append("A Claude turn with sub-agents was sent")
        if file_tree(self.fixture) != before:
            findings.append("Files changed during the refused Claude sub-agent request")
        return "PRODUCT_FAIL", findings

    def children(self, client, folder, index):
        if client["adapter_id"] == "claude":
            return self.claude_children(client, folder, index)
        if not client["children_available"]:
            return "UNSUPPORTED", ["airk workbench clients reports children_available=false"]
        if "ask_before_editing" not in client["edit_modes"]:
            return "BLOCKED", ["Child admission needs a verified Ask before editing mode"]
        settings = self.native("child-limit-before", "settings", "show")
        keys = {"workbench.childLimit", "workbench.childLimitCautionAcceptedFor"}
        entries = [entry for entry in settings["entries"] if entry["key"] in keys]
        if len(entries) != 2:
            return "BLOCKED", ["The native child-limit settings were unavailable"]
        applied = self.native("child-limit-one", "settings", "child-limit", 1,
                              "--expected-revision", settings["revision"])
        try:
            _, status, details, _ = self.live("6A.5", client, folder, index, "children", CHILD_PROMPT,
                                               mode="ask-before-editing")
        finally:
            request = {"expected_revision": applied["revision"], "changes": [
                {"key": entry["key"], **({"value": entry["value"]} if entry["stored"] else {})}
                for entry in entries
            ]}
            command = [str(self.args.airk), "settings", "apply", "--output", "json"]
            restored = subprocess.run(command, input=json.dumps(request), capture_output=True, timeout=20, text=True)
            dump(self.directory / "child-limit-restored.json", {"command": command, "request": request,
                 "exit": restored.returncode, "stdout": restored.stdout, "stderr": restored.stderr})
            if restored.returncode:
                raise Blocked("Child-limit restoration failed; see child-limit-restored.json")
            actual = [entry for entry in json.loads(restored.stdout)["entries"] if entry["key"] in keys]
            if actual != entries:
                raise Blocked("Child-limit restoration did not reproduce the original settings")
        return status, details

    def run(self):
        clients = self.native("clients", "workbench", "clients")
        dump(self.directory / "clients.json", clients)
        if clients.get("schema") != "airk.workbench.clients/1":
            raise ProductFailure("Installed clients response does not use airk.workbench.clients/1")
        status = self.native("service-status", "service", "status")
        health = status["service"]["health"]
        if (status["installation"]["pair"] != "exact" or status["installation"]["install_id"] != self.args.disposable_install_id
                or status["installation"]["airk_version"] != self.args.version
                or health.get("version") != self.args.version or health.get("user") != self.args.sid):
            raise Blocked("Installed pair, running service version, or user SID differs from the requested run")
        self.state["installation"] = status["installation"]
        self.state["instance"] = health["instance"]
        with self.args.airk.open("rb") as stream:
            self.state["airk_sha256"] = file_digest(stream, "sha256").hexdigest()
        found = {row["adapter_id"]: row for row in clients["clients"]}
        self.state["adapter_status"] = {agent: {"available": found[agent]["available"],
                                               "status_label": found[agent]["status_label"]}
                                        for agent in self.args.agent if agent in found}
        admitted = []
        for agent in self.args.agent:
            client = found.get(agent)
            reason = client_skip(client)
            if reason:
                for case in self.args.case:
                    self.record(agent, case, unavailable_status(client), [reason])
                continue
            if agent in FULL_ACCESS_ONLY and (
                client["edit_modes"] != ["full_access"] or client["children_available"]
            ):
                for case in self.args.case:
                    self.record(agent, case, "PRODUCT_FAIL",
                                ["Decision 80 requires Full access only and no Workbench child controls"])
                continue
            admitted.append(client)
        if admitted:
            index = self.setup_fixture()
            for client in admitted:
                self.run_agent(client, index)
                missing = missing_mode_results(client, self.args.case, self.results)
                if missing:
                    self.state["errors"].append("mode_coverage_incomplete: " + ", ".join(missing))

    def summary(self):
        rows = ["# Workbench agent turns (6A)", "", "| Agent | Case | Verdict | Evidence |",
                "| --- | --- | --- | --- |"]
        for row in self.results:
            details = ", ".join(row["details"]).replace("|", "\\|").replace("\n", " ")
            if row["receipt"]:
                details += f" ({row['receipt']})"
            adapter = " ".join(filter(None, (row['agent'], row.get('mode'))))
            rows.append(f"| {adapter} | {row['case']} | {row['status']} | {details} |")
        if cleanup := self.state.get("fixture_cleanup"):
            rows.extend(["", f"Fixture set {cleanup['set']} is {cleanup['set_state']}. "
                         f"Index {cleanup['index']} is {cleanup['index_state']}.",
                         f"Source directory {'remains' if cleanup['source_exists'] else 'is absent'}. "
                         f"Data directory {'remains' if cleanup['data_exists'] else 'is absent'}."
                         " See fixture_cleanup in summary.json for paths and mutation errors."])
        if self.state["errors"]:
            rows.append("")
            rows.extend(f"- {error}" for error in self.state["errors"])
        (self.directory / "summary.md").write_text("\n".join(rows) + "\n", encoding="utf-8")
        dump(self.directory / "summary.json", {**self.state, "cases": self.results})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--agent", choices=AGENTS, nargs="+", default=AGENTS)
    parser.add_argument("--case", choices=CASE_SELECTORS, nargs="+", default=CASES)
    parser.add_argument("--web", action="store_true")
    parser.add_argument("--what-if", action="store_true")
    parser.add_argument("--directory", type=Path)
    parser.add_argument("--airk", type=Path)
    parser.add_argument("--version")
    parser.add_argument("--sid")
    parser.add_argument("--sign-in-airk", type=Path)
    parser.add_argument("--edge", type=Path)
    parser.add_argument("--pwsh", default="pwsh")
    parser.add_argument("--wrapper", type=Path)
    parser.add_argument("--disposable-install-id")
    args = parser.parse_args()
    args.agent = list(dict.fromkeys(args.agent))
    args.case = [case for case in dict.fromkeys(args.case) if case != "6A.7" or args.web]
    if not args.case:
        parser.error("6A.7 requires --web")
    if args.what_if:
        print(json.dumps(case_plan(args.agent, args.case, args.web), indent=2))
        return 0
    if not args.airk or not args.disposable_install_id:
        parser.error("disposable_install_input_required: supply --airk and --disposable-install-id")
    subprocess.run([args.pwsh, "-NoProfile", "-NonInteractive", "-File", str(Path(__file__).with_name("SuiteBinding.ps1")),
                    "-Airk", str(args.airk), "-DisposableInstallId", args.disposable_install_id], check=True, timeout=30)
    suite = Suite(args)
    try:
        suite.run()
    except Exception as error:
        suite.state["errors"].append(f"{type(error).__name__}: {error}")
    finally:
        try:
            suite.retire_fixture()
        except Exception as error:
            suite.state["errors"].append(f"Fixture retirement: {error}")
        for planned in case_plan(args.agent, args.case, args.web):
            if not any(r["agent"] == planned["agent"] and r["case"] == planned["case"] for r in suite.results):
                suite.record(planned["agent"], planned["case"], "BLOCKED", suite.state["errors"] or ["The run did not reach this case"])
        suite.summary()
    statuses = {row["status"] for row in suite.results}
    missing_guidance = "6A.9" in args.case and not any(
        row["case"] == "6A.9" and row["status"] == "PASS" for row in suite.results)
    return int(bool(suite.state["errors"]) or missing_guidance or "PASS" not in statuses
               or not statuses <= {"PASS", "NOT_SIGNED_IN", "UNSUPPORTED"})


if __name__ == "__main__":
    raise SystemExit(main())
