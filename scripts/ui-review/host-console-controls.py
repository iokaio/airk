# SPDX-License-Identifier: Apache-2.0
"""Drive the AIRK terminal against the owned I4 service in a hidden Windows console."""
import json
import os
from pathlib import Path
import subprocess
import sys
import time

import win32con
import win32console

from console import fixture_client_image, key, wait_for


def verify(client, control, source, project, index, recorded_session, output):
    width = 120
    terminal = win32console.GetStdHandle(win32console.STD_ERROR_HANDLE)
    terminal.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, 39, 15))
    terminal.SetConsoleScreenBufferSize(win32console.PyCOORDType(width, 36))
    terminal.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, width - 1, 35))
    arguments = [client, "--service-runtime-dir", control, "--root", source, "--project", project,
                 "workbench", "--index", index, "--adapter", "claude", "--edit-mode", "ask-before-editing"]
    environment = {key_: value for key_, value in os.environ.items()
                   if key_.upper() in {"SYSTEMROOT", "WINDIR", "COMSPEC", "TEMP", "TMP"}}
    observations = []
    failure = None
    start = time.monotonic()
    child = subprocess.Popen(arguments, env=environment)
    try:
        def observe(name, marker, heading=None, empty_composer=False):
            frame = wait_for(child, width, marker, heading=heading, empty_composer=empty_composer)
            observations.append({"name": name, "frame": frame})
            return frame

        def type_text(text):
            for character in text:
                key(0, character)

        def submit(command):
            type_text(command)
            wait_for(child, width, "> " + command)
            key(win32con.VK_F2)

        observe("Open the scoped console", "Intended write folder")
        key(win32con.VK_F1)
        observe("Open the named task chooser", "Type to find a task by name.", "Workbench tasks")
        type_text("witnessed")
        observe("Filter the task chooser", "Browse or open a witnessed QA run", "Workbench tasks")
        key(win32con.VK_ESCAPE)
        submit("/case open")
        observe("Open empty witnessed-run chooser", "No witnessed runs are available in this session")
        submit("/trail")
        observe("Explain missing recording", "There is no current recording to read.")
        submit("/trail " + recorded_session)
        activity = observe("Explain recorded commands and limited capture", "Recording reached its size limit", empty_composer=True)
        assert "Command completed successfully" in activity and recorded_session not in activity
        submit("/help commands")
        observe("Open optional command reference", "Workbench command reference")
        key(win32con.VK_NEXT)
        observe("Page command reference", "PgUp/PgDn")
        key(win32con.VK_PRIOR)
        submit("/help index a folder")
        observe("Ask Help in plain words", "Search results")
        submit("/help 1")
        guide = observe("Open named Help guide", "AIRK 1.9.0", empty_composer=True)
        assert "Search results" not in guide
        submit("/transfer")
        observe("Open the named transfer menu", "Choose a record type by number.")
        submit("/transfer export 3")
        observe("Preview decision export", "Records eligible for export: 0")
        submit("/map components")
        observe("Read selected session map", "Session map")
        submit("/search wb_probe")
        observe("Show real indexed passages", "Indexed passages")
        observe("Label the scoped indexed version", "Indexed version")
        export = Path(source) / "probe-export.json"
        type_text("/export " + str(export))
        wait_for(child, width, export.name)
        key(win32con.VK_F2)
        observe("Export exact search result", "Saved the complete result to")
        with export.open(encoding="utf-8") as retained:
            assert "wb_probe" in json.dumps(json.load(retained))
        submit("/evidence add 1")
        wait_for(child, width, "Type a prompt or / for commands", empty_composer=True)
        for command, marker in [
            ("/review new hold", "Local review draft"),
            ("/review subject Probe API sign-off", "Probe API sign-off"),
            ("/review first The draft claimed the probe was missing.", "The draft claimed the probe was missing."),
            ("/review second The indexed API contains wb_probe.", "The indexed API contains wb_probe."),
            ("/review basis Retained public API source", "Retained public API source"),
            ("/review author Local QA", "Local review draft"),
        ]:
            submit(command)
            wait_for(child, width, marker, empty_composer=True)
        submit("/review save")
        stage = observe("Review a decision with a retained source", "F2 confirms this save", empty_composer=True)
        assert "Indexed version" in stage and "1 citation" in stage
        key(win32con.VK_ESCAPE)
        observe("Cancel a reviewed save", "Local review draft", empty_composer=True)
        submit("/review save")
        observe("Review the unchanged decision before saving", "F2 confirms this save", empty_composer=True)
        key(win32con.VK_F2)
        saved = observe("Save a decision and show its real citation", "Decision saved. Open Records to find it again.", empty_composer=True)
        assert "api/probe.rs" in saved and "1 citation" in saved
        submit("/records --class review-note")
        observe("Find the saved decision in Records", "1  Review note", empty_composer=True)
        submit("/review reopen 1")
        observe("Reopen the saved decision", "Recorded by Local QA", empty_composer=True)
        submit("/review note")
        observe("Read the exact retained decision note", "Probe API sign-off", empty_composer=True)
        submit("/transfer export 6")
        observe("Review the available note for transfer", "1. Review note", empty_composer=True)
        bundle = Path(source) / "probe-records.json"
        type_text("/transfer save 1 | " + str(bundle))
        wait_for(child, width, bundle.name)
        key(win32con.VK_F2)
        transfer = observe("Save the reviewed note", "Exported record", empty_composer=True)
        assert "Exported record · Review note" in transfer
        with bundle.open(encoding="utf-8") as retained:
            assert "Probe API sign-off" in json.dumps(json.load(retained))
        type_text("/transfer import 6 | " + str(bundle))
        wait_for(child, width, bundle.name)
        key(win32con.VK_F2)
        imported = observe("Review the note in the import preview", "Record 1", empty_composer=True)
        assert "Record 1 · Review note · Eligible to import" in imported
        submit("/transfer cancel")
        observe("Cancel the import review", "Record transfer cancelled.", empty_composer=True)
        key(win32con.VK_F8)
        observe("Refuse Stop with no active turn", "There is no active turn to stop.")
        submit("/draft Explain the probe")
        preview = observe("Prepare the console draft", "Included in this packet", heading="Outgoing preview", empty_composer=True)
        assert "api/probe.rs" in preview
        key(win32con.VK_F10)
        if child.wait(timeout=10):
            raise RuntimeError("The private console did not close successfully.")
    except Exception as error:
        failure = str(error)
        raise
    finally:
        if child.poll() is None:
            child.kill()
            child.wait(timeout=10)
        with Path(output).open("x", encoding="utf-8") as receipt:
            json.dump({"command": arguments, "control": control, "pid": child.pid, "exit": child.returncode,
                       "width": width, "elapsed_seconds": time.monotonic() - start,
                       "observations": observations, "failure": failure}, receipt, ensure_ascii=False, indent=2)


if __name__ == "__main__":
    arguments = sys.argv[1:]
    fixture_client_image(arguments[0], Path(arguments[1]).resolve(strict=True).parent)
    if arguments[-1] == "--terminal":
        verify(*arguments[:-1])
    else:
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = 0
        subprocess.run([sys.executable, "-B", __file__, *arguments, "--terminal"],
                       creationflags=subprocess.CREATE_NEW_CONSOLE, startupinfo=startup, check=True, timeout=85)
