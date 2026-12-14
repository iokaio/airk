# SPDX-License-Identifier: Apache-2.0
"""Capture role journeys on the foreground console of the disposable I4 project."""
import hashlib
import json
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys
import uuid
import traceback
import time

import win32con
import win32console

from console import cells, fixture_client_image, key, public_scope, type_and_observe, wait_for
from console_theme import capture_width
from console_case import review_case
from console_turns import NAMES as TURN_BOARDS, exporter_checks, role_turn
from console_read_boards import NAMES as READ_BOARDS, run_board


def save(view, width, directory, name, source=None, catalog=None):
    # Keep the untouched text private. Only the verified fixture folder can be projected.
    target = f"{name}-console-{width}"
    (directory / "raw" / (target + ".txt")).write_text(view, encoding="utf-8")
    if source:
        name_in_catalog = "Exporter" if name.startswith(("06-", "terminal-03-")) else "Manuscript"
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
        if command.startswith("SEND "):
            type_and_observe(self.child, self.width, command)
        else:
            for ch in command:
                key(0, ch)
            wait_for(self.child, self.width, "> " + command if len(command) <= 32 else command[-32:])
        key(win32con.VK_F2)
        return wait_for(self.child, self.width, marker, heading=heading, empty_composer=True)

    def confirm_management(self, action, marker):
        # Windows paste supplies a text-bearing Return. The following character
        # witnesses that the console consumed it before a separate physical F2.
        type_and_observe(self.child, self.width, action)
        key(0, "\r")
        key(win32con.VK_F3)
        key(0, "x")
        view = wait_for(self.child, self.width, "> " + action + "x", heading="Index management")
        if marker in view:
            raise AssertionError("Text-bearing Return confirmed an index action")
        key(win32con.VK_BACK)
        wait_for(self.child, self.width, "> " + action)
        key(win32con.VK_F2)
        return wait_for(self.child, self.width, marker)

    def documents(self):
        return [json.loads(line) for line in self.lane.read_bytes().split(b"\n")[:-1] if line]

    def ranked_hits(self):
        result = next(row["structuredContent"] for row in reversed(self.documents())
                      if isinstance(row, dict) and "ranking" in row.get("structuredContent", {}))
        for n, item in enumerate(result["ranking"], 1):
            value = result
            for part in item["result_pointer"].strip("/").split("/"):
                value = value[int(part)] if isinstance(value, list) else value[part]
            yield n, value

    def attach(self, query, path, contains=None):
        self.command("/search " + query, "Query: " + query)
        for n, value in self.ranked_hits():
            if value["citation"]["path"] == path and (contains is None or contains in value["text"]):
                self.command(f"/evidence add {n}", "Outgoing preview", heading="Outgoing preview")
                return
        raise ValueError(f"Native ranking for {query!r} is missing {path}")


def observed_console_windows(path):
    ids = path.read_text(encoding="ascii").splitlines()
    if not ids or any(not re.fullmatch(r"[0-9a-f]{32}", value) for value in ids):
        raise AssertionError("Missing or malformed console window observations")
    return ids


def populated_roster(run, save):
    run.command("/draft Review the guide with two local reviewers.", "Outgoing preview")
    run.attach("All exports", "docs/compatibility.md")
    run.command("/subagents on", "Sub-agents", heading="Sub-agents")
    run.command("/subagents", "Allow sub-agents: On", heading="Sub-agents")
    screen = run.command("/send", "Type SEND")
    challenge = re.search(r"Type SEND ([0-9a-f]{8})", screen).group(1)
    run.command("SEND " + challenge, "Requests 1")
    frame = run.command("/subagents", "Needs you", heading="Sub-agents")
    assert "2 observed sub-agents" in frame and "Done" in frame and "Allow sub-agents: On" in frame
    roster = next(doc for doc in reversed(run.documents()) if isinstance(doc, list) and len(doc) == 2)
    assert {child["phase"] for child in roster} == {"terminal", "waiting_for_approval"}
    assert len({child["parent_click_id"] for child in roster}) == 1
    pending_child = next(child for child in roster if child["phase"] == "waiting_for_approval")
    permission = next(event for doc in reversed(run.documents()) if isinstance(doc, dict)
                      for event in doc.get("events", []) if event["kind"] == "permission_request")
    assert permission["child_id"] == pending_child["child_id"]
    index = roster.index(pending_child) + 1
    selected = f"> {index}  Claude Code · Needs you"
    if selected not in frame:
        key(win32con.VK_DOWN if index == 2 else win32con.VK_UP)
        frame = wait_for(run.child, run.width, selected, heading="Sub-agents")
    save(frame)
    deny = next(opt["choice_id"] for opt in permission["options"] if "deny" in opt["choice_id"].lower())
    run.command("/permission " + permission["permission_id"] + " " + deny, "Permission answer relayed.")
    run.command("/activity", "Turn settled")


def permission_frame(run, save):
    run.command("/draft Review the proposed edit to the compatibility guide.", "Outgoing preview")
    run.attach("All exports","docs/compatibility.md")
    screen=run.command("/send","Type SEND")
    challenge=re.search(r"Type SEND ([0-9a-f]{8})",screen).group(1)
    run.command("SEND "+challenge,"Requests 1")
    frame=run.command("/permission","Inside the intended write folder",heading="Permissions")
    assert "compatibility.md" in frame and "Ask before editing" in frame
    assert "Intended write folder: Manuscript" in frame and "This client can write elsewhere." in frame
    save(frame)
    event=next(e for doc in reversed(run.documents()) if isinstance(doc,dict) for e in doc.get("events",[])
               if e["kind"]=="permission_request")
    deny=next(opt["choice_id"] for opt in event["options"] if "deny" in opt["choice_id"].lower())
    run.command("/permission "+event["permission_id"]+" "+deny,"Permission answer relayed.")
    run.command("/activity","Turn settled")


def publish_exporter(client,state,exporter,environment):
    root = Path(exporter).resolve(strict=True)
    assert root.name == "source3"
    log = (root / "reviews/exporter-tests.txt").read_text(encoding="utf-8")
    assert "6 passed · exit 0" in log and log.count(" ... ok") == 6
    for path in ("src/csv.rs","reviews/candidate-v2.rs"):
        assert hashlib.sha256((root / path).read_bytes()).hexdigest() in log
    binding = os.environ["AIRK_UI_REVIEW_EXPORTER_REGISTRATION"]
    assert re.fullmatch(r"[0-9a-f]{64}", binding)
    def owner(*args):
        result = subprocess.run([client,"--service-runtime-dir",state,"--service-project",binding,
                                 "--output","json",*args],env=environment,check=True,
                                capture_output=True,timeout=12)
        return json.loads(result.stdout)
    owner("index","resume")
    job = owner("index")["job"]
    assert job["project"] == binding and job["kind"] == "index"
    deadline = time.monotonic() + 40
    while time.monotonic() < deadline:
        current = owner("jobs","get",job["id"])["job"]
        assert current["id"] == job["id"] and current["project"] == binding
        if current["state"] == "succeeded":
            return
        if current["state"] in {"failed","canceled"}:
            raise RuntimeError("Exporter publication failed")
        time.sleep(.1)
    raise TimeoutError("Exporter publication is unfinished")


def check_start_coverage(frame, payout, missing_payments):
    names = ("Payments spec", "Exporter", "Importer") if payout else ("Contracts", "Manuscript", "QA exports")
    published = 0
    for name in names:
        prefix = re.escape(name) + r" · (?:Indexed version ([1-9][0-9]*)\b|(unpublished|could not verify)\b)"
        rows = re.findall(prefix, frame, re.IGNORECASE)
        if len(rows) != 1:
            raise AssertionError(f"Expected one publication disclosure for {name}")
        version, state = rows[0]
        if missing_payments and name == "Payments spec":
            if state.casefold() != "unpublished":
                raise AssertionError("Unpublished fixture member did not show an unpublished state")
        elif not version:
            raise AssertionError(f"Expected an indexed version for {name}, found {state}")
        else:
            published += 1
    if (f"Index coverage: {published} of 3 published" not in frame
            or f"{published} ready · 3 selected indexes" not in frame):
        raise AssertionError("Coverage totals did not match the three member disclosures")


def exercise(client, state, catalog, boards, roots, indexes, directory, width):

    light_preview = os.environ.get("AIRK_UI_REVIEW_LIGHT_PREVIEW") == "1"
    if light_preview:
        if boards != ["T03"]:
            raise ValueError("Select only the outgoing preview for the light terminal capture")
        # This process owns the fresh ConPTY. Observe its actual colors before AIRK starts.
        output = win32console.GetStdHandle(win32console.STD_OUTPUT_HANDLE)
        output.SetConsoleTextAttribute(0xF0)
        attributes = output.GetConsoleScreenBufferInfo()["Attributes"]
        if attributes != 0xF0:
            raise ValueError("Expected black text on a bright white terminal background")
        (directory / "raw" / f"light-host-{width}.txt").write_text(
            f"Win32 console attributes before launch: {attributes:#04x}\n", encoding="utf-8")

    for board in boards:
        qa = board in {"02", "03", "08", "09", "10", "11"}
        payout = board in {"04", "05", "06", "07", "T03"}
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
        if board == "04" and width == 80:
            observations = lane.with_suffix(".windows")
            observations.touch(exist_ok=False)
            environment["AIRK_TEST_CONSOLE_WINDOW_OBSERVATIONS"] = str(observations.resolve())
        with lane.open("wb") as stream:
            child = subprocess.Popen(command, stdout=stream, env=environment)
        run = Journey(child, width, lane)
        try:
            intro = wait_for(child, width, "Intended write folder")
            check_start_coverage(intro, payout, board == "04")
            if board.startswith("T"):
                if board == "T03":
                    frame = run_board(run, "06")
                    name = "terminal-03-outgoing-preview-light" if light_preview else "terminal-03-outgoing-preview"
                    save(frame, width, directory, name, source, catalog)
                elif board == "T04":
                    permission_frame(run, lambda view: save(view,width,directory,"terminal-04-permission"))
                elif board == "T05":
                    frame=run.command("/subagents","No sub-agents started.",heading="Sub-agents")
                    assert "Allow sub-agents: Off" in frame
                    populated_roster(run, lambda view: save(view, width, directory, "terminal-05-subagents"))
                    run.command("/mode full","Requested Full access",heading="Permissions")
                    review=next(doc for doc in reversed(run.documents()) if isinstance(doc,dict) and "acknowledgement_required" in doc)
                    assert review["acknowledgement_required"] and review["warning"]
                    run.command("/mode acknowledge unreviewed","Read /mode and its current warning")
                    run.command("/mode acknowledge "+review["policy"]["settings_revision"],"Requested Full access",heading="Permissions")
                    accepted=next(doc for doc in reversed(run.documents()) if isinstance(doc,dict) and "acknowledgement_required" in doc)
                    assert accepted["policy"]["full_access_acknowledged"] and not accepted["acknowledgement_required"]
                    run.command("/mode revoke","Requested Full access",heading="Permissions")
                    run.command("/mode ask","Requested Ask before editing",heading="Permissions")
                    run.command("/scoring","Local scoring",heading="Local scoring")
                    status=next(doc for doc in reversed(run.documents()) if isinstance(doc,dict) and "search_enabled" in doc)
                    assert status["search_enabled"] and status["screen_context_enabled"], "A fresh installation must enable both scoring settings"
                elif board == "T07":
                    key(win32con.VK_F1)
                    wait_for(child,width,"Type to filter",heading="Commands")
                    for ch in "search":
                        key(0,ch)
                    frame=wait_for(child,width,"> search",heading="Commands")
                    assert "/search" in frame
                    save(frame,width,directory,"terminal-07-command-palette")
                key(win32con.VK_F10)
                if child.wait(timeout=12):
                    raise RuntimeError("Console exited unsuccessfully")
                continue
            if board == "07":
                exporter_checks(run)
                key(win32con.VK_F10)
                if child.wait(timeout=12):
                    raise RuntimeError("Exporter check turn did not close")
                publish_exporter(client, state, source, environment)
                lane = directory / "raw" / f"review-{board}-{width}.jsonl"
                with lane.open("wb") as stream:
                    child = subprocess.Popen(command, stdout=stream, env=environment)
                run = Journey(child, width, lane)
                reopened = wait_for(child, width, "Intended write folder")
                assert "Index coverage: 3 of 3 published" in reopened, "Exporter publication unavailable after indexing"
            if board in TURN_BOARDS:
                role_turn(run, board, lambda view, name: save(view, width, directory, name))
                key(win32con.VK_F10)
                if child.wait(timeout=12):
                    raise RuntimeError("Console exited unsuccessfully")
                continue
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
                    before = observed_console_windows(observations)
                    run.command("/index-setup 1", "Opens index management for Payments spec")
                    run.confirm_management("resume", "Indexing resumed.")
                    run.confirm_management("queue", "Coverage: complete")
                    restored = wait_for(child, width, "Query: settlement date")
                    after = observed_console_windows(observations)
                    if len(after) != len(before) + 1 or after[:-1] != before or after[-1] in before:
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
    if Path(state).parent.name != "i4":
        raise ValueError("Role console requires the paired disposable I4 fixture")
    fixture_client_image(client, Path(state).resolve(strict=True).parent)
    roots, indexes = sys.argv[5:11], sys.argv[11:17]
    boards = selection.split(",")
    if not boards or set(boards) - ({"01", "09", "11", "T03", "T04", "T05", "T07"} | READ_BOARDS.keys() | TURN_BOARDS.keys()):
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
        # Every child at both widths consumes the same capture driver bytes.
        driver = output / "raw" / "driver"
        driver.mkdir()
        hashes = {}
        for script in ("console_boards.py","console_turns.py","console.py","console_theme.py","console_case.py","console_read_boards.py"):
            copy = driver / script
            shutil.copyfile(Path(__file__).with_name(script),copy)
            hashes[script]=hashlib.sha256(copy.read_bytes()).hexdigest()
        (driver / "sha256.json").write_text(json.dumps(hashes,sort_keys=True),encoding="utf-8")
        print(output, flush=True)
        for width in (120, 80):
            for board in boards:
                capture_width([sys.executable, "-B", str(driver / "console_boards.py"), *sys.argv[1:4], board,
                               *sys.argv[5:], str(output), str(width)], output, width)


if __name__ == "__main__":
    main()
