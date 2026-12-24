# SPDX-License-Identifier: Apache-2.0
"""Check that docs/campaigns/docs-reorg/dispositions.tsv decides every document once.

    python -B scripts/dev/docs-reorg/disposition_coverage.py [dispositions.tsv]

The documents are the files doc_inventory.py lists: every file under docs/ and
the root files with a document extension, plus LICENSE and NOTICE. Files that
are new and not yet staged count too. A row names one file or a glob, where
`*` also matches `/`. A file with its own row belongs to that row; any other
file must match exactly one glob.

Exit 1 when a document has no row, when two globs claim it, when a row matches
nothing, when a row's `files` count is wrong or when a column holds a value
outside its list. The script reads Git and the table and writes nothing.
"""
from collections import Counter
import csv
import fnmatch
from pathlib import Path
import posixpath
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[3]
TABLE = "docs/campaigns/docs-reorg/dispositions.tsv"
COLUMNS = ["path_or_glob", "files", "current_role", "status", "read_depth", "package", "action",
           "package_b_candidate", "package_b_target", "audience", "blocking_references", "reason"]
DOC_EXT = {".md", ".txt", ".html", ".docx", ".pdf"}
ROOT_EXTRA = {"LICENSE", "NOTICE"}
STATUSES = {"current", "versioned", "historical", "generated"}
# keep: unchanged; revise: rewritten for 1.10; label: stays with a notice or labelled sections;
# archived: moved to docs/archives/.
ACTIONS = {"keep", "revise", "label", "archived"}
PACKAGES = {"A", "none"}


def documents(root):
    done = subprocess.run(["git", "-c", "core.quotepath=off", "ls-files", "-z", "--cached", "--others",
                           "--exclude-standard", "--", "docs", ":(glob)*"], cwd=root, capture_output=True, check=True)
    paths = sorted({path for path in done.stdout.decode("utf-8").split("\0") if path and (root / path).is_file()})
    return [path for path in paths
            if path.startswith("docs/") or path in ROOT_EXTRA
            or ("/" not in path and posixpath.splitext(path)[1] in DOC_EXT)]


def check(root, table):
    with open(table, encoding="utf-8", newline="") as handle:
        rows = list(csv.DictReader(handle, delimiter="\t"))
    problems = []
    if not rows or list(rows[0]) != COLUMNS:
        return [f"columns differ from {COLUMNS}"], Counter(), 0
    keys = [row["path_or_glob"] for row in rows]
    problems += [f"duplicate row {key}" for key, count in Counter(keys).items() if count > 1]
    single = {key for key in keys if "*" not in key}
    globs = [key for key in keys if "*" in key]
    count = Counter()
    paths = documents(root)
    for path in paths:
        if path in single:
            count[path] += 1
            continue
        hits = [glob for glob in globs if fnmatch.fnmatchcase(path, glob)]
        if not hits:
            problems.append(f"no row: {path}")
        elif len(hits) > 1:
            problems.append(f"two globs: {path} matches {', '.join(hits)}")
        else:
            count[hits[0]] += 1
    by_action = Counter()
    for row in rows:
        key = row["path_or_glob"]
        if row["status"] not in STATUSES:
            problems.append(f"status {row['status']!r}: {key}")
        if row["action"] not in ACTIONS:
            problems.append(f"action {row['action']!r}: {key}")
        if row["package"] not in PACKAGES:
            problems.append(f"package {row['package']!r}: {key}")
        if (row["package"] == "none") != (row["action"] == "keep"):
            problems.append(f"package and action disagree: {key}")
        if bool(row["package_b_candidate"]) != bool(row["package_b_target"]):
            problems.append(f"candidate without target: {key}")
        if (row["action"] == "archived") != key.startswith("docs/archives/") and key != "docs/archives/README.md":
            problems.append(f"only pages under docs/archives/ are archived: {key}")
        if count[key] == 0:
            problems.append(f"row matches nothing: {key}")
        elif not row["files"].isdigit() or int(row["files"]) != count[key]:
            problems.append(f"files column says {row['files']}, counted {count[key]}: {key}")
        by_action[row["action"]] += count[key]
    return problems, by_action, len(paths)


def main(argv=None, root=ROOT):
    arguments = sys.argv[1:] if argv is None else argv
    table = Path(arguments[0]) if arguments else root / TABLE
    problems, by_action, total = check(root, table)
    for problem in problems:
        print(problem)
    actions = ", ".join(f"{action} {by_action[action]}" for action in sorted(by_action))
    print(f"disposition coverage: {total} documents; {actions}; {len(problems)} problems")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
