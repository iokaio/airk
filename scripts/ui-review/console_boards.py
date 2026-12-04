# SPDX-License-Identifier: Apache-2.0
"""Capture role journeys on the foreground console of the disposable I4 project."""
import json
import os
from pathlib import Path
import subprocess
import sys
import uuid
import traceback

import win32con
import win32console
from PIL import Image, ImageDraw, ImageFont

from console import cells, key, public_scope, wait_for


def render(text, width, attributes, destination):
    """Rasterize the observed console cells with the terminal mock's cell metrics."""
    palette = ("#0c0c0c", "#0037da", "#13a10e", "#3a96dd", "#c50f1f", "#881798",
               "#c19c00", "#cccccc", "#767676", "#3b78ff", "#16c60c", "#61d6d6",
               "#e74856", "#b4009e", "#f9f1a5", "#f2f2f2")
    image = Image.new("RGB", (width * 12, 36 * 24), palette[0])
    draw = ImageDraw.Draw(image)
    font = ImageFont.truetype(str(Path(os.environ["WINDIR"], "Fonts", "CascadiaMono.ttf")), 20)
    for y, line in enumerate(text.splitlines()):
        for x, ch in enumerate(line):
            attr = attributes[y * width + x]
            draw.rectangle((12*x, 24*y, 12*x+11, 24*y+23), fill=palette[(attr >> 4) & 15])
            draw.text((12*x, 24*y), ch, font=font, fill=palette[attr & 15])
    image.save(destination)


def save(view, width, directory, name, source=None, catalog=None):
    # Keep the untouched text private. Only the verified fixture folder can be projected.
    target = f"{name}-console-{width}"
    (directory / "raw" / (target + ".txt")).write_text(view, encoding="utf-8")
    public = public_scope(view, source, catalog, width) if source else view
    if len(public.splitlines()) > 36 or any(len(row) > width for row in public.splitlines()):
        raise ValueError("Frame exceeds the observed viewport")
    (directory / (target + ".txt")).write_text(public, encoding="utf-8")
    # CONOUT$ always refers to the active buffer, including the child's alternate screen.
    import ctypes
    import win32file
    output = win32file.CreateFile("CONOUT$", win32con.GENERIC_READ, 3, None, win32con.OPEN_EXISTING, 0, None)
    try:
        colors = (ctypes.c_ushort * (width * 36))()
        count = ctypes.c_ulong()
        if not ctypes.windll.kernel32.ReadConsoleOutputAttribute(ctypes.c_void_p(int(output)),
                colors, len(colors), 0, ctypes.byref(count)) or count.value != len(colors):
            raise ctypes.WinError()
        render(public, width, colors, directory / (target + ".png"))
    finally:
        output.Close()


class Journey:
    def __init__(self, child, width, lane):
        self.child = child
        self.width = width
        self.lane = lane

    def command(self, command, marker):
        for ch in command:
            key(0, ch)
        wait_for(self.child, self.width, "> " + command[-min(32, len(command)):] if len(command) <= 32 else command[-32:])
        key(win32con.VK_F2)
        return wait_for(self.child, self.width, marker)

    def documents(self):
        return [json.loads(line) for line in self.lane.read_bytes().splitlines() if line]

    def ranked_hits(self):
        result = next(row["structuredContent"] for row in reversed(self.documents())
                      if isinstance(row, dict) and "ranking" in row.get("structuredContent", {}))
        for n, item in enumerate(result["ranking"], 1):
            value = result
            for part in item["result_pointer"].strip("/").split("/"):
                value = value[int(part)] if isinstance(value, list) else value[part]
            yield n, value

    def attach(self, query, path):
        self.command("/search " + query, "Query: " + query)
        for n, value in self.ranked_hits():
            if value["citation"]["path"] == path:
                self.command(f"/evidence add {n}", "AIRK WORKBENCH  /  Outgoing preview")
                return
        raise ValueError(f"Native ranking for {query!r} is missing {path}")


def exercise(client, state, catalog, boards, roots, indexes, directory, width):
    screen = win32console.GetStdHandle(win32console.STD_ERROR_HANDLE)
    screen.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, 39, 15))
    screen.SetConsoleScreenBufferSize(win32console.PyCOORDType(width, 36))
    screen.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, width - 1, 35))

    for board in boards:
        qa = board == "09"
        project = "prj_" + "70" * 16
        source = roots[1]
        command = [client, "--service-runtime-dir", state, "--root", source, "workbench", "--project", project,
                   "--adapter", "codex" if qa else "claude", "--edit-mode", "ask-before-editing", "--output", "json"]
        for index in indexes[:3]:
            command.extend(["--index", index])
        lane = directory / "raw" / f"events-{board}-{width}.jsonl"
        # The role client receives Windows runtime folders and its isolated TEMP.
        # Provider credentials, profile selectors and per-user discovery paths stay out.
        allowed = {"SYSTEMROOT", "WINDIR", "COMSPEC", "TEMP", "TMP"}
        environment = {key: value for key, value in os.environ.items() if key.upper() in allowed}
        with lane.open("wb") as stream:
            child = subprocess.Popen(command, stdout=stream, env=environment)
        run = Journey(child, width, lane)
        try:
            intro = wait_for(child, width, "Intended write folder")
            if board == "01":
                save(intro, width, directory, "terminal-01-start", source, catalog)
                run.command("/search Manuscript DOCX", "Indexed passages")
                n = next(n for n, hit in run.ranked_hits()
                         if hit["citation"]["path"] == "export-contract.docx"
                         and "omits scenes marked Cut" in hit["text"])
                for offset in range(2, n + 1):
                    key(win32con.VK_DOWN)
                    wait_for(child, width, f"> {offset}  ")
                search = wait_for(child, width, "omits scenes marked Cut")
                save(search, width, directory, "terminal-02-search")
                key(win32con.VK_F1)
                wait_for(child, width, "Type to filter")
                for ch in "feedback":
                    key(0, ch)
                wait_for(child, width, "Showing 1")
                key(win32con.VK_RETURN)
                wait_for(child, width, "> /feedback")
                key(win32con.VK_ESCAPE)
            skill = "Qa" if qa else "Conflict investigation"
            run.command("/skill select " + skill, "AIRK WORKBENCH  /  Outgoing preview")
            prompt = ("Run the two-scene export on the patched build and check both sentinels." if qa
                      else "Compare the contract, writer and QA-17. Which rule governs Cut scenes?")
            run.command("/draft " + prompt, "AIRK WORKBENCH  /  Outgoing preview")
            sources = ([("two-scene fixture", "fixtures/two-scene.fixture.json"), ("BLUE HARBOR", "runs/qa-17.md"),
                        ("omits scenes marked Cut", "export-contract.docx")] if qa else
                       [("omits scenes marked Cut", "export-contract.docx"), ("Cut scene", "src/docx_writer.rs"),
                        ("BLUE HARBOR", "runs/qa-17.md")])
            for query, path in sources:
                run.attach(query, path)
            view = run.command("/evidence", "3 items")
            if qa:
                key(win32con.VK_DOWN)
                view = wait_for(child, width, "> 2  Selected")
            if "Ready preview" not in view or "/ 4096" not in view:
                raise ValueError("Expected the ready native attachment receipt on the role board")
            name = "09-qa-select-retest-evidence" if qa else "01-architect-open-conflict"
            save(view, width, directory, name)
            key(win32con.VK_F10)
            if child.wait(timeout=12):
                raise RuntimeError("Console exited unsuccessfully")
        finally:
            if child.poll() is None:
                (directory / "raw" / f"failure-{board}-{width}.txt").write_text(cells(width, 36), encoding="utf-8")
                child.kill()
                child.wait(timeout=10)


def main():
    client, state, catalog, selection = sys.argv[1:5]
    if Path(client).resolve().parent.parent != Path(state).resolve().parent or Path(state).parent.name != "i4":
        raise ValueError("Role console requires the paired disposable I4 fixture")
    roots, indexes = sys.argv[5:11], sys.argv[11:17]
    boards = selection.split(",")
    if not boards or set(boards) - {"01", "09"}:
        raise ValueError("Select a supported console board")
    if len(sys.argv) == 19:
        output = Path(sys.argv[17])
        try:
            exercise(client, state, catalog, boards, roots, indexes, output, int(sys.argv[18]))
        except Exception:
            (output / "raw" / "failure.log").write_text(traceback.format_exc(), encoding="utf-8")
            raise
    else:
        parent = Path("temp/wb-console-visual").resolve()
        batch = os.environ.get("AIRK_UI_REVIEW_CONSOLE_BATCH")
        if batch:
            output = Path(batch).resolve(strict=True)
            if output.parent != parent or not output.name.startswith("boards-") or list((output / "raw").iterdir()):
                raise ValueError("Console capture needs a fresh private workspace batch")
            if set(output.iterdir()) != {output / "raw"}:
                raise ValueError("Console capture would replace an existing observation")
        else:
            output = parent / ("boards-" + uuid.uuid4().hex)
            output.mkdir()
            (output / "raw").mkdir()
        print(output, flush=True)
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = 0
        for width in (120, 80):
            subprocess.run([sys.executable, "-B", __file__, *sys.argv[1:], str(output), str(width)],
                           startupinfo=startup, creationflags=subprocess.CREATE_NEW_CONSOLE,
                           check=True, timeout=150)


if __name__ == "__main__":
    main()
