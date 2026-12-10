# SPDX-License-Identifier: Apache-2.0
"""Run the installed Workbench read journey through the gallery ConPTY driver."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).parents[1] / "ui-review"))
import win32con
from console import key, wait_for  # noqa: E402
from console_boards import Journey, save  # noqa: E402
from console_theme import capture_width  # noqa: E402


def observe(client, source, directory, width, theme, query, project_id, index_id):
    lane = directory / "raw" / "events.jsonl"
    environment = {**os.environ, "AIRK_WORKBENCH_THEME": theme, "TERM": "xterm-256color"}
    environment.pop("NO_COLOR", None)
    with lane.open("xb") as stream:
        child = subprocess.Popen(
            [client, "workbench", "--project", project_id, "--index", index_id, "--output", "json"],
            cwd=source,
            env=environment,
            stdout=stream,
        )
    run = Journey(child, width, lane)
    try:
        frame = wait_for(child, width, "AIRK WORKBENCH")
        save(frame, width, directory, "initial")
        if not re.search(r"munarium", frame, re.IGNORECASE):
            raise AssertionError("The console did not show munarium")
        if "Select a project" in frame:
            key(win32con.VK_RETURN)
        project = wait_for(child, width, "Intended write folder")
        if "munarium" not in project.casefold():
            raise AssertionError("The selected project's rail did not show munarium")
        save(project, width, directory, "project")
        view = run.command("/search " + query, "Indexed passages")
        save(view, width, directory, "search")
        results = [row for row in run.documents()
                   if isinstance(row, dict)
                   and ({"hits", "ranking", "members"} & row.get("structuredContent", {}).keys())]
        if not results:
            raise AssertionError("The installed console did not emit a native search reply")
        (directory / "search.json").write_text(json.dumps(results[-1]), encoding="utf-8")
        ordinal, hit = next(run.ranked_hits())
        run.command("/draft Explain the selected indexed passage.", "Outgoing preview", heading="Outgoing preview")
        run.command(f"/evidence add {ordinal}", "Outgoing preview", heading="Outgoing preview")
        frame = run.command("/evidence", "1 item", heading="Draft evidence")
        save(frame, width, directory, "evidence")
        entries = next(row for row in reversed(run.documents()) if isinstance(row, list))
        expected_path = hit["citation"]["path"]
        if len(entries) != 1 or entries[0]["origin"]["source_relative_path"] != expected_path:
            raise AssertionError("console_evidence_citation_changed")
        frame = run.command("/preview", "Outgoing preview", heading="Outgoing preview")
        save(frame, width, directory, "outgoing-preview")
        prepared = next(row["result"]["outcome"] for row in reversed(run.documents())
                        if isinstance(row, dict) and row.get("status") == "turn_prepared")
        wire = prepared["request"]["attachment_utf8"].encode("utf-8")
        items = json.loads(wire)["items"]
        if (len(wire) != prepared["receipt"]["attachment_bytes"] or len(items) != 1
                or items[0]["origin"] != entries[0]["origin"] or items[0]["text"] != entries[0]["original_text"]):
            raise AssertionError("console_attachment_changed_after_review")
        (directory / "attachment-receipt.json").write_text(json.dumps({
            "path": expected_path, "bytes": len(wire), "sha256": hashlib.sha256(wire).hexdigest(),
        }), encoding="utf-8")
    finally:
        if child.poll() is None:
            child.terminate()
        child.wait(timeout=10)


def main():
    args = sys.argv[1:]
    inner = args[0] == "--observe"
    client, source, destination, columns, theme, query, project_id, index_id = args[int(inner):]
    width = int(columns)
    if width not in (80, 120) or theme not in ("light", "dark"):
        raise ValueError("Unsupported console dimensions or theme")
    directory = Path(destination)
    if inner:
        observe(client, source, directory, width, theme, query, project_id, index_id)
    else:
        capture_width([sys.executable, "-B", __file__, "--observe", *args], directory, width)


if __name__ == "__main__":
    main()
