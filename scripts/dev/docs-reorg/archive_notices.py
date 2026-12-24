# SPDX-License-Identifier: Apache-2.0
"""Put the opening notice on archived pages and keep the archive index in step.

    python -B scripts/dev/docs-reorg/archive_notices.py apply   # add missing notices, rewrite the index
    python -B scripts/dev/docs-reorg/archive_notices.py check   # exit 1 on a problem

archive-pages.tsv, beside this file, names each page under docs/archives/, the
versions it describes and the AIRK 1.10 page that replaces it. A path ending in
`/` covers every Markdown page under that folder.

`apply` adds one line under the title of each listed page: the versions and a
link to the 1.10 page. It rewrites the table between the index markers in
docs/archives/README.md. A page that already has its notice is left alone.

`check` reports a Markdown page under docs/archives/ that no row covers, a row
without a page, a page without its notice, a 1.10 page that does not exist and
an index that differs from the rows.
"""
import argparse
import csv
from pathlib import Path
import posixpath
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[3]
PAGES = Path(__file__).resolve().parent / "archive-pages.tsv"
ARCHIVES = "docs/archives/"
README = ARCHIVES + "README.md"
START, END = "<!-- archive index: start -->", "<!-- archive index: end -->"
LEAD = "> **Archived page.**"


def tracked(root, folder):
    done = subprocess.run(["git", "-c", "core.quotepath=off", "ls-files", "-z", "--", folder],
                          cwd=root, capture_output=True, check=True)
    return [path for path in done.stdout.decode("utf-8").split("\0") if path]


def read_rows(pages=PAGES):
    lines = [line for line in pages.read_text(encoding="utf-8").splitlines() if line and not line.startswith("#")]
    return list(csv.DictReader(lines, delimiter="\t"))


def relative(from_file, target):
    path, mark, fragment = target.partition("#")
    return posixpath.relpath(path, posixpath.dirname(from_file)) + mark + fragment


def notice(page, row):
    return (f"{LEAD} It describes AIRK {row['versions']}. "
            f"For AIRK 1.10, read [{row['label']}]({relative(page, row['current_page'])}).")


def covered(rows, files):
    """Map each archived Markdown page to its row; the longest matching path wins."""
    result = {}
    for path in files:
        if not path.endswith(".md") or path == README:
            continue
        matches = [row for row in rows
                   if path == row["path"] or (row["path"].endswith("/") and path.startswith(row["path"]))]
        result[path] = max(matches, key=lambda row: len(row["path"])) if matches else None
    return result


def title(root, path):
    first = (root / path).read_text(encoding="utf-8", errors="replace").split("\n", 1)[0]
    return first.lstrip("# ").strip() or posixpath.basename(path)


def index(root, rows):
    lines = ["| Page | Describes AIRK | AIRK 1.10 page |", "| --- | --- | --- |"]
    for row in sorted(rows, key=lambda row: row["path"]):
        path = row["path"]
        entry = path + "README.md" if path.endswith("/") else path
        name = f"{title(root, entry)} (folder)" if path.endswith("/") else title(root, entry)
        lines.append(f"| [{name}]({relative(README, entry)}) | {row['versions']} "
                     f"| [{row['label']}]({relative(README, row['current_page'])}) |")
    return "\n".join(lines)


def split_readme(text):
    head, found, rest = text.partition(START)
    _old, closed, tail = rest.partition(END)
    return (head, tail) if found and closed else None


def apply(root, rows):
    changed = 0
    for path, row in sorted(covered(rows, tracked(root, ARCHIVES)).items()):
        if row is None:
            continue
        text = (root / path).read_bytes().decode("utf-8")
        newline = "\r\n" if "\r\n" in text else "\n"
        lines = text.split(newline)
        line = notice(path, row)
        present = [number for number, value in enumerate(lines[:5]) if value.startswith(LEAD)]
        if present and lines[present[0]] == line:
            continue
        if present:
            lines[present[0]] = line
        elif lines[0].startswith("# "):
            lines[1:1] = ["", line] + ([] if len(lines) > 1 and not lines[1] else [""])
        else:
            lines[0:0] = [line, ""]
        text = newline.join(lines)
        (root / path).write_bytes(text.encode("utf-8"))
        changed += 1
    readme = root / README
    parts = split_readme(readme.read_text(encoding="utf-8")) if readme.is_file() else None
    if parts is None:
        raise SystemExit(f"{README}: add the lines {START} and {END} where the index belongs")
    readme.write_bytes((parts[0] + START + "\n" + index(root, rows) + "\n" + END + parts[1]).encode("utf-8"))
    print(f"archive notices: {changed} pages changed, index rewritten")
    return 0


def check(root, rows):
    problems = []
    files = tracked(root, ARCHIVES)
    pages = covered(rows, files)
    for row in rows:
        target = row["current_page"].partition("#")[0]
        if not (root / target).is_file():
            problems.append(f"{row['path']}: the 1.10 page {target} does not exist")
        if not any(found is row for found in pages.values()):
            problems.append(f"{row['path']}: no archived page")
    for path, row in sorted(pages.items()):
        if row is None:
            problems.append(f"{path}: no row in {PAGES.name}")
        elif notice(path, row) not in (root / path).read_text(encoding="utf-8", errors="replace").split("\n")[:5]:
            problems.append(f"{path}: the opening notice is missing or out of date")
    parts = split_readme((root / README).read_text(encoding="utf-8")) if (root / README).is_file() else None
    if parts is None:
        problems.append(f"{README}: no index markers")
    elif (parts[0] + START + "\n" + index(root, rows) + "\n" + END + parts[1]) != (root / README).read_text(encoding="utf-8"):
        problems.append(f"{README}: the index differs from {PAGES.name}; run apply")
    for problem in problems:
        print(problem)
    print(f"archive notices check: {len(pages)} pages, {len(problems)} problems")
    return 1 if problems else 0


def main(argv=None, root=ROOT):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("mode", choices=("apply", "check"))
    args = parser.parse_args(argv)
    rows = read_rows()
    return apply(root, rows) if args.mode == "apply" else check(root, rows)


if __name__ == "__main__":
    sys.exit(main())
