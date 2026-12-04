# SPDX-License-Identifier: Apache-2.0
"""Exercise native case qualification, acceptance and explicit detail in the I4 console."""
import json
import os
import uuid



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
    run.command(f"/case accept {decision} Local QA | {note}", "before accepting.")
    view = qualify(fixture["build"], "Accept this case")
    for label in ("BLUE HARBOR", "Found", "AMBER LANTERN", "Absent", "Output inspected"):
        if label not in view:
            raise AssertionError(f"Missing witnessed case disclosure: {label}")
    if not any(row.get("status") == "case_qualified" and row["run_id"] == run_id
               for row in run.documents() if isinstance(row, dict)):
        raise AssertionError("The native owner did not qualify the expected run")
    capture(view)
    run.command(f"/case accept {decision} Local QA | {note}", "Case accepted")
    view = run.command(f"/case reopen {index} {decision}", "Recorded by Local QA")
    if note in view or "Output inspected" in view:
        raise AssertionError("Reopen disclosed an unrequested detail")
    run.command("/case note", "Archive remains open.")
    view = run.command("/case receipt", "Output inspected")
    if "Archive remains open." in view:
        raise AssertionError("Opening the linked receipt retained the saved note")
    accepted = next(row for row in reversed(run.documents())
                    if isinstance(row, dict) and row.get("status") == "case_accepted")
    if accepted["id"] != decision or accepted["run_id"] != run_id:
        raise AssertionError("Saved decision does not refer to the qualified run")
