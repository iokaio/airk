# SPDX-License-Identifier: Apache-2.0
"""Confirm an indexed packet and inspect the actual local role turn and recording."""
import json
import re

import win32con
from console import key, paste_input, wait_for

NAMES = {
    "02": "02-architect-compare-remedies",
    "03": "03-architect-record-recommendation",
    "07": "07-developer-review-patch",
    "08": "08-qa-reopen-old-run",
    "10": "10-qa-hold-signoff",
    "13": "13-writer-redline-guide",
    "14": "14-writer-approve-wording",
}

FLOWS = {
    "07": ("Developer", "Review the indexed exporter log against the v2 candidate and the workbook.", [
        ("settlement date", "Payments.xlsx"), ("write_payout_row_v2", "reviews/candidate-v2.rs"),
        ("Exporter test log", "reviews/exporter-tests.txt")]),
    "02": ("Conflict investigation", "Compare the remedies and identify who can decide.", [
        ("omits scenes marked Cut", "export-contract.docx"), ("Cut scene", "src/docx_writer.rs")]),
    "13": ("Writer", "Revise the guide's claim and show its source.", [
        ("omits scenes marked Cut", "export-contract.docx"), ("All exports", "docs/compatibility.md")]),
    "08": ("Qa", "Inspect the earlier two-scene worksheet and the exported DOCX.", [
        ("QA-17", "runs/qa-17.md"), ("BLUE HARBOR", "out/manuscript-old.docx"),
        ("AMBER LANTERN", "out/manuscript-old.docx")]),
    "10": ("Qa", "Compare the patched retest report with its recorded activity.", [
        ("QA-17", "runs/qa-17.md"), ("sentinel", "runs/retest-exit-zero.md")]),
}


def reviewed_attachment(events, sources, prompt):
    latest = events[-1] if events else None
    if not isinstance(latest, dict) or latest.get("status") != "turn_prepared":
        raise AssertionError("The last native operation did not prepare the displayed packet")
    prepared = latest["result"]["outcome"]
    if prepared["status"] != "ready":
        raise AssertionError("The displayed role packet is not ready")
    request, receipt = prepared["request"], prepared["receipt"]
    attachment = json.loads(request["attachment_utf8"])
    paths = [row["origin"]["source_relative_path"] for row in attachment["items"]]
    if (paths != [path for _, path in sources] or request["prompt"] != prompt or receipt["omissions"]
            or len(receipt["included_item_ids"]) != len(sources)
            or request["packet_id"] != receipt["packet_id"] or request["packet_sha256"] != receipt["packet_sha256"]):
        raise AssertionError("The displayed role packet differs from the requested evidence or prompt")
    return prepared


def send_turn(run, board, skill, prompt, sources):
    run.command("/skill select " + skill, "Outgoing preview", heading="Outgoing preview")
    run.command("/draft " + prompt, "Outgoing preview", heading="Outgoing preview")
    for query, path in sources:
        run.attach(query, path, query if board == "08" and path.endswith(".docx") else None)
    wait_for(run.child, run.width, "Local omissions: 0", heading="Outgoing preview", empty_composer=True)
    prepared = reviewed_attachment(run.documents(), sources, prompt)
    screen = run.command("/send", "Type SEND")
    challenge = re.search(r"Type SEND ([0-9a-f]{8})", screen).group(1)
    run.command("SEND " + challenge, "Turn settled")
    settled = next(doc["turn"] for doc in reversed(run.documents()) if isinstance(doc, dict)
                   and isinstance(doc.get("turn"), dict) and doc["turn"]["phase"] == "terminal")
    assert settled["terminal_kind"] == "completed", "The offline role turn did not complete"
    assert settled["receipt"]["packet_sha256"] == prepared["receipt"]["packet_sha256"]
    assert settled["recording_address"], "The completed turn has no native recording address"
    activity = run.command("/turn-activity", "Command exited")
    page = next(doc for doc in reversed(run.documents()) if isinstance(doc,dict) and "disclosures" in doc)
    assert page["click"] == settled["receipt"]["click_id"] and page["session"] == settled["recording_address"]["session_id"]
    rows = [item["row"] for item in page["events"]]
    expected_events = [
        ("command_launch", "workbench_host"), ("agent_statement", "client_stream"),
        ("command_exit", "workbench_host"),
    ]
    if board in {"02", "03", "08", "10"}:
        expected_events.append(("workspace_change_coverage", "workbench_host"))
        coverage = rows[-1]["event"]
        assert coverage["observed"] == "write_folder_only" and coverage["write_folder"] == ""
        assert coverage["source_root_id"] == "src_33333333333333333333333333333333"
        assert coverage["complete"] and not coverage["limits"]
        assert all(coverage["counts"][name] == 0 for name in ("added", "modified", "removed"))
    assert [(row["event"]["kind"], row["witness"]["kind"]) for row in rows] == expected_events
    assert all(row["turn_id"] == page["click"] for row in rows)
    expected = "Sent with this turn · " + str(len(sources)) + (" item" if len(sources) == 1 else " items") + " · "
    assert page["packet_summary"].startswith(expected) and page["packet_summary"].endswith("(from the packet receipt)")
    assert all("packet_summary" not in item for item in page["events"])
    assert "Sent with this turn" in activity and "Agent statement recorded" in activity
    assert page["revision_notice"] == "Revision unavailable for this turn"
    assert "revision unavailable" not in page["disclosures"].lower()
    return activity


def exporter_checks(run):
    skill, _, sources = FLOWS["07"]
    return send_turn(run, "07", skill, "Review the v2 candidate against the workbook definition and run the exporter checks.", sources[:2])


def role_turn(run, board, save):
    flow = {"03": "02", "14": "13"}.get(board, board)
    activity = send_turn(run,board,*FLOWS[flow])
    if board == "02":
        save(activity, "terminal-06-records-and-trail")
    if board == "08":
        frame=run.command("/worksheet 2 3 | BLUE HARBOR | AMBER LANTERN | Archive uses a separate format. QA-17 did not check it.", "Found · Failed")
        assert "Found · Passed" in frame and "manuscript-old.docx" in frame
        save(frame, NAMES[board])
        return
    if flow == "02":
        run.attach("QA-17", "runs/qa-17.md")
        run.attach("AMBER LANTERN", "out/manuscript-old.docx", "AMBER LANTERN")
        args = ("approval", "How should Manuscript DOCX handle Cut scenes?",
                "Restore omission. Filter Cut scenes and verify the patched writer against the two-scene fixture.",
                "Revise the contract to permit inclusion. This needs product-owner approval.",
                "Awaiting owner. The current contract governs. QA-17 documents the earlier discrepancy.",
                "Architecture reviewer")
    elif flow == "07":
        args = ("patch", "Payout CSV · writer v2",
                "The v2 candidate uses the bank posting date from the Payouts worksheet.",
                "6 passed on the v1 writer. The indexed test log identifies the tested writer and the separate candidate.",
                "Consumer check open. Run reads_v1_payout against candidate output before changing the importer.",
                "Exporter reviewer")
    elif flow == "13":
        run.attach("QA-18", "runs/qa-18.md")
        args = ("wording", "Compatibility guide · section 2",
                "All exports omit scenes marked Cut.",
                "The Manuscript DOCX contract requires exports to omit scenes marked Cut.",
                "QA-18 covers Manuscript DOCX. Archive needs a separate fixture and result.",
                "Guide editor")
    else:
        args = ("hold", "Two-scene export · patched build c41d7a0",
                "The report says BLUE HARBOR is present and AMBER LANTERN is absent.",
                "The indexed report records exit 0 and a read. Neither sentinel has an attached observation.",
                "Hold sign-off until the generated output, build, fixture and both checks are witnessed.",
                "QA reviewer")
    kind, *fields = args
    owner_number = 2 if board == "07" else 1
    run.command(f"/review new {kind} {owner_number}", "Local review draft")
    for name, value in zip(("subject", "first", "second", "basis", "author"), fields):
        run.command("/review " + name + " " + value, "Local review draft")
    # Observing the reviewed native payload also verifies that the final field was applied.
    run.command("/review", "Local review draft")
    pending = next(doc for doc in reversed(run.documents()) if isinstance(doc,dict) and doc.get("author") == fields[-1])
    assert len(pending["citations"]) >= 2 and fields[-2] in pending["text"]
    armed_disclosures = {
        "03": "Save recommendation in Contracts · 4 citations · Recorded by Architecture reviewer",
        "07": "Offer patch in Exporter · 3 citations · Recorded by Exporter reviewer",
        "10": "Save hold decision in QA exports · 2 citations · Recorded by QA reviewer",
        "14": "Accept wording in Contracts · 3 citations · Recorded by Guide editor",
    }
    if board in armed_disclosures:
        key(0, "s")
        confirmation = "F2 confirms this save. Esc returns to the draft."
        frame = wait_for(run.child, run.width,
                         lambda view: confirmation in " ".join(view.split()))
        assert armed_disclosures[board] in " ".join(frame.split())
        assert pending["decision_id"][:8] not in frame
        save(frame, NAMES[board])
        paste_input("\rx")
        wait_for(run.child, run.width,
                 lambda frame: any(row.strip() == "x" for row in frame.splitlines()))
        assert not any(isinstance(row,dict) and row.get("status") == "saved" and row.get("id") == pending["decision_id"] for row in run.documents())
        key(win32con.VK_BACK)
        wait_for(run.child, run.width,
                 lambda frame: "(2 lines, F5 to review)" in frame
                 and all(row.strip() != "x" for row in frame.splitlines()))
        key(win32con.VK_BACK)
        wait_for(run.child, run.width, None, empty_composer=True)
        key(win32con.VK_F2)
        wait_for(run.child, run.width, "Decision saved.", heading="Review decision")
        full = next(doc for doc in reversed(run.documents()) if isinstance(doc,dict) and doc.get("status") == "saved")
        assert full["id"] == pending["decision_id"] and len(full["evidence"]) == len(pending["citations"])
        frame = run.command("/review reopen " + pending["index_id"] + " " + full["id"], "Open the saved note")
        assert fields[-2] not in frame and fields[0] not in frame
        run.command("/review note", fields[0])
        note = next(doc for doc in reversed(run.documents()) if isinstance(doc,dict) and doc.get("status") == "note_detail")
        assert note["text"] == pending["text"]
    else:
        save(wait_for(run.child, run.width, fields[0]), NAMES[board])
