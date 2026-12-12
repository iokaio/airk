# SPDX-License-Identifier: Apache-2.0
"""Forward the native MCP catalog and results for one private study checkout."""
from __future__ import annotations

import json
import re
import subprocess
import sys
from contextlib import closing
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import _paths  # noqa: E402,F401
import common
import mcp_wrapper
import product_skill_http
import tool_names

SCOPE_FIELDS = {"index_ids", "index_set_ids", "workspace", "configured_scope"}


class Client(product_skill_http.http_fixture.McpClient):
    def __init__(self, control: Path, index: str):
        self.index = index
        super().__init__(product_skill_http.http_fixture.read_endpoint(control), control)

    connection_headers = product_skill_http.ScopedClient.connection_headers
    exchange = product_skill_http.ScopedClient.exchange


def verify_sources(airkctl: Path, control: Path, index: str, work: Path) -> None:
    common.require(re.fullmatch(r"idx_[a-zA-Z0-9_-]+", index), "expected a single index ID")
    result = subprocess.check_output([str(airkctl), "--service-runtime-dir", str(control), "--output", "json",
                                      "library", "list", "--kind", "sources", "--index", index, "--all"],
                                     stderr=subprocess.PIPE, timeout=30)
    document = json.loads(result)
    common.require(isinstance(document, dict) and document.get("status") == "catalog_list",
                   "expected the native all-pages catalog document")
    pages = document.get("pages")
    common.require(isinstance(pages, list) and pages
                   and all(isinstance(page, dict) and page.get("status") == "catalog_page" for page in pages),
                   "expected complete native catalog pages")
    sources = [row["value"] for page in pages for row in page["page"]["items"] if row["value"]["enabled"]]
    common.require(len(sources) == 1 and sources[0]["index_id"] == index
                   and Path(sources[0]["canonical_path"]).samefile(work),
                   "native index must contain only the private session work folder")


def read_surface(client: Client) -> dict:
    init = client.exchange({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "bearing-check", "version": "1"}}})
    client.exchange({"jsonrpc": "2.0", "method": "notifications/initialized"})
    listing = client.exchange({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})["result"]
    tools = listing["tools"]
    common.require(not listing.get("nextCursor") and {t["name"] for t in tools} == set(tool_names.mcp_tools())
                   and all(not SCOPE_FIELDS.intersection(t["inputSchema"].get("properties", {})) for t in tools),
                   "native MCP catalog does not match the configured-scope agent surface")
    return {"instructions": init["result"]["instructions"], "tools": tools}


def serve(control: Path, index: str, surface: dict) -> None:
    with closing(Client(control, index)) as client:
        bridge = product_skill_http.Bridge(client, None, surface)
        mcp_wrapper.serve(bridge, sys.stdin.buffer, sys.stdout.buffer)


if __name__ == "__main__":
    control, index, surface = sys.argv[1:]
    serve(Path(control), index, common.read_json(Path(surface)))
