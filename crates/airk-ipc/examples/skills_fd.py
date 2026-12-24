# SPDX-License-Identifier: Apache-2.0
"""Measure one real Skills change at a time, with the full shipped catalog."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import resource
import subprocess
import tempfile
import time


CLIENTS = ("codex", "claude", "vscode", "copilot", "grok", "antigravity")
ALTERNATES = (".agents", ".claude", ".codex", ".copilot", ".gemini",
              ".gemini/antigravity-cli", ".grok")
SKILLS = frozenset(("navigate", "map-change", "requirements", "plan", "review",
                   "troubleshoot", "test", "decide", "issue", "pr", "handoff"))


def measure(binary, root, client, shared, action, cap):
    def limit():
        _, hard = resource.getrlimit(resource.RLIMIT_NOFILE)
        resource.setrlimit(resource.RLIMIT_NOFILE, (cap, hard))

    with tempfile.TemporaryFile(mode="w+") as output, tempfile.TemporaryFile(mode="w+") as error:
        with subprocess.Popen([binary, root, client, str(shared).lower(), action],
                              stdout=output, stderr=error, preexec_fn=limit) as process:
            observed = Path("/proc") / str(process.pid) / "fd"
            peak = samples = 0
            while process.poll() is None:
                try:
                    peak = max(peak, len(os.listdir(observed)))
                    samples += 1
                except FileNotFoundError:
                    break
                except PermissionError:
                    # During exec Linux can briefly restrict the child's fd directory.
                    pass
                time.sleep(0.001)
        output.seek(0)
        error.seek(0)
        out, errors = output.read(), error.read()
    assert samples > 0 and peak > 0, (client, shared, action, samples)
    assert process.returncode == 0, (client, shared, action, cap, peak, errors)
    result = json.loads(out)
    count = {"install": "installed", "update": "updated", "remove": "removed"}[action]
    assert result["complete"] and not result["left_behind"], (client, shared, action, result)
    assert result["counts"][count] == len(SKILLS), (client, shared, action, result)
    assert {row["skill"]["name"].removeprefix("airk-") for row in result["results"]} == SKILLS
    print(client, "shared" if shared else "own", action, "cap", cap,
          "peak", peak, "samples", samples, flush=True)
    return Path(result["destination"]["path"])


def previous_release(root, folder):
    """Replace one tracked file in each synthetic copy and describe those old bytes."""
    copies = sorted((root / "state" / "personal-skills").glob("*/*.json"))
    skill_receipts = [copy for copy in copies if copy.stem.startswith("airk-")]
    assert len(skill_receipts) == len(SKILLS), copies
    assert folder.resolve().is_relative_to((root / "home").resolve())
    for receipt in skill_receipts:
        data = json.loads(receipt.read_text(encoding="utf-8"))
        copy = data["installed"]
        tracked = copy["files"][0]
        path = folder / data["name"] / tracked["path"]
        assert path.resolve().is_relative_to(folder)
        old_bytes = path.read_bytes() + b"\nAn earlier synthetic release.\n"
        path.write_bytes(old_bytes)
        tracked["bytes"] = len(old_bytes)
        tracked["sha256"] = hashlib.sha256(old_bytes).hexdigest()
        copy["release"] = "0.0.1"
        receipt.write_text(json.dumps(data), encoding="utf-8")


def run(binary, parent, cap, depth, clients):
    for client in clients:
        for shared in ([False, True] if client not in ("claude", "codex") else [False]):
            with tempfile.TemporaryDirectory(prefix="skills-", dir=parent) as disposable:
                root = Path(disposable).joinpath(*(f"level-{part}" for part in range(depth)))
                for directory in ("home", "state"):
                    (root / directory).mkdir(mode=0o700, parents=True)
                # Real installations can already have all documented alternate directories.
                for alternate in ALTERNATES:
                    (root / "home" / alternate / "skills").mkdir(mode=0o700, parents=True)
                (root / "home" / ".gemini" / "config").mkdir(mode=0o700)
                folder = measure(binary, root, client, shared, "install", cap)
                previous_release(root, folder)
                assert folder == measure(binary, root, client, shared, "update", cap)
                assert folder == measure(binary, root, client, shared, "remove", cap)
                assert not list(folder.iterdir()), folder


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("parent", type=Path)
    parser.add_argument("--cap", type=int, default=256)
    parser.add_argument("--depth", type=int, default=0)
    parser.add_argument("--client", choices=CLIENTS, action="append")
    args = parser.parse_args()
    os.umask(0o077)
    run(args.binary.resolve(strict=True), args.parent.resolve(strict=True), args.cap, args.depth, args.client or CLIENTS)


if __name__ == "__main__":
    main()
