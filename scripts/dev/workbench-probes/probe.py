# SPDX-License-Identifier: Apache-2.0
"""Run one bounded command in a Windows Job Object and emit a JSON receipt."""
import argparse
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import threading
import time

from acp_receipt import is_acp_initialize, project
from job import Job


MAX_CAPTURE = 256 * 1024


def capture(pipe, stream, events):
    total = 0
    try:
        for line in iter(lambda: pipe.readline(MAX_CAPTURE + 1), b""):
            total += len(line)
            if total > MAX_CAPTURE:
                events.put(("limit", stream))
                break
            events.put((stream, line.decode("utf-8", errors="replace").rstrip("\r\n")))
    finally:
        events.put(("eof", stream))


def matches(line, selector):
    if not selector:
        return False
    if selector.startswith(("id=", "method=", "type=")):
        key, expected = selector.split("=", 1)
        try:
            message = json.loads(line)
        except ValueError:
            return False
        return isinstance(message, dict) and str(message.get(key)) == expected
    return selector in line


def run(args):
    if args.command[:1] == ["--"]:
        args.command = args.command[1:]
    if not args.command or not Path(args.command[0]).is_absolute():
        raise ValueError("Supply a command with an absolute executable path")
    worktree = Path(__file__).resolve().parents[3]
    temp = worktree / "temp"
    cwd = Path(args.cwd).resolve(strict=True)
    if not cwd.is_relative_to(temp) or cwd == temp:
        raise ValueError("Use a throwaway directory below the worktree's temp")
    started = time.monotonic()
    job = Job()
    child = None
    receipt = {
        "command": args.command,
        "cwd": str(cwd),
        "timeout_seconds": args.timeout,
        "input": args.input,
        "send": args.send,
        "stop_on": args.stop_on,
        "events": [],
    }
    try:
        # The bootstrap cannot start a CLI until the job owner opens the gate.
        child = subprocess.Popen(
            [sys.executable, "-B", __file__, "--bootstrap", *args.command],
            cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            creationflags=subprocess.CREATE_NO_WINDOW, bufsize=0,
        )
        job.attach(child.pid)
        events = queue.Queue()
        for stream in ("stdout", "stderr"):
            pipe = getattr(child, stream)
            threading.Thread(target=capture, args=(pipe, stream, events), daemon=True).start()
        child.stdin.write(b"G")
        pending = iter(args.send)
        next_send = next(pending, None)
        session_id = None
        if args.input is not None:
            child.stdin.write((args.input + "\n").encode("utf-8"))
        if not args.keep_stdin and next_send is None:
            child.stdin.close()

        deadline = started + args.timeout
        closed_pipes = set()
        reason = None
        while len(closed_pipes) < 2 and reason is None:
            try:
                stream, value = events.get(timeout=max(0, deadline - time.monotonic()))
            except queue.Empty:
                reason = "timeout"
                break
            if stream == "eof":
                closed_pipes.add(value)
            elif stream == "limit":
                reason = f"{value}_limit"
            else:
                receipt["events"].append({"stream": stream, "line": value})
                if stream == "stdout" and matches(value, args.stop_on):
                    reason = "stop_marker"
                if stream == "stdout" and next_send and matches(value, next_send[0]):
                    try:
                        envelope = json.loads(value)
                        result = envelope.get("result")
                        if isinstance(result, dict) and isinstance(result.get("sessionId"), str):
                            session_id = result["sessionId"]
                        payload = next_send[1]
                        if "{sessionId}" in payload:
                            if session_id is None:
                                raise ValueError("The exchange has no ACP session ID")
                            payload = payload.replace("{sessionId}", json.dumps(session_id)[1:-1])
                        if "{rpcId}" in payload:
                            payload = payload.replace("{rpcId}", json.dumps(envelope["id"]))
                        if "{threadId}" in payload:
                            payload = payload.replace("{threadId}", envelope["result"]["thread"]["id"])
                        if "{requestId}" in payload:
                            payload = payload.replace("{requestId}", envelope["request_id"])
                        child.stdin.write((payload + "\n").encode("utf-8"))
                        next_send = next(pending, None)
                        if next_send is None and not args.keep_stdin:
                            child.stdin.close()
                    except (OSError, ValueError, KeyError) as error:
                        receipt["protocol_error"] = str(error)
                        reason = "protocol_error"

        if reason is None:
            try:
                child.wait(timeout=max(0, deadline - time.monotonic()))
                reason = "exited"
            except subprocess.TimeoutExpired:
                reason = "timeout"
        if reason == "exited" and next_send is not None:
            reason = "exchange_incomplete"
        receipt["reason"] = reason
        receipt["bootstrap_pid"] = child.pid
        receipt["job_member_exits"] = job.close_and_observe(5)
        receipt["exit_code"] = child.wait(timeout=5)
        receipt["elapsed_seconds"] = round(time.monotonic() - started, 3)
        return receipt
    finally:
        job.close()
        if child is not None:
            if child.stdin and not child.stdin.closed:
                child.stdin.close()
            if child.poll() is None:
                # Job closure handles attached processes; this also clears a
                # bootstrap whose assignment failed before the gate opened.
                child.kill()
                child.wait(timeout=5)


def self_test(cwd):
    fake = str(Path(__file__).with_name("fake_client.py"))
    parser = arguments()
    basic = ["--cwd", cwd]
    command = ["--", sys.executable, "-B", fake]
    prompt = '{"prompt":"echo","attachment":"fixture-é"}'
    complete = run(parser.parse_args([*basic, "--input", prompt, *command]))
    messages = [
        json.loads(event["line"]) for event in complete["events"] if event["stream"] == "stdout"
    ]
    assert [message["type"] for message in messages] == ["delta", "result"], complete
    assert messages[0]["text"] == "fixture-é" and complete["exit_code"] == 0, complete
    assert complete["reason"] == "exited", complete

    stopped = run(parser.parse_args([
        *basic, "--stop-on", "descendants_ready", "--keep-stdin", *command, "--linger",
    ]))
    ready = next(
        json.loads(event["line"]) for event in stopped["events"]
        if event["stream"] == "stdout" and "descendants_ready" in event["line"]
    )
    expected = {str(pid) for pid in [stopped["bootstrap_pid"], *ready["pids"]]}
    assert len(expected) == 4 and expected <= set(stopped["job_member_exits"]), stopped
    assert all(stopped["job_member_exits"].values()), stopped
    assert stopped["reason"] == "stop_marker", stopped
    print(json.dumps({"checks": 2, "complete": complete, "stopped": stopped}, ensure_ascii=True))


def arguments():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cwd", required=True)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--timeout", type=float, default=20)
    parser.add_argument("--input")
    parser.add_argument("--keep-stdin", action="store_true")
    parser.add_argument("--send", nargs=2, action="append", default=[], metavar=("MATCH", "JSON"))
    parser.add_argument("--stop-on")
    parser.add_argument("command", nargs=argparse.REMAINDER)
    return parser


def main():
    if sys.argv[1:2] == ["--bootstrap"]:
        if os.read(0, 1) != b"G":
            return 2
        return subprocess.call(sys.argv[2:], stdin=sys.stdin, stdout=sys.stdout,
                               stderr=sys.stderr, close_fds=True)
    args = arguments().parse_args()
    if args.self_test:
        self_test(args.cwd)
        return 0
    receipt = run(args)
    retained = project(receipt) if is_acp_initialize(args.input) else receipt
    print(json.dumps(retained, ensure_ascii=True))
    members = receipt["job_member_exits"]
    stopped = receipt["reason"] == "stop_marker" and members and all(members.values())
    return 0 if stopped or (receipt["reason"] == "exited" and receipt["exit_code"] == 0) else 1


if __name__ == "__main__":
    raise SystemExit(main())
