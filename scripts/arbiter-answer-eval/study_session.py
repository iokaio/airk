# SPDX-License-Identifier: Apache-2.0
"""Prepare a study task for sessions, and grade a finished session against the task's hidden check.

Evaluation tooling for the agent study (``docs/arbiter/agent-needs-sessions.md``).
It sits between a proven task file (``study_task_check.py``) and the session
runner (``agent_cost_run.py``).

``prepare`` builds, once for a task, what every session of it starts from::

    <snapshots>/<task id>/tree/          the starting copy (a visible check is already in place)
    <snapshots>/<task id>/solver.json    id, repository, slot, kind and the instruction; nothing about the check
    <snapshots>/<task id>/profile.json   the tests the agent may run (absent for a research task)
    <snapshots>/<task id>/guidance.txt   the repository's own guidance file, when the tree has one

and prints the runner arguments that use them. ``tree`` is never edited: the
runner copies it into each session.

``grade`` takes a finished session folder. It copies the session's ``work``
to a new folder, lays the hidden check over the copy and runs the task's
selectors through the session test tool, unguarded. A coding task passes when
those tests pass. A test-writing task passes when the files the mutants touch
are unchanged from the starting copy, the selectors pass, and every mutant
makes them fail. A research task is not graded here: its answer and rubric
are written side by side for a person to judge. The result is
``<out>/grade.json``.

    python -B study_session.py prepare --task <task.json> --repo <repository> --snapshots <folder>
    python -B study_session.py grade --task <task.json> --repo <repository> --session <session folder> --out <new folder>
"""

from __future__ import annotations

import argparse
import hashlib
import json
import pathlib
import shutil
import sys

import study_task_check as check

GUIDANCE_FILES = ("CLAUDE.md", "AGENTS.md")
BUILD_OUTPUT = shutil.ignore_patterns("bin", "obj", "target", "node_modules", "__pycache__", ".pytest_cache")


def prepare(args) -> int:
    task = json.loads(args.task.read_text(encoding="utf-8"))
    home = args.snapshots / task["id"]
    home.mkdir(parents=True)
    scratch = home / "build"
    scratch.mkdir()
    work = check.starting_tree(args.repo, task, scratch)
    if task.get("check", {}).get("visible"):
        check.overlay(args.task, task, args.repo, work)
    tree = home / "tree"
    work.rename(tree)
    shutil.rmtree(scratch)
    solver = {key: task[key] for key in ("id", "repository", "slot", "kind", "instruction")}
    (home / "solver.json").write_text(json.dumps(solver, indent=1) + "\n", encoding="utf-8", newline="\n")
    arguments = ["--task", str(home / "solver.json"), "--snapshot", str(tree), "--repo", task["repository"], "--arm", "plain",
                 "--keep-work"]
    if "check" in task:
        (home / "profile.json").write_text(json.dumps(task["check"]["profile"], indent=1) + "\n", encoding="utf-8", newline="\n")
        arguments += ["--checked-windows", "--verification", str(home / "profile.json")]
    for name in GUIDANCE_FILES:
        if (tree / name).is_file():
            shutil.copyfile(tree / name, home / "guidance.txt")
            # The runner names the file in the prompt; keep the repository's own name.
            (home / name).write_bytes((tree / name).read_bytes())
            arguments += ["--guidance-file", str(home / name)]
            break
    record = {"task": task["id"], "task_sha256": hashlib.sha256(args.task.read_bytes()).hexdigest(),
              "files": sum(1 for path in tree.rglob("*") if path.is_file()), "runner_arguments": arguments}
    (home / "prepared.json").write_text(json.dumps(record, indent=1) + "\n", encoding="utf-8", newline="\n")
    print(json.dumps(record))
    return 0


def grade(args) -> int:
    task = json.loads(args.task.read_text(encoding="utf-8"))
    args.out.mkdir(parents=True)
    result = {"schema": "airk.private.study-grade/1", "task": task["id"], "session": str(args.session),
              "task_sha256": hashlib.sha256(args.task.read_bytes()).hexdigest()}
    if "check" not in task:
        answer = args.session / "answer.md"
        result.update(kind="research", graded=False, rubric=task["rubric"],
                      answer=answer.read_text(encoding="utf-8", errors="replace") if answer.is_file() else None)
        (args.out / "grade.json").write_text(json.dumps(result, indent=1) + "\n", encoding="utf-8", newline="\n")
        print(f"{task['id']}: research, to be judged by hand against {len(task['rubric']['facts'])} facts")
        return 0
    session = args.out / "copy"
    session.mkdir()
    (session / "verification").mkdir()
    work = session / "work"
    shutil.copytree(args.session / "work", work, ignore=BUILD_OUTPUT)
    if task["check"].get("kind") == "mutation":
        scratch = args.out / "start"
        scratch.mkdir()
        start = check.starting_tree(args.repo, task, scratch)
        touched = sorted({mutant["path"] for mutant in task["check"]["mutants"]})
        changed = [name for name in touched if (work / name).read_bytes() != (start / name).read_bytes()]
        shutil.rmtree(scratch)
        own = check.run(session, task)
        outcomes = {"own_tests_pass": own["passed"], "product_code_unchanged": not changed, "mutants": {}}
        if own["passed"] and not changed:
            for mutant in task["check"]["mutants"]:
                target = work / mutant["path"]
                original = target.read_bytes()
                find, replace = (check.as_file(original, mutant[key]) for key in ("find", "replace"))
                target.write_bytes(original.replace(find, replace))
                try:
                    outcomes["mutants"][mutant["id"]] = "caught" if not check.run(session, task)["passed"] else "missed"
                finally:
                    target.write_bytes(original)
        caught = sum(value == "caught" for value in outcomes["mutants"].values())
        result.update(kind="mutation", graded=True, **outcomes, caught=caught, of=len(task["check"]["mutants"]),
                      passed=own["passed"] and not changed and caught == len(task["check"]["mutants"]),
                      tail=own["tail"])
    else:
        laid = check.overlay(args.task, task, args.repo, work)
        outcome = check.run(session, task)
        result.update(kind="tests", graded=True, passed=outcome["passed"], overlay=laid, tail=outcome["tail"])
    (args.out / "grade.json").write_text(json.dumps(result, indent=1) + "\n", encoding="utf-8", newline="\n")
    shutil.rmtree(session)
    print(f"{task['id']}: {'PASS' if result['passed'] else 'FAIL'}"
          + (f" ({result['caught']} of {result['of']} planted faults caught)" if result["kind"] == "mutation" else ""))
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("prepare", "grade"):
        command = commands.add_parser(name)
        command.add_argument("--task", required=True, type=pathlib.Path)
        command.add_argument("--repo", required=True, type=pathlib.Path)
    commands.choices["prepare"].add_argument("--snapshots", required=True, type=pathlib.Path)
    commands.choices["grade"].add_argument("--session", required=True, type=pathlib.Path)
    commands.choices["grade"].add_argument("--out", required=True, type=pathlib.Path)
    args = parser.parse_args(argv)
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    return prepare(args) if args.command == "prepare" else grade(args)


if __name__ == "__main__":
    sys.exit(main())
