# SPDX-License-Identifier: Apache-2.0
"""Exercise the Linux and macOS foreground console with a local I1 fixture and fake Claude."""
import argparse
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
PEER_REFUSAL = "recording_peer_proof_unavailable"


def fake_vendor():
    def emit(frame):
        print(json.dumps(frame), flush=True)

    Path("vendor-started").touch()
    assert sys.argv[sys.argv.index("--permission-mode") + 1] == "plan"
    init = json.loads(sys.stdin.readline())
    assert init["request"]["subtype"] == "initialize"
    emit({"type": "control_response", "response": {
        "request_id": init["request_id"], "subtype": "success",
        "response": {"current_permission_mode": "plan",
                     "account": {"apiProvider": "firstParty", "apiKeySource": "ANTHROPIC_API_KEY"}},
    }})
    request = json.loads(sys.stdin.readline())
    prompt = request["message"]["content"][0]["text"]
    assert prompt in ("complete fixture turn", "stop fixture turn")
    session = f"fake-console-{os.getpid()}"
    # Verify the private SDK transport by listing its scoped tools before reporting it connected.
    emit(dict(type="control_request", request_id="fixture-list",
              request=dict(subtype="mcp_message", server_name="airk-workbench",
                           message=dict(jsonrpc="2.0", id=1, method="tools/list"))))
    reply = json.loads(sys.stdin.readline())["response"]
    assert reply["request_id"] == "fixture-list" and reply["subtype"] == "success"
    assert reply["response"]["mcp_response"]["result"]["tools"]
    emit(dict(type="system", subtype="init", session_id=session, permissionMode="plan",
              mcp_servers=[dict(name="airk-workbench", status="connected")]))
    emit(dict(type="user", isReplay=True, uuid=request["uuid"], session_id=session))
    if prompt == "stop fixture turn":
        Path("vendor.pid").write_text(str(os.getpid()))
    emit({"type": "stream_event", "session_id": session, "event": {
        "type": "content_block_delta",
        "delta": {"type": "text_delta", "text": "Fake Claude received " + prompt},
    }})
    if prompt == "complete fixture turn":
        emit({"type": "result", "session_id": session, "is_error": False})
    else:
        interrupt = json.loads(sys.stdin.readline())
        assert interrupt["request"]["subtype"] == "interrupt"
        emit(dict(type="control_response",
                  response=dict(request_id=interrupt["request_id"], subtype="success")))
        sys.stdin.read()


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
    elif method == "http_endpoint":
        response = dict(status=method, endpoint=None)
    elif method == "window_open":
        response = dict(status="window_opened", window_id=WINDOW, lease=LEASE,
                        ttl_ms=30000, service_instance=INSTANCE)
    elif method == "window_scope_grant":
        assert args["selection"]["project_ids"] == [PROJECT]
        assert args["selection"]["index_ids"] == [INDEX]
        response = dict(status="window_scope_granted", scope_identity=SCOPE,
                        catalog_revision=1, expires_at_ms=30000)
    elif method == "tools_call":
        scope = dict(owner="window", scope_identity=SCOPE, catalog_revision=1)
        selection = dict(project_ids=[PROJECT], index_ids=[INDEX], selection=scope,
                         member_availability="report", identity="88" * 32)
        if args["tool"] == "airk_query_scope":
            assert args["arguments"] == dict(view="indexes", project_id=PROJECT,
                                             limit=32, include_watch=True)
            body = dict(schema="airk.query-scope/1", view="indexes",
                        selection=selection, scope_identity=selection["identity"], items=[])
            return method, dict(status="tool_result", result=dict(structuredContent=body))
        assert args["tool"] in ("airk_status", "airk_list_files"), args
        assert args["arguments"]["project_ids"] == [PROJECT]
        assert args["arguments"]["index_ids"] == [INDEX]
        if args["tool"] == "airk_list_files":
            assert args["arguments"]["limit_per_index"] == 1
            assert args["arguments"]["member_availability"] == "report"
        member = dict(index_id=INDEX, state="published", publication=dict(
            collection="fixture", incarnation="aa" * 16, generation=1, revision="bb" * 32,
            token="airk-r1:" + "aa" * 16 + ":1:" + "bb" * 32))
        vector = dict(authority=selection["identity"], observed_from_unix_ms=1,
                      observed_to_unix_ms=2, members=[member])
        body = dict(selection=selection, publication_vector=vector, partial=False, error=None)
        response = dict(status="tool_result", result=dict(structuredContent=body))
    elif method == "window_renew":
        response = dict(status="window_renewed", ttl_ms=30000)
    elif method == "window_close":
        response = dict(status="window_closed")
    else:
        raise AssertionError(f"Unexpected I1 fixture request: {method}")
    return method, response


def start_console(binary, root, master, slave, read_json, write_json, project, index):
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
    env = dict(TERM="xterm-256color", HOME=str(root), TMPDIR=str(root),
               PATH=f"{root / 'bin'}:/usr/bin:/bin")
    if "XDG_RUNTIME_DIR" in os.environ:
        env["XDG_RUNTIME_DIR"] = os.environ["XDG_RUNTIME_DIR"]
    # Read only applies to this conversation and does not require a saved edit preference.
    argv = [binary, "workbench", "--console", "--output", "json",
            "--project", project or PROJECT, "--index", index or INDEX,
            "--adapter", "claude", "--edit-mode", "read-only"]
    if project is None:
        argv[1:1] = ["--service-runtime-dir", str(root)]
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

def exercise(binary, root, listener, expect_peer_refusal, owner_only, project=None, index=None):
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("4H", 28, 110, 0, 0))
    saved = termios.tcgetattr(slave)
    read_json, write_json = os.pipe()
    child = start_console(binary, root, master, slave, read_json, write_json, project, index)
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
            channels = [master] + ([listener] if listener is not None else [])
            if json_open:
                channels.append(read_json)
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
        assert Path(prepared["binding"]["executable"]) == root / "bin" / "claude"
        assert prepared["binding"]["effective_edit_mode"] == "read_only"
        confirm(screen_start)
        return event_start

    def settled_after(offset, terminal_kind):
        return any(event.get("turn", {}).get("terminal_kind") == terminal_kind
                   and event["turn"]["stop_status"] == "stopped" for event in events[offset:])

    try:
        until(lambda: b"Project and client" in screen and b"F1" in screen)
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
        if expect_peer_refusal:
            prompt = "keep this fixture draft"
            event_start = len(events)
            os.write(master, prompt.encode() + b"\r")
            reply = until(lambda: next((event for event in events[event_start:]
                                        if event.get("airkctl_error") or
                                        event.get("status") == "turn_prepared"), None))
            assert reply.get("code") == PEER_REFUSAL, reply
            assert "Linux 6.5 or newer" in reply["message"], reply
            assert "draft is kept" in reply["message"], reply
            os.write(master, b"/draft show\x1bOQ")
            until(lambda: any(event.get("prompt") == prompt for event in events[event_start:]))
            assert not (root / "vendor-started").exists()
            os.write(master, b"\x11")
            until(lambda: process_status is not None)
            assert process_status == 0 and methods[-1] == "window_close"
            assert not (root / "vendor-started").exists()
            print("The console refused at preview, kept the draft and launched no vendor.")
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
        if listener is not None:
            assert methods[-1] == "window_close"
        print(f"Completed fake turn; Ctrl+C cancelled and drained vendor PID {active_pid}.")
        print("F10 restored the original terminal modes and exited the console.")
    finally:
        if process_status is None:
            os.kill(child, signal.SIGKILL)
            os.waitpid(child, 0)
        for fd in (read_json, master, slave):
            os.close(fd)


def main(binary, expect_peer_refusal, owner_only, project, index):
    uid = os.geteuid()
    assert uid
    xdg = None
    if project is None:
        xdg = Path(os.environ["XDG_RUNTIME_DIR"]).resolve()
        assert xdg.stat().st_uid == uid and stat.S_IMODE(xdg.stat().st_mode) == 0o700
        assert len(os.fsencode(xdg / ("ak-" + "0" * 16))) <= 40, "use a shorter XDG_RUNTIME_DIR"
    with tempfile.TemporaryDirectory(prefix="airk-console-", dir=xdg) as directory:
        root = Path(directory).resolve()
        # Agent discovery excludes the working directory from PATH searches.
        vendor = root / "bin" / "claude"
        vendor.parent.mkdir(mode=0o700)
        fixture = shlex.quote(str(Path(__file__).resolve()))
        python = shlex.quote(sys.executable)
        vendor.write_text(f'#!/bin/sh\nexec {python} -B {fixture} --fake-vendor "$@"\n')
        vendor.chmod(0o700)
        if xdg is None:
            exercise(binary, root, None, False, False, project, index)
            return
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
                exercise(binary, root, listener, expect_peer_refusal, owner_only)
        finally:
            control.unlink(missing_ok=True)
            identity.unlink(missing_ok=True)
            endpoint.rmdir()


if __name__ == "__main__":
    if sys.argv[1:2] == ["--fake-vendor"]:
        fake_vendor()
    else:
        parser = argparse.ArgumentParser(description=__doc__)
        parser.add_argument("binary", type=Path)
        modes = parser.add_mutually_exclusive_group()
        modes.add_argument("--expect-peer-refusal", action="store_true")
        modes.add_argument("--owner-only", action="store_true")
        parser.add_argument("--project", help="Verified installation's disposable test project ID")
        parser.add_argument("--index", help="Published index ID in the disposable test project")
        options = parser.parse_args()
        simulated = options.expect_peer_refusal or options.owner_only
        if simulated and (options.project or options.index):
            parser.error("the simulated cases supply their own project and index")
        if not simulated and not (options.project and options.index):
            parser.error("full Sends require the verified installed client and a test --project and --index")
        binary = str(options.binary.resolve(strict=True))
        if simulated:
            VERSION = subprocess.check_output([binary, "--version"], text=True).strip().split()[1]
        main(binary, options.expect_peer_refusal, options.owner_only, options.project, options.index)
