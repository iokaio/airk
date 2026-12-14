# SPDX-License-Identifier: Apache-2.0
"""Capture the visible cells of a fresh, hidden Win32 console on the fixture service."""
import ctypes
import os
from pathlib import Path
import subprocess
import sys
import time

import win32console
import win32con
import win32file


def fixture_client_image(client, fixture_root):
    """Require the portable client in the same resolved I4 root as the caller's state."""
    image = Path(client).resolve(strict=True)
    if fixture_root.name != "i4" or image != fixture_root / "program" / "runtime" / "airk.exe":
        raise ValueError("Expected the portable client belonging to this I4 fixture")
    return image


def cells(width, height):
    # CONOUT$ follows the currently active alternate buffer.
    output = win32file.CreateFile("CONOUT$", win32con.GENERIC_READ, 3, None,
                                  win32con.OPEN_EXISTING, 0, None)
    try:
        return read_cells(output, width, height)
    finally:
        output.Close()


def read_cells(output, width, height):
    buf = ctypes.create_unicode_buffer(width * height)
    count = ctypes.c_ulong()
    ok = ctypes.windll.kernel32.ReadConsoleOutputCharacterW(
        ctypes.c_void_p(int(output)), buf, len(buf), 0, ctypes.byref(count))
    if not ok:
        raise ctypes.WinError()
    text = buf[:count.value]
    return "\n".join(text[n:n + width].rstrip() for n in range(0, len(text), width)).rstrip() + "\n"


def public_scope(raw, source, catalog_root, width, expected_name):
    """Repaint the one fixture path as a relative label in a separate console buffer."""
    rows = raw.splitlines()
    begin = next(i for i, row in enumerate(rows) if "│ Intended write folder: " in row)
    end = next(i for i in range(begin + 1, len(rows)) if "│ This client can write elsewhere." in rows[i])
    left = rows[begin].index("│ Intended write folder: ")
    # The region's right border separates its wrapped path from the coverage column.
    right = rows[begin].index("│", left + 1)
    values = [row[left + 2:right].rstrip() for row in rows[begin:end]]
    observed = "".join(values).removeprefix("Intended write folder: ")
    normal = lambda value: os.path.normcase(str(Path(value).resolve()).removeprefix("\\\\?\\"))
    relative = Path(normal(source)).relative_to(Path(normal(catalog_root))).as_posix()
    if observed == expected_name:
        return raw
    if normal(observed) != normal(source):
        raise ValueError("Rendered folder differs from the fixture's intended folder")
    label = "Intended write folder: fixture/" + relative
    capacity = right - left - 3
    for i in range(begin, end):
        section, label = label[:capacity], label[capacity:]
        rows[i] = rows[i][:left + 2] + section.ljust(right - left - 2) + rows[i][right:]
    if label:
        raise ValueError("Relative fixture label exceeds its original region")
    lines = rows
    screen = win32console.CreateConsoleScreenBuffer()
    try:
        screen.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, 39, 15))
        screen.SetConsoleScreenBufferSize(win32console.PyCOORDType(width, 36))
        for number, line in enumerate(lines):
            if line:
                screen.WriteConsoleOutputCharacter(line, win32console.PyCOORDType(0, number))
        return read_cells(screen, width, 36)
    finally:
        screen.Close()


def wait_for(child, width, marker, *, heading=None, empty_composer=False):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        frame = cells(width, 36)
        rows = frame.splitlines()
        title_matches = heading is None or (
            rows and (
                rows[0].strip() == heading
                or rows[0].strip().endswith(" / " + heading)
            )
        )
        cleared = not empty_composer or any("▌ > Type a prompt or / for commands" in row for row in rows)
        if title_matches and (marker is None or marker in frame) and cleared:
            return frame
        if child.poll() is not None:
            raise RuntimeError(f"Console exited with {child.returncode}: {frame}")
        time.sleep(0.04)
    raise TimeoutError(f"Expected {marker!r} in {frame!r}")


def key(code, character="\0"):
    record = win32console.PyINPUT_RECORDType(win32console.KEY_EVENT)
    record.KeyDown = True
    record.RepeatCount = 1
    if character.isprintable():
        mapping = ctypes.windll.user32.VkKeyScanW(ord(character))
        if mapping & 0xff != 0xff:
            code = mapping & 0xff
    record.VirtualKeyCode = code
    record.VirtualScanCode = ctypes.windll.user32.MapVirtualKeyW(code, 0)
    record.Char = character
    stream = win32console.GetStdHandle(win32console.STD_INPUT_HANDLE)
    stream.WriteConsoleInput([record])
    record.KeyDown = False
    stream.WriteConsoleInput([record])


def capture(client, control, source, output, catalog_root, width, explicit):
    handle = win32console.GetStdHandle(win32console.STD_ERROR_HANDLE)
    handle.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, 39, 15))
    handle.SetConsoleScreenBufferSize(win32console.PyCOORDType(width, 36))
    handle.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, width - 1, 35))
    launch = [client, "--service-runtime-dir", control, "--root", source, "workbench"]
    if explicit:
        launch.append("--console")
    label = f"console-{'explicit' if explicit else 'default'}-{width}"
    child = subprocess.Popen(launch)
    try:
        def save(name, marker, *, heading=None):
            text = wait_for(child, width, marker, heading=heading)
            filename = f"{label}-{name}.txt"
            (output / "raw" / filename).write_text(text, encoding="utf-8")
            if name == "scope":
                text = public_scope(text, source, catalog_root, width, "combined2")
            (output / filename).write_text(text, encoding="utf-8")
        save("picker", "Fictional Project", heading="Project picker")
        key(ord("3"), "3")
        key(win32con.VK_RETURN)
        save("scope", "Intended write folder", heading="Projects and scope")
        key(win32con.VK_F1)
        save("commands", "Type to filter commands", heading="Commands")
        key(win32con.VK_ESCAPE)
        for ch in "/search settlement":
            key(ord(ch.upper()), ch)
        wait_for(child, width, "> /search settlement")
        key(win32con.VK_RETURN)
        save("search", "Indexed passages", heading="Search")
        for ch in "/excerpt 1":
            key(ord(ch.upper()), ch)
        key(win32con.VK_F2)
        save("excerpt", '"hit":')
        key(win32con.VK_F10)
        if child.wait(timeout=12):
            raise RuntimeError("console exited unsuccessfully")
    finally:
        if child.poll() is None:
            child.kill()
            child.wait(timeout=10)


if __name__ == "__main__":
    cli, state, source_root, destination, catalog_root = sys.argv[1:6]
    fixture_client_image(cli, Path(state).resolve(strict=True).parent)
    if len(sys.argv) == 8:
        try:
            capture(cli, state, source_root, Path(destination), catalog_root, int(sys.argv[6]), sys.argv[7] == "explicit")
        except Exception:
            import traceback
            (Path(destination) / "console-failure.log").write_text(traceback.format_exc(), encoding="utf-8")
            raise
    else:
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = 0
        for columns in (120, 80):
            for selector in ("default", "explicit"):
                subprocess.run([sys.executable, "-B", __file__, *sys.argv[1:], str(columns), selector],
                               creationflags=subprocess.CREATE_NEW_CONSOLE, startupinfo=startup,
                               check=True, timeout=40)
