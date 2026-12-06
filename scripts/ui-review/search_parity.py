# SPDX-License-Identifier: Apache-2.0
"""Capture one Search JSON lane from the fixture's actual Win32 Workbench console."""
import os
import subprocess
import sys
import traceback
from pathlib import Path

import win32con
import win32console

from console import fixture_client_image, key, wait_for


def capture(client, control, source, query, output):
    screen = win32console.GetStdHandle(win32console.STD_ERROR_HANDLE)
    screen.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, 39, 15))
    screen.SetConsoleScreenBufferSize(win32console.PyCOORDType(120, 36))
    screen.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, 119, 35))
    folders = {"SYSTEMROOT", "WINDIR", "COMSPEC", "TEMP", "TMP"}
    environment = {name: value for name, value in os.environ.items() if name.upper() in folders}
    with Path(output).open("xb") as lane:
        child = subprocess.Popen(
            [client, "--service-runtime-dir", control, "--root", source, "workbench",
             "--adapter", "claude", "--edit-mode", "ask-before-editing", "--output", "json"],
            stdout=lane,
            env=environment,
        )
        try:
            wait_for(child, 120, "Fictional Project")
            key(ord("3"), "3")
            key(win32con.VK_F2)
            wait_for(child, 120, "Intended write folder")
            command = "/search " + query
            for char in command:
                key(ord(char.upper()), char)
            wait_for(child, 120, "> " + command)
            key(win32con.VK_F2)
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
        try:
            capture(*arguments[:-1])
        except Exception:
            Path(arguments[-2] + ".failure").write_text(traceback.format_exc(), encoding="utf-8")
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
            failure = Path(arguments[-1] + ".failure")
            if failure.is_file():
                print(failure.read_text(encoding="utf-8"), file=sys.stderr)
            raise
