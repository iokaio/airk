# SPDX-License-Identifier: Apache-2.0
"""Drive the read-only leg of the real-turn gate in one private Win32 console."""
import json
from pathlib import Path
import re
import subprocess
import sys
import time

import win32con
import win32console

from console import cells, fixture_client_image, key, submit_typed, type_and_observe, wait_for


def run(cli, control, workspace, project, index, other_index, receipt, send_marker):
    image = fixture_client_image(cli, Path(control).resolve(strict=True).parent)
    width, height = 120, 36
    console = win32console.GetStdHandle(win32console.STD_ERROR_HANDLE)
    console.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, 39, 15))
    console.SetConsoleScreenBufferSize(win32console.PyCOORDType(width, height))
    console.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, width - 1, height - 1))
    output = Path(receipt)
    review = settled = records = opened = last_frame = None
    args = [image, "--service-runtime-dir", control, "workbench", "--console",
            "--project", project, "--index", index, "--index", other_index,
            "--adapter", "codex", "--edit-mode", "read-only",
            "--output", "json"]
    with output.with_suffix(".jsonl").open("xb") as traffic:
        child = subprocess.Popen(args, cwd=workspace, stdout=traffic)
    try:
        wait_for(child, width, "Getting started")
        submit_typed(child, width, "/draft Reply with READ_ONLY_GATE_OK and no other text. Do not use a tool or edit a file.")
        wait_for(child, width, "Outgoing preview", heading="Outgoing preview", empty_composer=True)
        submit_typed(child, width, "/send")
        review = wait_for(child, width, "Type SEND")
        challenge = re.search(r"Type SEND ([a-f0-9]{8})", review)
        if not challenge:
            raise AssertionError("The console did not produce one exact Send challenge")
        with Path(send_marker).open("x", encoding="utf-8") as pending:
            pending.write("codex-console\n")
        type_and_observe(child, width, "SEND " + challenge[1])
        key(win32con.VK_RETURN)
        deadline = time.monotonic() + 70
        while time.monotonic() < deadline:
            frame = cells(width, height)
            if ("Turn settled" in frame and "process stopped" in frame
                    and "READ_ONLY_GATE_OK" in frame and "Recorded activity is available" in frame):
                settled = frame
                break
            if child.poll() is not None:
                raise RuntimeError(f"Private terminal exited before settlement ({child.returncode})")
            time.sleep(0.05)
        if settled is None:
            raise TimeoutError("Read-only terminal turn did not complete and show the fixture answer")
        submit_typed(child, width, "/records")
        records = wait_for(child, width, lambda frame:
                           "1  Second member gate search" in frame and "Enter /record followed" in frame)
        submit_typed(child, width, "/record 1")
        opened = wait_for(child, width, lambda frame:
                          "Second member gate search" in frame and "Citations: 0" in frame)
        key(win32con.VK_F10)
        if child.wait(timeout=12):
            raise RuntimeError("The private terminal did not shut down cleanly")
    finally:
        if child.poll() is None:
            last_frame = cells(width, height)
            child.kill()
            child.wait(timeout=10)
        record = json.dumps({"review": re.sub(r"(SEND )[a-f0-9]{8}", r"\1[challenge]", review or ""),
                           "settled": settled, "records": records, "opened": opened,
                           "last_frame": re.sub(r"(SEND )[a-f0-9]{8}", r"\1[challenge]", last_frame or ""),
                           "exit": child.returncode}, ensure_ascii=False)
        with output.open("x", encoding="utf-8") as stream:
            stream.write(record + "\n")


if __name__ == "__main__":
    if sys.argv[1] == "--child":
        run(*sys.argv[2:])
    else:
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = 0
        subprocess.run([sys.executable, "-B", __file__, "--child", *sys.argv[1:]],
                       creationflags=subprocess.CREATE_NEW_CONSOLE, startupinfo=startup,
                       check=True, timeout=110)
