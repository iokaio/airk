# SPDX-License-Identifier: Apache-2.0
"""Capture the terminal Workbench's project picker from a private service.

capture-projects.mjs runs this while the disposable service is alive. The
maintained console drivers need their own inner process and role boards, so
this one only opens the picker and reuses their renderer.
"""
from pathlib import Path
import os
import queue
import sys
import threading
import time

import pyte
from winpty import PtyProcess

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "ui-review"))
from console_theme import render  # noqa: E402

COLUMNS, ROWS = 120, 30
F10 = "\x1b[21~"


def observe(argv, folder, theme, marker):
    """Return the settled screen once it shows the marker, or the last output of a finished run."""
    keep = {"SYSTEMROOT", "WINDIR", "COMSPEC", "TEMP", "TMP"}
    environment = {key: value for key, value in os.environ.items() if key.upper() in keep}
    environment["AIRK_WORKBENCH_THEME"] = theme
    screen = pyte.Screen(COLUMNS, ROWS)
    stream = pyte.Stream(screen)
    child = PtyProcess.spawn(argv, cwd=folder, env=environment, dimensions=(ROWS, COLUMNS), backend="0")
    chunks = queue.Queue()

    def receive():
        try:
            while True:
                chunks.put(child.read(65536))
        except (EOFError, OSError):
            chunks.put(None)

    threading.Thread(target=receive, daemon=True).start()
    deadline, found, ended = time.monotonic() + 30, False, False
    try:
        while time.monotonic() < deadline and not ended:
            try:
                chunk = chunks.get(timeout=.3)
            except queue.Empty:
                if found:
                    break
                continue
            if chunk is None:
                ended = True
            else:
                stream.feed(chunk)
            found = marker in " ".join(" ".join(screen.display).split())
        if not found:
            raise TimeoutError(f"The terminal did not show {marker!r}:\n" + "\n".join(screen.display))
        if not ended:
            child.write(F10)
            until = time.monotonic() + 10
            while child.isalive() and time.monotonic() < until:
                time.sleep(.05)
        return screen
    finally:
        child.close(force=True)


def main():
    client, control, folder, output, name, marker, *workbench = sys.argv[1:]
    if Path(control).parent.name != "i4":
        raise ValueError("The project console requires the disposable I4 fixture")
    for theme in ("dark", "light"):
        argv = [client, "--service-runtime-dir", control, "--root", folder, "workbench", "--console", *workbench]
        screen = observe(argv, folder, theme, marker)
        text = "\n".join(line.rstrip() for line in screen.display)
        private = [str(Path(folder)), str(Path(control).parent), str(Path.home())]
        if any(value.lower().removeprefix("\\\\?\\") in text.lower() for value in private):
            raise ValueError("The terminal shows a local path")
        render(screen, text, Path(output) / f"{name}-today-{theme}.png")
        (Path(output) / f"{name}-{theme}.txt").write_text(text + "\n", encoding="utf-8")
        proposal = Path(output) / f"{name}.proposal"
        if proposal.exists():
            rows = propose(screen, text.split("\n"), proposal.read_text(encoding="utf-8").split("\n"))
            render(screen, rows, Path(output) / f"{name}-proposed-{theme}.png")


def propose(screen, rows, lines):
    """Put the proposed lines in the picker's panel, or in place of plain output, and keep each row's colors."""
    rows = rows + [""] * (ROWS - len(rows))
    panel = next((n for n, row in enumerate(rows) if "┌─ Projects" in row), None)
    if panel is None:
        first, last = 0, max(n for n, row in enumerate(rows) if row)
        drawn = lines
    else:
        first = panel + 1
        last = next(n for n, row in enumerate(rows) if "└" in row) - 1
        left, right = rows[first].index("│"), rows[first].rindex("│")
        if any(len(line) > right - left - 3 for line in lines):
            raise ValueError("A proposed line is wider than the panel")
        drawn = [rows[first][:left] + "│ " + line.ljust(right - left - 2) + "│" for line in lines]
    sources = [*range(first), *[min(first + n, last) for n in range(len(lines))], *range(last + 1, ROWS)]
    text = [*rows[:first], *drawn, *rows[last + 1:]]
    extra = len(sources) - ROWS
    blank = next(n for n in range(first + len(lines) + 1, len(text)) if not any(row.strip() for row in text[n:n + max(extra, 1)]))
    del sources[blank:blank + extra], text[blank:blank + extra]
    cells = [dict(screen.buffer[n]) for n in sources]
    for n, row in enumerate(cells):
        screen.buffer[n].clear()
        screen.buffer[n].update(row)
    return "\n".join(text)


if __name__ == "__main__":
    main()
