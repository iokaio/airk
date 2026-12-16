# SPDX-License-Identifier: Apache-2.0
"""Capture the visible cells of a fresh, hidden Win32 console on the fixture service."""
import ctypes
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

import psutil
import win32console
import win32con
import win32file


KEY_INTERVAL_SECONDS = 0.1
_next_key_at = 0.0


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


def composer_echo(frame):
    for row in reversed(frame.splitlines()):
        entry = row.strip().removeprefix("▌ ")
        if entry == ">":
            return ""
        if entry.startswith("> "):
            return entry[2:]
    return None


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
        cleared = not empty_composer or composer_echo(frame) in ("", "Type a prompt or / for commands")
        observed = marker(frame) if callable(marker) else marker is None or marker in frame
        if title_matches and observed and cleared:
            return frame
        if child.poll() is not None:
            raise RuntimeError(f"Console exited with {child.returncode}: {frame}")
        time.sleep(0.04)
    raise TimeoutError(f"Expected {marker!r} in {frame!r}")


def key_records(code, character, control_state):
    if character.isprintable():
        mapping = ctypes.windll.user32.VkKeyScanW(ord(character))
        if mapping & 0xff != 0xff:
            code = mapping & 0xff
    scan = ctypes.windll.user32.MapVirtualKeyW(code, 0)
    for down in (True, False):
        record = win32console.PyINPUT_RECORDType(win32console.KEY_EVENT)
        record.KeyDown = down
        record.RepeatCount = 1
        record.VirtualKeyCode = code
        record.VirtualScanCode = scan
        record.Char = character
        record.ControlKeyState = control_state
        yield record


def write_input(records):
    global _next_key_at
    remaining = _next_key_at - time.monotonic()
    if remaining > 0:
        time.sleep(remaining)
    stream = win32console.GetStdHandle(win32console.STD_INPUT_HANDLE)
    stream.WriteConsoleInput(records)
    _next_key_at = time.monotonic() + KEY_INTERVAL_SECONDS


def key(code, character="\0", control_state=0):
    write_input(list(key_records(code, character, control_state)))


def paste_input(text):
    """Send a single input burst for an explicit paste test."""
    write_input([record for character in text for record in key_records(0, character, 0)])


def type_and_observe(child, width, text, *, prefix="", interval=0.0):
    """Type into the displayed composer and wait for each printable edit."""
    for length, letter in enumerate(text, 1):
        key(0, letter)
        if not letter.isspace() or interval:
            entered = (prefix + text[:length]).rstrip()
            next_key_at = time.monotonic() + interval

            def visible(frame):
                if time.monotonic() < next_key_at:
                    return False
                composer = composer_echo(frame) or ""
                if len(entered) <= 32:
                    return composer == entered
                return composer.endswith(entered[-32:])

            wait_for(child, width, visible)


def submit_typed(child, width, text, *, interval=0.0):
    type_and_observe(child, width, text, interval=interval)
    key(win32con.VK_RETURN if text.startswith("/") else win32con.VK_F2)


def fixture_service(child, client, control, service_id):
    """Return the verified service process for this driver's disposable console."""
    root = Path(control).resolve(strict=True).parent
    image = fixture_client_image(client, root)
    console = psutil.Process(child.pid)
    service = psutil.Process(int(service_id))
    args = service.cmdline()[1:]
    if (console.ppid() != os.getpid() or not Path(console.exe()).samefile(image)
            or not Path(service.exe()).samefile(image.parent / "airksvc.exe")
            or "--fixture-i4-root" not in args
            or Path(args[args.index("--fixture-i4-root") + 1]).resolve(strict=True) != root
            or "--runtime-dir" not in args
            or Path(args[args.index("--runtime-dir") + 1]).resolve(strict=True) != root / "state"):
        raise ValueError("Expected this console and the verified disposable I4 service")
    return service


def search_while_service_is_held(child, client, control, width, command, service_id):
    """Observe Search progress while the exact disposable service cannot reply."""
    service = fixture_service(child, client, control, service_id)
    type_and_observe(child, width, command)
    service.suspend()
    try:
        key(win32con.VK_RETURN)
        frame = wait_for(child, width, "Searching…")
        if "Indexed passages" in frame:
            raise AssertionError("Search showed its result while the reply was held")
        return frame
    finally:
        service.resume()


def capture(client, control, source, output, catalog_root, width, explicit):
    handle = win32console.GetStdHandle(win32console.STD_ERROR_HANDLE)
    handle.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, 39, 15))
    handle.SetConsoleScreenBufferSize(win32console.PyCOORDType(width, 36))
    handle.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, width - 1, 35))
    launch = [client, "--service-runtime-dir", control, "--root", source, "workbench"]
    if explicit:
        launch.append("--console")
    label = f"console-{'explicit' if explicit else 'default'}-{width}"
    evidence_lane = output / "raw" / f"{label}-events.jsonl"
    with evidence_lane.open("xb") as events:
        child = subprocess.Popen([*launch, "--output", "json"], stdout=events)
    try:
        def save(name, marker, *, heading=None):
            text = wait_for(child, width, marker, heading=heading)
            filename = f"{label}-{name}.txt"
            (output / "raw" / filename).write_text(text, encoding="utf-8")
            if name == "scope":
                text = public_scope(text, source, catalog_root, width, "combined2")
            (output / filename).write_text(text, encoding="utf-8")
            return text

        save("picker", "Fictional Project", heading="Project picker")
        type_and_observe(child, width, "3")
        key(win32con.VK_RETURN)
        save("scope", "Intended write folder", heading="Projects and scope")
        key(win32con.VK_F1)
        save("commands", "Type to filter commands", heading="Commands")
        key(win32con.VK_ESCAPE)
        wait_for(child, width, "Intended write folder", heading="Projects and scope")
        held_service = os.environ.get("AIRK_TEST_UI_HELD_SEARCH_SERVICE")
        if held_service:
            pending = search_while_service_is_held(
                child, client, control, width, "/search settlement", held_service)
            (output / f"{label}-search-pending.txt").write_text(pending, encoding="utf-8")
        else:
            submit_typed(child, width, "/search settlement")
        result = save("search", "Indexed passages", heading="Search")
        if "Query: settlement" not in result or "Searching…" in result:
            raise AssertionError("Search progress did not settle to the submitted query")
        submit_typed(child, width, "/excerpt 1")
        excerpt = save("excerpt", "Lines 1–1", heading="Evidence")
        rows = map(json.loads, evidence_lane.read_bytes().split(b"\n")[:-1])
        readback = next(row for row in rows if isinstance(row, dict) and "hit" in row and "origin" in row)
        if ("api/relationship.ts" not in excerpt
                or readback["origin"]["source_relative_path"] != "api/relationship.ts"
                or "ledger.lookup('settlement')" not in readback["hit"]["text"]):
            raise AssertionError("The visible excerpt and native receipt did not retain the indexed relationship")
        key(win32con.VK_F10)
        if child.wait(timeout=12):
            raise RuntimeError("console exited unsuccessfully")
    finally:
        if child.poll() is None:
            child.kill()
            child.wait(timeout=10)


def capture_held_stop(client, control, source, output, project, width):
    installation = Path(control).resolve(strict=True).parent
    fixture_client_image(client, installation)
    profile = installation / "tmp"
    events_path = output / "held-stop-events.jsonl"
    handle = win32console.GetStdHandle(win32console.STD_ERROR_HANDLE)
    handle.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, 39, 15))
    handle.SetConsoleScreenBufferSize(win32console.PyCOORDType(width, 36))
    handle.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, width - 1, 35))

    def frame(label, text):
        with (output / "held-stop.txt").open("a", encoding="utf-8") as receipt:
            print(f"{label} · {width} columns\n{text}", file=receipt)

    def slash(text, marker):
        submit_typed(child, width, text)
        return wait_for(child, width, marker, empty_composer=True)

    def read_turn():
        lines = events_path.read_bytes().split(b"\n")[:-1]
        return next((row["turn"] for row in map(json.loads, reversed(lines))
                     if isinstance(row, dict) and row.get("status") in {"turn", "turn_read"}), {})

    args = [client, "--fixture-hold-interrupt", "workbench", "--console", "--project", project,
            "--adapter", "claude", "--edit-mode", "read-only", "--output", "json"]
    with events_path.open("xb") as events:
        child = subprocess.Popen(args, cwd=source, stdout=events)
    try:
        wait_for(child, width, "Getting started")
        frame("Search submitted by typed Enter", slash("/search boundaryneedle", "Indexed passages"))
        slash("/draft Check the indexed policy.", "Outgoing preview")
        slash("/evidence add 1", "Included evidence: 1")
        review = slash("/send", "Type SEND")
        challenge = re.search(r"Type SEND ([0-9a-f]{8})", review)
        if not challenge:
            raise AssertionError("No live Send challenge in the verified I4 fixture")
        submit_typed(child, width, "SEND " + challenge[1])
        agent_receipt = profile / "held-console-agent.json"

        def vendor_running(_):
            turn = read_turn()
            return (turn.get("phase") == "admitted" and turn.get("stop_status") == "running"
                    and agent_receipt.is_file())

        running = wait_for(child, width, vendor_running)
        agent = psutil.Process(json.loads(agent_receipt.read_text(encoding="utf-8"))["process_id"])
        if Path(agent.exe()).resolve(strict=True) != Path(client).resolve(strict=True):
            raise AssertionError("The active agent was not the I4 executable")
        frame("Agent running", running)

        key(ord("C"), "\x03", 8)
        message = wait_for(child, width, "Stop requested.")
        if child.poll() is not None:
            raise AssertionError("Ctrl+C closed the console while stopping")
        frame("First Ctrl+C left the console open", message)

        def terminal_turn(_):
            turn = read_turn()
            return (turn.get("phase") == "terminal" and turn.get("stop_status") == "stopped"
                    and turn.get("terminal_kind") == "cancelled")

        settled = wait_for(child, width, terminal_turn)
        if (profile / "held-console-interrupt-received").read_bytes() != b"one matching interrupt":
            raise AssertionError("The I4 agent did not receive its matching interrupt")
        try:
            agent.wait(timeout=8)
        except psutil.NoSuchProcess:
            pass
        frame("Native turn settled, agent process exited", settled)

        start = time.monotonic()
        key(ord("C"), "\x03", 8)
        exit_notice = wait_for(child, width, "Press Ctrl+C again within two seconds")
        if child.poll() is not None or time.monotonic() - start >= 2:
            raise AssertionError("The first idle Ctrl+C did not leave a two-second repeat window")
        key(ord("C"), "\x03", 8)
        if child.wait(timeout=6) != 0:
            raise AssertionError("The second idle Ctrl+C did not exit cleanly")
        frame("Second idle Ctrl+C exited cleanly", exit_notice)
    except Exception:
        import traceback
        (output / "held-stop-failure.txt").write_text(traceback.format_exc(), encoding="utf-8")
        last = re.sub(r"(?i)(SEND )[0-9a-f]{8}", r"\1[challenge]", cells(width, 36))
        frame("Last fixture frame before failure", last)
        raise
    finally:
        if child.poll() is None:
            child.terminate()
            child.wait(timeout=10)


if __name__ == "__main__" and sys.argv[1:2] == ["--held-stop"]:
    cli, state, source_root, destination, project = sys.argv[2:7]
    if len(sys.argv) == 8:
        capture_held_stop(cli, state, source_root, Path(destination), project, int(sys.argv[7]))
    else:
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = 0
        subprocess.run([sys.executable, "-B", __file__, *sys.argv[1:], "120"],
                       creationflags=subprocess.CREATE_NEW_CONSOLE, startupinfo=startup,
                       check=True, timeout=90)
elif __name__ == "__main__":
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
