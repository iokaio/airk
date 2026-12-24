# SPDX-License-Identifier: Apache-2.0
"""Shared helpers of the retained study readers. Standard library only.

Every writer here produces UTF-8 with LF line endings. Nothing in this module
starts a process or talks to a model.
"""

from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
from typing import Any

SLOTS = ("C1", "C2", "C3", "W1", "W2", "T1", "T2", "A1", "A2", "A3")
# Every repository name a retained scenario or record may carry.
KNOWN_REPOS = ("airk", "bookbuilder", "munarium")
# The tasks of the cost series, and the source snapshot and index of each repository.
BROAD = {"bookbuilder": ("C3", "A1", "T1"), "munarium": ("C2", "A1", "T1")}
NARROW = ("N-C1", "N-C2", "N-C3", "N-C4", "N-A1", "N-A2", "N-W1")
SNAPSHOT = {"bookbuilder": ("bookbuilder-v2-238b22a722ce", "bookbuilder-v2"), "munarium": ("munarium-9948345d1d14", "munarium")}


class HarnessError(RuntimeError):
    pass


def require(condition: bool, message: str) -> None:
    if not condition:
        raise HarnessError(message)


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def read_json(path: Path) -> Any:
    return json.loads(Path(path).read_bytes())


def write_bytes(path: Path, data: bytes) -> None:
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(path.name + ".tmp")
    with tmp.open("wb") as stream:
        stream.write(data)
    os.replace(tmp, path)


def write_json(path: Path, value: Any) -> None:
    write_bytes(path, (json.dumps(value, indent=2, ensure_ascii=False) + "\n").encode("utf-8"))


def read_jsonl(path: Path) -> list[Any]:
    path = Path(path)
    if not path.is_file():
        return []
    return [json.loads(line) for line in path.read_bytes().splitlines() if line.strip()]


def envelope_content(envelope: dict | None) -> list[dict]:
    if not envelope:
        return []
    content = envelope.get("content")
    if isinstance(content, list):
        return [block for block in content if isinstance(block, dict)]
    if "structuredContent" in envelope:
        return [{"type": "text", "text": json.dumps(envelope["structuredContent"], ensure_ascii=False)}]
    return [{"type": "text", "text": json.dumps(envelope, ensure_ascii=False)}]


def envelope_body(envelope: dict | None) -> Any:
    """The JSON body of a tool result (structuredContent, else the single text block)."""
    if not envelope:
        return None
    if "structuredContent" in envelope:
        return envelope["structuredContent"]
    texts = [block.get("text", "") for block in envelope_content(envelope) if block.get("type") == "text"]
    if len(texts) == 1:
        try:
            return json.loads(texts[0])
        except ValueError:
            return texts[0]
    return texts or None


def raw_body(raw: bytes) -> Any:
    try:
        envelope = json.loads(raw)
    except ValueError:
        return None
    return envelope_body(envelope) if isinstance(envelope, dict) else None


def load_scenario(path: Path) -> dict:
    scenario = read_json(path)
    require(scenario.get("schema") == "airk.private.answer-eval-scenario/1", f"{path}: unknown scenario schema")
    require(scenario.get("repository") in KNOWN_REPOS, f"{path}: unknown repository")
    require(scenario.get("slot") in SLOTS, f"{path}: unknown slot")
    notes = scenario.get("notes") or []
    require(4 <= len(notes) <= 10, f"{path}: needs 4 to 10 notes")
    require(sum(n.get("mark") == "essential" for n in notes) >= 3, f"{path}: needs at least 3 essential notes")
    for note in notes:
        require(isinstance(note.get("path"), str), f"{path}: note {note.get('id')} has no path")
        if note.get("mark") == "essential":
            require(bool(note.get("fact")), f"{path}: essential note {note.get('id')} has no fact")
    scenario["_path"] = str(path)
    scenario["_sha256"] = sha256_file(path)
    return scenario


def working_set(campaign: Path) -> list[dict]:
    sources = Path(os.environ.get("AIRK_STUDY_SOURCES", campaign / "sources"))
    rows = []
    for repository in sorted(BROAD):
        folder, index = SNAPSHOT[repository]
        snapshot = sources / folder
        for slot in BROAD[repository]:
            rows.append({"id": f"{repository}-{slot}", "set": "broad", "repository": repository, "index": index,
                         "task": campaign / "scenarios" / repository / f"{slot}.json", "snapshot": snapshot})
        for slot in NARROW:
            rows.append({"id": f"{repository}-{slot}", "set": "narrow", "repository": repository, "index": index,
                         "task": campaign / "scenarios-narrow" / repository / f"{slot}.json", "snapshot": snapshot})
    return rows
