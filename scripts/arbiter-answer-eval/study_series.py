# SPDX-License-Identifier: Apache-2.0
"""Run a series of study sessions one after another, grade each, and stop at a spending ceiling.

Evaluation tooling for the agent study (``docs/arbiter/agent-needs-sessions.md``).
For every task file given and every repeat it prepares the task's starting
copy if that is not done yet (``study_session.py prepare``), runs one session
with ordinary tools (``agent_cost_run.py``, arm ``plain``), grades it
(``study_session.py grade``) and appends one line to ``<series>/series.jsonl``.
A session that already has a line there is skipped, so an interrupted series
resumes where it stopped.

Sessions run one at a time: a Cargo build belongs to one session, and a
shared test database serves one run at a time.

Spending is the sum of ``cost_usd`` over every session receipt in the folders
named by ``--count-spend`` (the campaign's study series) plus this series.
Before each session the script stops if that sum has reached ``--ceiling``,
and it never starts a session when the sum plus ``--reserve-per-session``
would pass it.

    python -B study_series.py --series <new or existing folder> --snapshots <folder> --repos <folder of repositories>
        --tasks <task.json> [<task.json> ...] --repeats 2 --ceiling 40 [--count-spend <folder> ...]
"""

from __future__ import annotations

import argparse
import json
import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
REPOSITORY_FOLDER = {"servicewire": "ServiceWire"}


def spent(folders: list[pathlib.Path]) -> float:
    total = 0.0
    for folder in folders:
        for receipt in folder.glob("*/session.json"):
            total += float(json.loads(receipt.read_text(encoding="utf-8")).get("cost_usd") or 0.0)
    return total


def run(command: list[str]) -> subprocess.CompletedProcess:
    return subprocess.run([sys.executable, "-B", *command], cwd=HERE, capture_output=True, text=True, encoding="utf-8",
                          errors="replace")


def prepare_indexed(args: argparse.Namespace, home: pathlib.Path, output: pathlib.Path, name: str) -> str | None:
    """Make the session's checked working copy, then have the Heron fixture index it. None when ready."""
    import time
    guard = HERE / "checked_cost_fixture.ps1"
    if not (output / "work").is_dir():
        made = subprocess.run(["pwsh", "-NoProfile", "-File", str(guard), "-Mode", "Prepare", "-Session", str(output),
                               "-Snapshot", str(home / "tree")], capture_output=True, text=True)
        if made.returncode:
            return f"prepare failed: {made.stderr.strip()[-300:]}"
    request = args.heron_fixture / "requests" / f"{name}.json"
    response = args.heron_fixture / "responses" / f"{name}.json"
    if not response.is_file():
        request.write_text(json.dumps({"root": str((output / "work").resolve()), "data": str((args.series / f"{name}.index-data").resolve()),
                                       "label": name.replace(".", "-")}), encoding="utf-8")
    deadline = time.monotonic() + 1500
    while not response.is_file():
        if time.monotonic() > deadline:
            return "index request timed out"
        time.sleep(2)
    answer = json.loads(response.read_text(encoding="utf-8"))
    return None if answer.get("ok") else f"index failed: {answer.get('error', '')[:300]}"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--series", required=True, type=pathlib.Path)
    parser.add_argument("--snapshots", required=True, type=pathlib.Path)
    parser.add_argument("--repos", required=True, type=pathlib.Path)
    parser.add_argument("--tasks", required=True, nargs="+", type=pathlib.Path)
    parser.add_argument("--repeats", type=int, default=2)
    parser.add_argument("--first-repeat", type=int, default=1)
    parser.add_argument("--model", default="claude-sonnet-5-5")
    parser.add_argument("--ceiling", required=True, type=float, help="USD; no session starts at or past it")
    parser.add_argument("--reserve-per-session", type=float, default=1.0, help="USD assumed for the next session")
    parser.add_argument("--count-spend", nargs="*", default=[], type=pathlib.Path, help="other series folders that count")
    parser.add_argument("--arms", nargs="+", default=["plain"],
                        help="plain (control), map (session-start map) or map-tests (map plus covering tests after an edit); "
                             "arms of one task and repeat run back to back")
    parser.add_argument("--heron-fixture", type=pathlib.Path,
                        help="folder of a running heron_fixture (airk-cli/tests/agent_hooks.rs), for the airk-hooks arm")
    parser.add_argument("--airkctl", type=pathlib.Path, help="the airkctl built with the service under test, for airk-hooks")
    parser.add_argument("--maps", type=pathlib.Path, help="folder of hand-written maps, <repository>.md, for the map arms")
    args = parser.parse_args(argv)
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    args.series.mkdir(parents=True, exist_ok=True)
    log = args.series / "series.jsonl"
    done = {json.loads(line)["session"] for line in log.read_text(encoding="utf-8").splitlines()} if log.is_file() else set()
    for repeat in range(args.first_repeat, args.first_repeat + args.repeats):
        for task_file, arm in [(t, a) for t in args.tasks for a in args.arms]:
            task = json.loads(task_file.read_text(encoding="utf-8"))
            name = f"{task['id']}.{arm}.r{repeat}"
            if name in done:
                continue
            total = spent([args.series, *args.count_spend])
            if total + args.reserve_per_session > args.ceiling:
                print(f"STOP before {name}: spent ${total:.2f}, ceiling ${args.ceiling:.2f}")
                return 2
            repo = args.repos / REPOSITORY_FOLDER.get(task["repository"].lower(), task["repository"])
            home = args.snapshots / task["id"]
            if not (home / "prepared.json").is_file():
                made = run(["study_session.py", "prepare", "--task", str(task_file), "--repo", str(repo),
                            "--snapshots", str(args.snapshots)])
                if made.returncode:
                    print(f"{name}: prepare failed: {made.stderr.strip()[-300:]}")
                    return 1
            arguments = json.loads((home / "prepared.json").read_text(encoding="utf-8"))["runner_arguments"]
            output = args.series / name
            receipt = output / "session.json"
            extra = []
            if arm == "airk-hooks":
                # The session folder is prepared and indexed by the product service before the agent starts.
                prepared = prepare_indexed(args, home, output, name)
                if prepared is not None:
                    print(f"{name}: {prepared}")
                    return 1
                hooks_file = args.series / f"{name}.product-hooks.json"
                ready = json.loads((args.heron_fixture / "ready.json").read_text(encoding="utf-8"))
                hooks_file.write_text(json.dumps({"airkctl": str(args.airkctl), "control": ready["control"]}), encoding="utf-8")
                extra = ["--product-hooks", str(hooks_file), "--prepared-work"]
            elif arm != "plain":
                # The hook's own files sit beside the session folder, which the runner creates itself.
                profile = home / "profile.json"
                config = {"map": str((args.maps / f"{task['repository'].lower()}.md").resolve(strict=True)),
                          "tests": arm == "map-tests", "profile": str(profile) if profile.is_file() else None,
                          "state": str((args.series / f"{name}.hook-state.json").resolve()),
                          "log": str((args.series / f"{name}.hook-log.jsonl").resolve())}
                config_file = args.series / f"{name}.hooks.json"
                config_file.write_text(json.dumps(config, indent=1), encoding="utf-8")
                extra = ["--study-hooks", str(config_file)]
            if receipt.is_file():
                # A session that ran outside this script (the pilot) is recorded and graded, not run again.
                session = subprocess.CompletedProcess([], 0, "", "")
            else:
                session = run(["agent_cost_run.py", *arguments, *extra, "--model", args.model, "--max-round-trips", "80",
                               "--output", str(output)])
            record = {"session": name, "task": task["id"], "arm": arm, "kind": task["kind"], "width": task["width"],
                      "repository": task["repository"], "runner_exit": session.returncode}
            if receipt.is_file():
                data = json.loads(receipt.read_text(encoding="utf-8"))
                hooks = (data.get("study_hooks") or {}).get("events") or []
                record.update(hook_added_bytes=sum(e.get("added_bytes") or 0 for e in hooks),
                              hook_additions=sum(1 for e in hooks if e.get("added_bytes")))
                record.update(cost_usd=data.get("cost_usd"), round_trips=data.get("round_trips"),
                              completed=data.get("completed"), tool_uses=data.get("tool_uses"),
                              wall_seconds=data.get("wall_seconds"),
                              test_runs=len((data.get("verification") or {}).get("runs") or []))
                grade = output / "grade" / "grade.json"
                graded = None if grade.is_file() else run(
                    ["study_session.py", "grade", "--task", str(task_file), "--repo", str(repo),
                     "--session", str(output), "--out", str(output / "grade")])
                if grade.is_file():
                    result = json.loads(grade.read_text(encoding="utf-8"))
                    record.update(graded=result.get("graded"), passed=result.get("passed"), caught=result.get("caught"))
                else:
                    record.update(grade_error=graded.stderr.strip()[-300:])
            else:
                record.update(runner_error=session.stderr.strip()[-300:])
            with log.open("a", encoding="utf-8", newline="\n") as stream:
                stream.write(json.dumps(record) + "\n")
            print(f"{name}: cost {record.get('cost_usd')} trips {record.get('round_trips')} "
                  f"tests {record.get('test_runs')} passed {record.get('passed')}"
                  + (f" ERROR {record.get('runner_error') or record.get('grade_error')}"
                     if record.get("runner_error") or record.get("grade_error") else ""))
    print(f"series complete; spent ${spent([args.series, *args.count_spend]):.2f} counted against ${args.ceiling:.2f}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
