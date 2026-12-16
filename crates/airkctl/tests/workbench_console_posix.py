# SPDX-License-Identifier: Apache-2.0
"""Exercise the Linux and macOS foreground console with a local I1 fixture and fake Claude."""
from contextlib import contextmanager
import fcntl
import hashlib
import json
import os
from pathlib import Path
import pty
import re
import select
import shlex
import signal
import socket
import stat
import struct
import subprocess
import sys
import tempfile
import termios
import time

INSTANCE, NAMESPACE, WINDOW = "11" * 16, "22" * 16, "33" * 16
SCOPE, LEASE = "44" * 32, "55" * 32
PROJECT, INDEX = "prj_" + "66" * 16, "idx_" + "77" * 16
GAP = "recording_peer_proof_unavailable"


def fake_vendor():
    def emit(frame):
        print(json.dumps(frame), flush=True)

    init = json.loads(sys.stdin.readline())
    assert init["request"]["subtype"] == "initialize"
    emit({"type": "control_response", "response": {
        "request_id": init["request_id"], "subtype": "success",
        "response": {"current_permission_mode": "acceptEdits",
                     "account": {"apiProvider": "firstParty", "apiKeySource": "ANTHROPIC_API_KEY"}},
    }})
    prompt = json.loads(sys.stdin.readline())["message"]["content"][0]["text"]
    assert prompt in ("complete fixture turn", "stop fixture turn")
    session = f"fake-console-{os.getpid()}"
    if prompt == "stop fixture turn":
        Path("vendor.pid").write_text(str(os.getpid()))
    emit({"type": "stream_event", "session_id": session, "event": {
        "type": "content_block_delta",
        "delta": {"type": "text_delta", "text": "Fake Claude received " + prompt},
    }})
    if prompt == "complete fixture turn":
        emit({"type": "result", "session_id": session, "is_error": False})
    else:
        while sys.stdin.readline():
            pass


def response_for(field):
    method = field if isinstance(field, str) else next(iter(field))
    args = {} if isinstance(field, str) else field[method]
    if method == "catalog_detail":
        assert args["entity"] in ({"kind": "project", "id": PROJECT}, {"kind": "index", "id": INDEX})
        project = dict(id=PROJECT, name="Console native fixture", definition_revision=1,
                       scope_revision=1, defaults_revision=1, default_indexes=[INDEX])
        caps = dict(maximum_registry_schema=1, authority_contract=1, policy_contract=1,
                    production_activation_enabled=False)
        item = dict(kind="project", value=project) if args["entity"]["kind"] == "project" else None
        response = dict(status=method, capabilities=caps, detail=dict(
            namespace=NAMESPACE, revision=1, item=item))
    elif method == "health":
        response = dict(status=method, observation=dict(
            catalog_clock=dict(namespace=NAMESPACE, revision=1),
            logs=dict(available=False, dropped_records=0, write_failures=0),
            version=VERSION, protocol=1, instance=INSTANCE, process_id=os.getpid(),
            executable_sha256="00" * 32, user=str(os.geteuid()), uptime_ms=1,
            policy=dict(service=INSTANCE, accepting=True, projects=1, draining_projects=0,
                        pending_connections=0, allocated=dict(concurrent_queries=0, response_bytes=0),
                        active_queries=0, reserved_response_bytes=0)))
    elif method == "window_open":
        response = dict(status="window_opened", window_id=WINDOW, lease=LEASE,
                        ttl_ms=30000, service_instance=INSTANCE)
    elif method == "window_scope_grant":
        assert args["selection"]["project_ids"] == [PROJECT]
        assert args["selection"]["index_ids"] == [INDEX]
        response = dict(status="window_scope_granted", scope_identity=SCOPE,
                        catalog_revision=1, expires_at_ms=30000)
    elif method == "tools_call":
        assert args["tool"] == "airk_status"
        assert args["arguments"]["project_ids"] == [PROJECT]
        assert args["arguments"]["index_ids"] == [INDEX]
        scope = dict(owner="window", scope_identity=SCOPE, catalog_revision=1)
        selection = dict(project_ids=[PROJECT], index_ids=[INDEX], selection=scope,
                         member_availability="report", identity="88" * 32)
        member = dict(index_id=INDEX, state="published", publication=dict(
            collection="fixture", incarnation="aa" * 16, generation=1, revision="bb" * 32,
            token="airk-r1:" + "aa" * 16 + ":1:" + "bb" * 32))
        vector = dict(authority=selection["identity"], observed_from_unix_ms=1,
                      observed_to_unix_ms=2, members=[member])
        body = dict(selection=selection, publication_vector=vector)
        response = dict(status="tool_result", result=dict(structuredContent=body))
    elif method == "window_renew":
        response = dict(status="window_renewed", ttl_ms=30000)
    elif method == "window_close":
        response = dict(status="window_closed")
    else:
        raise AssertionError(f"Unexpected I1 fixture request: {method}")
    return method, response


def start_console(binary, root, master, slave, read_json, write_json):
    child = os.fork()
    if child:
        os.close(write_json)
        return child
    os.close(read_json)
    os.close(master)
    os.setsid()
    fcntl.ioctl(slave, termios.TIOCSCTTY, 0)
    os.tcsetpgrp(slave, os.getpgrp())
    os.dup2(slave, 0)
    os.dup2(slave, 2)
    os.dup2(write_json, 1)
    os.close(slave)
    os.close(write_json)
    os.chdir(root)
    env = dict(TERM="xterm-256color", HOME=str(root), PATH=f"{root}:/usr/bin:/bin",
               XDG_RUNTIME_DIR=os.environ["XDG_RUNTIME_DIR"])
    argv = [binary, "--service-runtime-dir", str(root), "workbench", "--console", "--output", "json",
            "--project", PROJECT, "--index", INDEX, "--adapter", "claude"]
    os.execve(binary, argv, env)


@contextmanager
def watch_process_exit(pid):
    if sys.platform == "darwin":
        watcher = select.kqueue()
        try:
            event = select.kevent(
                pid, filter=select.KQ_FILTER_PROC,
                flags=select.KQ_EV_ADD | select.KQ_EV_ONESHOT,
                fflags=select.KQ_NOTE_EXIT,
            )
            watcher.control([event], 0, 0)
            yield watcher.fileno()
        finally:
            watcher.close()
        return

    pidfd = os.pidfd_open(pid)
    try:
        yield pidfd
    finally:
        os.close(pidfd)

def exercise(binary, root, listener, expect_gap, owner_only):
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("4H", 28, 110, 0, 0))
    saved = termios.tcgetattr(slave)
    read_json, write_json = os.pipe()
    child = start_console(binary, root, master, slave, read_json, write_json)
    screen, partial = bytearray(), bytearray()
    events, methods = [], []
    process_status = None
    json_open = True

    def until(predicate):
        nonlocal process_status, json_open
        deadline = time.monotonic() + 12
        while not (result := predicate()):
            remaining = deadline - time.monotonic()
            assert remaining > 0 and process_status is None, (
                methods, events[-6:], bytes(screen)[-3000:])
            channels = [listener, master] + ([read_json] if json_open else [])
            ready = select.select(channels, [], [], min(remaining, 0.25))[0]
            if master in ready:
                screen.extend(os.read(master, 65536))
            if read_json in ready:
                data = os.read(read_json, 65536)
                json_open = bool(data)
                partial.extend(data)
                while b"\n" in partial:
                    line, _, tail = partial.partition(b"\n")
                    events.append(json.loads(line))
                    partial[:] = tail
            if listener in ready:
                with listener.accept()[0] as connection, connection.makefile("rb") as stream:
                    connection.settimeout(3)
                    size, = struct.unpack(">I", stream.read(4))
                    assert 0 < size <= 65536
                    request = json.loads(stream.read(size))
                    assert request["protocol"] == 1
                    method, response = response_for(request["method"])
                    methods.append(method)
                    body = json.dumps(response).encode()
                    connection.sendall(struct.pack(">I", len(body)) + body)
            pid, status = os.waitpid(child, os.WNOHANG)
            if pid:
                process_status = os.waitstatus_to_exitcode(status)
        return result

    def confirm(screen_start):
        os.write(master, b"\x1b[17~")
        challenge = until(lambda: re.search(rb"Type SEND ([0-9a-f]{8})", screen[screen_start:]))
        os.write(master, b"SEND " + challenge[1] + b"\x1bOQ")

    def send(prompt):
        event_start, screen_start = len(events), len(screen)
        os.write(master, prompt.encode() + b"\r")
        prepared = until(lambda: next((e for e in events[event_start:]
                                        if e.get("status") == "turn_prepared"), None))
        assert Path(prepared["binding"]["executable"]) == root / "claude"
        confirm(screen_start)
        if expect_gap:
            until(lambda: dict(status="recording_gap", code=GAP) in events[event_start:])
        return event_start

    def settled_after(offset, terminal_kind):
        return any(event.get("turn", {}).get("terminal_kind") == terminal_kind
                   and event["turn"]["stop_status"] == "stopped" for event in events[offset:])

    try:
        until(lambda: b"Console native fixture" in screen and b"F1" in screen)
        assert not termios.tcgetattr(slave)[3] & (termios.ECHO | termios.ICANON | termios.ISIG)
        if owner_only:
            # Chat::connected renders this panel only after Owner::open has
            # received and verified Hello from the production child process.
            until(lambda: b"Project and client" in screen or b"reconnecting" in screen)
            assert b"Project and client" in screen, ("no owner greeting", methods)
            os.write(master, b"\x11")
            until(lambda: process_status is not None)
            assert process_status == 0 and methods[-1] == "window_close"
            return
        first = send("complete fixture turn")
        until(lambda: settled_after(first, "completed"))
        second = send("stop fixture turn")
        until(lambda: b"Fake Claude received stop fixture turn" in screen)
        active_pid = int((root / "vendor.pid").read_text())
        with watch_process_exit(active_pid) as exit_fd:
            assert not select.select([exit_fd], [], [], 0)[0]
            os.write(master, b"\x03")
            until(lambda: settled_after(second, "cancelled"))
            assert select.select([exit_fd], [], [], 0)[0]
        if expect_gap:
            event_start, screen_start = len(events), len(screen)
            os.write(master, b"/subagents on\x1bOQ")
            until(lambda: any(event.get("status") == "turn_prepared"
                              for event in events[event_start:]))
            confirm(screen_start)
            until(lambda: any(event.get("code") == "workbench_children_peer_proof_unavailable"
                              for event in events[event_start:]))
            assert int((root / "vendor.pid").read_text()) == active_pid
        os.write(master, b"\x1b[21~")
        until(lambda: process_status is not None)
        while select.select([master], [], [], 0)[0]:
            data = os.read(master, 65536)
            if not data:
                break
            screen.extend(data)
        # Darwin invalidates the slave ioctl after the controlling session exits.
        mode_fd = master if sys.platform == "darwin" else slave
        assert process_status == 0 and termios.tcgetattr(mode_fd) == saved
        assert b"\x1b[?1049h" in screen and b"\x1b[?1049l" in screen
        assert methods[-1] == "window_close"
        print(f"Completed fake turn; Ctrl+C cancelled and drained vendor PID {active_pid}.")
        if expect_gap:
            print("Both Sends proceeded with a typed recording_peer_proof_unavailable gap.")
            print("A separate Send requesting children returned typed peer-proof unavailability.")
        print("F10 restored the original terminal modes and closed the scoped window.")
    finally:
        if process_status is None:
            os.kill(child, signal.SIGKILL)
            os.waitpid(child, 0)
        for fd in (read_json, master, slave):
            os.close(fd)


def main(binary, expect_gap, owner_only):
    uid = os.geteuid()
    xdg = Path(os.environ["XDG_RUNTIME_DIR"])
    assert uid and xdg.stat().st_uid == uid and stat.S_IMODE(xdg.stat().st_mode) == 0o700
    with tempfile.TemporaryDirectory(prefix="airk-console-", dir=xdg) as directory:
        root = Path(directory).resolve()
        vendor = root / "claude"
        fixture = shlex.quote(str(Path(__file__).resolve()))
        vendor.write_text(f"#!/bin/sh\nexec /usr/bin/python3 -B {fixture} --fake-vendor\n")
        vendor.chmod(0o700)
        digest = hashlib.sha256(str(uid).encode() + b"\0" + os.fsencode(root)).hexdigest()
        endpoint = xdg / ("ak-" + digest[:16])
        endpoint.mkdir(mode=0o700)
        control, identity = endpoint / "control.sock", endpoint / "identity"
        try:
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as listener:
                listener.bind(str(control))
                control.chmod(0o600)
                identity.write_text(digest)
                identity.chmod(0o600)
                listener.listen()
                exercise(str(Path(binary).resolve()), root, listener, expect_gap, owner_only)
        finally:
            control.unlink(missing_ok=True)
            identity.unlink(missing_ok=True)
            endpoint.rmdir()


if __name__ == "__main__":
    if sys.argv[1:] == ["--fake-vendor"]:
        fake_vendor()
    else:
        assert sys.argv[2:] in ([], ["--expect-gap"], ["--owner-only"])
        VERSION = subprocess.check_output([sys.argv[1], "--version"], text=True).strip().split()[1]
        main(sys.argv[1], sys.argv[2:] == ["--expect-gap"], sys.argv[2:] == ["--owner-only"])
