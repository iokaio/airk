# SPDX-License-Identifier: Apache-2.0
"""Exercise streamable HTTP MCP client loss and clean session closure on an owned fixture."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import threading
import uuid


catalog_spec = importlib.util.spec_from_file_location("lifetime_service_clients", Path(__file__).with_name("check-service-clients.py"))
catalog_clients = importlib.util.module_from_spec(catalog_spec)
catalog_spec.loader.exec_module(catalog_clients)


def lines(stream):
    replies = queue.Queue()
    def read():
        for line in stream:
            replies.put(line)
        replies.put(None)
    threading.Thread(target=read, daemon=True).start()
    return replies


class NativeConsole:
    """One actual native administrative peer for context-bound grant review."""
    def __init__(self, launcher, control):
        self.child = subprocess.Popen([str(launcher), "service", "console", "--runtime-dir", str(control)],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=sys.stderr,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        self.replies = queue.Queue(maxsize=2)
        def exact(length):
            chunks = bytearray()
            while len(chunks) < length:
                part = self.child.stdout.read(length - len(chunks))
                if not part:
                    raise EOFError("Native console closed before its complete response")
                chunks.extend(part)
            return chunks
        def read():
            try:
                while True:
                    length = int.from_bytes(exact(4), "big")
                    if not 0 < length <= 65536:
                        raise RuntimeError("Native console response exceeds its frame bound")
                    self.replies.put(json.loads(exact(length)))
            except Exception as error:
                self.replies.put(error)
        threading.Thread(target=read, daemon=True).start()

    def request(self, method):
        identifier = uuid.uuid4().hex
        body = json.dumps({"id": identifier, "method": method}).encode()
        if not 0 < len(body) <= 65536:
            raise RuntimeError("Native console request exceeds its frame bound")
        self.child.stdin.write(len(body).to_bytes(4, "big") + body)
        self.child.stdin.flush()
        reply = self.replies.get(timeout=60)
        if isinstance(reply, Exception):
            raise reply
        if reply.get("id") != identifier:
            raise RuntimeError("Crossed native console reply")
        response = reply["response"]
        if catalog_clients.is_metadata_refusal(response):
            raise RuntimeError(f"Native console refused fixture request: {response}")
        return response

    def close(self):
        self.child.stdin.close()
        try:
            self.child.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.child.kill()  # Only this owned metadata adapter.
            self.child.wait(timeout=10)
            raise RuntimeError("Owned native console did not drain after EOF") from None
        if self.child.returncode:
            raise RuntimeError(f"Owned native console exited {self.child.returncode}")


def receive(replies):
    line = replies.get(timeout=45)
    if line is None:
        raise RuntimeError("Fixture connection closed before its reply")
    return json.loads(line)


def owner(control, scope):
    transport = catalog_clients.http_transport()
    endpoint = transport.read_endpoint(control)
    client = transport.McpClient(endpoint, control, configured=scope)
    identifier = 2
    try:
        client.send({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-11-25", "capabilities": {},
            "clientInfo": {"name": "lifetime-fixture", "version": "1"}}})
        assert client.receive(1)["result"]["serverInfo"]["name"] == "airk"
        client.send({"jsonrpc": "2.0", "method": "notifications/initialized"})
        for request in sys.stdin:
            if request.strip() == "close":
                break
            client.send({"jsonrpc": "2.0", "id": identifier, "method": "tools/list", "params": {}})
            tools = client.receive(identifier)["result"]["tools"]
            names = [tool["name"] for tool in tools]
            if len(names) != len(catalog_clients.AGENT_TOOLS) or set(names) != catalog_clients.AGENT_TOOLS:
                raise RuntimeError("Live MCP connection changed its advertised catalog")
            identifier += 1
            client.send({"jsonrpc": "2.0", "id": identifier, "method": "tools/call",
                         "params": {"name": "airk_help", "arguments": {"topic": "tools"}}})
            help_reply = transport.agent_reply(client.receive(identifier)["result"])
            assert help_reply["topic"] == "tools", help_reply
            identifier += 1
            print(json.dumps({"pid": os.getpid(), "tools": len(names)}), flush=True)
    finally:
        client.close()
    print(json.dumps({"closed": 0}), flush=True)


def check(launcher, root, control):
    console = NativeConsole(launcher, control)
    try:
        return check_connected(root, control, console.request)
    finally:
        console.close()


def check_connected(root, control, rpc):
    root.mkdir(exist_ok=True)
    (root / "source").mkdir(exist_ok=True)
    (root / "data").mkdir(exist_ok=True)
    cached = root / "lifetime-scope.json"
    if cached.is_file():
        if cached.stat().st_size > 4096:
            raise RuntimeError("Retained fixture selector exceeds its bound")
        selected = json.loads(cached.read_text(encoding="utf-8"))
        detail = rpc({"catalog_detail": {"entity": {"kind": "index", "id": selected["index_id"]}, "expected_catalog_revision": None}})["detail"]
        index = detail["item"]["value"]
        backing = index["backing"]
        if (detail["namespace"] != selected["namespace"] or index["tombstone"] or index["source_import"] != "complete"
            or not Path(backing["root"]).samefile(root / "source") or not Path(backing["data_root"]).samefile(root / "data")
            or backing["collection"] != "lifetime-fixture"):
            raise RuntimeError("Retained fixture selector differs from its actual index")
        return exercise_clients(control, selected["index_id"])
    def key():
        epoch = rpc("request_epoch")
        return {"namespace": epoch["namespace"], "epoch": epoch["epoch"], "nonce": uuid.uuid4().hex}
    context_key = uuid.uuid4().hex + uuid.uuid4().hex
    descriptor = rpc({"catalog_host_context": {"key": context_key, "expected_catalog_revision": None}})["descriptor"]
    selection = {"key": key(), "expected_catalog_revision": descriptor["catalog_revision"],
                 "name": "Lifetime fixture", "primary_root": str(root / "source"),
                 "data_root": str(root / "data"), "collection": "lifetime-fixture",
                 "additional_roots": [], "setup_watch": False}
    review = rpc({"catalog_index_setup_draft": {"selection": selection}})
    setup = rpc({"catalog_index_setup_apply": {"draft": review["draft"]}})
    if setup.get("status") != "catalog_index_setup_applied" or setup["receipt"]["stage"] != "ready":
        raise RuntimeError(f"Reviewed native fixture setup was not completed: {setup}")
    index = setup["receipt"]["index_id"]
    selector = {"schema": 1, "namespace": descriptor["namespace"], "index_id": index}
    with cached.open("x", encoding="utf-8") as stream:
        json.dump(selector, stream)
        stream.write("\n")
    return exercise_clients(control, index)


def exercise_clients(control, index):
    clients = []
    try:
        for _ in range(2):
            child = subprocess.Popen([sys.executable, __file__, "--owner", "--scope", index,
                                      "--control-dir", str(control)],
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=sys.stderr,
                                     text=True, encoding="utf-8", creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
            clients.append((child, lines(child.stdout)))
        def catalog(client):
            child, replies = client
            child.stdin.write("tools\n")
            child.stdin.flush()
            value = receive(replies)
            if value.get("tools") != len(catalog_clients.AGENT_TOOLS):
                raise RuntimeError("Live MCP connection lost its tool catalog")
            assert value["pid"] == child.pid, value
        catalog(clients[0])
        catalog(clients[1])
        clients[0][0].kill()  # This exact fixture client owns only its HTTP session.
        clients[0][0].wait(timeout=10)
        catalog(clients[1])
        clients[1][0].stdin.write("close\n")
        clients[1][0].stdin.flush()
        if receive(clients[1][1]) != {"closed": 0}:
            raise RuntimeError("Normal MCP session deletion did not close cleanly")
        clients[1][0].wait(timeout=10)
        print("MCP abrupt client loss, concurrent session preservation and normal closure passed.", flush=True)
    finally:
        for child, _ in clients:
            if child.poll() is None:
                child.kill()
            child.wait(timeout=10)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--launcher", type=Path)
    parser.add_argument("--root", type=Path)
    parser.add_argument("--control-dir", type=Path, required=True, help="Isolated fixture service control directory")
    parser.add_argument("--owner", action="store_true")
    parser.add_argument("--scope")
    args = parser.parse_args()
    control = args.control_dir.resolve(strict=True)
    if args.owner:
        if not args.scope:
            parser.error("the child HTTP client requires its fixture scope")
        owner(control, args.scope)
    else:
        if args.launcher is None or args.root is None:
            parser.error("--launcher and --root are required for the fixture")
        check(args.launcher.resolve(strict=True), args.root.resolve(strict=True), control)
