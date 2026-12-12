# SPDX-License-Identifier: Apache-2.0
"""Load the sealed Bearing study task book, write solver files, build the counterbalanced schedule and freeze.

Evaluation tooling for ``docs/history/campaigns/bearing/actor-study-design.md`` (Task sample, Order and
counterbalancing, Freeze checklist). The task book and keys are sealed: this tool takes their paths
as inputs and never prints a task text. Everything it writes goes under ``--output``, which must
be private (outside any checkout).

The book is Markdown. Its sections are ``## Main sample``, ``## Confirmation reserve`` and
``## Shakedown``; main-sample categories are ``### Category <letter>: ...`` headings. An entry is a
line ``**<id>** · <cases> · <repository> · <reason>`` (cases and reason optional) followed by the task text as ``>`` lines. A pins
table row is ``| <repository> | `<40-hex commit>` | ... |``.

    tasks    --book <book.md> --output <dir>      solver.json per task and manifest.json
    schedule --manifest <dir>/manifest.json --seed <int> --output <schedule.json>
    freeze   --book <book.md> --keys <dir> --manifest <..> --schedule <..> --arms <arms.json>
             [--prompts-freeze <file>] --output <freeze.json>
"""
from __future__ import annotations

import argparse
import json
import random
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))  # python -I leaves the script folder off sys.path
import _paths  # noqa: E402,F401
import common

REPOSITORIES = ("munarium", "askthefiles", "ServiceWire")
SETS = {"main sample": "main", "confirmation reserve": "reserve", "shakedown": "shakedown"}
ENTRY = re.compile(r"^\*\*([A-Z][0-9]{1,2})\*\* · (?:([^·]+?) · )?(munarium|askthefiles|ServiceWire)(?: · (.+)|\.)?$")
PIN = re.compile(r"^\| (munarium|askthefiles|ServiceWire) \| `([0-9a-f]{40})` \|")
ARMS = ("S0", "S1")


def parse_book(text: str) -> dict:
    """Pins and tasks of the book; refuses an entry without text, a duplicate id or an unpinned repository."""
    pins, tasks = {}, []
    section = category = None
    current = None
    for number, line in enumerate(text.splitlines(), 1):
        if found := PIN.match(line):
            if found[1] in pins and pins[found[1]] != found[2]:
                raise ValueError(f"line {number}: {found[1]} is pinned twice")
            pins[found[1]] = found[2]
            continue
        if line.startswith("## "):
            title = line[3:].split("(")[0].strip().lower()
            section = SETS.get(title)
            category = None
            current = None
            continue
        if line.startswith("### Category "):
            category = line[len("### Category "):].split(":")[0].strip()
            current = None
            continue
        if section and (found := ENTRY.match(line)):
            current = {"id": found[1], "cases": (found[2] or "").strip(), "repository": found[3],
                       "reason": (found[4] or "").strip(),
                       "set": section, "category": category if section == "main" else None, "lines": []}
            tasks.append(current)
            continue
        if current is not None and line.startswith(">"):
            current["lines"].append(line[1:].strip())
        elif current is not None and current["lines"] and line.strip():
            current = None  # the text ended; later prose belongs to the key writer, never to the actor
    ids = [t["id"] for t in tasks]
    if len(ids) != len(set(ids)):
        raise ValueError("duplicate task ids")
    for task in tasks:
        task["instruction"] = " ".join(task.pop("lines")).strip()
        if not task["instruction"]:
            raise ValueError(f"task {task['id']} has no text")
        if task["repository"] not in pins:
            raise ValueError(f"task {task['id']}: {task['repository']} has no pin")
        task["commit"] = pins[task["repository"]]
    return {"pins": pins, "tasks": tasks}


def write_tasks(book_path: Path, output: Path) -> dict:
    book = parse_book(book_path.read_text(encoding="utf-8"))
    output.mkdir(parents=True, exist_ok=True)
    rows = []
    for task in book["tasks"]:
        solver = {"id": task["id"], "repository": task["repository"], "slot": task["id"], "kind": "bearing-study",
                  "instruction": task["instruction"]}
        home = output / task["id"]
        home.mkdir(exist_ok=False)
        (home / "solver.json").write_text(json.dumps(solver, indent=1) + "\n", encoding="utf-8", newline="\n")
        rows.append({key: task[key] for key in ("id", "set", "category", "cases", "repository", "commit")}
                    | {"solver_sha256": common.sha256_file(home / "solver.json")})
    manifest = {"schema": "airk.bearing.study-tasks/1", "book_sha256": common.sha256_file(book_path),
                "pins": book["pins"], "tasks": rows}
    with (output / "manifest.json").open("x", encoding="utf-8", newline="\n") as file:
        file.write(json.dumps(manifest, indent=2) + "\n")
    return manifest


def interleave(tasks: list[dict], rng: random.Random) -> list[dict]:
    """Round-robin across repositories, each repository's tasks shuffled, starting repository drawn."""
    queues = {repo: [t for t in tasks if t["repository"] == repo] for repo in REPOSITORIES}
    for queue in queues.values():
        rng.shuffle(queue)
    order = list(REPOSITORIES)
    rng.shuffle(order)
    out = []
    while any(queues.values()):
        for repo in order:
            if queues[repo]:
                out.append(queues[repo].pop())
    return out


def first_arms(tasks: list[dict], rng: random.Random, group) -> dict[str, str]:
    """S0 first for half of each group's tasks (an odd group's extra task drawn by the seed)."""
    groups: dict[object, list[str]] = {}
    for task in tasks:
        groups.setdefault(group(task), []).append(task["id"])
    first = {}
    for key in sorted(groups, key=str):
        ids = sorted(groups[key])
        rng.shuffle(ids)
        half = len(ids) // 2 + (rng.random() < 0.5 if len(ids) % 2 else 0)
        for index, task_id in enumerate(ids):
            first[task_id] = "S0" if index < half else "S1"
    return first


def schedule(manifest: dict, seed: int) -> dict:
    """Shakedown first, then the main sample interleaved by repository, both arms of a task back to back."""
    rng = random.Random(seed)
    shakedown = [t for t in manifest["tasks"] if t["set"] == "shakedown"]
    main = [t for t in manifest["tasks"] if t["set"] == "main"]
    if not main:
        raise ValueError("the manifest has no main-sample tasks")
    first = first_arms(shakedown, rng, lambda t: "shakedown") | first_arms(main, rng, lambda t: t["category"])
    runs = []
    for phase, tasks in (("shakedown", sorted(shakedown, key=lambda t: t["id"])), ("main", interleave(main, rng))):
        for task in tasks:
            order = ARMS if first[task["id"]] == "S0" else ARMS[::-1]
            for arm in order:
                runs.append({"position": len(runs) + 1, "phase": phase, "task": task["id"], "arm": arm,
                             "repository": task["repository"], "category": task["category"]})
    return {"schema": "airk.bearing.study-schedule/1", "seed": seed, "book_sha256": manifest["book_sha256"],
            "reserve": sorted(t["id"] for t in manifest["tasks"] if t["set"] == "reserve"), "runs": runs}


def freeze(book: Path, keys: Path, manifest_path: Path, schedule_path: Path, arms: Path,
           prompts_freeze: Path | None, checks: Path | None = None, classes: Path | None = None,
           check_dispositions: Path | None = None) -> dict:
    """Hashes of every frozen input; every main and reserve task must have a key file (read only to hash)."""
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    if common.sha256_file(book) != manifest["book_sha256"]:
        raise ValueError("the book changed after the manifest was written")
    plan = json.loads(schedule_path.read_text(encoding="utf-8"))
    if plan["book_sha256"] != manifest["book_sha256"]:
        raise ValueError("the schedule was built from another book")
    needed = sorted(t["id"] for t in manifest["tasks"] if t["set"] in ("main", "reserve"))
    missing = [task_id for task_id in needed if not (keys / f"{task_id}.md").is_file()]
    if missing:
        raise ValueError(f"missing sealed keys: {missing}")
    files = {"book": book, "manifest": manifest_path, "schedule": schedule_path, "arms": arms}
    if prompts_freeze:
        files["prompts_freeze"] = prompts_freeze
    if classes:
        from bearing_exposure import load_classes

        load_classes(common.read_json(classes))
        files["exposure_classes"] = classes
    dispositions = {}
    if check_dispositions:
        declared = common.read_json(check_dispositions)
        if checks is None or declared.get("schema") != "airk.bearing.check-dispositions/1":
            raise ValueError("check dispositions require the hidden-check folder and the Bearing disposition schema")
        dispositions = declared["checks"]
        files["check_dispositions"] = check_dispositions
    proofs = {}
    judge_only = {}
    if checks is not None:
        for task in manifest["tasks"]:
            task_id = task["id"]
            check = checks / f"{task_id}.py"
            if not (task["set"] == "main" and task["category"] == "A") and not check.is_file():
                continue
            path = keys / f"{task_id}.check-proof.json"
            if task_id in dispositions:
                entry = dispositions[task_id]
                if path.is_file() or entry.get("status") != "judges-only" or not entry.get("reason"):
                    raise ValueError(f"conflicting or incomplete hidden-check disposition: {task_id}")
                result = {"reason": entry["reason"]}
                if receipt := entry.get("receipt"):
                    result["receipt_sha256"] = common.sha256_file(Path(receipt))
                if check.is_file():
                    result["check_sha256"] = common.sha256_file(check)
                judge_only[task_id] = result
                continue
            if not path.is_file():
                raise ValueError(f"missing hidden-check proof: {path}")
            proof = common.read_json(path)
            if (proof.get("schema") != "airk.private.study-task-proof/1" or proof.get("task") != task_id
                    or proof.get("sound") is not True):
                raise ValueError(f"invalid hidden-check proof: {path}")
            if proof.get("kind") != "mutation" and (proof.get("base", {}).get("passed") is not False
                                                     or proof.get("solution", {}).get("passed") is not True):
                raise ValueError(f"proof does not show a failing base and passing solution: {path}")
            proofs[task_id] = {"path": str(path), "sha256": common.sha256_file(path)}
            if check.is_file():
                digest = common.sha256_file(check)
                if proof.get("kind") != "mutation" and not all(
                    any(entry.get("sha256") == digest for entry in proof[side].get("overlay", []))
                    for side in ("base", "solution")
                ):
                    raise ValueError(f"proof does not cover the sealed check: {path}")
                proofs[task_id]["check_sha256"] = digest
    if set(dispositions) != judge_only.keys():
        raise ValueError("check dispositions name a task without a check requirement")
    return {"schema": "airk.bearing.study-freeze/1", "at": common.now_iso(),
            "files": {name: {"path": str(path), "sha256": common.sha256_file(path)} for name, path in files.items()},
            "keys": {task_id: common.sha256_file(keys / f"{task_id}.md") for task_id in needed},
            "hidden_check_proofs": proofs,
            "judge_only": judge_only,
            "counts": {name: sum(t["set"] == name for t in manifest["tasks"]) for name in ("main", "reserve", "shakedown")}}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("tasks")
    p.add_argument("--book", required=True, type=Path)
    p.add_argument("--output", required=True, type=Path)
    p = sub.add_parser("schedule")
    p.add_argument("--manifest", required=True, type=Path)
    p.add_argument("--seed", required=True, type=int)
    p.add_argument("--output", required=True, type=Path)
    p = sub.add_parser("freeze")
    for name in ("book", "keys", "manifest", "schedule", "arms", "output"):
        p.add_argument(f"--{name}", required=True, type=Path)
    p.add_argument("--prompts-freeze", type=Path)
    p.add_argument("--checks", type=Path, help="hash hidden checks and require sound proof receipts beside the keys")
    p.add_argument("--classes", type=Path, help="freeze the exposure classifier")
    p.add_argument("--check-dispositions", type=Path, help="record cases with no proved check and hash any failed proof")
    args = parser.parse_args(argv)

    if args.command == "tasks":
        manifest = write_tasks(args.book, args.output)
        counts = {name: sum(t["set"] == name for t in manifest["tasks"]) for name in ("main", "reserve", "shakedown")}
        print(f"wrote {len(manifest['tasks'])} solver files {counts}")
        return 0
    if args.command == "schedule":
        plan = schedule(json.loads(args.manifest.read_text(encoding="utf-8")), args.seed)
        value = plan
    else:
        value = freeze(args.book, args.keys, args.manifest, args.schedule, args.arms, args.prompts_freeze, args.checks,
                       args.classes, args.check_dispositions)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("x", encoding="utf-8", newline="\n") as file:
        file.write(json.dumps(value, indent=2) + "\n")
    print(f"wrote {args.output} sha256={common.sha256_file(args.output)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
