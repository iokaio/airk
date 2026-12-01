# SPDX-License-Identifier: Apache-2.0
"""Review actual fixture hook order in a Windows Claude Code session JSONL."""

import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import sys
from uuid import UUID


NOTE = "AIRK Bearing phase 2 received the intentional fixture failure."
POST = {"PostToolUse", "PostToolUseFailure"}


def rows(path):
    with path.open(encoding="utf-8-sig") as stream:
        return [json.loads(line) for line in stream if line.strip()]


def contains_note(value):
    if isinstance(value, str):
        return NOTE in value
    if isinstance(value, list):
        return any(contains_note(item) for item in value)
    if isinstance(value, dict):
        return any(contains_note(item) for item in value.values())
    return False


def summarize(transcript):
    # Assistant rows sharing a single API request are sibling blocks. They are
    # already generated before any tool result from that request is available.
    actions = []
    results = {}
    notes = []
    origins = {}
    distinct = set()
    request_rows = {}
    for index, row in enumerate(transcript, 1):
        message = row.get("message", {})
        blocks = message.get("content", [])
        blocks = blocks if isinstance(blocks, list) else []
        if row.get("type") == "api-request" and row.get("id"):
            request_rows.setdefault(row["id"], index)
        elif row.get("type") == "assistant" and row.get("madeBy", "model") == "model":
            request = row.get("requestId") or message.get("id")
            if not request:
                continue
            if any(block.get("type") in {"tool_use", "text"} for block in blocks):
                if request not in distinct:
                    actions.append((index, request, row.get("requestRef")))
                    distinct.add(request)
            for block in blocks:
                if block.get("type") == "tool_use":
                    origins[block["id"]] = request
        elif row.get("type") == "user":
            for block in blocks:
                if block.get("type") == "tool_result":
                    results[block["tool_use_id"]] = index
        elif row.get("type") == "attachment":
            attachment = row.get("attachment", {})
            if (attachment.get("type") == "hook_additional_context"
                    and attachment.get("hookEvent") in POST
                    and contains_note(attachment)):
                notes.append((attachment.get("toolUseID"), index))

    deliveries = {}
    for tool, note in notes:
        result = results.get(tool)
        origin = origins.get(tool)
        if result is None or origin is None:
            continue
        next_action = next((action for action in actions if action[0] > result and action[1] != origin), None)
        if next_action is not None:
            action_row, _, request_ref = next_action
            if note < request_rows.get(request_ref, action_row):
                deliveries.setdefault(tool, {"tool_use_id": tool, "note": note, "next_action": action_row})
    return {
        "rows": len(transcript),
        "hooks": dict(Counter(row.get("attachment", {}).get("hookEvent")
                              for row in transcript if row.get("attachment", {}).get("hookEvent"))),
        "notes": len(notes),
        "deliveries": list(deliveries.values()),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("transcript", type=Path, nargs="*")
    parser.add_argument("--capture", type=Path, help="save one fixture Bash hook from stdin")
    args = parser.parse_args()
    if args.capture:
        event = json.load(sys.stdin)
        session = UUID(event["session_id"])
        if event["hook_event_name"] in POST and event["tool_name"] == "Bash":
            # The client supplies the identity. Hash it before using it in a filename.
            tool = sha256(event["tool_use_id"].encode()).hexdigest()[:20]
            path = args.capture / f"{session}-{event['hook_event_name']}-{tool}.json"
            with path.open("x", encoding="utf-8") as output:
                json.dump(event, output, indent=2)
        return
    if not args.transcript:
        parser.error("provide at least one transcript or --capture")
    print(json.dumps({path.name: summarize(rows(path)) for path in args.transcript}, indent=2))


if __name__ == "__main__":
    main()
