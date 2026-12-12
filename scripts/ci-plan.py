# SPDX-License-Identifier: Apache-2.0
"""Select cheap PR checks and verify their exact GitHub job conclusions."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys


def docs_only(paths):
    # A rename supplies both paths. Unknown inputs, including empty diffs,
    # receive the code checks. The extension README ships in a VSIX.
    return bool(paths) and all(
        path in {"README.md", "CONTRIBUTING.md", "AGENTS.md"}
        or path.endswith(".md") and path.startswith(("docs/roadmap/", "docs/development/"))
        for path in paths
    )


def code_required(event, payload):
    if event != "pull_request":
        return True
    pull = payload["pull_request"]
    base, head = pull["base"]["sha"], pull["head"]["sha"]
    if not all(re.fullmatch(r"[0-9a-f]{40}", sha) for sha in (base, head)):
        raise ValueError("Invalid PR comparison")
    changed = subprocess.check_output(["git", "diff", "--no-renames", "--name-only", "-z", f"{base}...{head}", "--"])
    return not docs_only([path.decode("utf-8") for path in changed.split(b"\0") if path])


def require_results(needs):
    code = needs["quick"]["outputs"].get("code")
    if code not in ("true", "false"):
        raise ValueError("Missing CI selection")
    selected = "success" if code == "true" else "skipped"
    expected = {"quick": "success", "contracts": selected, "extension": selected, "cli": selected, "fixtures": selected}
    actual = {name: job["result"] for name, job in needs.items()}
    if actual != expected:
        raise ValueError(f"Required checks differ: expected {expected}, received {actual}")


if __name__ == "__main__":
    if sys.argv[1:] == ["gate"]:
        require_results(json.loads(os.environ["AIRK_NEEDS"]))
    elif sys.argv[1:] == ["plan"]:
        selected = code_required(os.environ["GITHUB_EVENT_NAME"], json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_bytes()))
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            print(f"code={str(selected).lower()}", file=output)
    else:
        raise SystemExit("Expected plan or gate")
