# SPDX-License-Identifier: Apache-2.0
"""Check the console across private I4 publication and catalog changes."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time
import traceback

import psutil
import win32con
import win32console

from console import cells, composer_echo, fixture_client_image, fixture_service, key, submit_typed, type_and_observe, wait_for


def wait_for_composer(child, line):
    return wait_for(child, 120, lambda frame: composer_echo(frame) == line)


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
    stdin = win32console.GetStdHandle(win32console.STD_INPUT_HANDLE)
    saved_modes = stdin.GetConsoleMode(), screen.GetConsoleMode()
    with lane_path.open("wb") as lane:
        child = subprocess.Popen(
            [client, "--service-runtime-dir", control, "--root", source, "workbench",
             "--adapter", "claude", "--edit-mode", "ask-before-editing", "--output", "json"],
            stdout=lane,
            env=environment,
        )
    try:
        def type_text(text, *, prefix=""):
            type_and_observe(child, 120, text, prefix=prefix, interval=0.1)

        def run(line, expected):
            verb = line.split(maxsplit=1)[0]
            assert verb in {"/search", "/draft", "/evidence", "/send", "SEND", "/preview", "/excerpt", "/more"}
            (rendezvous / "driver-step.txt").write_text(verb, encoding="ascii")
            submit_typed(child, 120, line, interval=0.1)
            if expected:
                return wait_for(child, 120, expected, empty_composer=True)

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
        type_text("3")
        key(win32con.VK_RETURN)
        wait_for(child, 120, "Intended write folder")
        run("/search settlement", "Indexed passages")
        run("/draft Inspect the settlement evidence.", "Outgoing preview")
        run("/evidence add 1", "Outgoing preview")
        before_drop = await_receipt(ready, "Expected a ready preview with indexed evidence")
        key(ord("X"), "x")
        wait_for(child, 120, "> x")
        key(win32con.VK_F1)
        wait_for(child, 120, "Type to filter", heading="Commands")
        type_text("exc")
        wait_for_composer(child, "exc")
        # Only terminate the isolated owner under this driver’s own foreground client.
        image = fixture_client_image(client, Path(control).resolve(strict=True).parent)
        peers = [p for p in psutil.Process(child.pid).children() if
                 Path(p.exe()).samefile(image) and p.cmdline()[1:] == ["workbench", "owner-stdio"]]
        assert len(peers) == 1
        service = fixture_service(child, client, control, os.environ["AIRK_TEST_I4_RECONNECT_SERVICE"])
        (rendezvous / "driver-step.txt").write_text("reconnect-scope", encoding="ascii")
        (rendezvous / "hold-reconnect").touch()
        peers[0].kill()
        peers[0].wait(timeout=10)
        wait_for(child, 120, lambda _frame: (rendezvous / "reconnect-admitted").exists())
        service.suspend()
        try:
            (rendezvous / "hold-reconnect").unlink()
            (rendezvous / "reconnect-released").touch()
            frame = wait_for(child, 120, "Press F5 to review the draft.")
            assert "> exc" in frame
            type_text("e", prefix="exc")
            key(win32con.VK_BACK)
            wait_for_composer(child, "exc")
            (rendezvous / "reconnected-with-service-held.txt").write_text(frame, encoding="utf-8")
        finally:
            service.resume()
        key(win32con.VK_F1)
        frame = wait_for(child, 120, "> x")
        assert "> x" in frame
        key(win32con.VK_BACK)
        wait_for(child, 120, None, empty_composer=True)
        run("/send", "Review a native preview before Send.")
        assert any(r.get("code") == "workbench_preview_required" for r in documents())
        assert not any(r.get("status") == "turn" for r in documents())
        new_epoch = len(documents())
        key(win32con.VK_F5)
        wait_for(child, 120, "Outgoing preview")
        first = await_receipt(lambda rows: ready(rows[new_epoch:]), "A new preview was required after reconnect")
        assert first["packet_id"] != before_drop["packet_id"]
        assert first["prompt"] == before_drop["prompt"]
        assert first["attachment_utf8"] == before_drop["attachment_utf8"]
        run(confirm_line(), None)
        turn = await_settlement(first["packet_id"])
        assert turn["receipt"]["packet_id"] == first["packet_id"]
        assert turn["receipt"]["packet_sha256"] == first["packet_sha256"]
        wire = Path(control).parent / "tmp" / "send-attachment-observed"
        assert wire.read_bytes() == first["attachment_utf8"].encode("utf-8")
        wire.unlink()
        observe(child, rendezvous, "reconnected")

        # Reconnect retained the query. Reopen its ranked rows before exercising
        # the independent publication change against an existing Search result.
        restored = run("/search", "Indexed passages")
        assert "Query: settlement" in restored
        after_first_turn = len(documents())
        run("/preview", "Outgoing preview")
        second = await_receipt(lambda rows: ready(rows[after_first_turn:], first["packet_id"]), "Expected a fresh packet")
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
        consent = confirm_line()
        service_pid = os.environ.get("AIRK_TEST_UI_DELAY_POST_CLAIM_READ")
        if service_pid:
            from concurrent.futures import ThreadPoolExecutor
            from console_claim_observation import hold_observation

            with ThreadPoolExecutor(max_workers=1) as executor:
                witness = executor.submit(hold_observation, child, client, rendezvous, int(service_pid))
                run(consent, None)
                witness.result(timeout=20)
        else:
            run(consent, None)
        sent = await_settlement(second["packet_id"])
        if service_pid:
            dispatched = next(row["turn"] for row in documents() if row.get("status") == "turn"
                              and row["turn"]["receipt"]["packet_id"] == second["packet_id"])
            assert [w["status"] for w in dispatched["snapshot_warnings"]] == ["could_not_verify"]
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
        wait_for(child, 120, "May be out of date", heading="Outgoing preview")
        recorded = json.loads(second["attachment_utf8"])["items"][0]
        before_open = len(documents())
        run("/excerpt 1", None)
        reopened = await_receipt(
            lambda rows: next((row for row in rows[before_open:] if "hit" in row and "origin" in row), None),
            "The returned passage did not reopen after publication",
        )
        assert reopened["origin"] == recorded["origin"] and reopened["hit"]["text"] == recorded["text"]
        before_add = len(documents())
        run("/evidence add 1", None)
        attached = await_receipt(lambda rows: ready(rows[before_add:]), "The returned passage was not added")
        assert json.loads(attached["attachment_utf8"])["items"] == [recorded, recorded]
        # Fresh Search may replace these retained rows only with a new native reply.
        before_search = len(documents())
        run("/search", None)
        await_receipt(
            lambda rows: next((row for row in rows[before_search:] if not row.get("isError", True)
                               and row.get("structuredContent", {}).get("ranking")), None),
            "Expected the completed fresh Search before changing the catalog",
        )
        refreshed = wait_for(child, 120, "Indexed passages", empty_composer=True)
        if "Query: settlement" not in refreshed:
            raise ValueError("The original query was not retained across publication invalidation")
        def refusals(rows):
            return [row["code"] for row in rows if "code" in row and row.get("status") != "recording_gap"]

        expected = ["workbench_preview_required"]
        (rendezvous / "driver-step.txt").write_text("other-project", encoding="ascii")
        type_text("/exc")
        wait_for_composer(child, "/exc")
        before_other = len(documents())
        observe(child, rendezvous, "other-project")
        type_text("erpt 1", prefix="/exc")
        unchanged = wait_for_composer(child, "/excerpt 1")
        assert "Indexed passages" in unchanged and "Query: settlement" in unchanged
        assert "scope changed" not in unchanged and refusals(documents()) == expected
        key(win32con.VK_F2)
        kept = await_receipt(
            lambda rows: next((row for row in rows[before_other:] if "hit" in row and "origin" in row), None),
            "An unrelated project change prevented the existing passage from opening",
        )
        assert kept["origin"]["source_relative_path"] == recorded["origin"]["source_relative_path"]
        assert not any(row.get("structuredContent", {}).get("ranking") for row in documents()[before_other:])
        assert refusals(documents()) == expected

        run("/search", "Indexed passages")
        (rendezvous / "driver-step.txt").write_text("narrowed-project", encoding="ascii")
        type_text("/excerpt 1")
        wait_for_composer(child, "/excerpt 1")
        before_narrowing = len(documents())
        observe(child, rendezvous, "narrowed-project")
        key(win32con.VK_F2)
        notice = wait_for(child, 120, "Evidence items dropped: 2. Draft kept. Run /search again.")
        assert "Project folders or read scope changed." in notice
        assert "Added:" in notice and "Removed:" in notice
        assert composer_echo(notice) == "/excerpt 1"
        assert not any("hit" in row or row.get("structuredContent", {}).get("ranking")
                       for row in documents()[before_narrowing:])
        assert refusals(documents()) == expected
        (rendezvous / "scope-change.txt").write_text(notice, encoding="utf-8")

        key(win32con.VK_F2)
        expected.append("workbench_search_unavailable")
        await_receipt(lambda rows: refusals(rows) == expected, "The removed passage was still selectable")
        run("/more", "Search before selecting a passage")
        expected.append("workbench_search_unavailable")
        await_receipt(lambda rows: refusals(rows) == expected, "Missing continuation refusal")
        assert not any("hit" in row for row in documents()[before_narrowing:])

        before_preview = len(documents())
        run("/preview", "Outgoing preview")
        preserved = await_receipt(
            lambda rows: next((row["result"]["outcome"]["request"] for row in rows[before_preview:]
                               if row.get("status") == "turn_prepared"
                               and row["result"]["outcome"]["status"] == "ready"), None),
            "The draft could not be previewed after narrowing its read scope",
        )
        assert preserved["prompt"] == before_drop["prompt"]
        assert refusals(documents()) == expected, refusals(documents())
        key(win32con.VK_F10)
        if child.wait(timeout=10):
            raise RuntimeError("The console failed to close")
        assert saved_modes == (stdin.GetConsoleMode(), screen.GetConsoleMode())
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
    fixture_client_image(client, Path(control).resolve(strict=True).parent)
    if len(sys.argv) == 6:
        exercise(client, control, source, Path(rendezvous))
    else:
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = 0
        subprocess.run([sys.executable, "-B", __file__, *sys.argv[1:], "terminal"],
                       creationflags=subprocess.CREATE_NEW_CONSOLE, startupinfo=startup,
                       check=True, timeout=145)
