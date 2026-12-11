# SPDX-License-Identifier: Apache-2.0
"""Classify OCR and bind a private review to exact input and replacement bytes."""
import argparse
from collections import Counter
import getpass
import hashlib
import json
import os
from pathlib import Path
import re
import socket
import unicodedata

from gallery import read_json, dump


def simplified(text):
    return re.sub(r"[^a-z0-9]", "", unicodedata.normalize("NFKD", text).lower())


def rules(extra):
    local = {getpass.getuser(), socket.gethostname(), os.environ.get("USERNAME", ""), *extra}
    return [(label, re.compile(pattern, re.I)) for label, pattern in [
        ("home path", r"(?:[a-z]\s*[:;]\s*)?[\\/|]\s*(?:u[s5]ers?|user[s5])\s*[\\/|]|\b[a-z]\s*[:;]\s*[\\/| ]\s*[uü][s5]er[s5]\b|\busers\s*[/\\|]"),
        ("private workspace", r"\borca\b|\bwork\s*spaces?\b|airk[\s_.-]*verify|source[\s_.-]*scratch|\bwb[\s_.-]*ui[\s_.-]|mgmt[\s_.-]*editor[\s_.-]*fixes"),
        ("email address", r"[a-z0-9._%+\-]+\s*@\s*[a-z0-9.\-]+\s*\.\s*[a-z]{2,}\b"),
        ("credential context", r"\b(?:api[ _-]?key|password|bearer|credential|authorization|access[ _-]?token|refresh[ _-]?token|secret|session[ _-]?token)\b"),
        ("token or digest", r"\btokens?\b|\b[a-f0-9]{24,}\b"),
        ("capture directory", r"(?:host[ -]*visible|native[ -]*gallery|gallery[ -]*management|workbench[ -]*native|(?:mgmt|host)[ /\\\\]*temp|(?<!wo)rkspaces|ureconnect[ -]*r[0-9])"),
        ("credential-shaped text", r"(?:github_pat_|gh[pousr]_|sk-[a-z0-9_-]{12}|AKIA[0-9A-Z]{8}|eyJ[a-z0-9_-]{10}\.|[?&](?:key|token|code|session|signature)=\S+|-----BEGIN .*PRIVATE KEY)"),
        ("local path", r"\b[a-z]\s*[:;]\s*[\\/]|\\\\[^\\ ]+\\|/home/[^ /]+|/private/var/"),
        ("local build path", r"ui[ _.-]?(?:workbench|host|mgmt|admin|help)[ _.-](?:temp|test)|(?:verification|service|source|audit)[ _.-]?(?:fixture|scratch)[ _.-]?\d+|(?:appdata|localhost|127\.0\.0\.1)"),
    ]], {simplified(word) for word in local if len(word.strip()) >= 3}


def findings(record, patterns, local):
    matches = []
    seen = set()
    for left, top, right, bottom, text in record["lines"]:
        labels = [name for name, pattern in patterns if pattern.search(text)]
        normalized = simplified(text)
        if any(word in normalized for word in local):
            labels.append("local account or machine")
        if any(word in normalized for word in ("airkverify", "sourcescratch", "orcawork", "workspacesairk", "wbuiworkbench", "wbuihost", "wbuimgmt")):
            labels.append("private workspace")
        if not labels:
            continue
        signature = (left, top, right, bottom, text)
        if signature not in seen:
            matches.append({"box": [left, top, right, bottom], "text": text, "rules": sorted(set(labels))})
            seen.add(signature)
    return matches


def inspect(args):
    expected = {row["key"]: row for row in read_json(args.queue)}
    patterns, local = rules(args.private_term)
    records = {}
    for file in args.parts:
        with file.open(encoding="utf8") as stream:
            for line in stream:
                row = json.loads(line)
                key = row["key"]
                if key in records or key not in expected or not row["lines"]:
                    raise ValueError(f"Missing OCR or unexpected duplicate: {key}")
                digest = hashlib.sha256(Path(expected[key]["path"]).read_bytes()).hexdigest()
                if digest != row["sha256"]:
                    raise ValueError(f"Image changed after OCR: {key}")
                records[key] = {"sha256": digest, "size": [row["width"], row["height"]],
                                "matches": findings(row, patterns, local)}
    if records.keys() != expected.keys():
        raise ValueError(f"Missing {len(expected.keys() - records.keys())} scans")
    dump(args.out, records)
    totals = Counter(label for row in records.values() for label in {tag for m in row["matches"] for tag in m["rules"]})
    print(len(records), "scans,", sum(bool(r["matches"]) for r in records.values()), "flagged.", dict(totals))


if __name__ == "__main__":
    p = argparse.ArgumentParser(__doc__)
    p.add_argument("queue", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("parts", type=Path, nargs="+")
    p.add_argument("--private-term", action="append", default=[], help="Additional local name or host alias")
    inspect(p.parse_args())
