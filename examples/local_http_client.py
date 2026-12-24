# SPDX-License-Identifier: Apache-2.0
"""Read AIRK's local JSON API using the endpoint record the native service publishes.

The endpoint is plain HTTP on 127.0.0.1. Use --scope with the index or group
selected for agent reads. Omit --tool to get the six-tool catalog.
"""
import argparse
import http.client
import json
import os
from pathlib import Path
import re
import stat

MAX_REPLY = 1024 * 1024


def private_bytes(filename, maximum):
    """Reject redirects/changes; the native service must have created private ACLs."""
    path = Path(filename)
    if not path.is_absolute() or path.resolve(strict=True) != path:
        raise ValueError("Expected an absolute native-owned file without redirects")
    before = path.lstat()
    if (not stat.S_ISREG(before.st_mode) or before.st_nlink != 1
            or before.st_size > maximum):
        raise ValueError("Invalid private file")
    if os.name != "nt" and (before.st_uid != os.geteuid() or before.st_mode & 0o077):
        raise ValueError("File is not private to this user")
    with path.open("rb") as source:
        opened = os.fstat(source.fileno())
        data = source.read(maximum + 1)
        after = os.fstat(source.fileno())
    identity = lambda value: (value.st_dev, value.st_ino, value.st_size, value.st_mtime_ns)
    if identity(before) != identity(opened) or identity(opened) != identity(after) or len(data) != before.st_size:
        raise ValueError("Private file changed while reading")
    return data


def query(control_dir, tool=None, arguments=None, *, scope=None):
    if not os.path.isabs(control_dir):
        raise ValueError("Expected the absolute service control directory")
    native = Path(control_dir) / "http-1"
    endpoint = json.loads(private_bytes(str(native / "endpoint.json"), 64 * 1024))
    if endpoint.get("schema") != 1 or endpoint.get("state") != "ready":
        raise ValueError("The native endpoint is not ready; start the AIRK service")
    match = re.fullmatch(r"http://127\.0\.0\.1:([1-9][0-9]{0,4})/mcp", endpoint.get("url", ""))
    if not match or not 1 <= int(match[1]) <= 65535:
        raise ValueError("Invalid loopback endpoint")
    route, method, body = "/api/v1/tools", "GET", None
    headers = {}
    if tool is not None:
        if not re.fullmatch(r"[A-Za-z0-9_]{1,64}", tool) or not isinstance(arguments, dict):
            raise ValueError("Use an advertised tool name and JSON argument object")
        route, method = route + "/" + tool, "POST"
        body = json.dumps(arguments).encode("utf-8")
        if len(body) > 65536:
            raise ValueError("Request exceeds the transport budget")
        headers["Content-Type"] = "application/json"
        if scope is not None:
            headers["X-AIRK-Scope"] = scope.encode("utf-8")
    # Plain HTTP to the literal loopback address: no proxy, no redirects followed.
    client = http.client.HTTPConnection("127.0.0.1", int(match[1]), timeout=125)
    try:
        client.request(method, route, body=body, headers=headers)
        response = client.getresponse()
        data = response.read(MAX_REPLY + 1)
        if len(data) > MAX_REPLY:
            raise ValueError("Response exceeds the transport budget")
        return response.status, json.loads(data)
    finally:
        client.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--control-dir", required=True,
                        help="Absolute AIRK service control directory (holds http-1/endpoint.json)")
    parser.add_argument("--tool", help="Omit to list supported tools and complete schemas")
    parser.add_argument("--arguments", default="{}", help="JSON argument object")
    parser.add_argument("--scope", help="Index or group name or ID")
    args = parser.parse_args()
    if args.scope is not None and args.tool is None:
        parser.error("--scope needs --tool")
    status, result = query(args.control_dir, args.tool, json.loads(args.arguments), scope=args.scope)
    print(json.dumps(result, indent=2))
    return 0 if status == 200 and not result.get("isError", False) else 1


if __name__ == "__main__":
    raise SystemExit(main())
