# SPDX-License-Identifier: Apache-2.0
"""Framed bridge driver for the retained service-console process observation."""
import importlib.util
import json
from pathlib import Path
import queue
import subprocess
import threading
import time


spec = importlib.util.spec_from_file_location("service_clients", Path(__file__).with_name("check-service-clients.py"))
clients = importlib.util.module_from_spec(spec)
spec.loader.exec_module(clients)


class Bridge:
    def __init__(self, binary, runtime, binding, environment, collection):
        self.binding, self.collection = binding, collection
        self.process = subprocess.Popen(
            [str(binary), "bridge", "--runtime-dir", str(runtime), "--project", binding],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            env=environment, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        self.responses = queue.Queue(maxsize=4)
        self.sequence = 0

        def read():
            while True:
                line = self.process.stdout.readline(128 * 1024 + 1)
                if not line or len(line) > 128 * 1024:
                    return
                try:
                    self.responses.put_nowait(json.loads(line))
                except (ValueError, queue.Full):
                    return

        self.reader = threading.Thread(target=read, daemon=True)
        self.reader.start()
        self.call("initialize", {"protocolVersion": "2025-11-25", "capabilities": {},
                                "clientInfo": {"name": "airk-console-original-fixture", "version": "1"}})
        self.send({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def send(self, value):
        self.process.stdin.write((json.dumps(value) + "\n").encode("utf-8"))
        self.process.stdin.flush()

    def call(self, method, params, deadline=None):
        deadline = min(deadline if deadline is not None else float("inf"), time.monotonic() + 120)
        clients.remaining(deadline, 120)
        self.sequence += 1
        self.send({"jsonrpc": "2.0", "id": self.sequence, "method": method, "params": params})
        response = self.responses.get(timeout=clients.remaining(deadline, 120))
        if response.get("id") != self.sequence or "error" in response:
            raise RuntimeError("MCP bridge returned an invalid response")
        return response["result"]

    def read(self, name, arguments, deadline=None):
        deadline = min(deadline if deadline is not None else float("inf"), time.monotonic() + 120)
        params = {"name": name, "arguments": arguments}
        result, _ = clients.read_envelope(lambda until: self.call("tools/call", params, until), deadline)
        return clients.tool_value(result)

    def search(self, mode, query="copper beacon"):
        result = self.read("airk_search", {"query": query, "mode": mode, "max_bytes": 4096})
        if "memo.md" not in json.dumps(result):
            raise RuntimeError(f"{mode} retrieval lost the original collection citation")

    def published_status(self, deadline=None):
        deadline = min(deadline if deadline is not None else float("inf"), time.monotonic() + 120)
        return clients.observe_publication(lambda until: self.read("airk_diagnostics", {"response_mode": "full"}, until),
                                           self.collection, self.binding, deadline)

    def close(self):
        self.process.stdin.close()
        try:
            self.process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait(timeout=10)
        self.reader.join(timeout=5)
        self.process.stdout.close()
