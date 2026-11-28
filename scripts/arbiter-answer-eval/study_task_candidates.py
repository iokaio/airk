# SPDX-License-Identifier: Apache-2.0
"""List commits a study task could be drawn from: those that changed code together with tests.

Evaluation tooling for the agent study (``docs/arbiter/agent-needs-sessions.md``,
section 4.1). A task's snapshot is a commit's parent and its independent check
is that commit's own tests, so a candidate is a non-merge commit that touched
at least one source file and at least one test file. This script only lists
candidates with what they touched; choosing tasks and writing their statements
is done by hand. It reads Git history and writes nothing to the repository.

Input: a repository folder. Output: one line a candidate, newest first, and
with ``--json`` the full records.

    python -B study_task_candidates.py --repo <folder> [--limit 400] [--max-files 25] [--json <file>]
"""

from __future__ import annotations

import argparse
import json
import pathlib
import re
import subprocess
import sys

TEST = re.compile(r"(^|/)(tests?|__tests__|spec|specs)(/|$)|(^|/)test_[^/]+\.py$|[._-](test|spec|tests)\.[a-z]+$|Tests?\.cs$",
                  re.IGNORECASE)
SOURCE = re.compile(r"\.(cs|rs|py|ts|tsx|js|mjs|vue|java|go|kt|swift|cshtml|razor|sql|proto)$", re.IGNORECASE)
SKIP = re.compile(r"(^|/)(node_modules|bin|obj|target|dist|generated|migrations)(/|$)|\.g\.cs$|_generated\.", re.IGNORECASE)


def git(repo: pathlib.Path, *arguments: str) -> str:
    return subprocess.run(["git", "-C", str(repo), *arguments], capture_output=True, text=True, encoding="utf-8",
                          errors="replace", check=True).stdout


def candidates(repo: pathlib.Path, limit: int, max_files: int) -> list[dict]:
    log = git(repo, "log", f"-{limit}", "--no-merges", "--format=%x1e%H%x1f%ad%x1f%s", "--date=short", "--numstat")
    found = []
    for block in log.split("\x1e")[1:]:
        head, _, body = block.partition("\n")
        commit, date, subject = head.split("\x1f", 2)
        tests, sources, other, lines = [], [], 0, 0
        for row in body.splitlines():
            parts = row.split("\t")
            if len(parts) != 3:
                continue
            added, removed, path = parts
            if SKIP.search(path):
                continue
            if TEST.search(path):
                tests.append(path)
            elif SOURCE.search(path):
                sources.append(path)
                lines += (int(added) if added.isdigit() else 0) + (int(removed) if removed.isdigit() else 0)
            else:
                other += 1
        if tests and sources and len(tests) + len(sources) <= max_files:
            kinds = sorted({pathlib.PurePosixPath(path).suffix.lower() for path in sources})
            found.append({"commit": commit[:12], "date": date, "subject": subject.strip(), "sources": sources,
                          "tests": tests, "other_files": other, "source_lines": lines, "languages": kinds,
                          "width": "narrow" if len(sources) <= 2 else "broad"})
    return found


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--repo", required=True, type=pathlib.Path)
    parser.add_argument("--limit", type=int, default=400, help="commits of history to scan")
    parser.add_argument("--max-files", type=int, default=25, help="skip commits touching more source and test files")
    parser.add_argument("--json", type=pathlib.Path)
    args = parser.parse_args(argv)
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    found = candidates(args.repo, args.limit, args.max_files)
    for row in found:
        print(f"{row['commit']} {row['date']} {row['width']:<6} src {len(row['sources']):>2} test {len(row['tests']):>2} "
              f"lines {row['source_lines']:>5} {','.join(row['languages']):<14} {row['subject'][:90]}")
    print(json.dumps({"scanned": args.limit, "candidates": len(found),
                      "narrow": sum(row["width"] == "narrow" for row in found),
                      "broad": sum(row["width"] == "broad" for row in found)}))
    if args.json:
        args.json.write_text(json.dumps(found, indent=1) + "\n", encoding="utf-8", newline="\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
