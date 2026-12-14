# SPDX-License-Identifier: Apache-2.0
"""Installed console journeys for partial coverage, qualified sources and the outgoing packet."""
import json
import win32con

from console import key, wait_for

NAMES = {
    "04": "04-developer-search-selection",
    "05": "05-developer-find-posting-date",
    "06": "06-developer-preview-send",
    "12": "12-writer-find-governing-passage",
}


def choose(run, ordinal, label):
    for item in range(2, ordinal + 1):
        key(win32con.VK_DOWN)
        wait_for(run.child, run.width, f"> {item}  ")
    return wait_for(run.child, run.width, label)


def run_board(run, board):
    if board == "04":
        run.command("/search settlement date", "Query: settlement date")
        hit = next(n for n, value in run.ranked_hits() if value["citation"]["path"] == "src/csv.rs")
        frame = choose(run, hit, "PARTIAL COVERAGE")
        member_states = ("Payments spec · unpublished", "Payments spec · could not verify")
        if sum(label in frame for label in member_states) != 1:
            raise ValueError("Missing the Payments coverage disclosure")
        if not all(value in frame for value in ("Exporter", "Importer")):
            raise ValueError("Missing roots from the native partial result")
        if "read failed" not in frame or "read_failed" in frame:
            raise ValueError("Search did not translate the unavailable member reason")
        result = next(row["structuredContent"] for row in reversed(run.documents())
                      if isinstance(row, dict) and "ranking" in row.get("structuredContent", {}))
        member = next(row for row in result["members"] if row["index_name"] == "Payments spec")
        observed = next(row for row in result["publication_vector"]["members"] if row["index_id"] == member["index_id"])
        if observed["state"] != "unpublished" or "publication" in observed:
            raise ValueError("The Payments fixture must have a confirmed absent publication")
        if "read_failed" not in json.dumps(member):
            raise ValueError("Full native Search no longer retains the refusal code")
        return frame

    writer = board == "12"
    prompt = {
        "05": "Trace the settlement date definition and preserve the v1 payout columns.",
        "06": "Add a v2 writer using the bank posting date. Keep v1 at three columns.",
        "12": "Trace the governing passage before proposing wording for the compatibility guide.",
    }[board]
    skill = {"05": "Developer", "06": "Packet preview", "12": "Writer"}[board]
    run.command("/skill select " + skill, "Outgoing preview", heading="Outgoing preview")
    run.command("/draft " + prompt, "Outgoing preview", heading="Outgoing preview")
    sources = ([("omits scenes marked Cut", "export-contract.docx"),
                ("Cut scene", "src/docx_writer.rs"), ("All exports", "docs/compatibility.md")] if writer else
               [("settlement date", "Payments.xlsx"), ("reads_v1_payout", "tests/payout.rs"),
                ("write_payout_row", "src/csv.rs")])
    for query, path in sources:
        run.attach(query, path)
    frame = run.command("/evidence", "3 in context · 0 removed (restorable)", heading="Draft evidence")
    if board != "06":
        return choose(run, 3, "> 3  Selected")

    entries = next(item for item in reversed(run.documents()) if isinstance(item, list))
    by_path = {item["origin"]["source_relative_path"]: item for item in entries}
    source = by_path["src/csv.rs"]
    body = source["original_text"].encode("utf-8")
    start = body.index(b"    row.push(payout.id")
    end = body.index(b"\n", body.index(b"row.push(payout.submitted_at", start))
    run.command(f"/evidence trim {source['id']} {start} {end}", "Outgoing preview", heading="Outgoing preview")
    run.command("/evidence remove " + by_path["tests/payout.rs"]["id"],
                "Local omissions: 1", heading="Outgoing preview")
    frame = run.command("/preview", "Local omissions: 1", heading="Outgoing preview")
    prepared = next(item["result"]["outcome"] for item in reversed(run.documents())
                    if isinstance(item, dict) and item.get("status") == "turn_prepared")
    wire = prepared["request"]["attachment_utf8"]
    receipt = prepared["receipt"]
    if len(wire.encode("utf-8")) != receipt["attachment_bytes"] or len(receipt["omissions"]) != 1:
        raise ValueError("Native byte count or omission disagrees with reviewed packet")
    packet = json.loads(wire)
    paths = {item["origin"]["source_relative_path"] for item in packet["items"]}
    if paths != {"Payments.xlsx", "src/csv.rs"} or "tests/payout.rs" in wire:
        raise ValueError("The frozen attachment includes unexpected material")
    if body[start:end].decode("utf-8") not in [item["text"] for item in packet["items"]]:
        raise ValueError("The selected writer bytes differ from the frozen packet")
    return frame
