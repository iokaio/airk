# SPDX-License-Identifier: Apache-2.0
"""Build and verify the offline AIRK screen catalogue. See README.md."""
import argparse
import csv
from concurrent.futures import ThreadPoolExecutor
from html.parser import HTMLParser
import json
from pathlib import Path
import re
import unicodedata
from collections import Counter
from dataclasses import dataclass

from pages import pages
from png import optimize, sha

SURFACES = ("Admin", "Help", "Workbench", "Host", "Management")
LINK = re.compile(r"\[[^\]]+\]\((?:<([^>]+)>|([^()]+))\)")
ID = re.compile(r"(?:[WNC])?\d+[a-z]?")
ROOT = Path(__file__).resolve().parents[2]


def slug(value):
    plain = unicodedata.normalize("NFKD", value).encode("ascii", "ignore").decode().lower()
    return re.sub(r"[^a-z0-9]+", "-", plain).strip("-")


def safe_name(value):
    return slug(value)[:72].rstrip("-")


@dataclass
class Screen:
    section: str
    number: str
    host: str
    title: str
    state: str
    images: list

    @property
    def key(self):
        return f"{self.section}/{self.number}"

    @property
    def folder(self):
        numeric = re.fullmatch(r"(\d+)([a-z]?)", self.number)
        prefix = numeric[1].zfill(3) + numeric[2] if numeric else self.number.lower()
        return f"{self.section.lower()}/{prefix}-{safe_name(self.title)}-{safe_name(self.state)}"

    @property
    def variants(self):
        small, large = ("80-columns", "120-columns") if self.number.startswith("C") else ("panel", "wide")
        return [f"{color}-{size}" for size in (small, large) for color in ("dark", "light")]

    @property
    def fixture(self):
        return self.section == "Admin" and self.number.isdecimal() and int(self.number) in {*range(22, 81), 86}


def read_master(path):
    rows, changes, section = {}, {}, ""
    for line in path.read_text(encoding="utf-8-sig").splitlines():
        if line.startswith("## "):
            section = line[3:].strip()
        if not line.startswith("|"):
            continue
        cells = [cell.strip() for cell in line.strip("|").split("|")]
        if section in SURFACES and ID.fullmatch(cells[0]):
            links = [a or b for a, b in LINK.findall(line)]
            if len(links) != 4:
                raise ValueError(f"{section}/{cells[0]} needs four image links")
            screen = Screen(section, *cells[:4], [(path.parent / link).resolve(strict=True) for link in links])
            if screen.key in rows:
                raise ValueError(f"Duplicate screen {screen.key}")
            rows[screen.key] = screen
        if section == "Significant layout changes":
            match = re.fullmatch(r"(Admin|Help|Workbench|Host|Management) ([WNC]?\d+[a-z]?)", cells[0])
            if match:
                changes["/".join(match.groups())] = cells[1]
    if len(rows) != 403 or sum(row.fixture for row in rows.values()) != 60:
        raise ValueError(f"Expected the 403-state edition with 60 bridge states, read {len(rows)} states")
    if len({row.folder for row in rows.values()}) != len(rows) or not changes or changes.keys() - rows.keys():
        raise ValueError("Duplicate output directory or unresolved layout change")
    return rows, changes


def images(rows):
    for row in rows.values():
        for variant, path in zip(row.variants, row.images):
            yield f"{row.key}/{variant}", path, f"{row.folder}/{variant}.png"


def dump(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf8")


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def inventory(args):
    rows, _ = read_master(args.master)
    queue = [{"key": key, "path": str(path), "destination": dest} for key, path, dest in images(rows)]
    # Check native dialogs early, where paths can appear outside the product renderer.
    queue.sort(key=lambda item: ("native" not in item["path"].lower() and "visible" not in item["path"].lower(), item["key"]))
    dump(args.queue, queue)
    totals = Counter(r.section for r in rows.values())
    print(dict(totals), len(queue), "images,", sum(Path(i["path"]).stat().st_size for i in queue), "bytes")


REVIEW = Path(__file__).with_name("approved-images.tsv")
DEFAULT_OUT = ROOT / "docs/design/screens"
FIELDS = ("key", "original_sha", "accepted_sha", "output_sha", "original_bytes", "accepted_bytes", "output_bytes",
          "action", "flags", "replacement_source", "reason")
DOCS = ["README.md", "index.html", "screens.md", "significant-changes.md", "significant-changes.html", "privacy-review.md",
        *(s.lower() + "/index.html" for s in SURFACES)]


def review_table(path):
    with path.open(encoding="utf8", newline="") as source:
        records = list(csv.DictReader(source, delimiter="\t"))
    by_key = {}
    for r in records:
        if r["key"] in by_key:
            raise ValueError("Duplicate approval: " + r["key"])
        r["flags"] = r["flags"].split(",") if r["flags"] else []
        for field in ("original_bytes", "accepted_bytes", "output_bytes"):
            r[field] = int(r[field])
        by_key[r["key"]] = r
    return by_key


def paths_for(rows):
    return DOCS + [dest for _, _, dest in images(rows)]


def layout(args):
    rows, _ = read_master(args.master)
    for path in paths_for(rows):
        print(path)


def build(args):
    rows, changes = read_master(args.master)
    evidence = review_table(args.review)
    jobs = list(images(rows))
    if {key for key, _, _ in jobs} != evidence.keys() or len(changes) != 70:
        raise ValueError("The approvals and the master screen list must describe the same edition")
    replacements = read_json(args.replacements) if args.replacements else {}
    if replacements.keys() - evidence.keys():
        raise ValueError("Unknown replacement key")
    output = args.output.resolve()
    planned = set(paths_for(rows))
    unexpected = [p for p in output.rglob("*") if p.is_file() and p.relative_to(output).as_posix() not in planned]
    if unexpected:
        raise ValueError(f"Unexpected file in generated directory: {unexpected[0].name}")

    def render(job):
        key, original, destination = job
        record = evidence[key]
        source = Path(replacements[key]) if key in replacements else original
        raw = source.read_bytes()
        digest = sha(raw)
        if digest == record["output_sha"]:
            result = raw
        elif digest == record["accepted_sha"]:
            result = optimize(raw)
        else:
            raise ValueError(f"{key} has no approved publication bytes. Supply the reviewed replacement.")
        if sha(result) != record["output_sha"]:
            raise ValueError(f"Lossless encoder output differs for {key}. See the documented zlib version.")
        path = output / destination
        path.parent.mkdir(parents=True, exist_ok=True)
        if not path.is_file() or path.read_bytes() != result:
            path.write_bytes(result)

    with ThreadPoolExecutor(max_workers=8) as pool:
        for _ in pool.map(render, jobs):
            pass
    texts = pages(rows, changes, evidence)
    for filename, document in texts.items():
        path = output / filename
        path.parent.mkdir(parents=True, exist_ok=True)
        encoded = document.encode("utf8")
        if not path.is_file() or path.read_bytes() != encoded:
            path.write_bytes(encoded)
    verify_tree(output, evidence)
    print(f"{len(rows)} states, {len(jobs)} PNGs, {len(texts)} documents.")


class Links(HTMLParser):
    def __init__(self):
        super().__init__()
        self.urls = []
        self.ids = set()

    def handle_starttag(self, tag, attrs):
        for name, value in attrs:
            if name in ("href", "src"):
                self.urls.append(value)
            if name == "id":
                if value in self.ids:
                    raise ValueError(f"Duplicate HTML anchor {value}")
                self.ids.add(value)
        if tag in ("script", "iframe", "base", "object"):
            raise ValueError(f"Unexpected element: {tag}")


def verify_tree(output, evidence):
    rows, changes = read_master(output / "screens.md")
    expected = {key: (output / dest).resolve() for key, _, dest in images(rows)}
    if set(expected) != set(evidence) or len(changes) != 70:
        raise ValueError("Generated inventory differs from the reviewed catalogue")
    actual = {p.relative_to(output).as_posix() for p in output.rglob("*") if p.is_file()}
    if actual != set(paths_for(rows)):
        raise ValueError("Generated tree has unexpected or missing files")
    for key, path, _ in images(rows):
        if path != expected[key] or sha(path.read_bytes()) != evidence[key]["output_sha"]:
            raise ValueError(f"Image or relative path mismatch: {key}")
    parsed = {}
    for path in output.rglob("*.html"):
        parsed[path.resolve()] = parser = Links()
        parser.feed(path.read_text(encoding="utf8"))
        parser.close()
    for html_path, parser in parsed.items():
        for value in parser.urls:
            if re.search(r"^(?:[a-z][a-z0-9+.-]*:|/|\\)|\\", value, re.I):
                raise ValueError(f"Non-relative link in {html_path.name}")
            name, _, fragment = value.partition("#")
            target = (html_path.parent / name).resolve() if name else html_path
            if not target.is_file() or (fragment and (target not in parsed or fragment not in parsed[target].ids)):
                raise ValueError(f"Unresolved local link in {html_path.name}: {value}")
    print("Verified every published fingerprint, gallery link and HTML fragment.")


def main():
    parser = argparse.ArgumentParser(__doc__)
    sub = parser.add_subparsers(required=True)
    inv = sub.add_parser("inventory")
    inv.add_argument("master", type=Path)
    inv.add_argument("queue", type=Path)
    inv.set_defaults(run=inventory)
    plan = sub.add_parser("plan")
    plan.add_argument("master", type=Path)
    plan.set_defaults(run=layout)
    publish = sub.add_parser("build")
    publish.add_argument("master", type=Path)
    publish.add_argument("--output", type=Path, default=DEFAULT_OUT)
    publish.add_argument("--review", type=Path, default=REVIEW)
    publish.add_argument("--replacements", type=Path, help="Private JSON object mapping image keys to replacement files")
    publish.set_defaults(run=build)
    check = sub.add_parser("verify")
    check.add_argument("--output", type=Path, default=DEFAULT_OUT)
    check.add_argument("--review", type=Path, default=REVIEW)
    check.set_defaults(run=lambda a: verify_tree(a.output.resolve(), review_table(a.review)))
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
