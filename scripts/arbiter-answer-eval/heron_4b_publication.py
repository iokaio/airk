# SPDX-License-Identifier: Apache-2.0
"""Bind a study scope to the current published target through the signed, explicitly scoped native reader."""
import json
import os
from pathlib import Path
import re
import subprocess
import time

from heron_g1_hook_replay import require, sha
from study_series import collection_label

TOKEN = re.compile(r"airk-r1:([0-9a-f]{32}):([0-9]+):([0-9a-f]{64})")


def replies(value):
    if isinstance(value, dict):
        if value.get("schema") == "airk.agent.tests/1":
            yield value
            return
        if value.get("type") == "text" and isinstance(value.get("text"), str):
            try:
                parsed = json.loads(value["text"])
            except ValueError:
                return
            yield from replies(parsed)
        else:
            for child in value.values():
                yield from replies(child)
    elif isinstance(value, list):
        for child in value:
            yield from replies(child)


def bind_settled_publication(airkctl, control, registration, session_name, target, target_hash, *, wait_seconds=0):
    """Require a complete current named index between matching source-bound serving reads."""
    def observe():
        return bind_publication(airkctl, control, registration, session_name, target, target_hash)
    selector = "Owned additional " + collection_label(session_name)
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("AIRK_STUDY_4B_")}
    env["AIRK_MCP_RESPONSE_MODE"] = "full"
    command = [str(airkctl), "--service-runtime-dir", str(control), "tools", "call", "airk_status",
               "--index", selector, "--args", '{"response_mode":"full"}']
    deadline = time.monotonic() + wait_seconds
    prior = TOKEN.fullmatch(registration["publication"])
    index = None
    while True:
        remaining = deadline - time.monotonic()
        require(not wait_seconds or remaining > 0, "native index readiness deadline expired")
        result = subprocess.run(command, capture_output=True, timeout=min(60, remaining) if wait_seconds else 60,
                                env=env, check=True)
        envelope = json.loads(result.stdout)
        status = envelope["structuredContent"]
        scope, sem = status["read_scope"], status["semantic_readiness"]
        live = TOKEN.fullmatch(status["publication"]["token"])
        states = (status["discovery_readiness"]["state"], sem["state"])
        require(envelope.get("isError") is not True and status["cached"] is False and status["index_state"] == "available"
                and scope["source"] == "named" and len(scope["index_ids"]) == 1
                and index in (None, scope["index_ids"][0]) and prior and live and live[1] == prior[1]
                and int(live[2]) >= int(prior[2]) and (live[2] != prior[2] or live[0] == prior[0])
                and all(state in ("pending", "partial", "ready") for state in states),
                "index is unavailable or publication identity changed during readiness observation")
        index = scope["index_ids"][0]
        prior = live
        if states == ("ready", "ready"):
            break
        require(wait_seconds and time.monotonic() < deadline, "native index has not completed discovery and semantic work")
        time.sleep(min(0.5, max(0, deadline - time.monotonic())))
    first = observe()
    second = observe()
    require(envelope.get("isError") is not True and status["cached"] is False
            and scope["source"] == "named" and len(scope["index_ids"]) == 1
            and status["index_state"] == "available" and status["discovery_readiness"]["state"] == "ready"
            and sem["state"] == "ready" and sem["completed_artifacts"] == sem["selected_artifacts"] > 0
            and status["publication"]["token"] == first["publication"] == second["publication"]
            and first["publication_observation"]["links"] == second["publication_observation"]["links"],
            "signed status and source reads do not identify a single complete settled publication")
    return {**second, "index": scope["index_ids"][0], "readiness": {
        "index_state": status["index_state"], "read_scope": scope, "discovery": status["discovery_readiness"],
        "semantic": sem, "status_stdout_sha256": sha(result.stdout),
        "first_stdout_sha256": first["publication_observation"]["stdout_sha256"]}}


def bind_publication(airkctl, control, registration, session_name, target, target_hash):
    """Return a serving receipt. The registration remains unchanged and separately sealed."""
    registry = registration["publication"]
    prior = TOKEN.fullmatch(registry)
    require(prior and registry == registration["revision"], "invalid registration token")
    selector = "Owned additional " + collection_label(session_name)
    arguments = {"path": target, "assist_hook": False, "assist_profile": registration["profile"]}
    command = [str(airkctl), "--service-runtime-dir", str(control), "tools", "call",
               "airk_covering_tests", "--index", selector, "--args", json.dumps(arguments)]
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("AIRK_STUDY_4B_")}
    env["AIRK_MCP_RESPONSE_MODE"] = "full"
    result = subprocess.run(command, capture_output=True, timeout=60, env=env)
    require(result.returncode == 0, f"canonical model-free publication read failed: {result.stderr[-300:]!r}")
    envelope = json.loads(result.stdout)
    require(envelope.get("isError") is not True, "canonical publication read refused")
    observed = list(replies(envelope))
    require(observed and all(r == observed[0] for r in observed), "missing or ambiguous scoped covering reply")
    current = observed[0]
    token = current.get("hook_publication", "")
    live = TOKEN.fullmatch(token)
    source = Path(registration["root"]) / target
    require(live and live[1] == prior[1] and int(live[2]) >= int(prior[2])
            and (live[2] != prior[2] or token == registry)
            and current["target"]["path"] == target and current["target_hash"] == target_hash == sha(source.read_bytes())
            and current.get("hook_ranking") is None, "canonical reply differs from registered scope or frozen target")
    links = [{"path": link["path"], "content_hash": link.get("content_hash"),
              "tests": link.get("tests", []), "references": link.get("verified_references", [])}
             for link in current.get("links", [])]
    return {**registration, "publication": token, "revision": token, "registration_publication": registry,
            "publication_observation": {"selector": selector, "target_sha256": target_hash,
                                        "stdout_sha256": sha(result.stdout), "model_requested": False, "links": links}}
