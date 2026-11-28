# SPDX-License-Identifier: Apache-2.0
"""Find candidate commits whose source changes alone can be taken back out of the newest commit.

Evaluation tooling for the agent study (``docs/arbiter/back-to-rust.md``, Phase 0
step 0.2). A larger study task starts from the head commit with one earlier
change to several source files taken back out, and the repository's own tests
at head are its hidden check. Whole commits rarely reverse at head, because
they also touch tests and notes that changed later; the source files alone
reverse more often.

For each candidate of ``study_task_candidates.py`` (a commit that changed source
and tests) with at least ``--min-sources`` source files, this script checks,
without touching any working tree, whether that commit's diff of its source
files applies in reverse to a clean export of ``--head``. It writes nothing to
the repository; with ``--json`` it writes the passing candidates.

    python -B study_reversible_sources.py --repo <folder> [--head HEAD] [--min-sources 2] [--json <file>]
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import subprocess
import sys
import tarfile
import tempfile

import study_task_candidates as candidates_module


def reverses(repo: pathlib.Path, tree: pathlib.Path, commit: str, paths: list[str]) -> bool:
    patch = subprocess.run(["git", "-C", str(repo), "diff", "--binary", f"{commit}~1", commit, "--", *paths],
                           capture_output=True, check=True).stdout
    if not patch:
        return False
    # The export may sit under another repository; a ceiling keeps Git from treating it as part of that one.
    result = subprocess.run(["git", "apply", "-R", "--check", "--ignore-whitespace", "-"], input=patch, cwd=tree,
                            capture_output=True, env={**os.environ, "GIT_CEILING_DIRECTORIES": str(tree.parent)})
    return result.returncode == 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--repo", required=True, type=pathlib.Path)
    parser.add_argument("--head", default="HEAD")
    parser.add_argument("--limit", type=int, default=400)
    parser.add_argument("--min-sources", type=int, default=2)
    parser.add_argument("--json", type=pathlib.Path)
    args = parser.parse_args(argv)
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    found = [c for c in candidates_module.candidates(args.repo, args.limit, 25) if len(c["sources"]) >= args.min_sources]
    passing = []
    with tempfile.TemporaryDirectory() as scratch:
        tree = pathlib.Path(scratch) / "tree"
        tree.mkdir()
        archive = pathlib.Path(scratch) / "head.tar"
        archive.write_bytes(subprocess.run(["git", "-C", str(args.repo), "archive", "--format=tar", args.head],
                                           capture_output=True, check=True).stdout)
        with tarfile.open(archive) as tar:
            tar.extractall(tree, filter="data")
        for candidate in found:
            if reverses(args.repo, tree, candidate["commit"], candidate["sources"]):
                passing.append(candidate)
                print(f"{candidate['commit'][:10]} {candidate['date']} {len(candidate['sources'])} sources "
                      f"{len(candidate['tests'])} tests  {candidate['subject'][:90]}")
    if args.json:
        args.json.write_text(json.dumps(passing, indent=1) + "\n", encoding="utf-8", newline="\n")
    print(f"{len(passing)} of {len(found)} candidates with {args.min_sources}+ source files reverse at {args.head}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
