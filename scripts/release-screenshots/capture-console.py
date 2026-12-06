# SPDX-License-Identifier: Apache-2.0
"""Capture the Workbench console for the fixture project through the ConPTY, pyte and Pillow driver."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "ui-review"))
import win32con  # noqa: E402
from console import key, wait_for  # noqa: E402
from console_boards import Journey, save  # noqa: E402
from console_theme import capture_width  # noqa: E402

WIDTH = 120
NAME = "airk-workbench-console.png"


def guard(frame, forbidden):
    visible = frame.casefold()
    if any(value.casefold() in visible for value in forbidden):
        raise AssertionError("The console shows another catalog entry or a private path; it was not captured")


def observe(client, source, directory, project_id, index_id, query, forbidden_file):
    forbidden = json.loads(Path(forbidden_file).read_text(encoding="utf-8"))
    lane = directory / "raw" / "events.jsonl"
    environment = {**os.environ, "AIRK_WORKBENCH_THEME": "dark", "TERM": "xterm-256color"}
    environment.pop("NO_COLOR", None)
    with lane.open("xb") as stream:
        child = subprocess.Popen(
            [client, "workbench", "--project", project_id, "--index", index_id, "--output", "json"],
            cwd=source, env=environment, stdout=stream)
    run = Journey(child, WIDTH, lane)
    try:
        frame = wait_for(child, WIDTH, "AIRK WORKBENCH")
        if "Select a project" in frame:
            key(win32con.VK_RETURN)
        project = wait_for(child, WIDTH, "Intended write folder")
        if "payout-demo-" not in project:
            raise AssertionError("The console did not open the fixture project")
        view = run.command("/search " + query, "Indexed passages")
        if "payout_export.py" not in view:
            raise AssertionError("The console search did not show the fixture result")
        guard(view, forbidden)
        save(view, WIDTH, directory, "workbench")
    finally:
        if child.poll() is None:
            child.terminate()
        child.wait(timeout=10)


def main():
    args = sys.argv[1:]
    if args[0] == "--observe":
        client, source, destination, project_id, index_id, query, forbidden_file = args[1:]
        observe(client, source, Path(destination), project_id, index_id, query, forbidden_file)
        return
    client, source, destination, project_id, index_id, query, forbidden_file, staging = args
    directory = Path(destination)
    (directory / "raw").mkdir(parents=True, exist_ok=False)
    capture_width([sys.executable, "-B", __file__, "--observe", client, source, destination, project_id, index_id,
                   query, forbidden_file], directory, WIDTH)
    shutil.copyfile(directory / f"workbench-console-{WIDTH}.png", Path(staging) / NAME)


if __name__ == "__main__":
    main()
