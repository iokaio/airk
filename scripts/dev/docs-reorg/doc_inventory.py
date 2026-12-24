# SPDX-License-Identifier: Apache-2.0
"""Print one tab-separated row of facts for every tracked document.

Covers tracked files in the repository root with a document extension and every
tracked file under docs/. Read-only: it reads the working tree and Git, and
writes only to standard output. It proposes nothing; people and planners decide
what to do with each file.
"""

import collections
import os
import posixpath
import re
import subprocess
import sys
import urllib.parse

DOC_EXT = {".md", ".txt", ".html", ".docx", ".pdf"}
TEXT_LIMIT = 4_000_000
LINK = re.compile(r"\]\(<?([^)\s>]+)>?(?:\s+\"[^\"]*\")?\)|(?:href|src)=\"([^\"]+)\"")
REF_LINK = re.compile(r"^\s*\[[^\]]+\]:\s+<?(\S+?)>?\s*$", re.M)
STATUS = re.compile(
    r"historical|superseded|closed|dated|archived|not current|suspended|proposal|draft", re.I
)


def git(*args):
    return subprocess.run(
        ["git", *args], check=True, capture_output=True, encoding="utf-8"
    ).stdout


def read(path):
    try:
        if os.path.getsize(path) > TEXT_LIMIT:
            return None
        with open(path, "rb") as handle:
            data = handle.read()
    except OSError:
        return None
    return None if b"\0" in data else data.decode("utf-8", "replace")


def last_changes():
    """Newest commit date for each path, from one history walk."""
    dates, date = {}, ""
    for line in git("-c", "core.quotePath=false", "log", "--format=@%cs", "--name-only").splitlines():
        if line.startswith("@"):
            date = line[1:]
        elif line:
            dates.setdefault(line, date)
    return dates


def main():
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    tracked = git("-c", "core.quotePath=false", "ls-files").splitlines()
    names = set(tracked)
    documents = [
        p for p in tracked
        if p.startswith("docs/") or ("/" not in p and os.path.splitext(p)[1] in DOC_EXT)
    ]
    wanted = set(documents)
    links, strings = collections.defaultdict(set), collections.defaultdict(set)
    texts = {}
    mention = re.compile(r"docs/[A-Za-z0-9_.\-/]+")
    for path in tracked:
        text = read(path)
        if text is None:
            continue
        if path in wanted:
            texts[path] = text
        is_document = path.endswith((".md", ".html"))
        if is_document:
            for match in [a or b for a, b in LINK.findall(text)] + REF_LINK.findall(text):
                target = urllib.parse.unquote(match.split("#")[0].split("?")[0])
                if not target or "://" in target or target.startswith("mailto:"):
                    continue
                full = posixpath.normpath(posixpath.join(posixpath.dirname(path), target))
                if full in wanted and full != path:
                    links[full].add(path)
        if not path.startswith("docs/") and not is_document:
            for found in mention.findall(text):
                found = found.rstrip("./")
                if found in names:
                    strings[found].add(path)
    dates = last_changes()
    print("\t".join([
        "path", "bytes", "words", "last_change", "inbound_doc_links",
        "inbound_links_outside_history", "non_document_references", "referring_files",
        "status_words_in_opening", "title",
    ]))
    for path in documents:
        text = texts.get(path) if os.path.splitext(path)[1] in DOC_EXT else None
        words = len(text.split()) if text else ""
        title = ""
        status = ""
        if text and path.endswith((".md", ".txt")):
            heading = re.search(r"^#\s+(.+)$", text, re.M)
            title = heading.group(1).strip() if heading else ""
            status = ",".join(sorted({w.lower() for w in STATUS.findall(text[:1200])}))
        outside = [p for p in links[path] if not p.startswith("docs/history/")]
        row = [
            path, os.path.getsize(path) if os.path.exists(path) else "", words,
            dates.get(path, ""), len(links[path]), len(outside), len(strings[path]),
            ";".join(sorted(strings[path])[:6]), status, title,
        ]
        print("\t".join(str(v).replace("\t", " ") for v in row))


if __name__ == "__main__":
    main()
