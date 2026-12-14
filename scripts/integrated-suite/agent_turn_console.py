# SPDX-License-Identifier: Apache-2.0
"""Win32 input, ConPTY frame capture and process witnesses for installed Workbench."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import threading
import time

import psutil
import win32api
import win32con
import win32file
import win32job
import win32pipe
import winerror

from agent_turn_suite import EDIT_LINE, PAYOUT_PATH, event_rows, fixture_permission, output_text

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "ui-review"))
from console import cells, key, type_and_observe, wait_for
from console_boards import save
from console_theme import capture_width


HEIGHT = 36


def dump(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def read_events(path):
    return [json.loads(line) for line in path.read_bytes().split(b"\n")[:-1] if line]


def latest_turn(events):
    return next((row["turn"] for row in reversed(events) if isinstance(row, dict) and row.get("status") in {"turn", "turn_read"}), None)


def normalized(path):
    return os.path.normcase(os.path.normpath(str(path).removeprefix("\\\\?\\")))


def process_identity(process):
    return process.pid, process.create_time()


class ProcessWitness:
    """Retain transient descendants by PID and creation time, including before Stop."""

    def __init__(self, child, executable, bridge=None):
        self.client = child
        self.console = psutil.Process(child)
        self.console_image = normalized(self.console.exe())
        self.expected = normalized(executable)
        self.bridge = normalized(bridge) if bridge else None
        self.bridge_pipes = {}
        self.seen = {}
        self.match = threading.Event()
        self.done = threading.Event()
        self.thread = threading.Thread(target=self.observe, daemon=True)
        self.before = self.snapshot()

    def snapshot(self):
        rows = []
        if not self.console.is_running():
            return rows
        for process in [self.console, *self.console.children(recursive=True)]:
            try:
                with process.oneshot():
                    row = {"pid": process.pid, "parent": process.ppid(),
                           "created": process.create_time(), "image": process.exe()}
                    if (row["parent"] == self.client and normalized(row["image"]) == self.console_image
                            and process.cmdline()[1:] == ["workbench", "owner-stdio"]):
                        row["owner_stdio"] = True
                    rows.append(row)
            except psutil.NoSuchProcess:
                continue
            except psutil.AccessDenied:
                rows.append({"pid": process.pid, "access": "denied"})
        return rows

    def observe(self):
        while not self.done.is_set():
            self.sample()
            self.done.wait(.025)

    def sample(self):
        rows = self.snapshot()
        for row in rows:
            self.seen[(row["pid"], row.get("created"))] = row
            image = normalized(row.get("image", ""))
            if self.bridge and image == self.bridge:
                self.observe_bridge(row)
        if self.turn_roots(rows, self.process_history(rows)):
            self.match.set()
        return rows

    def observe_bridge(self, row):
        try:
            process = psutil.Process(row["pid"])
            if process_identity(process) != (row["pid"], row["created"]):
                return
            if process.cmdline()[1:] != ["workbench", "evidence-mcp"]:
                return
            locator = process.environ().get("AIRK_WORKBENCH_EVIDENCE_PIPE", "")
            parts = locator.split(":", 2)
            if (len(parts) != 3 or not re.fullmatch(r"[0-9]{1,10}", parts[0])
                    or not re.fullmatch(r"[0-9]{1,20}", parts[1])
                    or not re.fullmatch(r"\\\\\.\\pipe\\airk-1\.4-wb-child-[0-9a-f]{32}", parts[2])):
                return
            # The private owner child opens the pipe. Its foreground console
            # parent keeps running when the turn's guarded descendants exit.
            owner_pid = int(parts[0])
            owner = next((parent for parent in process.parents() if parent.pid == owner_pid), None)
            if (owner and owner.ppid() == self.client and normalized(owner.exe()) == self.bridge
                    and owner.cmdline()[1:] == ["workbench", "owner-stdio"]):
                self.bridge_pipes[parts[2]] = locator
        except (psutil.NoSuchProcess, psutil.AccessDenied):
            return

    def bridge_closed(self):
        if not self.bridge_pipes:
            return False
        for path in self.bridge_pipes:
            try:
                win32pipe.WaitNamedPipe(path, 0)
            except win32pipe.error as error:
                if error.winerror == winerror.ERROR_FILE_NOT_FOUND:
                    continue
            return False
        return True

    def replay_bridge_locator(self, config):
        if len(self.bridge_pipes) != 1:
            return {"locator_copied": False}
        path, locator = next(iter(self.bridge_pipes.items()))
        result = {"locator_copied": True}
        # Probe the named pipe itself so an early bridge error cannot masquerade
        # as transport revocation. The owning console is still running here.
        try:
            handle = win32file.CreateFile(
                path, win32con.GENERIC_READ | win32con.GENERIC_WRITE, 0, None,
                win32con.OPEN_EXISTING, 0, None,
            )
        except win32file.error as error:
            result["pipe_open_error"] = error.winerror
        else:
            handle.Close()
            result["pipe_open_error"] = None
        # Keep the locator in the replay child's environment only. Retain no
        # request, response bytes or vendor diagnostic text.
        frame = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                 "params": {"name": "find_code", "arguments": config["replay_bridge_read"]}}
        try:
            reply = subprocess.run(
                [config["bridge"], "workbench", "evidence-mcp"],
                input=(json.dumps(frame) + "\n").encode("utf-8"), capture_output=True,
                env=dict(os.environ, AIRK_WORKBENCH_EVIDENCE_PIPE=locator),
                cwd=config["root"], timeout=10, creationflags=subprocess.CREATE_NO_WINDOW,
            )
        except subprocess.TimeoutExpired:
            result["mcp_timeout"] = True
        else:
            result.update({"mcp_exit": reply.returncode, "mcp_stdout_bytes": len(reply.stdout)})
        return result

    @staticmethod
    def parent_in(row, histories):
        created = row.get("created")
        if created is None:
            return None
        return next((parent for parent in histories.get(row.get("parent"), ())
                     if parent["created"] <= created), None)

    @staticmethod
    def process_history(rows):
        histories = {}
        for row in sorted((row for row in rows if "created" in row),
                          key=lambda row: row["created"], reverse=True):
            histories.setdefault(row["pid"], []).append(row)
        return histories

    def turn_roots(self, rows, histories):
        return [row for row in rows
                if normalized(row.get("image", "")) == self.expected
                and (self.parent_in(row, histories) or {}).get("owner_stdio")]

    def evidence(self, after):
        observed = list(self.seen.values())
        histories = self.process_history(observed)
        roots = self.turn_roots(observed, histories)
        children = {}
        for row in observed:
            parent = self.parent_in(row, histories)
            if parent is not None:
                children.setdefault((parent["pid"], parent["created"]), []).append(row)
        owned = list(roots)
        identities = {(row["pid"], row["created"]) for row in owned}
        for row in owned:
            for child in children.get((row["pid"], row["created"]), ()):
                identity = (child["pid"], child["created"])
                if identity not in identities:
                    owned.append(child)
                    identities.add(identity)
        return {"console_pid": self.client, "before": self.before, "during": observed, "after": after,
                "turn_roots": roots, "survivors": [row for row in owned if self.alive(row)],
                "bridge_observed": bool(self.bridge_pipes), "bridge_closed": self.bridge_closed()}

    def alive(self, row):
        if row["pid"] == self.client:
            return False
        try:
            process = psutil.Process(row["pid"])
            return row.get("created") is None or process_identity(process) == (row["pid"], row["created"])
        except psutil.NoSuchProcess:
            return False


class Console:
    def __init__(self, child, lane, width, directory):
        self.child, self.lane = child, lane
        self.stop_sent = False
        self.width, self.directory = width, directory

    def wait(self, predicate, timeout=20, start=0):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            events = read_events(self.lane)[start:]
            frame = cells(self.width, HEIGHT)
            if predicate(events, frame):
                return events, frame
            if self.child.poll() is not None:
                raise RuntimeError(f"Installed console exited with {self.child.returncode}")
            time.sleep(.04)
        raise TimeoutError("Timed out observing Workbench console")

    def command(self, command):
        if command.startswith("SEND "):
            # Confirmations must be typed. A bulk text burst cannot authorize Send.
            type_and_observe(self.child, self.width, command)
        else:
            for character in command:
                key(0, character)
            wait_for(self.child, self.width, command[-min(32, len(command)):])
        submitted_at_ms = time.time_ns() // 1_000_000
        key(win32con.VK_F2)
        return submitted_at_ms

    def capture(self, name, frame=None):
        save(frame if frame is not None else cells(self.width, HEIGHT),
             self.width, self.directory, name)


def is_error(row):
    return isinstance(row, dict) and isinstance(row.get("code"), str) and isinstance(row.get("message"), str)


def turn_notice(events):
    return next((row for row in reversed(events) if is_error(row)), None)


def child_limit_observed(events):
    text = "".join(event.get("text", "") for row in events for event in row.get("events", [])
                   if event.get("kind") == "output")
    return bool(re.search(r"child.limit|limit (of|is|reached)|maximum", text, re.I))


def keep_failure(result, message):
    result.setdefault("product_findings", []).append(message)


def expect_view(console, command, name, predicate):
    start = len(read_events(console.lane))
    console.command(command)
    events, frame = console.wait(
        lambda events, frame: predicate(events, frame) or turn_notice(events),
        start=start,
    )
    console.capture(name, frame)
    return events, frame


def terminal(turn):
    return turn and turn["phase"] in {"terminal", "uncertain"} and turn["stop_status"] not in {"running", "stopping"}


def stop_active(console, result, start):
    turn = latest_turn(read_events(console.lane)[start:])
    if turn is not None and not terminal(turn) and not console.stop_sent:
        console.stop_sent = True
        key(win32con.VK_F8)
        try:
            console.wait(lambda rows, _: terminal(latest_turn(rows)), timeout=12, start=start)
        except TimeoutError:
            keep_failure(result, "Workbench did not report turn and process settlement within 12 seconds of Stop")
        return True
    return False


def observe_payout(console, config, result, start):
    """Use one admission and one decision. Never send a second prompt on timeout."""
    mode = config["mode"]
    target = Path(config["root"]) / PAYOUT_PATH
    if mode == "ask-before-editing":
        def requested(rows, frame):
            return terminal(latest_turn(rows)) or fixture_permission(rows, config["root"], config["adapter"], deny=True)
        rows, frame = console.wait(requested, timeout=85, start=start)
        permission = fixture_permission(rows, config["root"], config["adapter"], deny=True)
        if not permission:
            keep_failure(result, "permission_request_missing: no request to change the selected payout module")
            return
        console.capture("permission-request", frame)
        console.command(f"/permission {permission} deny")
        result["denied_permission"] = permission

    def ready(rows, frame):
        if terminal(latest_turn(rows)):
            return True
        text = output_text({"stream": rows})
        if not all(re.search(term, text, re.I) for term in (r"payout_export\.py", "negative", "blank|empty|whitespace")):
            return False
        if mode in {"automatic", "full-access"}:
            return target.is_file() and EDIT_LINE in target.read_text(encoding="utf-8").splitlines()
        if mode == "ask-before-editing":
            return any(row.get("kind") == "permission_resolved" and row.get("choice_id") == "deny"
                       and row.get("resolution") == "answered" and row.get("permission_id") == result["denied_permission"]
                       for row in event_rows({"stream": rows}))
        return bool(re.search(r"read.only|cannot (edit|modify|write)|editing is unavailable", text, re.I))

    rows, frame = console.wait(ready, timeout=85, start=start)
    result["requested_stop"] = stop_active(console, result, start)
    result["stop_observation"] = "requested" if result["requested_stop"] else "settled_before_request"
    console.capture("answer-before-stop", frame)


def run_turn(console, config, witness, result):
    if config["attach"]:
        expect_view(console, "/draft " + config["prompt"], "draft",
                    lambda rows, frame: any(row.get("status") == "turn_prepared" for row in rows))
        console.command("/search BRASS-LANTERN")
        events, _ = console.wait(lambda rows, frame: "payout" in frame.lower() and
                                 any("ranking" in row.get("structuredContent", {}) for row in rows))
        search = next(row["structuredContent"] for row in reversed(events) if "ranking" in row.get("structuredContent", {}))
        for number, ranked in enumerate(search["ranking"], 1):
            value = search
            for segment in ranked["result_pointer"].strip("/").split("/"):
                value = value[int(segment)] if isinstance(value, list) else value[segment]
            if value.get("citation", {}).get("path") == "payout_export.py":
                expect_view(console, f"/evidence add {number}", "evidence", lambda _, frame: "Outgoing preview" in frame)
                break
        else:
            keep_failure(result, "AIRK Search did not supply the indexed payout module")
            return

    if config["action"] == "children":
        events, frame = expect_view(console, "/subagents on", "child-setting",
                                    lambda _, frame: "Allow sub-agents: On" in frame)
        if "Allow sub-agents: On" not in frame:
            result["refusal"] = turn_notice(events)
            if (result["refusal"] or {}).get("code") != "workbench_claude_children_unavailable":
                keep_failure(result, f"Workbench refused Allow sub-agents: {turn_notice(events)}")
            return

    start = len(read_events(console.lane))
    console.command("/preview" if config["attach"] else "/draft " + config["prompt"])
    events, preview = console.wait(lambda rows, frame: (
        "Outgoing preview" in frame and any(row.get("status") == "turn_prepared" for row in rows)
    ) or turn_notice(rows), start=start)
    console.capture("preview", preview)
    prepared = next((row for row in reversed(events) if row.get("status") == "turn_prepared"), None)
    if not prepared or prepared["result"]["outcome"]["status"] != "ready":
        result["refusal"] = turn_notice(events)
        keep_failure(result, f"Installed console could not prepare the turn: {turn_notice(events) or prepared}")
        return

    result["preview"] = prepared
    binding = prepared.get("binding", {})
    request = prepared["result"]["outcome"]["request"]
    if (binding.get("adapter_id") != config["adapter"]
            or normalized(binding.get("executable")) != normalized(config["executable"])
            or normalized(binding.get("working_directory")) != normalized(config["root"])
            or binding.get("effective_edit_mode") != config["mode"].replace("-", "_")
            or request.get("prompt") != config["prompt"]):
        keep_failure(result, "The native preview did not bind the exact adapter, folder, edit mode and prompt")
        return
    start = len(read_events(console.lane))
    console.command("/send")
    events, confirm = console.wait(
        lambda rows, frame: re.search(r"Type SEND [0-9a-f]{8}", frame) or turn_notice(rows),
        start=start,
    )
    console.capture("confirm", confirm)
    challenge = re.search(r"Type SEND ([0-9a-f]{8})", confirm)
    if not challenge:
        result["refusal"] = turn_notice(events)
        keep_failure(result, f"Workbench refused Send confirmation: {turn_notice(events)}")
        return

    # A physical F2 submits the exact challenge once. A timeout never resends it.
    start = len(read_events(console.lane))
    result["send_submitted_at_ms"] = console.command("SEND " + challenge[1])
    result["confirmed"] = True
    try:
        events, frame = console.wait(
            lambda rows, _: latest_turn(rows) is not None or turn_notice(rows), start=start
        )
        initial = latest_turn(events)
        if not initial:
            result["refusal"] = turn_notice(events)
            keep_failure(result, f"Workbench refused the confirmed send: {turn_notice(events)}")
            console.capture("refused", frame)
            return
        receipt = initial["receipt"]
        result["admission"] = initial
        if receipt["effective_edit_mode"] != config["mode"].replace("-", "_"):
            keep_failure(result, "The admitted edit level differs from the requested level")
            return
        if config["action"] == "payout-matrix":
            observe_payout(console, config, result, start)
        if config["action"] in {"stop", "children"}:
            observed, frame = console.wait(
                lambda rows, frame: terminal(latest_turn(rows)) or (
                    witness.match.is_set()
                    and (not config.get("stop_after_acknowledgement")
                         or (latest_turn(rows) or {}).get("phase") in {"acknowledged", "streaming"})
                    and (not config.get("stop_after_text") or config["stop_after_text"] in frame)
                    and (not config.get("stop_after_bridge") or witness.bridge_pipes)
                    and (config["action"] == "stop" or
                    (any(event.get("kind") == "child" for row in rows for event in row.get("events", []))
                     and child_limit_observed(rows)))
                ), start=start, timeout=35,
            )
            if terminal(latest_turn(observed)):
                keep_failure(result, "The active process or child could not be stopped before it settled")
            else:
                console.capture("active", frame)
                if config["action"] == "children":
                    children, roster = expect_view(console, "/subagents", "roster",
                                                   lambda _, f: "observed sub-agents" in f)
                    result["roster"] = roster
                    result["roster_events"] = children
                result["requested_stop"] = stop_active(console, result, start)

        def settled_or_approval(rows, frame):
            if (config.get("replay_bridge_read") and not result.get("startup_status_visible")
                    and "Starting Antigravity..." in frame):
                result["startup_status_visible"] = True
                console.capture("starting", frame)
            turn = latest_turn(rows)
            return terminal(turn) or (turn and turn["phase"] == "waiting_for_approval")

        events, frame = console.wait(settled_or_approval, timeout=85, start=start)
        if latest_turn(events)["phase"] == "waiting_for_approval":
            result["approval"] = True
            console.capture("approval", frame)
            grant = None
            if config["action"] == "fixture-edit":
                grant = fixture_permission(events, config["root"], config["adapter"])
            if grant:
                console.command(f"/permission {grant} allow")
                result["fixture_permission"] = grant
                console.wait(lambda rows, _: terminal(latest_turn(rows)), timeout=55, start=start)
            else:
                stop_active(console, result, start)
        console.capture("settled")
    except TimeoutError as error:
        keep_failure(result, str(error))
    finally:
        stop_active(console, result, start)
        events = read_events(console.lane)[start:]
        result["turn"] = latest_turn(events)
        result["stream"] = events

    if (result.get("turn") or {}).get("recording_address"):
        try:
            activity, frame = expect_view(console, "/turn-activity", "activity",
                                          lambda rows, text: "Turn activity" in text and any("disclosures" in row for row in rows))
            result["activity"] = next((row for row in activity if "disclosures" in row), None)
            result["activity_frame"] = frame
            if config["mode"] in {"automatic", "full-access"}:
                frames = [frame]
                paging = re.compile(r"Rows (\d+)–(\d+)(?: of |/)(\d+)")
                deadline = time.monotonic() + 20
                while (position := paging.search(frame)) and int(position[2]) < int(position[3]):
                    key(win32con.VK_NEXT)
                    _, frame = console.wait(lambda _, current: (next_page := paging.search(current))
                                            and int(next_page[2]) > int(position[2]),
                                            timeout=max(0, deadline - time.monotonic()))
                    frames.append(frame)
                result["activity_frames"] = frames
        except TimeoutError as error:
            keep_failure(result, str(error))


def trail_view(events):
    for row in reversed(events):
        body = row.get("structuredContent") or {}
        if body.get("schema") == "airk.workbench.trail-query/1":
            return body["result"]
    return None


def trail_window(frame):
    match = re.search(r"^Rows (\d+)–(\d+) of (\d+) · PgUp/PgDn", frame, re.M)
    return tuple(map(int, match.groups())) if match else None


def observe_trail_pages(console, frame):
    pages = []
    markers = {"payout_export.py": "trail-payout-citation",
               '"kind": "agent_statement"': "trail-agent-statement",
               '"kind": "command_exit"': "trail-command-exit"}
    window = trail_window(frame)
    if window is None or window[0] != 1:
        raise ValueError("The displayed Trail did not start at row one")
    while True:
        pages.append(frame)
        for marker, capture in list(markers.items()):
            if marker in frame:
                console.capture(capture, frame)
                del markers[marker]
        if window[1] == window[2]:
            return pages
        key(win32con.VK_NEXT)
        _, frame = console.wait(lambda _, text: (view := trail_window(text)) and view[1] > window[1])
        next_window = trail_window(frame)
        if next_window[2] != window[2] or next_window[0] > window[1] + 1:
            raise ValueError("Trail paging skipped displayed rows or changed its total")
        window = next_window


def reopen(console, config, result):
    def painted_trail(rows, frame):
        return "Trail" in frame.partition("\n")[0] and trail_view(rows) is not None

    # A new console has no turn of its own; reopen the saved recording ID.
    session = config.get("session")
    command = f"/trail {session}" if session else "/trail"
    activity, frame = expect_view(console, command, "reloaded-trail", painted_trail)
    result["reloaded"] = activity
    result["trail_view"] = trail_view(activity)
    if turn_notice(activity):
        keep_failure(result, f"Reopened console trail refused: {turn_notice(activity)}")
    if config["action"] == "render" and (result["trail_view"] or {}).get("status") == "found":
        result["trail_frames"] = observe_trail_pages(console, frame)
    result["frame"] = frame
    result["theme"] = config["theme"]


def start_marker(mode):
    return "Permission: Read only" if mode == "read-only" else "Projects and scope"


def inner(job_file):
    config = json.loads(job_file.read_text(encoding="utf-8"))
    directory = job_file.parent
    lane = directory / "events.jsonl"
    result = {}
    job = win32job.CreateJobObject(None, "")
    info = win32job.QueryInformationJobObject(job, win32job.JobObjectExtendedLimitInformation)
    info["BasicLimitInformation"]["LimitFlags"] |= win32job.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    win32job.SetInformationJobObject(job, win32job.JobObjectExtendedLimitInformation, info)

    with lane.open("wb") as stream:
        child = subprocess.Popen(config["command"], cwd=config["root"], stdout=stream, stdin=None, stderr=None)
    try:
        handle = win32api.OpenProcess(win32con.PROCESS_SET_QUOTA | win32con.PROCESS_TERMINATE, False, child.pid)
        try:
            win32job.AssignProcessToJobObject(job, handle)
        finally:
            handle.Close()
        console = Console(child, lane, config["width"], directory)
        witness = ProcessWitness(child.pid, config["executable"], config.get("bridge"))
        witness.thread.start()
        try:
            intro = wait_for(child, config["width"], start_marker(config["mode"]))
            console.capture("start", intro)
            if config["action"] in {"reopen", "render"}:
                reopen(console, config, result)
            elif config["action"] != "start-only":
                run_turn(console, config, witness, result)
        except Exception as error:
            result["harness_error"] = f"{type(error).__name__}: {error}"
            (directory / "last-win32.txt").write_text(cells(config["width"], HEIGHT), encoding="utf-8")
        finally:
            witness.done.set()
            witness.thread.join(timeout=2)
            result["processes"] = witness.evidence(witness.sample())
            if (config.get("replay_bridge_read") and terminal(result.get("turn"))
                    and not result["processes"]["survivors"] and child.poll() is None):
                result["copied_locator_probe"] = witness.replay_bridge_locator(config)
            dump(directory / "processes.json", result["processes"])
            key(win32con.VK_F10)
            child.wait(timeout=10)
    except Exception as error:
        result["harness_error"] = f"{type(error).__name__}: {error}"
        if child.poll() is None:
            child.terminate()
            child.wait(timeout=5)
    finally:
        job.Close()
        dump(directory / "console.json", result)


def capture(config, directory):
    directory.mkdir()
    (directory / "raw").mkdir()
    descriptor = directory / "console-input.json"
    dump(descriptor, config)
    previous = os.environ.get("AIRK_WORKBENCH_THEME")
    os.environ["AIRK_WORKBENCH_THEME"] = config["theme"]
    try:
        capture_width([sys.executable, "-B", str(Path(__file__).resolve()), str(descriptor)],
                      directory, config["width"])
    finally:
        if previous is None:
            os.environ.pop("AIRK_WORKBENCH_THEME", None)
        else:
            os.environ["AIRK_WORKBENCH_THEME"] = previous
    return json.loads((directory / "console.json").read_text(encoding="utf-8"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("job_file", type=Path)
    inner(parser.parse_args().job_file)
