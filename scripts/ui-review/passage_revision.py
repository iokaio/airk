# SPDX-License-Identifier: Apache-2.0
"""Run the console while its private I4 owner changes an index and a window grant."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time
import traceback

import win32con
import win32console

from console import cells, key, wait_for


def observe(child, rendezvous, stage):
    (rendezvous / (stage + ".ready")).touch()
    deadline = time.monotonic() + 45
    while not (rendezvous / (stage + ".done")).exists():
        if child.poll() is not None or time.monotonic() >= deadline:
            raise RuntimeError("Missing native change for " + stage)
        time.sleep(0.03)


def exercise(client, control, source, rendezvous):
    screen = win32console.GetStdHandle(win32console.STD_ERROR_HANDLE)
    screen.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, 39, 15))
    screen.SetConsoleScreenBufferSize(win32console.PyCOORDType(120, 36))
    screen.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, 119, 35))
    lane_path = rendezvous / "native.jsonl"
    folders = {"SYSTEMROOT", "WINDIR", "COMSPEC", "TEMP", "TMP"}
    environment = {key: value for key, value in os.environ.items() if key.upper() in folders}
    with lane_path.open("wb") as lane:
        child = subprocess.Popen(
            [client, "--service-runtime-dir", control, "--root", source, "workbench",
             "--adapter", "claude", "--edit-mode", "ask-before-editing", "--output", "json"],
            stdout=lane,
            env=environment,
        )
    try:
        def run(line, expected):
            for ch in line:
                key(ord(ch.upper()), ch)
            wait_for(child, 120, "> " + line)
            key(win32con.VK_F2)
            if expected:
                return wait_for(child, 120, expected)

        def documents():
            return [json.loads(line) for line in lane_path.read_bytes().split(b"\n")[:-1] if line]

        def await_receipt(find, message):
            deadline = time.monotonic() + 15
            while time.monotonic() < deadline and child.poll() is None:
                if result := find(documents()):
                    return result
                time.sleep(0.03)
            raise ValueError(message)

        def ready(rows, excluded=None):
            return next((row["result"]["outcome"]["request"] for row in reversed(rows)
                         if row.get("status") == "turn_prepared"
                         and row["result"]["outcome"]["status"] == "ready"
                         and row["result"]["outcome"]["request"]["attachment_utf8"]
                         and row["result"]["outcome"]["request"]["packet_id"] != excluded), None)

        def await_settlement(packet_id):
            return await_receipt(
                lambda rows: next((row["turn"] for row in rows if row.get("status") == "turn_read"
                                   and row["turn"]["receipt"]["packet_id"] == packet_id
                                   and row["turn"]["phase"] == "terminal"
                                   and row["turn"]["terminal_kind"] == "completed"), None),
                "The reviewed packet did not complete its turn",
            )

        def confirm_line():
            pending = run("/send", "Type SEND")
            challenge = re.search(r"Type SEND ([a-f0-9]{8})", pending)
            if challenge is None:
                raise ValueError("The native Send challenge was not visible")
            return "SEND " + challenge[1]

        wait_for(child, 120, "Fictional Project")
        key(ord("3"), "3")
        key(win32con.VK_F2)
        wait_for(child, 120, "Intended write folder")
        run("/search settlement", "Indexed passages")
        run("/draft Inspect the settlement evidence.", "Outgoing preview")
        run("/evidence add 1", "Outgoing preview")
        first = await_receipt(ready, "Expected a ready preview with indexed evidence")
        run(confirm_line(), None)
        turn = await_settlement(first["packet_id"])
        assert turn["receipt"]["packet_id"] == first["packet_id"]
        assert turn["receipt"]["packet_sha256"] == first["packet_sha256"]
        wire = Path(control).parent / "tmp" / "send-attachment-observed"
        assert wire.read_bytes() == first["attachment_utf8"].encode("utf-8")
        wire.unlink()

        run("/preview", "Outgoing preview")
        second = await_receipt(lambda rows: ready(rows, first["packet_id"]), "Expected a fresh packet")
        confirm = confirm_line()
        observe(child, rendezvous, "publication")
        run(confirm, None)
        warning = await_receipt(
            lambda rows: next((row for row in rows if row.get("status") == "snapshot_warning"), None),
            "The console did not warn about the changed snapshot",
        )
        assert [source["status"] for source in warning["sources"]] == ["changed"]
        assert not any(row.get("status") == "turn" and row["turn"]["receipt"]["packet_id"] == second["packet_id"]
                       for row in documents()), "A warning dispatched the snapshot"
        run(confirm_line(), None)
        sent = await_settlement(second["packet_id"])
        assert sent["receipt"]["packet_sha256"] == second["packet_sha256"]
        assert wire.read_bytes() == second["attachment_utf8"].encode("utf-8")
        run("/preview", None)
        refreshed_preview = await_receipt(
            lambda rows: next((row for row in reversed(rows)
                               if row.get("status") == "turn_prepared" and row.get("evidence_warnings")), None),
            "Refreshing the retained evidence did not report its snapshot status",
        )
        assert [row["status"] for row in refreshed_preview["evidence_warnings"]] == ["changed"]
        assert refreshed_preview["result"]["outcome"]["request"]["attachment_utf8"] == second["attachment_utf8"]
        run("/excerpt 1", "Search again")
        run("/evidence add 1", "Search before selecting a passage")
        # A fresh canonical search can reuse only the retained query after invalidation.
        refreshed = run("/search", "Indexed passages")
        if "Query: settlement" not in refreshed:
            raise ValueError("The original query was not retained across publication invalidation")
        observe(child, rendezvous, "scope")
        run("/excerpt 1", "Workbench response")
        run("/more", "Search before selecting a passage")
        rows = [json.loads(line) for line in lane_path.read_text(encoding="utf-8").splitlines() if line]
        failures = [row["code"] for row in rows if "code" in row and row.get("status") != "recording_gap"]
        expected = ["workbench_search_revision_changed", "workbench_search_unavailable",
                    "scoped_read_unavailable", "workbench_search_unavailable"]
        if failures != expected:
            raise ValueError("Unexpected refusal codes " + repr(failures))
        (rendezvous / "scope-refusal.txt").write_text(failures[2], encoding="utf-8")
        key(win32con.VK_F10)
        if child.wait(timeout=10):
            raise RuntimeError("The console failed to close")
    except Exception:
        # The fixture removes the private JSON lane at teardown. Retain the typed
        # refusal and publication observations, without copying packet or agent text.
        observations = []
        for row in documents():
            native = row.get("native") or {}
            if not isinstance(native, dict):
                native = {}
            vector = native.get("publication_vector") or row.get("publication_vector") or {}
            members = [{"index": item.get("index_id"), "state": item.get("state"),
                        "token": (item.get("publication") or {}).get("token")}
                       for item in vector.get("members", [])]
            if row.get("code") or members:
                observations.append({"code": row.get("code"),
                                     "native_code": (native.get("error") or {}).get("code"),
                                     "members": members})
        (rendezvous / "failure.txt").write_text(traceback.format_exc() + cells(120, 36)
                                               + "\nNative observations: " + json.dumps(observations),
                                               encoding="utf-8")
        raise
    finally:
        if child.poll() is None:
            child.kill()
            child.wait(timeout=10)


if __name__ == "__main__":
    client, control, source, rendezvous = sys.argv[1:5]
    if Path(client).resolve().parent.parent != Path(control).resolve().parent:
        raise ValueError("The client and control must belong to the same fixture")
    if len(sys.argv) == 6:
        exercise(client, control, source, Path(rendezvous))
    else:
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = 0
        subprocess.run([sys.executable, "-B", __file__, *sys.argv[1:], "terminal"],
                       creationflags=subprocess.CREATE_NEW_CONSOLE, startupinfo=startup,
                       check=True, timeout=145)
