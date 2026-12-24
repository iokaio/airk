# SPDX-License-Identifier: Apache-2.0
"""Compare the links that touch moved pages, before and after a move map runs.

    python -B scripts/dev/docs-reorg/link_snapshot.py snapshot --map <map> --side old --out before.tsv
    (apply the map)
    python -B scripts/dev/docs-reorg/link_snapshot.py snapshot --map <map> --side new --out after.tsv
    python -B scripts/dev/docs-reorg/link_snapshot.py compare --map <map> before.tsv after.tsv

`snapshot` lists every relative link in tracked .md and .html files and in
llms.txt whose source or target is a page of the map: source, line, the target
as written, the file it resolves to, its fragment, whether the file exists and
whether the fragment names a heading or an id of that file. It also lists
`main` branch GitHub URLs of those pages. `--side old` reads the map's old
paths, for the tree before the move; `--side new` reads its new paths.

`compare` translates the earlier rows through the map and reports every link
that is missing afterwards, or whose fragment or result changed. Links that are
only in the later snapshot are counted as added. It exits 1 when a link is
missing or changed. Lines are not compared, because a notice added to a moved
page shifts them.

This script has its own link reader, so that it does not repeat a mistake of
docs_reorg.py. It reads the tree and writes only the file named by --out.
"""
import argparse
from collections import Counter
import csv
from pathlib import Path
import posixpath
import re
import subprocess
import sys
from urllib.parse import unquote

ROOT = Path(__file__).resolve().parents[3]
FIELDS = ("source", "line", "target", "resolved", "fragment", "file", "anchor")
LINK = re.compile(r"\]\(\s*<?([^)\s>]+)>?|^[ ]{0,3}\[[^\]\n]+\]:[ \t]*<?(\S+?)>?(?:\s|$)|\b(?:href|src)\s*=\s*[\"']([^\"']+)[\"']",
                  re.MULTILINE | re.IGNORECASE)
MAIN_URL = re.compile(r"(?:github\.com/iokaio/airk/(?:blob|tree)/main/|raw\.githubusercontent\.com/iokaio/airk/main/)"
                      r"(docs/[A-Za-z0-9_.\-/]+)(#[A-Za-z0-9_.\-]+)?")
SCHEME = re.compile(r"[A-Za-z][A-Za-z0-9+.-]*:")
HEADING = re.compile(r"#{1,6}\s+(.*)")
IDS = re.compile(r"\b(?:id|name)\s*=\s*[\"']([^\"']+)[\"']")


def tracked(root):
    done = subprocess.run(["git", "-c", "core.quotepath=off", "ls-files", "-z"], cwd=root, capture_output=True, check=True)
    return [path for path in done.stdout.decode("utf-8").split("\0") if path]


def read_map(map_file):
    """Return the (old, new) rules of a move map; a rule ending in `/` covers a folder."""
    rules = []
    for line in Path(map_file).read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        old, arrow, rest = line.partition(" => ")
        if not arrow:
            raise SystemExit(f"{map_file}: expected 'old => new' in {line!r}")
        new = rest.split()[0]
        rules.append((old.strip(), old.strip() if new == "=" else new))
    return rules


def translate(path, rules):
    """Give the path after the move; the most specific rule wins, as in docs_reorg.py."""
    best = None
    for old, new in rules:
        if path == old or (old.endswith("/") and path.startswith(old)):
            if best is None or len(old) > len(best[0]):
                best = (old, new)
    if best is None:
        return path
    return best[1] + path[len(best[0]):]


def slug(heading):
    """GitHub's heading anchor: lower case, punctuation dropped, spaces to hyphens."""
    text = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", heading.strip().lower())
    text = re.sub(r"<[^>]+>", "", text).replace("`", "")
    return re.sub(r"[^\w\- ]", "", text).replace(" ", "-")


def anchors(text):
    found, seen, fenced = set(), Counter(), False
    for line in text.split("\n"):
        if line.lstrip().startswith(("```", "~~~")):
            fenced = not fenced
        if fenced:
            continue
        match = HEADING.match(line)
        if match:
            name = slug(match.group(1))
            found.add(name if not seen[name] else f"{name}-{seen[name]}")
            seen[name] += 1
        found.update(IDS.findall(line))
    return found


def snapshot(root, rules, side):
    files = tracked(root)
    known = set(files)
    folders = set()
    for path in files:
        folder = posixpath.dirname(path)
        while folder:
            folders.add(folder)
            folder = posixpath.dirname(folder)
    pick = 0 if side == "old" else 1
    exact = {rule[pick] for rule in rules if not rule[pick].endswith("/")}
    prefixes = tuple(rule[pick] for rule in rules if rule[pick].endswith("/"))
    olds = [rule[0] for rule in rules]

    def page(path):
        return path in exact or (prefixes and path.startswith(prefixes)) or path + "/" in prefixes

    cache = {}

    def anchor_set(path):
        if path not in cache:
            cache[path] = anchors((root / path).read_text(encoding="utf-8", errors="replace"))
        return cache[path]

    rows = []
    for source in sorted(files):
        if not (source.endswith((".md", ".html")) or source == "llms.txt") or not (root / source).is_file():
            continue
        text = (root / source).read_text(encoding="utf-8", errors="replace")
        for match in MAIN_URL.finditer(text):
            target = match.group(1).rstrip(".")
            before = translate(target, [(old, old) for old in olds]) if side == "old" else target
            if page(before):
                line = text.count("\n", 0, match.start()) + 1
                rows.append((source, line, match.group(0), target, (match.group(2) or "")[1:],
                             "yes" if target in known or target.rstrip("/") in folders else "no", "main-url"))
        for match in LINK.finditer(text):
            raw = match.group(1) or match.group(2) or match.group(3)
            if SCHEME.match(raw) or raw.startswith(("#", "//", "{", "$")):
                continue
            path, _, fragment = raw.partition("#")
            path = unquote(path.split("?")[0])
            if not path:
                continue
            resolved = posixpath.normpath(posixpath.join(posixpath.dirname(source), path))
            if not (page(source) or page(resolved)):
                continue
            exists = resolved in known or resolved in folders
            if not fragment:
                state = "-"
            elif not exists or resolved not in known or not resolved.endswith((".md", ".html")):
                state = "unchecked"
            else:
                names = anchor_set(resolved)
                state = "yes" if unquote(fragment) in names or unquote(fragment).lower() in names else "no"
            line = text.count("\n", 0, match.start()) + 1
            rows.append((source, line, raw, resolved, fragment, "yes" if exists else "no", state))
    return rows


def key(row, rules):
    return (translate(row["source"], rules), translate(row["resolved"], rules), row["fragment"], row["file"], row["anchor"])


def load(path):
    with open(path, encoding="utf-8", newline="") as handle:
        return list(csv.DictReader(handle, delimiter="\t"))


def compare(rules, before, after):
    same = [(old, old) for old, _new in rules]
    earlier = Counter(key(row, rules) for row in before)
    later = Counter(key(row, same) for row in after)
    problems = []
    for item, count in sorted((earlier - later).items()):
        source, resolved, fragment, exists, state = item
        others = [other for other in later if other[:3] == item[:3]]
        if others:
            problems.append(f"changed {source} -> {resolved}#{fragment}: file {exists}, fragment {state} before; "
                            f"file {others[0][3]}, fragment {others[0][4]} after")
        else:
            problems.append(f"missing {source} -> {resolved}#{fragment} ({count})")
    added = sum((later - earlier).values())
    return problems, added


def main(argv=None, root=ROOT):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    modes = parser.add_subparsers(dest="mode", required=True)
    take = modes.add_parser("snapshot")
    take.add_argument("--map", required=True)
    take.add_argument("--side", choices=("old", "new"), required=True)
    take.add_argument("--out", required=True)
    match = modes.add_parser("compare")
    match.add_argument("--map", required=True)
    match.add_argument("before")
    match.add_argument("after")
    args = parser.parse_args(argv)
    rules = read_map(args.map)
    if args.mode == "snapshot":
        rows = snapshot(root, rules, args.side)
        with open(args.out, "w", encoding="utf-8", newline="") as handle:
            writer = csv.writer(handle, delimiter="\t", lineterminator="\n")
            writer.writerow(FIELDS)
            writer.writerows(rows)
        broken = sum(1 for row in rows if row[5] == "no" or row[6] == "no")
        print(f"link snapshot ({args.side}): {len(rows)} links touch the map's pages; {broken} do not resolve")
        return 0
    before, after = load(args.before), load(args.after)
    problems, added = compare(rules, before, after)
    for problem in problems:
        print(problem)
    print(f"link comparison: {len(before)} links before, {len(after)} after, {added} added, {len(problems)} missing or changed")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
