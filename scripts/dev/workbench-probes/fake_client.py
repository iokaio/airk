# SPDX-License-Identifier: Apache-2.0
"""Inert NDJSON stream and descendant fixture for the Windows probe."""
import json
import os
import subprocess
import sys
import threading


def launch(mode, stdout=None):
    return subprocess.Popen([sys.executable, "-B", __file__, mode], stdout=stdout)


def claude_fixture(mode):
    initialization = json.loads(sys.stdin.buffer.readline())
    assert initialization["request"]["subtype"] == "initialize"
    initialization_error = mode == "init-error"
    permission_mode = "acceptEdits" if mode == "wrong-mode" else "default"
    print(json.dumps({"type": "control_response", "response": {
        "subtype": "error" if initialization_error else "success",
        "request_id": initialization["request_id"],
        "response": {"current_permission_mode": permission_mode},
    }}), flush=True)
    payload = sys.stdin.buffer.readline()
    if initialization_error or mode == "wrong-mode":
        assert not payload, "prompt was sent without valid initialization"
        return
    prompt = json.loads(payload)
    assert prompt["type"] == "user"
    if mode == "lost-ack":
        return
    session = "fake-claude-session"
    if mode in {"invalid-session", "unbound-resume", "bound-resume", "mismatched-resume"}:
        result = {"type": "result", "is_error": False}
        if mode != "unbound-resume":
            result["session_id"] = {
                "invalid-session": 17,
                "bound-resume": session,
                "mismatched-resume": "different-session",
            }[mode]
        print(json.dumps(result), flush=True)
        return
    if mode == "unbound-permission":
        print(json.dumps({"type": "control_request", "request_id": "unbound-request",
                          "request": {"subtype": "can_use_tool", "tool_name": "Write"}}),
              flush=True)
        sys.stdin.buffer.readline()
        return
    print(json.dumps({"type": "system", "subtype": "init", "session_id": session,
                      "permissionMode": "acceptEdits" if mode == "wrong-system-mode" else "default"}),
          flush=True)
    print(json.dumps({"type": "user", "isReplay": True, "uuid": prompt["uuid"],
                      "session_id": session}), flush=True)

    def delta(text):
        print(json.dumps({"type": "stream_event", "session_id": session, "event": {
            "type": "content_block_delta", "delta": {"type": "text_delta", "text": text},
        }}), flush=True)

    if mode == "children":
        child = launch("--parent", subprocess.PIPE)
        assert int(child.stdout.readline()) > 0
        delta("children ready")
    else:
        delta("streaming")
    if mode == "approval":
        print(json.dumps({"type": "control_request", "request_id": "fake-write",
                          "session_id": session, "request": {
            "subtype": "can_use_tool", "tool_name": "Write", "input": {
                "file_path": os.path.join(os.getcwd(), "denied-canary.txt"), "content": "probe",
            },
        }}), flush=True)
        answer = json.loads(sys.stdin.buffer.readline())
        assert answer["response"]["request_id"] == "fake-write"
        assert answer["response"]["response"]["behavior"] == "deny"
        delta("denied")
    for raw in sys.stdin.buffer:
        message = json.loads(raw)
        assert message["request"]["subtype"] == "fixture_next"
        delta("still streaming")

def main():
    mode = sys.argv[1:2]
    if len(sys.argv) == 3 and mode == ["--claude-stream"]:
        claude_fixture(sys.argv[2])
    elif mode == ["--leaf"]:
        print(os.getpid(), flush=True)
        threading.Event().wait()
    elif mode == ["--parent"]:
        child = launch("--leaf", subprocess.PIPE)
        print(child.stdout.readline().decode().strip(), flush=True)
        threading.Event().wait()
    elif mode == ["--linger"]:
        child = launch("--parent", subprocess.PIPE)
        leaf = int(child.stdout.readline())
        print(json.dumps({"type": "descendants_ready", "pids": [os.getpid(), child.pid, leaf]}),
              flush=True)
        threading.Event().wait()
    else:
        message = json.loads(sys.stdin.buffer.readline())
        assert message["prompt"] == "echo"
        delta = json.dumps({"type": "delta", "text": message["attachment"]}, ensure_ascii=False)
        prefix, suffix = delta.encode().split(b"\xc3", 1)
        os.write(1, prefix + b"\xc3")
        os.write(1, suffix + b"\n")
        print(json.dumps({"type": "result"}), flush=True)


if __name__ == "__main__":
    main()