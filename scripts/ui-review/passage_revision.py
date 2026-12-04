# SPDX-License-Identifier: Apache-2.0
"""Run the console while its private I4 owner changes an index and a window grant."""
import json
from pathlib import Path
import subprocess
import sys
import time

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
    with lane_path.open("wb") as lane:
        child = subprocess.Popen([client, "--service-runtime-dir", control, "--root", source, "workbench", "--output", "json"], stdout=lane)
    try:
        def run(line, expected):
            for ch in line:
                key(ord(ch.upper()), ch)
            wait_for(child, 120, "> " + line)
            key(win32con.VK_F2)
            return wait_for(child, 120, expected)

        wait_for(child, 120, "Fictional Project")
        key(ord("3"), "3")
        key(win32con.VK_F2)
        wait_for(child, 120, "Intended write folder")
        run("/search settlement", "Indexed passages")
        observe(child, rendezvous, "publication")
        run("/excerpt 1", "An index publication changed")
        run("/evidence add 1", "Search before selecting a passage")
        # A fresh canonical search can reuse only the retained query after invalidation.
        refreshed = run("/search", "Indexed passages")
        if "Query: settlement" not in refreshed:
            raise ValueError("The original query was not retained across publication invalidation")
        observe(child, rendezvous, "scope")
        run("/excerpt 1", "Workbench response")
        run("/more", "Search before selecting a passage")
        rows = [json.loads(line) for line in lane_path.read_text(encoding="utf-8").splitlines() if line]
        failures = [row["code"] for row in rows if isinstance(row, dict) and "code" in row]
        if len(failures) != 4 or failures[0:2] != ["workbench_publication_changed", "workbench_search_unavailable"] or failures[-1] != "workbench_search_unavailable":
            raise ValueError("Unexpected refusal codes " + repr(failures))
        (rendezvous / "scope-refusal.txt").write_text(failures[2], encoding="utf-8")
        key(win32con.VK_F10)
        if child.wait(timeout=10):
            raise RuntimeError("The console failed to close")
    except Exception:
        (rendezvous / "failure.txt").write_text(cells(120, 36), encoding="utf-8")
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
