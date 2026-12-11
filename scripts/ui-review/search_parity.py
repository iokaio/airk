# SPDX-License-Identifier: Apache-2.0
"""Capture scoped Search and Records JSON replies from the fixture's Win32 console."""
import os
import subprocess
import sys
import traceback
from pathlib import Path

import win32con
import win32console

from console import fixture_client_image, key, wait_for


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
                loaded = 0 if continue_records else 1
                wait_for(child, 120, f"{loaded} loaded. More records available.", heading="Records", empty_composer=True)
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
