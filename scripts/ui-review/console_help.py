# SPDX-License-Identifier: Apache-2.0
"""Verify release Help through the real Workbench console on a private I4 service."""
import os
from pathlib import Path
import re
import traceback
import subprocess
import sys

import win32con
import win32console

from console import fixture_client_image, key, wait_for


def check_help(client, control, source, project, receipt):
    screen = win32console.GetStdHandle(win32console.STD_ERROR_HANDLE)
    screen.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, 39, 15))
    screen.SetConsoleScreenBufferSize(win32console.PyCOORDType(120, 36))
    screen.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, 119, 35))
    folders = {"SYSTEMROOT", "WINDIR", "COMSPEC", "TEMP", "TMP"}
    environment = {name: value for name, value in os.environ.items() if name.upper() in folders}
    child = subprocess.Popen([
        str(client), "--service-runtime-dir", str(control), "--root", str(source),
        "--project", project, "workbench", "--console",
    ], cwd=source, env=environment)
    try:
        wait_for(child, 120, "Intended write folder")
        key(win32con.VK_F1)
        menu = wait_for(child, 120, "Type to filter commands", heading="Commands")
        key(win32con.VK_ESCAPE)

        def command(line, expected):
            for char in line:
                key(ord(char.upper()), char)
            wait_for(child, 120, "> " + line)
            key(win32con.VK_F2)
            return wait_for(child, 120, expected, heading="Help")

        help_home = command("/help", "Enter /help followed by a question")
        query = "find help before choosing a project"
        result = command("/help " + query, "How do I find a Workbench guide before setup?")
        numbered = re.search(r"(\d+)\.\s+How do I find a Workbench guide before setup\?", result)
        if not numbered:
            raise RuntimeError("The release guide was not numbered in the console result")
        guide = command("/help " + numbered.group(1), "The cited guide opens while no workspace is selected.")
        if "Find a guide before setup" not in guide or "Technical details" in guide:
            raise RuntimeError("The console did not show the expected readable release guide")
        empty = command("/help zimmu33 quixnvops blorptangled", "No guides match this question")
        with receipt.open('x', encoding='utf-8') as output:
            output.write(menu + help_home + result + guide + empty)
        key(win32con.VK_F10)
        if child.wait(timeout=10):
            raise RuntimeError("Workbench console failed to close")
    finally:
        if child.poll() is None:
            child.kill()
            child.wait(timeout=10)


if __name__ == "__main__":
    if len(sys.argv) not in (6, 7):
        raise SystemExit("usage: console_help.py CLI CONTROL SOURCE PROJECT RECEIPT")
    exe_path, control_path, source_path, project_id, receipt_path = sys.argv[1:6]
    control_dir = Path(control_path).resolve(strict=True)
    source_dir = Path(source_path).resolve(strict=True)
    client_path = fixture_client_image(exe_path, control_dir.parent)
    parent = Path(os.environ["AIRK_HELP_FIXTURE_PARENT"]).resolve(strict=True)
    if not (source_dir.is_relative_to(parent) and control_dir.is_relative_to(parent)):
        raise SystemExit("Expected the private I4 installation and fictional source under the same fixture parent")
    if not re.fullmatch(r"prj_[a-f0-9]{32}", project_id):
        raise SystemExit("Expected the private fixture's registered project ID")
    receipt = Path(receipt_path).resolve()
    root = (Path.cwd() / 'temp' / 'help').resolve(strict=True)
    if not receipt.is_relative_to(root) or not receipt.parent.is_dir() or receipt.exists():
        raise SystemExit('Expected a new receipt file under the checked Help output directory')
    if len(sys.argv) == 7 and sys.argv[-1] == "--terminal":
        try:
            check_help(client_path, control_dir, source_dir, project_id, receipt)
        except Exception:
            if not receipt.exists():
                with receipt.open('x', encoding='utf-8') as output:
                    output.write(traceback.format_exc())
            raise
    else:
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = 0
        subprocess.run([sys.executable, "-B", __file__, *sys.argv[1:], "--terminal"],
                       creationflags=subprocess.CREATE_NEW_CONSOLE, startupinfo=startup,
                       check=True, timeout=110)
