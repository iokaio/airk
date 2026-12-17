# SPDX-License-Identifier: Apache-2.0
"""Capture one Copilot ACP edit turn for a disposable two-file fixture."""
import argparse
import json
import os
from pathlib import Path
import queue
import shutil
import subprocess
import sys
import threading
import time

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
sys.path.insert(0, str(HERE.parent / "workbench-probes"))
from job import Job

MODEL = "mai-code-2"
VERSION = "1.0.128"
AGENT_MODE = "https://agentclientprotocol.com/protocol/session-modes#agent"
MAX_FRAME = 256 * 1024
MAX_TRAFFIC = 4 * 1024 * 1024
EXISTING = b"original sample\n"
REFERENCE = b"reference sample\n"
NEW = b"new sample\n"


class Capture:
    def __init__(self, child, output):
        self.child = child
        self.output = output
        self.inbox = queue.Queue(maxsize=32)
        self.trace_lock = threading.Lock()
        self.deadline = time.monotonic() + 120
        threading.Thread(
            target=self.read_stdout, daemon=True,
        ).start()

    def read_stdout(self):
        total = 0
        try:
            while line := self.child.stdout.readline(MAX_FRAME + 1):
                total += len(line)
                if len(line) > MAX_FRAME or total > MAX_TRAFFIC:
                    raise RuntimeError("ACP capture limit reached")
                decoded = line.decode("utf-8").rstrip("\r\n")
                with self.trace_lock:
                    self.record("agent", decoded)
                self.inbox.put(decoded)
        except (OSError, RuntimeError, UnicodeError) as error:
            self.inbox.put(error)
        else:
            self.inbox.put(None)

    def record(self, direction, line):
        self.output.write(json.dumps({"direction": direction, "line": line}) + "\n")
        self.output.flush()

    def send(self, frame):
        line = json.dumps({"jsonrpc": "2.0", **frame}, separators=(",", ":"))
        with self.trace_lock:
            self.child.stdin.write((line + "\n").encode("utf-8"))
            self.child.stdin.flush()
            self.record("client", line)

    def read(self):
        raw = self.inbox.get(timeout=max(0, self.deadline - time.monotonic()))
        if isinstance(raw, Exception):
            raise raw
        if raw is None:
            return None
        frame = json.loads(raw)
        if not isinstance(frame, dict) or frame.get("jsonrpc") != "2.0":
            raise RuntimeError("Invalid ACP message")
        return frame

    def result(self, request_id):
        while (frame := self.read()) is not None:
            if frame.get("id") == request_id and "method" not in frame:
                return result(frame)
            if "id" in frame:
                raise RuntimeError("Unexpected ACP request during startup")
        raise RuntimeError("ACP closed before its startup reply")


def result(frame):
    value = frame.get("result")
    if not isinstance(value, dict):
        code = frame.get("error", {}).get("code")
        raise RuntimeError(f"ACP request failed (code {code if type(code) is int else 'unknown'})")
    return value


def option(frame, session, expected, kind):
    params = frame["params"]
    tool = params["toolCall"]
    locations = tool.get("locations")
    if params["sessionId"] != session or tool.get("kind") != "edit" or not isinstance(locations, list):
        return None
    if len(locations) != 1 or not isinstance(locations[0].get("path"), str):
        return None
    path = Path(locations[0]["path"])
    if not path.is_absolute() or path.resolve() != expected:
        return None
    choices = [item["optionId"] for item in params["options"] if item.get("kind") == kind]
    return choices[0] if len(choices) == 1 and isinstance(choices[0], str) and choices[0] else None


def exchange(wire, workspace, separate):
    wire.send({"id": 1, "method": "initialize", "params": {
        "protocolVersion": 1, "clientCapabilities": {},
        "clientInfo": {"name": "airk-acp-capture", "version": "1"},
    }})
    if wire.result(1).get("protocolVersion") != 1:
        raise RuntimeError("ACP version 1 was not confirmed")
    wire.send({"id": 2, "method": "session/new", "params": {
        "cwd": str(workspace), "mcpServers": [],
    }})
    opened = wire.result(2)
    session = opened.get("sessionId")
    config = {item["id"]: item.get("currentValue") for item in opened.get("configOptions", [])}
    model = config.get("model", opened.get("models", {}).get("currentModelId"))
    if not session or config.get("allow_all") != "off" or model != MODEL:
        raise RuntimeError("ACP did not confirm the scoped approval state and requested model")
    mode = config.get("mode", opened.get("modes", {}).get("currentModeId"))
    if mode != AGENT_MODE:
        raise RuntimeError("ACP did not confirm agent mode")

    instruction = (
        "Send two separate apply_patch tool calls together in one parallel tool-call batch. Send the update first and the creation second. Do not wait for the first result before sending the second call."
        if separate else
        "Use a single apply_patch call with the update first and the creation second."
    )
    prompt = (
        f"{instruction} Update existing.txt by replacing 'original sample' with 'edited sample'. "
        "Add new.txt with the line 'new sample'. If the update is denied, do not retry it. "
        "Still try the creation separately if needed. Do not change any other files or run commands."
    )
    wire.send({"id": 3, "method": "session/prompt", "params": {
        "sessionId": session, "prompt": [{"type": "text", "text": prompt}],
    }})
    choices = []
    while (frame := wire.read()) is not None:
        if frame.get("id") == 3 and "method" not in frame:
            return choices, result(frame).get("stopReason")
        if "id" not in frame:
            continue
        if frame.get("method") != "session/request_permission":
            raise RuntimeError("Unexpected ACP client request during the turn")
        target, kind = (
            (workspace / "existing.txt", "reject_once") if not choices
            else (workspace / "new.txt", "allow_once")
        )
        selected = option(frame, session, target, kind) if len(choices) < 2 else None
        if kind == "allow_once" and (choices != ["reject_once"] or target.exists()):
            selected = None
        outcome = {"outcome": "selected", "optionId": selected} if selected else {"outcome": "cancelled"}
        wire.send({"id": frame["id"], "result": {"outcome": outcome}})
        choices.append(kind if selected else "cancelled")
    raise RuntimeError("ACP closed before the prompt result")


def run(executable, package, scratch, output, separate):
    if not scratch.is_dir() or any(scratch.iterdir()):
        raise RuntimeError("Use a newly created empty scratch directory")
    if any((parent / ".git").exists() for parent in (scratch, *scratch.parents)):
        raise RuntimeError("The scratch directory must be outside a Git checkout")
    if scratch.is_relative_to(package):
        raise RuntimeError("The scratch directory must be separate from the installed package")
    if not output.is_relative_to(REPO / "artifacts"):
        raise RuntimeError("Put the private capture under this worktree's artifacts")
    with (
        output.open("x", encoding="utf-8", newline="\n") as report,
        output.with_suffix(".stderr").open("xb") as diagnostics,
    ):
        home = scratch / "profile"
        cache = scratch / "cache"
        staged = cache / "pkg" / "win32-x64" / VERSION
        if json.loads((package / "package.json").read_text(encoding="utf-8")).get("version") != VERSION:
            raise RuntimeError("The installed ACP package is not the selected version")
        shutil.copytree(package, staged, ignore=shutil.ignore_patterns("inuse.*"))
        workspace = scratch / "work"
        temp = scratch / "tmp"
        for folder in (home, workspace, temp):
            folder.mkdir()
        (home / "config.json").write_text(
            json.dumps({"trustedFolders": [str(workspace)]}), encoding="utf-8",
        )
        (workspace / "existing.txt").write_bytes(EXISTING)
        (workspace / "reference.txt").write_bytes(REFERENCE)
        admitted = {
            "APPDATA", "LOCALAPPDATA", "USERPROFILE", "HOMEDRIVE", "HOMEPATH", "SYSTEMROOT",
            "WINDIR", "COMSPEC", "PATH", "PATHEXT", "SYSTEMDRIVE", "PROGRAMDATA", "ALLUSERSPROFILE",
        }
        environment = {key: val for key, val in os.environ.items() if key.upper() in admitted}
        environment.update({
            "HOME": str(home), "COPILOT_HOME": str(home), "TEMP": str(temp), "TMP": str(temp),
            "GIT_CEILING_DIRECTORIES": str(scratch), "COPILOT_ENABLE_TGREP": "0",
            "COPILOT_CACHE_HOME": str(cache), "COPILOT_PKG_CACHE_HOME": str(cache),
            "COPILOT_CLI_DISABLE_WEBSOCKET_RESPONSES": "true",
        })
        args = [
            str(executable), "--acp", "--model", MODEL, "--no-auto-update",
            "--prefer-version", VERSION,
            "--disable-builtin-mcps", "--no-custom-instructions", "--sync-session=off",
            "--disallow-temp-dir", "--available-tools", "view,apply_patch",
        ]
        job = Job()
        child = None
        try:
            child = subprocess.Popen(
                [sys.executable, "-B", str(HERE.parent / "workbench-probes/probe.py"), "--bootstrap", *args],
                cwd=workspace, env=environment, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                stderr=diagnostics, creationflags=subprocess.CREATE_NO_WINDOW,
            )
            job.attach(child.pid)
            child.stdin.write(b"G")
            child.stdin.flush()
            wire = Capture(child, report)
            choices, stop = exchange(wire, workspace, separate)
            child.stdin.close()
            while wire.read() is not None:
                pass
            exit_code = child.wait(timeout=5)
            confirmed = (
                {path.name for path in workspace.iterdir()} == {"existing.txt", "new.txt", "reference.txt"}
                and (workspace / "existing.txt").read_bytes() == EXISTING
                and (workspace / "reference.txt").read_bytes() == REFERENCE
                and (workspace / "new.txt").read_bytes() == NEW
            )
            print(json.dumps({"answers": choices, "stop_reason": stop, "exit_code": exit_code,
                              "fixture_verified": confirmed}))
            return 0 if choices == ["reject_once", "allow_once"] and stop == "end_turn" and exit_code == 0 and confirmed else 1
        finally:
            if not all(job.close_and_observe(5).values()):
                raise RuntimeError("ACP job drain was not confirmed")
            if child is not None and child.poll() is None:
                child.kill()
                child.wait(timeout=5)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("package", type=Path, help="Read-only installed 1.0.128 package cache")
    parser.add_argument("scratch", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--separate", action="store_true", help="Ask for separate patch calls")
    args = parser.parse_args()
    executable = args.executable.resolve(strict=True)
    if executable.name.lower() != "copilot.exe" or not executable.is_file():
        parser.error("Supply the installed native copilot.exe")
    package = args.package.resolve(strict=True)
    return run(executable, package, args.scratch.resolve(strict=True), args.output.resolve(), args.separate)


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (RuntimeError, OSError, ValueError, KeyError, queue.Empty) as error:
        print(type(error).__name__ + (": " + str(error) if type(error) is RuntimeError else ""), file=sys.stderr)
        raise SystemExit(1)
