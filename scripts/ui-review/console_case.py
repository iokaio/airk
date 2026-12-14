# SPDX-License-Identifier: Apache-2.0
"""Exercise native case qualification, acceptance and explicit detail in the I4 console."""
import json
import os
import uuid

import win32con

from console import composer_echo, key, paste_input, type_and_observe, wait_for

def review_case(run, capture):
    fixture = json.loads(os.environ["AIRK_UI_REVIEW_CASE"])
    index, run_id = fixture["index"], fixture["run"]
    decision = uuid.uuid4().hex
    note = "This build and fixture cover Manuscript DOCX. Archive remains open."
    run.command("/skill select Qa", "Outgoing preview")
    run.attach("two-scene fixture", "fixtures/two-scene.fixture.json")
    run.command(f"/case open {index} " + "f" * 32, "did not retain a case witness.")
    run.command(f"/case open {index} {run_id}", "Native witness available")

    def qualify(build, marker):
        return run.command(f"/case check 1 {build} {fixture['fixture']} | BLUE HARBOR | AMBER LANTERN", marker)

    qualify("e" * 64, "differs from the reviewed build.")
    run.command(f"/case check 1 {fixture['build']} {'e' * 64} | BLUE HARBOR | AMBER LANTERN",
                "differs from the reviewed fixture.")
    run.command(f"/case accept {decision} Local QA | {note}", "before accepting.")
    view = qualify(fixture["build"], "Accept this case")
    for label in ("BLUE HARBOR", "Found", "AMBER LANTERN", "Absent", "Output inspected", "Qualified",
                  "May be out of date", "Both observations recorded", "Typed receipt · Manuscript DOCX",
                  "A  Accept this case", "File: output.docx"):
        if label not in view:
            raise AssertionError(f"Missing witnessed case disclosure: {label}")
    if not any(row.get("status") == "case_qualified" and row["run_id"] == run_id and row.get("fixture_status") == "changed"
               for row in run.documents() if isinstance(row, dict)):
        raise AssertionError("The native owner did not qualify the expected run")
    if "case-outputs/" in view or run_id[:8] in view:
        raise AssertionError("The overview must show the output file name without the run ID or folder")
    capture(view)
    key(win32con.VK_F3)
    wait_for(run.child, run.width,
             lambda frame: f"Run ID: {run_id}" in frame and f"case-outputs/{run_id}/output.docx" in frame)
    key(win32con.VK_F3)
    wait_for(run.child, run.width, "Both observations recorded")
    key(0, "A")
    wait_for(run.child, run.width, "Confirm acceptance", heading="Accept this case")
    type_and_observe(run.child, run.width, note)
    # A synthetic Return in this paste witness must stay in the note.
    paste_input("\rx")
    wait_for(run.child, run.width,
             lambda frame: any(row.strip() == "x" for row in frame.splitlines()),
             heading="Accept this case")
    if any(isinstance(row, dict) and row.get("status") == "case_accepted" for row in run.documents()):
        raise AssertionError("Text-bearing Return saved a case")
    key(win32con.VK_BACK)
    wait_for(run.child, run.width,
             lambda frame: "(2 lines, F5 to review)" in frame
             and all(row.strip() != "x" for row in frame.splitlines()),
             heading="Accept this case")
    key(win32con.VK_BACK)
    wait_for(run.child, run.width,
             lambda frame: "(2 lines, F5 to review)" not in frame
             and (composer_echo(frame) or "").endswith(note[-32:]),
             heading="Accept this case")
    key(win32con.VK_F2)
    wait_for(run.child, run.width, "Case accepted")
    accepted = next(row for row in reversed(run.documents())
                    if isinstance(row, dict) and row.get("status") == "case_accepted")
    decision = accepted["id"]
    # The documented typed alternative reuses this stable decision ID and exact note.
    if run.width == 120:
        qualify(fixture["build"], "Accept this case")
        run.command(f"/case accept {decision} Local QA | {note}", "Case accepted")
    view = run.command(f"/case reopen {index} {decision}", "Recorded by Local QA")
    if "Archive" in view or "Output inspected" in view:
        raise AssertionError("Reopen disclosed an unrequested detail")
    run.command("/case note", "Archive remains open.")
    view = run.command("/case receipt", "Output inspected")
    if "Archive remains open." in view:
        raise AssertionError("Opening the linked receipt retained the saved note")
    if "File: output.docx" not in view or "case-outputs/" in view or run_id[:8] in view:
        raise AssertionError("The linked receipt overview should show only the output file name")
    key(win32con.VK_F3)
    wait_for(run.child, run.width,
             lambda frame: f"Run ID: {run_id}" in frame and f"case-outputs/{run_id}/output.docx" in frame)
    accepted = next(row for row in reversed(run.documents())
                    if isinstance(row, dict) and row.get("status") == "case_accepted")
    for status in ("case_qualified", "case_accepted", "case_found", "case_run_detail"):
        row = next(row for row in reversed(run.documents())
                   if isinstance(row, dict) and row.get("status") == status)
        if row.get("fixture_status") != "changed":
            raise AssertionError(f"{status} lost the witnessed fixture warning")
    if accepted["id"] != decision or accepted["run_id"] != run_id:
        raise AssertionError("Saved decision does not refer to the qualified run")
