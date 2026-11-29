# SPDX-License-Identifier: Apache-2.0
"""Pause dispensable vector work on settled, fixture-owned Heron worktrees."""
import argparse
import hashlib
import json
import re
import sqlite3
import subprocess
import time
from pathlib import Path


def read(path):
    return json.loads(path.read_bytes())


def canonical(path):
    return Path(str(path).removeprefix("\\\\?\\")).resolve(strict=True)


def terminal_result(path):
    with path.open("rb") as stream:
        stream.seek(0, 2)
        stream.seek(max(0, stream.tell() - 256 * 1024))
        last = stream.read().rstrip().rsplit(b"\n", 1)[-1]
    try:
        row = json.loads(last)
    except (ValueError, UnicodeError):
        return False
    return row.get("type") == "result" and row.get("subtype") == "success" and row.get("is_error") is False


def settled(folder, row, control, cli):
    if not row.get("completed") or row["runner_exit"] != 0:
        return None
    session = read(folder / "session.json")
    grade = read(folder / "grade" / "grade.json")
    if not (session["completed"] and session["exit_code"] == 0 and not session["timed_out"]
            and session["cost_usd"] == row["cost_usd"] and session["product_hooks"]["profile"] == row["arm"]
            and grade["task"] == row["task"] and grade["graded"] == row["graded"]
            and canonical(grade["session"]) == folder
            and canonical(session["prepared_workspace"]["work"]) == folder / "work"
            and terminal_result(folder / "stream.jsonl")):
        return None
    hooks = read(folder.parent / (folder.name + ".product-hooks.json"))
    if not Path(hooks["control"]).is_dir() or not Path(hooks["airkctl"]).is_file():
        return None
    pub = hooks["fixture_publication"]
    if (session["product_hooks"] == hooks and canonical(hooks["control"]) == control and canonical(hooks["airkctl"]) == cli
            and pub["ok"] and pub["profile"] == row["arm"] and pub["publication"] == pub["revision"]):
        return pub
    return None


def eligible_jobs(db, binding, work):
    project = db.execute("SELECT payload,paused FROM projects WHERE binding=? AND registered=1", (binding,)).fetchone()
    if not project or project[1] or canonical(json.loads(project[0])["root"]) != work:
        return []
    rows = db.execute("SELECT id,kind,state FROM service_jobs WHERE project=? AND state IN ('pending','running')",
                      (binding,)).fetchall()
    return rows if rows and all(kind == "vectors" for _, kind, _ in rows) else []


def control_call(cli, control, *args):
    proc = subprocess.run([str(cli), "--output", "json", "--service-runtime-dir", str(control), *args],
                          check=True, capture_output=True, timeout=20)
    return json.loads(proc.stdout)


def main(args):
    fixture = canonical(args.fixture)
    ready = read(fixture / "ready.json")
    control = canonical(ready["control"])
    if not control.is_relative_to(fixture.parent):
        raise ValueError("The service must be owned by this private product fixture")
    seal = read(fixture.parent / "native-receipt.json")
    cli = canonical(fixture.parent / "matched" / "airkctl.exe")
    if (ready["pid"] != seal["pid"]
            or hashlib.sha256(cli.read_bytes()).hexdigest() != seal["bins"]["airkctl.exe"].lower()):
        raise ValueError("Private transport seal mismatch")
    campaign = fixture.parents[3]
    db_path = control / "service-1.4.sqlite3"
    with sqlite3.connect(db_path.as_uri() + "?mode=ro", uri=True, timeout=2) as db:
        for path in args.series:
            series = canonical(path)
            if series.parent != campaign / "agent-cost" or not series.name.startswith("Heron-part"):
                raise ValueError("Series outside this private campaign")
            seen = set()
            for line in (series / "series.jsonl").read_bytes().splitlines():
                row = json.loads(line)
                name = row["session"]
                if name in seen or not re.fullmatch(r"[\w.-]+", name):
                    raise ValueError("Invalid or duplicate journal session")
                seen.add(name)
                if row["arm"] not in {"small-map", "default-map", "edit-only", "cover-only"}:
                    continue
                folder = canonical(series / name)
                if folder.parent != series:
                    raise ValueError("Session outside series")
                pub = settled(folder, row, control, cli)
                if not pub:
                    continue
                binding = pub["binding"]
                jobs = eligible_jobs(db, binding, folder / "work")
                if not jobs:
                    continue
                receipt = dict(series=series.name, session=name, binding=binding, publication=pub["revision"],
                               jobs=jobs, observed_utc=time.time(), applied=args.apply)
                if args.apply:
                    start = time.monotonic()
                    receipt["pause"] = control_call(cli, control, "--service-project", binding, "pause")
                    receipt["cancel_receipts"] = []
                    for job, kind, state in jobs:
                        if state != "running":
                            continue
                        current = control_call(cli, control, "jobs", "get", job)["job"]
                        if current["project"] == binding and current["kind"] == kind and current["state"] == "running":
                            receipt["cancel_receipts"].append(control_call(cli, control, "jobs", "cancel", job))
                    receipt["elapsed_ms"] = round(1000 * (time.monotonic() - start))
                print(json.dumps(receipt, separators=(",", ":")), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture", required=True, type=Path)
    parser.add_argument("--series", required=True, nargs="+", type=Path)
    parser.add_argument("--apply", action="store_true")
    main(parser.parse_args())