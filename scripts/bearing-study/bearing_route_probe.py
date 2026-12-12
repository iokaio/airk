# SPDX-License-Identifier: Apache-2.0
"""Observe whether the installed Windows adapter sends its receipt after a delayed probe."""

import argparse
import concurrent.futures
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import threading
import time

from bearing_route_transcript import NOTE


MAX_FRAME = 4 * 1024 * 1024
CAPABILITIES = {"agent_hook_capabilities": {}}
INSTANCE = "91" * 16
HOOK_METHODS = {"agent_hook", "agent_hook_capabilities", "agent_hook_prompt_context"}


def pipe_name(control, sid):
    canonical = rf"\\?\{control.resolve(strict=True)}"
    digest = hashlib.sha256(f"{sid}{canonical}control".encode()).hexdigest()
    return rf"\\.\pipe\airk-1.4-{digest}"


def encode_frame(value):
    payload = json.dumps(value, separators=(",", ":")).encode()
    if len(payload) > MAX_FRAME:
        raise ValueError("native frame exceeds the wire limit")
    return struct.pack(">I", len(payload)) + payload


def read_frame(stream):
    header = read_exactly(stream, 4)
    length = struct.unpack(">I", header)[0]
    if not 0 < length <= MAX_FRAME:
        raise ValueError("invalid native frame length")
    return json.loads(read_exactly(stream, length))


def read_exactly(stream, length):
    data = bytearray(length)
    remaining = memoryview(data)
    while remaining:
        size = stream.readinto(remaining)
        if not size:
            raise ValueError("incomplete native frame")
        remaining = remaining[size:]
    return data


def request(control, sid, method):
    """Read a response from the owned fixture service over its native endpoint."""
    return exchange(pipe_name(control, sid), {"protocol": 1, "method": method})


def exchange(name, frame):
    with open(name, "r+b", buffering=0) as pipe:
        pipe.write(encode_frame(frame))
        return read_frame(pipe)


def connect_server(handle):
    import _winapi

    try:
        _winapi.ConnectNamedPipe(handle, False)
    except OSError as error:
        if error.winerror != 535:  # ERROR_PIPE_CONNECTED
            raise


def server_stream(handle):
    import msvcrt

    return os.fdopen(msvcrt.open_osfhandle(int(handle), os.O_BINARY), "r+b", buffering=0)


def serve_probe(name, delay, ready):
    import _winapi

    # Start both instances before the client. The fallback may arrive before
    # the intentionally late capability response finishes.
    handles = [
        _winapi.CreateNamedPipe(name, 3 | flags, 8, 2, 65536, 65536, 0, 0)
        for flags in (0x00080000, 0)
    ]
    results = []
    try:
        ready.set_result(None)
        for handle in handles:
            connect_server(handle)
            with server_stream(handle) as pipe:
                frame = read_frame(pipe)
                method = frame["method"]
                if method == CAPABILITIES:
                    started = time.monotonic()
                    time.sleep(delay)
                    reply = {
                        "status": "agent_hook_capabilities", "instance": INSTANCE,
                        "command_result/1": True,
                    }
                    try:
                        pipe.write(encode_frame(reply))
                        wrote_reply = True
                    except OSError as error:
                        # The CRT also maps a disconnected named pipe to EINVAL.
                        if error.errno not in (22, 32):
                            raise
                        wrote_reply = False
                    results.append({
                        "role": "capability", "reply_written": wrote_reply,
                        "reply_elapsed_ms": round((time.monotonic() - started) * 1000, 3),
                    })
                else:
                    event = method["agent_hook"]["event"]
                    results.append({
                        "role": "hook", "expected_instance": frame.get("expected_instance"),
                        "receipt": event.get("command_result"),
                    })
                    pipe.write(encode_frame({
                        "status": "agent_hook", "reply": {
                            "schema": "airk.agent.hook/1", "reason": "observed",
                        },
                    }))
    except Exception as error:
        if not ready.done():
            ready.set_exception(error)
        raise
    return results


def fixed_note_for(frame, response, enabled):
    """Use the stock A21 admission as the test seam for the fixed-note producer."""
    event = frame["method"].get("agent_hook", {}).get("event", {})
    receipt = event.get("command_result", {})
    if (enabled and frame.get("expected_instance") and event.get("client") == "claude-code"
            and receipt.get("completion") == "finished_tests"
            and receipt.get("termination") == {"kind": "exit", "code": 101}
            and any(target.get("identity", {}).get("target") == "bearing_route_fixture"
                    and any(test.get("outcome") == "failed" for test in target.get("named", []))
                    for target in receipt.get("targets", []))
            and response.get("status") == "agent_hook"):
        reply = response["reply"]
        if reply.get("reason") == "added" and reply.get("add", "").startswith("Cargo test receipt (AIRK,"):
            return {**response, "reply": {**reply, "add": NOTE}}
    return response


def serve_proxy(control, upstream, sid, enabled):
    """Forward a private fixture pipe to the pinned installed service."""
    import _winapi

    name = pipe_name(control, sid)
    destination = pipe_name(upstream, sid)
    if name == destination:
        raise ValueError("use separate checked proxy and service control directories")
    output = threading.Lock()

    def relay(handle):
        with server_stream(handle) as pipe:
            try:
                frame = read_frame(pipe)
                methods = frame.get("method", {})
                if len(methods) != 1 or next(iter(methods)) not in HOOK_METHODS:
                    raise ValueError("only the fixture hook route is forwarded")
                started = time.monotonic()
                response = exchange(destination, frame)
                reply = fixed_note_for(frame, response, enabled)
                pipe.write(encode_frame(reply))
                event = frame["method"].get("agent_hook", {}).get("event", {})
                receipt = event.get("command_result", {})
                summary = {
                    "method": next(iter(frame["method"])), "session": event.get("session"),
                    "expected_instance": frame.get("expected_instance"),
                    "invocation": receipt.get("invocation_id"), "completion": receipt.get("completion"),
                    "status": response.get("status"), "reason": response.get("reply", {}).get("reason"),
                    "fixed_note": reply is not response, "elapsed_ms": round((time.monotonic() - started) * 1000, 3),
                }
            except (OSError, ValueError) as error:
                summary = {"forward_error": type(error).__name__}
            with output:
                print(json.dumps(summary), flush=True)

    def listener(flags):
        return _winapi.CreateNamedPipe(name, 3 | flags, 8, 16, 65536, 65536, 0, 0)

    handle = listener(0x00080000)
    print(json.dumps({"ready": True, "fixed_note_enabled": enabled}), flush=True)
    with concurrent.futures.ThreadPoolExecutor(max_workers=15) as workers:
        while True:
            connect_server(handle)
            next_handle = listener(0)
            workers.submit(relay, handle)
            handle = next_handle


def capture_failure(fixture):
    command = "cargo test --lib tests::route_failure -- --exact"
    completed = subprocess.run(command.split(), cwd=fixture, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT, timeout=60, check=False)
    if completed.returncode != 101:
        raise RuntimeError(f"expected Cargo failure 101, got {completed.returncode}")
    return {
        "session_id": "bearing-phase2-local-probe", "cwd": str(fixture),
        "hook_event_name": "PostToolUseFailure", "tool_name": "Bash",
        "tool_use_id": "route-fixture-probe", "tool_input": {"command": command},
        "is_interrupt": False, "error": "Exit code 101\n" + completed.stdout.decode(),
    }


def attempt(adapter, control, sid, payload, delay):
    ready = concurrent.futures.Future()
    observed = concurrent.futures.Future()
    name = pipe_name(control, sid)

    def serve():
        try:
            observed.set_result(serve_probe(name, delay, ready))
        except Exception as error:
            observed.set_exception(error)

    threading.Thread(target=serve, daemon=True).start()
    ready.result(timeout=5)
    completed = subprocess.run(
        [str(adapter), "--service-runtime-dir", str(control), "hook", "claude-code"],
        input=json.dumps(payload).encode(), capture_output=True, timeout=10, check=False,
    )
    result = observed.result(timeout=10)
    return {"adapter_exit": completed.returncode, "frames": result}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--adapter", type=Path)
    parser.add_argument("--control", type=Path, required=True)
    parser.add_argument("--fixture", type=Path)
    parser.add_argument("--sid", required=True)
    parser.add_argument("--upstream", type=Path, help="forward to an owned fixture service")
    parser.add_argument("--fixed-note", action="store_true", help="enable test-only relabeling")
    args = parser.parse_args()
    if os.name != "nt":
        parser.error("run on Windows")
    if args.upstream:
        serve_proxy(args.control, args.upstream, args.sid, args.fixed_note)
        return
    if not args.adapter or not args.fixture or args.fixed_note or not os.environ.get("CARGO_TARGET_DIR"):
        parser.error("run on Windows with a verified CARGO_TARGET_DIR")
    payload = capture_failure(args.fixture)
    evidence = {label: attempt(args.adapter, args.control, args.sid, payload, delay)
                for label, delay in (("immediate", 0), ("delayed", 0.150))}
    print(json.dumps(evidence, indent=2))


if __name__ == "__main__":
    main()
