# SPDX-License-Identifier: Apache-2.0
"""Capture scoped Search and Records JSON replies from the fixture's Win32 console."""
import argparse
import os
import subprocess
import sys
import traceback
from pathlib import Path

import win32con
import win32console

from console import fixture_client_image, key, wait_for


RECORDS_MORE_LABEL = (
    Path(__file__).resolve().parents[2]
    / "crates/airkctl/src/cli/workbench/chat/live/records-more-label.txt"
)


def capture(client, control, source, query, output, *project_indexes,
            records_loaded=None, continue_records=False, opening=None):
    screen = win32console.GetStdHandle(win32console.STD_ERROR_HANDLE)
    screen.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, 39, 15))
    screen.SetConsoleScreenBufferSize(win32console.PyCOORDType(120, 36))
    screen.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, 119, 35))
    folders = {"SYSTEMROOT", "WINDIR", "COMSPEC", "TEMP", "TMP"}
    environment = {name: value for name, value in os.environ.items() if name.upper() in folders}
    arguments = [client, "--service-runtime-dir", control, "--root", source]
    if project_indexes:
        project, *indexes = project_indexes
        arguments += ["--project", project]
    arguments += ["workbench", "--adapter", "claude", "--edit-mode", "ask-before-editing", "--output", "json"]
    if project_indexes:
        for index in indexes:
            arguments += ["--index", index]
    with Path(output).open("xb") as lane:
        child = subprocess.Popen(
            arguments,
            stdout=lane,
            env=environment,
        )
        try:
            if not project_indexes:
                wait_for(child, 120, "Fictional Project")
                key(ord("3"), "3")
                key(win32con.VK_F2)
            frame = wait_for(child, 120, "Intended write folder")
            if opening:
                Path(opening).write_text(frame, encoding="utf-8")
            command = query if project_indexes else "/search " + query
            for char in command:
                key(0 if project_indexes else ord(char.upper()), char)
            wait_for(child, 120, "> " + command)
            key(win32con.VK_F2)
            if project_indexes and not query.startswith("/search "):
                marker = None
                if records_loaded is not None:
                    more = RECORDS_MORE_LABEL.read_text(encoding="utf-8").rstrip()
                    marker = f"{records_loaded} loaded. {more}"
                wait_for(child, 120, marker, heading="Records", empty_composer=True)
                if continue_records:
                    for char in "/records more":
                        key(0, char)
                    wait_for(child, 120, "> /records more")
                    key(win32con.VK_F2)
                    wait_for(child, 120, "No records were returned.", heading="Records", empty_composer=True)
            else:
                wait_for(child, 120, "Indexed passages")
            key(win32con.VK_F10)
            if child.wait(timeout=10):
                raise RuntimeError("Workbench console failed to close")
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=10)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("client")
    parser.add_argument("control")
    parser.add_argument("source")
    parser.add_argument("query")
    parser.add_argument("output")
    parser.add_argument("project_indexes", nargs="*")
    parser.add_argument("--records-loaded", type=int)
    parser.add_argument("--continue-records", action="store_true")
    parser.add_argument("--opening", help="save the first Workbench screen in this file")
    parser.add_argument("--terminal", action="store_true")
    args = parser.parse_args()
    if args.continue_records and args.records_loaded is None:
        parser.error("--continue-records requires --records-loaded")
    fixture_client_image(args.client, Path(args.control).resolve(strict=True).parent)
    if args.terminal:
        try:
            capture(args.client, args.control, args.source, args.query, args.output,
                    *args.project_indexes, records_loaded=args.records_loaded,
                    continue_records=args.continue_records, opening=args.opening)
        except Exception:
            Path(args.output + ".failure").write_text(traceback.format_exc(), encoding="utf-8")
            raise
    else:
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = 0
        try:
            subprocess.run(
                [sys.executable, "-B", __file__, *sys.argv[1:], "--terminal"],
                creationflags=subprocess.CREATE_NEW_CONSOLE,
                startupinfo=startup,
                check=True,
                timeout=75,
            )
        except subprocess.CalledProcessError:
            failure = Path(args.output + ".failure")
            if failure.is_file():
                print(failure.read_text(encoding="utf-8"), file=sys.stderr)
            raise
