# SPDX-License-Identifier: Apache-2.0
"""Capture role journeys on the foreground console of the disposable I4 project."""
import json
import os
import re
from pathlib import Path
import subprocess
import sys
import uuid
import traceback
import time

import win32con

from console import cells, key, public_scope, wait_for
from console_theme import capture_width
from console_case import review_case
from console_read_boards import NAMES as READ_BOARDS, run_board


def save(view, width, directory, name, source=None, catalog=None):
    # Keep the untouched text private. Only the verified fixture folder can be projected.
    target = f"{name}-console-{width}"
    (directory / "raw" / (target + ".txt")).write_text(view, encoding="utf-8")
    if source:
        name_in_catalog = "Exporter" if name.startswith("06-") else "Manuscript"
        if "Intended write folder: " + name_in_catalog not in view or "This client can write elsewhere." not in view:
            raise ValueError("The reviewed write folder or its boundary warning is missing")
        public = public_scope(view, source, catalog, width, name_in_catalog)
    else:
        public = view
    if len(public.splitlines()) > 36 or any(len(row) > width for row in public.splitlines()):
        raise ValueError("Frame exceeds the observed viewport")
    (directory / (target + ".txt")).write_text(public, encoding="utf-8")
    # Wait until the independently decoded VT screen agrees with this Win32 text observation.
    marker = directory / "raw" / (target + ".rendered")
    (directory / "raw" / (target + ".capture")).touch()
    deadline = time.monotonic() + 15
    while not marker.is_file():
        if time.monotonic() >= deadline:
            raise RuntimeError("VT and Win32 visible cells did not agree for " + target)
        time.sleep(.025)


class Journey:
    def __init__(self, child, width, lane):
        self.child = child
        self.width = width
        self.lane = lane

    def command(self, command, marker, *, heading=None):
        for ch in command:
            key(0, ch)
        wait_for(self.child, self.width, "> " + command[-min(32, len(command)):] if len(command) <= 32 else command[-32:])
        key(win32con.VK_F2)
        return wait_for(self.child, self.width, marker, heading=heading)

    def confirm_management(self, action, marker):
        # Windows paste supplies a text-bearing Return. The following character
        # witnesses that the console consumed it before a separate physical F2.
        for ch in action:
            key(0, ch)
        key(win32con.VK_RETURN, "\r")
        key(0, "x")
        view = wait_for(self.child, self.width, "> " + action + "x", heading="Index management")
        if marker in view:
            raise AssertionError("Text-bearing Return confirmed an index action")
        key(win32con.VK_BACK)
        wait_for(self.child, self.width, "> " + action)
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
                self.command(f"/evidence add {n}", "Outgoing preview", heading="Outgoing preview")
                return
        raise ValueError(f"Native ranking for {query!r} is missing {path}")


def live_console_window(state, environment):
    observed = subprocess.run([os.environ["AIRK_UI_REVIEW_CONSOLE_OBSERVER"], "--ignored", "--nocapture", "--exact",
                               "combined_reads::ui_parity::console_management_window"],
                              capture_output=True, check=True, text=True, timeout=10,
                              env={**environment, "AIRK_UI_REVIEW_WINDOW_CONTROL": state})
    return re.search(r"^console-window ([a-f0-9]{32})$", observed.stdout, re.MULTILINE).group(1)


def exercise(client, state, catalog, boards, roots, indexes, directory, width):

    for board in boards:
        qa = board in {"09", "11"}
        payout = board in {"04", "05", "06"}
        project = "prj_" + ("71" if payout else "70") * 16
        source = roots[3 if payout else 1]
        command = [client, "--service-runtime-dir", state, "--root", source, "workbench", "--project", project,
                   "--adapter", "codex" if qa else "claude", "--edit-mode", "ask-before-editing", "--output", "json"]
        for index in (indexes[3:] if payout else indexes[:3]):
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
            if board == "11":
                review_case(run, lambda view: save(view, width, directory, "11-qa-reopen-receipt"))
                key(win32con.VK_F10)
                if child.wait(timeout=12):
                    raise RuntimeError("Console exited unsuccessfully")
                continue
            if board in READ_BOARDS:
                frame = run_board(run, board)
                save(frame, width, directory, READ_BOARDS[board],
                     source if board == "06" else None, catalog)
                if board == "04" and width == 80:
                    # Both widths see the original unpublished member. Only the last
                    # viewport changes this service's durable index state.
                    before = live_console_window(state, environment)
                    run.command("/index-setup 1", "Opens index management for Payments spec")
                    run.confirm_management("resume", "Indexing resumed.")
                    run.confirm_management("queue", "Coverage: complete")
                    restored = wait_for(child, width, "Query: settlement date")
                    after = live_console_window(state, environment)
                    if before == after:
                        raise ValueError("The returned query reused the old WindowScope")
                    hits = list(run.ranked_hits())
                    if not any(item["citation"]["path"] == "Payments.xlsx" for _, item in hits):
                        raise ValueError("Returned query did not include the newly published Payments workbook")
                    if "COMPLETE" not in restored or "PARTIAL COVERAGE" in restored:
                        raise ValueError("Returned Search did not reacquire all three members")
                key(win32con.VK_F10)
                if child.wait(timeout=12):
                    raise RuntimeError("Console exited unsuccessfully")
                continue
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
                wait_for(child, width, "Type to filter", heading="Commands")
                for ch in "feedback":
                    key(0, ch)
                wait_for(child, width, "Showing 1")
                key(win32con.VK_RETURN)
                wait_for(child, width, "> /feedback")
                key(win32con.VK_ESCAPE)
            skill = "Qa" if qa else "Conflict investigation"
            run.command("/skill select " + skill, "Outgoing preview", heading="Outgoing preview")
            prompt = ("Run the two-scene export on the patched build and check both sentinels." if qa
                      else "Compare the contract, writer and QA-17. Which rule governs Cut scenes?")
            run.command("/draft " + prompt, "Outgoing preview", heading="Outgoing preview")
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
    if not boards or set(boards) - ({"01", "09", "11"} | READ_BOARDS.keys()):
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
        for width in (120, 80):
            for board in boards:
                capture_width([sys.executable, "-B", __file__, *sys.argv[1:4], board,
                               *sys.argv[5:], str(output), str(width)], output, width)


if __name__ == "__main__":
    main()
