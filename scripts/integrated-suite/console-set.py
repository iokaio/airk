# SPDX-License-Identifier: Apache-2.0
"""Drive selected-set reads and recipe operations through the installed Win32 console."""
import json
import os
from pathlib import Path
import subprocess
import sys
from uuid import uuid4

import win32con

from agent_turn_console import Console, read_events, turn_notice
from console import key, wait_for
from console_theme import capture_width


def observe(config, directory):
    lane = directory / "raw" / "events.jsonl"
    command = [config["cli"], "workbench", "--console", "--root", config["root"],
               "--project", config["project"], "--output", "json"]
    with lane.open("xb") as stream:
        child = subprocess.Popen(command, cwd=config["root"], stdout=stream)
    console = Console(child, lane, 120, directory)

    def action(line, name, select, refusal=None):
        offset = len(read_events(lane))
        console.command(line)
        try:
            rows, frame = console.wait(lambda events, screen: turn_notice(events) or any(
                select(r) for r in events if isinstance(r, dict)), start=offset)
        except TimeoutError as error:
            raise TimeoutError("console_event_deadline: " + name) from error
        notice = turn_notice(rows)
        if refusal:
            if not notice or notice["code"] != refusal:
                raise AssertionError("console_stale_scope_accepted: " + name)
            value = notice
        else:
            if notice:
                raise AssertionError("console_operation_refused: " + name + " " + notice["code"])
            value = next(r for r in rows if isinstance(r, dict) and select(r))
        console.capture(name, frame)
        return value

    def records(kind):
        return action("/records --class " + kind, "list-" + kind,
                      lambda row: row.get("structuredContent", {}).get("schema") == "airk.workbench.read-work-list/2")

    def request(payload, name, status):
        return action("/record-action " + json.dumps(payload, separators=(",", ":")), name,
                      lambda row: row.get("status") == status)

    index = config["index"]
    recipe_id = uuid4().hex
    native_scope = {"index_id": index["id"], "roots": [index["sourceId"]]}

    def recipe(operation, **fields):
        return {"action": "recipe", "scope": native_scope,
                "request": {"operation": operation, "id": recipe_id, **fields}}

    try:
        frame = wait_for(child, 120, "AIRK WORKBENCH")
        if "Select a project" in frame:
            key(win32con.VK_RETURN)
        wait_for(child, 120, "Intended write folder")
        result = {"project": config["project"]}
        if config["phase"] == "before":
            # Establish that the very same request succeeded at the reviewed catalog revision.
            request(config["review"], "initial-review", "previewed")
        else:
            action("/record-action " + json.dumps(config["review"], separators=(",", ":")), "stale-review",
                   lambda row: row.get("status") == "previewed", refusal="preview_changed")
            # The refreshed project has one remaining index, so /record can reopen its saved recipe.
            title = "Juniper telescope recipe " + recipe_id[:6]
            query = {"query": "brass telescope", "mode": "lexical"}
            request(recipe("save_query", recipe={"title": title, "capture": "full_text", "inputs": query}),
                    "save-recipe", "saved")
            try:
                page = records("saved-query")["structuredContent"]["result"]
                row = next((r for r in page["records"] if r.get("ref", {}).get("id") == recipe_id), None)
                if not row or row["index_id"] != index["id"] or row["record"]["title"] != title:
                    raise AssertionError("console_saved_recipe_missing")
                opened = action("/record saved_query " + recipe_id, "reopen-recipe",
                                lambda row: "record" in row.get("structuredContent", {}).get("result", {}))
                saved = opened["structuredContent"]["result"]["record"]["full_text"]["body"]["recipe"]
                if saved["title"] != title or saved["inputs"] != query:
                    raise AssertionError("console_reopened_different_recipe")
                result["recipe"] = {"id": recipe_id, "title": title, "index": index["id"]}
            finally:
                review = request(recipe("preview_removal", **{"class": "saved_query"}),
                                 "review-cleanup", "previewed")
                request(recipe("remove", **{"class": "saved_query", "expected_snapshot": review["preview"]["snapshot"]}),
                        "remove-recipe", "removed")
        result["records"] = records("review-note")
        (directory / "result.json").write_text(json.dumps(result), encoding="utf-8")
    finally:
        if child.poll() is None:
            key(win32con.VK_F10)
            try:
                child.wait(timeout=10)
            except subprocess.TimeoutExpired:
                child.terminate()
                child.wait(timeout=5)
                raise RuntimeError("console_exit_deadline")
        if child.returncode:
            raise RuntimeError(f"console_exit_failed: {child.returncode}")


if __name__ == "__main__":
    config_file = Path(sys.argv[-1])
    config = json.loads(config_file.read_text(encoding="utf-8"))
    directory = Path(config["directory"])
    if sys.argv[1] == "--observe":
        observe(config, directory)
    else:
        os.environ["AIRK_WORKBENCH_THEME"] = "dark"
        capture_width([sys.executable, "-B", __file__, "--observe", str(config_file)], directory, 120)
