# SPDX-License-Identifier: Apache-2.0
"""Verify one serial Claude Code Read witness. See docs/history/campaigns/bearing/installed-journey.md."""

import argparse
import hashlib
import json
import ntpath
from pathlib import Path

MAX_STREAM_BYTES = 16 * 1024 * 1024
HOOK_NAME = "PostToolUse:Read"
C2_HEADING = "Generated file (AIRK"


class WitnessError(ValueError):
    pass


def require(condition, message):
    if not condition:
        raise WitnessError(message)


def windows_path(path):
    return ntpath.normcase(ntpath.normpath(path))


def tool_blocks(rows, role, kind):
    for line, row in enumerate(rows, 1):
        if row.get("type") == role:
            for block in row.get("message", {}).get("content", []):
                if block.get("type") == kind:
                    yield line, block


def context(row):
    output = row.get("stdout")
    require(isinstance(output, str), "missing captured hook stdout")
    if not output.strip():
        return ""
    hook = json.loads(output)["hookSpecificOutput"]
    text = hook["additionalContext"]
    require(hook["hookEventName"] == "PostToolUse" and isinstance(text, str),
            "unexpected hook output shape")
    return text


def verify(rows, read_path, expect, required_text):
    sessions = {row.get("session_id") for row in rows if "session_id" in row}
    require(len(sessions) == 1 and all(isinstance(s, str) and s for s in sessions),
            "expected a single client session")
    final = [(i, row) for i, row in enumerate(rows) if row.get("type") == "result"]
    require(len(final) == 1 and final[0][1].get("subtype") == "success"
            and final[0][1].get("is_error") is False
            and all(row.get("type") == "system" for row in rows[final[0][0] + 1:]),
            "missing successful client completion")
    calls = list(tool_blocks(rows, "assistant", "tool_use"))
    results = list(tool_blocks(rows, "user", "tool_result"))
    reads = [(line, tool) for line, tool in calls
             if tool.get("name") == "Read" and isinstance(tool.get("input", {}).get("file_path"), str)
             and windows_path(tool["input"]["file_path"]) == windows_path(read_path)]
    require(len(reads) == 1, "expected exactly one Read of the requested path")
    read, tool = reads[0]
    tool_id = tool["id"]
    require(isinstance(tool_id, str) and tool_id, "missing Read identity")
    target = [(line, block) for line, block in results if block.get("tool_use_id") == tool_id]
    require(len(target) == 1 and target[0][1].get("is_error", False) is False,
            "missing successful Read result")
    result = target[0][0]
    require(sum(line == read for line, _ in calls) == 1, "Read was issued in a parallel batch")
    settled = {block.get("tool_use_id") for line, block in results if line < read}
    require(all(block["id"] in settled for line, block in calls if line < read),
            "another tool was still outstanding when the Read was issued")
    next_call = min((line for line, _ in calls if line > read), default=0)
    require(read < result < next_call, "missing next serial action after the Read")
    frames = [(line, row) for line, row in enumerate(rows, 1)
              if read < line < result and row.get("type") == "system"
              and row.get("hook_name") == HOOK_NAME]
    require(len(frames) == 2, "expected one Read hook start and response before the tool result")
    (start, begin), (reply, end) = frames
    require(begin.get("subtype") == "hook_started" and end.get("subtype") == "hook_response"
            and isinstance(begin.get("hook_id"), str) and begin["hook_id"]
            and begin["hook_id"] == end.get("hook_id")
            and begin.get("hook_event") == end.get("hook_event") == "PostToolUse"
            and begin.get("session_id") == end.get("session_id") == next(iter(sessions)),
            "Read hook frames could not be correlated")
    require(end.get("outcome") == "success" and type(end.get("exit_code")) is int
            and end["exit_code"] == 0, "the Read hook did not succeed")
    addition = context(end)
    if expect == "addition":
        require(addition.startswith(C2_HEADING), "the Read hook did not deliver the C2 addition")
        require(all(cite in addition for cite in required_text), "expected citation missing")
    else:
        require(C2_HEADING not in addition, "the control delivered a C2 addition")
    return {
        "expect": expect,
        "read_line": read,
        "hook_start_line": start,
        "hook_response_line": reply,
        "read_result_line": result,
        "next_tool_line": next_call,
        "context_sha256": hashlib.sha256(addition.encode("utf-8")).hexdigest() if addition else None,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stream", type=Path, help="private Claude Code stream-json capture")
    parser.add_argument("--read-path", required=True, help="expected absolute Windows fixture path")
    parser.add_argument("--expect", required=True, choices=("addition", "silence"))
    parser.add_argument("--contains", action="append", default=[], help="literal citation expected in C2 context")
    args = parser.parse_args()
    if not ntpath.isabs(args.read_path) or not ntpath.splitdrive(args.read_path)[0]:
        parser.error("--read-path must be absolute")
    if args.expect == "addition" and (not args.contains or any(not text.strip() for text in args.contains)):
        parser.error("specify at least one --contains citation for a positive witness")
    if args.expect == "silence" and args.contains:
        parser.error("--contains applies only to an addition")
    try:
        with args.stream.open("rb") as stream:
            raw = stream.read(MAX_STREAM_BYTES + 1)
        require(len(raw) <= MAX_STREAM_BYTES, "stream exceeds size bound")
        lines = raw.decode("utf-8-sig").removesuffix("\n").split("\n")
        rows = [json.loads(line) for line in lines]
        print(json.dumps(verify(rows, args.read_path, args.expect, args.contains), indent=2))
    except (ValueError, OSError, KeyError, TypeError, AttributeError) as error:
        # Do not echo values from malformed records, paths or captured output.
        reason = str(error) if isinstance(error, WitnessError) else "unreadable or invalid stream"
        parser.exit(1, f"{reason}\n")


if __name__ == "__main__":
    main()
