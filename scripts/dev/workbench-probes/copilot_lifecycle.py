# SPDX-License-Identifier: Apache-2.0
"""Measure a read-only Copilot ACP exchange without retaining frame payloads."""
import argparse
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import threading
import time

from job import Job


AGENT_MODE = "https://agentclientprotocol.com/protocol/session-modes#agent"
NOTIFICATIONS = {
    "agent_message_chunk", "agent_thought_chunk", "available_commands_update",
    "config_option_update", "current_mode_update", "plan", "session_info_update",
    "tool_call", "tool_call_update", "usage_update", "user_message_chunk",
}


def capture(pipe, stream, events):
    total = 0
    while line := pipe.readline(1024 * 1024 + 1):
        total += len(line)
        if total > 2 * 1024 * 1024:
            events.put((time.monotonic(), "capture_limit", b""))
            return
        events.put((time.monotonic(), stream, line))


def blocked(text):
    for reason, phrases in (
        ("folder_trust", ("trust this folder", "folder trust", "not trusted")),
        ("billing_or_key", ("api key", "additional billing", "extra billing", "enable billing")),
        ("sign_in", ("authentication required", "not signed in", "sign in to continue")),
    ):
        if any(phrase in text.lower() for phrase in phrases):
            return reason
    return None


def run(executable, cwd, prompt):
    job = Job()
    launched = time.monotonic()
    sent = None
    eof = None
    exited = None
    first_text = False
    receipt = {"events": [], "result": "protocol_incomplete"}
    child = None
    admitted = {
        "APPDATA", "LOCALAPPDATA", "USERPROFILE", "HOMEDRIVE", "HOMEPATH", "SYSTEMROOT",
        "WINDIR", "COMSPEC", "PATH", "PATHEXT", "SYSTEMDRIVE", "PROGRAMDATA",
        "ALLUSERSPROFILE", "TEMP", "TMP", "GIT_CEILING_DIRECTORIES",
    }
    environment = {key: value for key, value in os.environ.items() if key.upper() in admitted}
    environment.update({
        "TEMP": str(cwd), "TMP": str(cwd), "GIT_CEILING_DIRECTORIES": str(cwd.parent),
        "COPILOT_ENABLE_TGREP": "0", "COPILOT_CLI_DISABLE_WEBSOCKET_RESPONSES": "true",
    })

    def record(at, kind):
        receipt["events"].append({
            "kind": kind,
            "from_launch_ms": round(1000 * (at - launched)),
            "from_prompt_ms": None if sent is None else round(1000 * (at - sent)),
        })

    def send(request_id, method, params):
        frame = {"jsonrpc": "2.0", "id": request_id, "method": method, "params": params}
        child.stdin.write((json.dumps(frame) + "\n").encode("utf-8"))
        child.stdin.flush()

    try:
        argv = [
            executable, "--acp", "--model", "mai-code-2", "--no-auto-update",
            "--disable-builtin-mcps", "--no-custom-instructions", "--sync-session=off",
            "--disallow-temp-dir", "--available-tools", "view,grep,glob",
        ]
        child = subprocess.Popen(
            [sys.executable, "-B", __file__, "--bootstrap", *argv],
            cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, creationflags=subprocess.CREATE_NO_WINDOW, env=environment,
        )
        job.attach(child.pid)
        events = queue.Queue()
        for stream in ("stdout", "stderr"):
            threading.Thread(
                target=capture, args=(getattr(child, stream), stream, events), daemon=True,
            ).start()
        child.stdin.write(b"G")
        send(1, "initialize", {
            "protocolVersion": 1, "clientCapabilities": {},
            "clientInfo": {"name": "airk-workbench", "version": "1.9.3"},
        })
        limit = launched + 15
        session = None
        while True:
            try:
                at, stream, line = events.get(timeout=max(0, limit - time.monotonic()))
            except queue.Empty:
                receipt["result"] = "exit_timeout" if eof else "prompt_timeout" if sent else "startup_timeout"
                break
            if stream == "capture_limit":
                receipt["result"] = stream
                break
            if stream == "stderr":
                if line.startswith(b"probe-native-launch "):
                    launched = float(line.split()[1])
                elif line.startswith(b"probe-native-exit "):
                    _, timestamp, code = line.split()
                    exited = float(timestamp)
                    receipt["exit_code"] = int(code)
                    record(exited, "process_exit")
                    if eof is not None:
                        receipt["eof_to_exit_ms"] = round((exited - eof) * 1000)
                    break
                elif reason := blocked(line.decode("utf-8", errors="replace")):
                    receipt["result"] = reason
                    break
                continue

            try:
                frame = json.loads(line)
            except ValueError:
                receipt["result"] = "invalid_frame"
                break
            if not isinstance(frame, dict):
                receipt["result"] = "invalid_frame"
                break
            if "error" in frame:
                record(at, "error_reply")
                receipt["result"] = blocked(json.dumps(frame["error"])) or "error_reply"
                break
            if "method" in frame:
                params = frame.get("params", {})
                if frame["method"] == "session/update" and params.get("sessionId") == session:
                    update = params.get("update", {})
                    kind = update.get("sessionUpdate")
                    if kind not in NOTIFICATIONS:
                        kind = "other_session_update"
                    has_text = kind == "agent_message_chunk" and bool(update.get("content", {}).get("text"))
                    if not first_text or kind != "agent_message_chunk":
                        record(at, kind)
                    first_text |= has_text
                    if reason := blocked(str(update.get("content", {}).get("text", ""))):
                        receipt["result"] = reason
                        break
                elif "id" in frame:
                    record(at, "client_request")
                    receipt["result"] = "client_request_requires_action"
                    break
                else:
                    record(at, "other_notification")
                continue

            result = frame.get("result", {})
            match frame.get("id"):
                case 1 if result.get("protocolVersion") == 1:
                    record(at, "initialize_reply")
                    send(2, "session/new", {"cwd": str(cwd), "mcpServers": []})
                case 2 if "sessionId" in result:
                    record(at, "session_new_reply")
                    config = {option["id"]: option.get("currentValue")
                              for option in result.get("configOptions", [])}
                    if (config.get("allow_all") != "off"
                            or result.get("modes", {}).get("currentModeId") != AGENT_MODE
                            or result.get("models", {}).get("currentModelId") != "mai-code-2"):
                        receipt["result"] = "ready_read_only_session_unverified"
                        break
                    session = result["sessionId"]
                    sent = time.monotonic()
                    send(4, "session/prompt", {
                        "sessionId": session, "prompt": [{"type": "text", "text": prompt}],
                    })
                    record(sent, "prompt_written")
                    limit = sent + 90
                case 4 if sent is not None:
                    reason = result.get("stopReason")
                    receipt["result"] = "end_turn" if reason == "end_turn" else "other_prompt_result"
                    record(at, "prompt_reply")
                    eof = time.monotonic()
                    child.stdin.close()
                    record(eof, "stdin_eof")
                    limit = eof + 10
        receipt["forced_cleanup"] = exited is None
    finally:
        if child is not None:
            if not child.stdin.closed:
                child.stdin.close()
            try:
                receipt["job_drained"] = all(job.close_and_observe(5).values())
            finally:
                job.close()
                if child.poll() is None:
                    child.kill()
                child.wait(timeout=5)
        else:
            job.close()
    return receipt


def main():
    if sys.argv[1:2] == ["--bootstrap"]:
        if os.read(sys.stdin.fileno(), 1) != b"G":
            return 2
        print(f"probe-native-launch {time.monotonic()}", file=sys.stderr, flush=True)
        code = subprocess.call(sys.argv[2:], stdin=sys.stdin, stdout=sys.stdout, stderr=sys.stderr)
        print(f"probe-native-exit {time.monotonic()} {code}", file=sys.stderr, flush=True)
        return code

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("cwd", type=Path)
    parser.add_argument("case", choices=("direct", "tool-first"))
    args = parser.parse_args()
    cwd = args.cwd.resolve(strict=True)
    root = Path(__file__).resolve().parents[3] / "artifacts" / "copilot-stop"
    if not cwd.is_relative_to(root) or cwd == root or not args.executable.is_absolute():
        parser.error("Use an absolute executable and a private disposable directory.")
    prompt = {
        "direct": "Give a two-sentence answer without tools or edits. In the fictional Finch app, "
                  "an invalid explicit colour setting raises an error instead of using the default. "
                  "Explain one benefit and one drawback.",
        "tool-first": "Before writing an answer, use the view tool to read finch.txt in this folder. "
                      "Then report the value on its second line. Do not edit anything.",
    }[args.case]
    receipt = run(str(args.executable), cwd, prompt)
    print(json.dumps(receipt, indent=2))
    return 0 if (receipt["result"] == "end_turn"
                 and receipt.get("exit_code") == 0 and receipt["job_drained"]) else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as failure:
        # Runtime failures may contain arguments from the provider. Report the class only.
        print(json.dumps({"result": "probe_error", "error_class": type(failure).__name__}))
        sys.exit(2)
