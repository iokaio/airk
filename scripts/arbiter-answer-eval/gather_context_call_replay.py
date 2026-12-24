# SPDX-License-Identifier: Apache-2.0
"""Read recorded Gather Context calls, and score a retained reply against the truth.

Evaluation tooling of the Gather Context strategy of 27 November 2026.
``collect`` takes each task's first Gather Context call from the sessions of
a retained series and writes them to one file.

``classify`` places each essential note of a task that has a location:

- ``passage``: its lines are in a passage the brief carries;
- ``where``: the brief names its location without carrying the text;
- ``near``: a location the brief names overlaps its lines without covering
  them, so an agent is sent to the right place and reads on from there;
- ``file``: the brief names its file, at other lines;
- ``gathered``: only the full reply holds its file, so the kernel reached
  it and the brief left it out;
- ``missed``: the kernel never reached its file.

    python -B gather_context_call_replay.py collect --campaign <dir> --series <name> --output <calls.json>
"""

from __future__ import annotations

import argparse
import json
import pathlib
import sys

import common
import evidence

SCHEMA = "airk.private.gather-context-replay/1"
STAGES = ("passage", "where", "near", "file", "gathered", "missed")


def span_of(at: str, text: str = "x") -> evidence.Span | None:
    """A brief location ``path:start-end`` as a span."""
    path, _, lines = at.rpartition(":")
    start, _, end = lines.partition("-")
    if not path or not start.isdigit() or not end.isdigit():
        return None
    return evidence.Span(evidence.norm_path(path), int(start), int(end), text, "text")


def classify(task: dict, brief: dict, full: dict) -> dict[str, str]:
    """Where each located essential note of ``task`` stands in the two replies."""
    passages = [span for item in brief.get("passages") or [] if (span := span_of(item.get("at", ""), item.get("text") or "x"))]
    where = [span for need in brief.get("needs") or [] for row in need.get("where") or [] if (span := span_of(row.get("at", "")))]
    where += [span for at in brief.get("omitted") or [] if isinstance(at, str) and (span := span_of(at))]
    gathered = [span for record in full.get("records") or [] for span in evidence.extract(record.get("canonical_result"))]
    named = passages + where
    files = [span.path for span in named] + [path for path in (brief.get("next") or {}).get("paths") or [] if isinstance(path, str)]
    stages = {}
    for note in task.get("notes") or []:
        if note.get("mark") != "essential" or note.get("absence") or not note.get("path"):
            continue
        first, last = note["lines"][0], note["lines"][-1]
        same = [span for span in named if evidence.path_matches(span.path, note["path"])]
        stages[note["id"]] = (
            "passage" if evidence.covers(passages, note) else "where" if evidence.covers(where, note)
            else "near" if any(span.start <= last and span.end >= first for span in same)
            else "file" if any(evidence.path_matches(path, note["path"]) for path in files)
            else "gathered" if any(evidence.path_matches(span.path, note["path"]) for span in gathered) else "missed")
    return stages


def collect(args) -> int:
    series = args.campaign / "agent-cost" / args.series
    calls = {}
    for path in sorted(series.glob("*/gather/calls.jsonl")):
        task_id = path.parent.parent.name.rsplit(".", 2)[0]
        rows = common.read_jsonl(path)
        if rows and task_id not in calls:
            calls[task_id] = rows[0]["arguments"]
    args.output.write_text(json.dumps({"schema": SCHEMA, "series": args.series, "calls": calls}, indent=2, sort_keys=True) + "\n",
                           encoding="utf-8", newline="\n")
    print(f"{len(calls)} first call(s) from {args.series}")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("command", choices=("collect",))
    parser.add_argument("--campaign", required=True, type=pathlib.Path)
    parser.add_argument("--series", required=True)
    parser.add_argument("--output", required=True, type=pathlib.Path)
    return collect(parser.parse_args(argv))


if __name__ == "__main__":
    sys.exit(main())
