# SPDX-License-Identifier: Apache-2.0
"""Publish the A73 pilot fixture's edited function before the next Claude action."""

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time
from uuid import UUID


def fixture_edit(event, root):
    if event.get("hook_event_name") != "PostToolUse" or event.get("tool_name") != "Edit":
        raise ValueError("Expected a successful Claude Edit hook")
    session = UUID(event["session_id"])
    working = Path(event["cwd"]).resolve(strict=True)
    if working != root:
        raise ValueError("Edit did not run in the approved fixture")
    filename = root / "src" / "calculator.rs"
    for reported in (event["tool_input"]["file_path"], event["tool_response"]["filePath"]):
        if (working / reported).resolve(strict=True) != filename:
            raise ValueError("Edit did not target the approved fixture function")
    return session, filename


def index_fixture(adapter, root, binding):
    if not re.fullmatch(r"[0-9a-f]{64}", binding):
        raise ValueError("Expected the approved registry binding")
    deadline = time.monotonic() + 25
    environment = {
        key: value
        for key, value in os.environ.items()
        if key.upper() not in {"CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"}
    }

    def call(*command):
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError("The fixture index did not settle")
        process = subprocess.run(
            [adapter, "--service-project", binding, *command, "--output", "json"],
            cwd=root, env=environment, capture_output=True, check=True,
            timeout=remaining, creationflags=subprocess.CREATE_NO_WINDOW,
        )
        response = json.loads(process.stdout)
        if response["job"]["project"] != binding:
            raise ValueError("Native index job named a different registry binding")
        return response["job"]

    job = call("index")
    while job["state"] not in {"succeeded", "failed", "cancelled"}:
        time.sleep(min(0.1, max(0.0, deadline - time.monotonic())))
        job = call("jobs", "get", job["id"])
    if job["state"] != "succeeded":
        raise RuntimeError(f"Fixture index job ended {job['state']}")
    return job["id"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ("adapter", "fixture", "receipts"):
        parser.add_argument(f"--{flag}", type=Path, required=True)
    parser.add_argument("--binding", required=True)
    args = parser.parse_args()
    root = args.fixture.resolve(strict=True)
    receipt_dir = args.receipts.resolve(strict=True)
    event = json.load(sys.stdin)
    session, filename = fixture_edit(event, root)
    revision = sha256(filename.read_bytes()).hexdigest()
    job_id = index_fixture(args.adapter.resolve(strict=True), root, args.binding)
    if sha256(filename.read_bytes()).hexdigest() != revision:
        raise ValueError("Fixture source changed during publication")
    receipt = {
        "session": str(session), "tool_use_id": event["tool_use_id"], "job_id": job_id,
        "binding": args.binding, "source_sha256": revision,
    }
    with (receipt_dir / f"{session}.a73-index.json").open("x", encoding="utf-8") as output:
        json.dump(receipt, output, indent=2)
        output.write("\n")


if __name__ == "__main__":
    main()
