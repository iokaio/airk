# SPDX-License-Identifier: Apache-2.0
"""Prove a study task's check: it fails on the starting code and passes on the real change.

Evaluation tooling for the agent study (``docs/arbiter/agent-needs-sessions.md``,
section 4.1). A coding task is drawn from a commit: the session starts from
``base_commit`` and the independent check is a set of tests the solver never
sees. A commit often bundles several changes, so the check is usually a few
tests extracted by hand into files kept beside the task. This script freezes
nothing by itself; it proves a hand-written task is sound before it is used.

For one task it makes two clean copies of tracked files under ``--work``
(``git archive``, never the user's checkout): the base commit and the
solution commit. It lays the check files over each, runs the task's selectors
through the session test tool (``session_verify.py``, unguarded: no agent is
present), and requires the base copy to FAIL and the solution copy to PASS.
It writes ``check-proof.json`` beside the task with both outcomes and the
digests of the task and check files.

Task file (private, under the campaign folder), ``airk.private.study-task/1``::

    {"schema": "airk.private.study-task/1", "id": "servicewire-E1", "repository": "ServiceWire",
     "kind": "bugfix", "width": "narrow", "area": "logging", "instruction": "...",
     "base_commit": "<sha>", "solution_commit": "<sha>",
     "check": {"overlay": [{"path": "src/Tests/Unit/X/CheckE1.cs", "file": "check/CheckE1.cs"}],
               "visible": false,
               "selectors": ["src/Tests/Unit/X/X.csproj::CheckE1"],
               "profile": {"kind": "dotnet-test", "runtime": "...", "projects": ["src/Tests/Unit/X/X.csproj"]}}}

A task may instead start from a newer commit with one change taken back out,
which keeps old history usable when its own dependencies are no longer
installed: ``"revert": {"commit": "<sha>", "paths": ["src/...", "tests/..."]}``
makes the base copy from ``solution_commit`` with that commit's changes to
those paths applied in reverse, and ``base_commit`` is then omitted. The same
function (``starting_tree``) is what a session's starting copy must be built
with.

``overlay`` entries copy ``file`` (relative to the task file) to ``path`` in
the checkout; an entry with ``"from": "solution"`` instead takes ``path`` from
the solution commit. ``visible`` says whether the session also starts with the
check files in place (a bug-fix task that names its failing test).

    python -B study_task_check.py --task <task.json> --repo <repository folder> --work <new empty folder>
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import pathlib
import subprocess
import sys
import tarfile
import tempfile

import session_verify

SCHEMA = "airk.private.study-task/1"


def git(repo: pathlib.Path, *arguments: str) -> bytes:
    return subprocess.run(["git", "-C", str(repo), *arguments], capture_output=True, check=True).stdout


def checkout(repo: pathlib.Path, commit: str, session: pathlib.Path, revert: dict | None = None) -> pathlib.Path:
    """A clean copy of the commit's tracked files at ``session/work``, with the tool's record folder.
    With ``revert``, that commit's changes to the named paths are then taken back out."""
    work = session / "work"
    work.mkdir(parents=True)
    (session / "verification").mkdir()
    with tempfile.TemporaryDirectory(dir=session) as scratch:
        archive = pathlib.Path(scratch) / "tree.tar"
        archive.write_bytes(git(repo, "archive", "--format=tar", commit))
        with tarfile.open(archive) as tar:
            tar.extractall(work, filter="data")
        if revert:
            patch = pathlib.Path(scratch) / "change.patch"
            patch.write_bytes(git(repo, "diff", "--binary", f"{revert['commit']}~1", revert["commit"], "--", *revert["paths"]))
            if not patch.stat().st_size:
                raise ValueError("the commit to take back out changes none of the named paths")
            # The copy may sit inside another repository's folder tree. Without a ceiling Git treats it
            # as part of that repository, skips every path and still reports success.
            before = {name: (work / name).read_bytes() if (work / name).is_file() else None for name in revert["paths"]}
            subprocess.run(["git", "apply", "-R", "--ignore-whitespace", "--whitespace=nowarn", str(patch)],
                           cwd=work, check=True, capture_output=True,
                           env={**os.environ, "GIT_CEILING_DIRECTORIES": str(work.parent)})
            unchanged = [name for name in revert["paths"]
                         if ((work / name).read_bytes() if (work / name).is_file() else None) == before[name]]
            if unchanged:
                raise ValueError(f"taking the change back out left these paths as they were: {unchanged}")
    return work


def starting_tree(repo: pathlib.Path, task: dict, session: pathlib.Path) -> pathlib.Path:
    """The tree a session of this task starts from, before any visible check or start overlay."""
    if task.get("revert"):
        return checkout(repo, task["solution_commit"], session, task["revert"])
    return checkout(repo, task["base_commit"], session)


def overlay(task_file: pathlib.Path, task: dict, repo: pathlib.Path, work: pathlib.Path) -> list[dict]:
    laid = []
    for entry in task["check"]["overlay"]:
        target = (work / entry["path"]).resolve()
        if not target.is_relative_to(work.resolve()):
            raise ValueError(f"check file escapes the checkout: {entry['path']}")
        data = (git(repo, "show", f"{task['solution_commit']}:{entry['path']}") if entry.get("from") == "solution"
                else (task_file.parent / entry["file"]).read_bytes())
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
        laid.append({"path": entry["path"], "sha256": hashlib.sha256(data).hexdigest()})
    return laid


def run(session: pathlib.Path, task: dict) -> dict:
    profile_path = session / "verification-profile.json"
    profile_path.write_text(json.dumps(task["check"]["profile"]), encoding="utf-8")
    server = session_verify.Server(session, session_verify.profile(profile_path), guarded=False)
    result = server.execute({"selectors": task["check"]["selectors"]})
    text = result["content"][0]["text"]
    return {"passed": not result["isError"], "tail": text[-1200:]}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--task", required=True, type=pathlib.Path)
    parser.add_argument("--repo", required=True, type=pathlib.Path)
    parser.add_argument("--work", required=True, type=pathlib.Path, help="new folder for the two copies")
    args = parser.parse_args(argv)
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    task = json.loads(args.task.read_text(encoding="utf-8"))
    if task.get("schema") != SCHEMA:
        raise SystemExit(f"not a {SCHEMA} file")
    args.work.mkdir(parents=True)
    outcomes = {}
    for name in ("base", "solution"):
        session = args.work / name
        session.mkdir()
        commit = task["solution_commit"] if name == "solution" or task.get("revert") else task["base_commit"]
        work = starting_tree(args.repo, task, session) if name == "base" else checkout(args.repo, commit, session)
        laid = overlay(args.task, task, args.repo, work)
        outcomes[name] = {"commit": commit, "overlay": laid, **run(session, task)}
        print(f"{task['id']} {name}: {'PASS' if outcomes[name]['passed'] else 'FAIL'}")
    sound = not outcomes["base"]["passed"] and outcomes["solution"]["passed"]
    proof = {"schema": "airk.private.study-task-proof/1", "task": task["id"], "sound": sound,
             "task_sha256": hashlib.sha256(args.task.read_bytes()).hexdigest(), **outcomes}
    (args.task.parent / f"{args.task.stem}.check-proof.json").write_text(json.dumps(proof, indent=1) + "\n",
                                                                         encoding="utf-8", newline="\n")
    if not sound:
        for name in ("base", "solution"):
            print(f"--- {name} output tail\n{outcomes[name]['tail']}")
        print("NOT SOUND: the check must fail on the base commit and pass on the solution commit")
    return 0 if sound else 1


if __name__ == "__main__":
    sys.exit(main())
