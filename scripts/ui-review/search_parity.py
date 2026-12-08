# SPDX-License-Identifier: Apache-2.0
"""Capture scoped Search and Records JSON replies from the fixture's Win32 console."""
import json
import os
import subprocess
import sys
import traceback
from pathlib import Path

import win32con
import win32console

from console import fixture_client_image, key, wait_for


def record_continuation(output):
    with Path(output).open(encoding="utf-8") as lane:
        packets = [json.loads(line) for line in lane]
    pages = [packet["structuredContent"]["result"] for packet in packets
             if packet.get("structuredContent", {}).get("schema") == "airk.workbench.read-work-list/2"]
    if len(pages) != 1:
        raise RuntimeError("Expected exactly one Records reply before continuing")
    cursor = pages[0].get("next_cursor")
    if not isinstance(cursor, str) or not cursor or any(char.isspace() for char in cursor):
        raise RuntimeError("The first Records reply did not supply a usable cursor")
    return cursor


def capture(client, control, source, query, output, *project_indexes, continue_records=False):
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
            wait_for(child, 120, "Intended write folder")
            command = query if project_indexes else "/search " + query
            for char in command:
                key(0 if project_indexes else ord(char.upper()), char)
            wait_for(child, 120, "> " + command)
            key(win32con.VK_F2)
            if project_indexes:
                wait_for(child, 120, '"disclosure": "full_text"', heading="Records", empty_composer=True)
                if continue_records:
                    cursor = record_continuation(output)
                    for char in command + " --cursor " + cursor:
                        key(0, char)
                    # The composer shows the tail once the command exceeds its width.
                    wait_for(child, 120, cursor[-40:])
                    key(win32con.VK_F2)
                    wait_for(child, 120, '"next_cursor": null', heading="Records", empty_composer=True)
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
    arguments = sys.argv[1:]
    fixture_client_image(arguments[0], Path(arguments[1]).resolve(strict=True).parent)
    if arguments[-1] == "--terminal":
        terminal_args = arguments[:-1]
        continue_records = terminal_args[-1] == "--continue-records"
        if continue_records:
            terminal_args.pop()
        try:
            capture(*terminal_args, continue_records=continue_records)
        except Exception:
            Path(arguments[4] + ".failure").write_text(traceback.format_exc(), encoding="utf-8")
            raise
    else:
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = 0
        try:
            subprocess.run(
                [sys.executable, "-B", __file__, *arguments, "--terminal"],
                creationflags=subprocess.CREATE_NEW_CONSOLE,
                startupinfo=startup,
                check=True,
                timeout=75,
            )
        except subprocess.CalledProcessError:
            failure = Path(arguments[4] + ".failure")
            if failure.is_file():
                print(failure.read_text(encoding="utf-8"), file=sys.stderr)
            raise
