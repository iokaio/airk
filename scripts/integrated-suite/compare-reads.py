# SPDX-License-Identifier: Apache-2.0
"""Compare retained CLI and I3 bodies and sample the installed MCP transport."""

import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from http_fixture import (  # noqa: E402
    McpClient,
    parity_envelope,
    parity_value,
    read_endpoint,
    scope_value,
    validate_native_identity,
)


def load(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))


def body(reply):
    return reply.get("structuredContent", reply)


def check_text(argv):
    text, machine = (load(path) for path in argv)
    if parity_value(body(text)) != parity_value(body(machine)):
        raise ValueError("Text and JSON native bodies differ after documented timing normalization.")
    print("Complete native bodies match.")


def check_parity(argv):
    control, health, cli, admin = argv
    saved = load(admin)
    endpoint = read_endpoint(control)
    validate_native_identity(endpoint, load(health)["observation"])
    scope = scope_value(index_ids=[saved["index_id"]])
    client = McpClient(endpoint, control, timeout=25, scope=scope)
    try:
        initialize = {
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {
                "protocolVersion": "2025-11-25", "capabilities": {},
                "clientInfo": {"name": "airk-installed-suite", "version": "1"},
            },
        }
        client.send(initialize)
        client.receive(1)
        client.send({"jsonrpc": "2.0", "method": "notifications/initialized"})
        request = {
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": saved["tool"], "arguments": saved["arguments"]},
        }
        client.send(request)
        received = client.receive(2)
    finally:
        client.close()
    cli_envelope = load(cli)
    i3_envelope = saved["i3"]["body"]["result"]["result"]
    mcp_envelope = received["result"]
    print(json.dumps({
        "request": client.with_scope(request), "reply": received,
        "normalizer": "scripts/http_fixture.py:parity_envelope",
    }), flush=True)
    for reply in (cli_envelope, i3_envelope, mcp_envelope):
        if reply.get("isError") or not reply.get("content"):
            raise ValueError("At least one of the three routes omitted a successful result.")
    cli_value = parity_envelope(cli_envelope)
    differences = [
        label for label, reply in [("I3", i3_envelope), ("MCP", mcp_envelope)]
        if parity_envelope(reply) != cli_value
    ]
    if differences:
        raise ValueError("Complete result differs from CLI for " + ", ".join(differences))


if __name__ == "__main__":
    mode, *paths = sys.argv[1:]
    if mode == "text" and len(paths) == 2:
        check_text(paths)
    elif mode == "parity" and len(paths) == 4:
        check_parity(paths)
    else:
        raise SystemExit("Expected text TEXT JSON or parity CONTROL HEALTH CLI ADMIN.")
