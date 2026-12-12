# SPDX-License-Identifier: Apache-2.0
"""Project Workbench ACP diagnostics to a configuration-free receipt."""
import argparse
import json
import math
from pathlib import Path

REASONS = ("exited", "stop_marker", "timeout", "protocol_error",
           "exchange_incomplete", "stdout_limit", "stderr_limit")
MODES = ("default", "plan", "accept-edits", "auto", "bypassPermissions")
STOPS = ("end_turn", "cancelled", "max_tokens", "max_turn_requests", "refusal")
USAGE = ("inputTokens", "outputTokens", "cachedReadTokens", "cachedWriteTokens",
         "thoughtTokens", "totalTokens")


def object_value(value):
    return value if isinstance(value, dict) else {}


def frame(line):
    try:
        return object_value(json.loads(line))
    except (TypeError, ValueError):
        return {}


def is_acp_initialize(line):
    request = frame(line)
    return (request.get("jsonrpc") == "2.0" and request.get("method") == "initialize"
            and object_value(request.get("params")).get("protocolVersion") == 1)


def project(receipt):
    elapsed = receipt.get("elapsed_seconds")
    exit_code = receipt.get("exit_code")
    processes = object_value(receipt.get("job_member_exits"))
    reason = receipt.get("reason")
    result = {
        "schema": "airk.workbench.probe-outcome/1",
        "reason": reason if reason in REASONS else None,
        "exit_code": exit_code if type(exit_code) is int else None,
        "elapsed_seconds": elapsed if type(elapsed) in (int, float) and math.isfinite(elapsed) else None,
        "observed_processes": len(processes),
        "all_observed_processes_exited": bool(processes) and all(
            value is True for value in processes.values()
        ),
        "acp_initialized": False,
        "session_opened": False,
        "signed_in_tier_reported": False,
        "effective_mode": None,
        "permission_requests": 0,
        "edits_completed": 0,
        "thought_updates": 0,
        "stop_reason": None,
        "usage": {},
    }
    for event in receipt["events"]:
        if event.get("stream") != "stdout":
            continue
        message = frame(event.get("line"))
        if message.get("jsonrpc") != "2.0":
            continue
        reply = object_value(message.get("result"))
        params = object_value(message.get("params"))
        update = object_value(params.get("update"))
        meta = object_value(reply.get("_meta"))
        tier = object_value(object_value(meta.get("antigravity")).get("tier"))
        result["acp_initialized"] |= reply.get("protocolVersion") == 1
        result["session_opened"] |= bool(reply.get("sessionId"))
        result["signed_in_tier_reported"] |= bool(tier.get("id"))
        result["permission_requests"] += message.get("method") == "session/request_permission"
        result["edits_completed"] += (
            update.get("sessionUpdate") == "tool_call_update"
            and update.get("kind") == "edit" and update.get("status") == "completed"
        )
        result["thought_updates"] += update.get("sessionUpdate") == "agent_thought_chunk"
        options = reply.get("configOptions")
        if isinstance(options, list):
            for option in options:
                option = object_value(option)
                value = option.get("currentValue")
                if option.get("id") == "mode" and value in MODES:
                    result["effective_mode"] = value
        stop = reply.get("stopReason")
        if stop in STOPS:
            result["stop_reason"] = stop
            usage = object_value(reply.get("usage"))
            result["usage"] = {
                key: usage[key] for key in USAGE
                if type(usage.get(key)) is int and usage[key] >= 0
            }
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", type=Path, nargs="+")
    for path in parser.parse_args().paths:
        projected = project(json.loads(path.read_text(encoding="utf-8")))
        stage = path.with_name(path.name + ".projected")
        with stage.open("x", encoding="utf-8", newline="\n") as output:
            json.dump(projected, output, ensure_ascii=True, indent=2, allow_nan=False)
            output.write("\n")
        stage.replace(path)


if __name__ == "__main__":
    main()
