# SPDX-License-Identifier: Apache-2.0
"""Check persisted Claude request order for the live A73 Cargo gate."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import sys

CARGO = "cargo test --lib route_tests::fails -- --exact"
SIBLING = "echo route-sibling"
FOLLOWUP = "echo route-followup"
NOTE = "The runner reported test route_tests::fails failed in target bearing_route_fixture."


def read_rows(path):
    return [json.loads(line) for line in path.read_text(encoding="utf-8-sig").splitlines()
            if line.strip()]


def require(condition, message):
    if not condition:
        raise ValueError(message)


def check(transcript, case):
    calls, results, notes, requests = [], {}, [], {}
    actions = []
    for number, row in enumerate(transcript, 1):
        message = row.get("message", {})
        blocks = message.get("content", [])
        blocks = blocks if isinstance(blocks, list) else []
        if row["type"] == "api-request":
            requests[row["id"]] = number
        elif row["type"] == "assistant" and row.get("madeBy", "model") == "model":
            request = row.get("requestId")
            if not request:
                continue
            for block in blocks:
                kind = block["type"]
                if kind in {"text", "tool_use"}:
                    actions.append((number, request, row.get("requestRef"), kind))
                if kind == "tool_use":
                    calls.append({"row": number, "request": request, "tool": block["name"],
                                  "id": block["id"], "input": block["input"]})
        elif row["type"] == "user":
            for item in blocks:
                if item["type"] == "tool_result":
                    results[item["tool_use_id"]] = (number, item.get("is_error", False))
        elif row["type"] == "attachment":
            attachment = row["attachment"]
            if (attachment["type"] == "hook_additional_context"
                    and attachment.get("hookEvent") == "PostToolUseFailure"
                    and any(text.startswith(NOTE) for text in attachment["content"])):
                notes.append((number, attachment["toolUseID"]))

    expected = {"restart": [CARGO], "parallel": [CARGO, SIBLING],
                "next-bash": [CARGO, FOLLOWUP]}[case]
    require([call["tool"] for call in calls[:2]] == ["Read", "Edit"]
            and all(call["tool"] == "Bash" for call in calls[2:])
            and sorted(call["input"]["command"] for call in calls[2:]) == sorted(expected),
            "The actor did not issue exactly the required Read, Edit and Bash calls")
    edit = calls[1]
    cargo = next(call for call in calls if call["input"].get("command") == CARGO)
    require(not cargo["input"].get("run_in_background"), "Cargo ran in the background")
    require(results.get(edit["id"], (cargo["row"], True))[0] < cargo["row"]
            and not results[edit["id"]][1], "Edit did not succeed before Cargo")
    require(results.get(cargo["id"], (None, False))[1], "No failed Cargo tool result")
    result_row, _ = results[cargo["id"]]
    require(len(notes) == 1 and notes[0][1] == cargo["id"],
            "Expected exactly one A73 attachment for the failed Cargo call")
    note_row, _ = notes[0]
    action = next((action for action in actions
                   if action[0] > result_row and action[1] != cargo["request"]), None)
    require(action is not None, "No newly generated action followed Cargo")
    action_row, request, reference, kind = action
    require(reference in requests and result_row < note_row < requests[reference] < action_row,
            "The A73 attachment did not precede the next API request")
    if case == "parallel":
        sibling = next(call for call in calls if call["input"].get("command") == SIBLING)
        require(sibling["request"] == cargo["request"] and sibling["id"] in results
                and results[sibling["id"]][0] < requests[reference]
                and not results[sibling["id"]][1], "Expected a successful same-response Bash sibling")
    if case == "next-bash":
        followup = next(call for call in calls if call["input"].get("command") == FOLLOWUP)
        require(kind == "tool_use" and followup["row"] == action_row and followup["request"] == request
                and followup["id"] in results
                and not results[followup["id"]][1],
                "The first new API response did not issue a successful follow-up Bash call")
    return {"calls": calls, "cargo_result_row": result_row, "note_row": note_row,
            "next_request_row": requests[reference], "next_action_row": action_row,
            "next_action_kind": kind}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("case", choices=("restart", "parallel", "next-bash"))
    parser.add_argument("transcript", type=Path)
    args = parser.parse_args()
    try:
        facts = check(read_rows(args.transcript), args.case)
    except (ValueError, KeyError, OSError) as error:
        sys.exit(str(error))
    facts["transcript_sha256"] = sha256(args.transcript.read_bytes()).hexdigest()
    print(json.dumps(facts))


if __name__ == "__main__":
    main()
