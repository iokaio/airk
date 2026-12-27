# SPDX-License-Identifier: Apache-2.0
"""Compare retained CLI reads and construct the disposable future-format registry."""

from contextlib import closing
from copy import deepcopy
import json
from itertools import islice
from pathlib import Path
import sqlite3
import sys

from importlib import import_module

reads = import_module("compare-reads")
# `airk_core::index_catalog::REGISTRY_SCHEMA`, the only version this AIRK reads.
CURRENT_VERSION = 15
FUTURE_VERSION = 777077
# The states whose `checked_unix_ms` is the time of the report itself. For
# `current` it is the completion time of the reconciliation, which kept data
# keeps (docs/architecture/service/service-freshness.md).
REPORT_TIMED = ("unknown", "changes_detected", "refreshing")


def set_report_times_aside(search):
    """A copy of one search without the time at which it reported each folder's freshness."""
    search = deepcopy(search)
    for place, folder in enumerate(search["data"].get("folders", [])):
        checked = folder.get("checked_unix_ms") if isinstance(folder, dict) else None
        # An unsigned 64-bit time that is set. Two equal invalid times prove no observation.
        if type(checked) is not int or not 0 < checked < 2**64:
            raise ValueError(f"A search has no valid time at /data/folders/{place}/checked_unix_ms.")
        if folder.get("state") in REPORT_TIMED:
            folder["checked_unix_ms"] = "<report time>"
    return search


def compare_controls(path):
    """The complete replies to the same searches before and after.

    Each search reports the freshness of its folders anew. Only the time of that
    report may differ. Every other field is compared exactly.
    """
    controls = reads.load(path)
    if not controls["before"]:
        raise ValueError("The controls contain no search.")
    for before, after in zip(controls["before"], controls["after"], strict=True):
        # Two equal empty or failed replies prove nothing about kept data.
        for side in (before, after):
            results = (side.get("data") or {}).get("results")
            if not side.get("query") or not results or not all(row.get("citation") for row in results):
                raise ValueError("A control is not a search with cited results.")
        before, after = set_report_times_aside(before), set_report_times_aside(after)
        differences = list(islice(reads.difference_paths(before, after), 12))
        if differences:
            raise ValueError("Search result changed at " + ", ".join(differences))


def future_registry(path):
    """Edit one stopped, harness-owned registry through SQLite's format API."""
    check_stopped_registry(path)
    with closing(sqlite3.connect(path.resolve().as_uri() + "?mode=rw", uri=True)) as db, db:
        original = db.execute("PRAGMA user_version").fetchone()[0]
        if original != CURRENT_VERSION:
            raise ValueError(f"Fixture did not begin with the current registry version: {original}.")
        db.execute(f"PRAGMA user_version = {FUTURE_VERSION}")
        if db.execute("PRAGMA user_version").fetchone()[0] != FUTURE_VERSION:
            raise ValueError("Could not set the fixture's future registry format.")
    return {"original_user_version": original, "fixture_user_version": FUTURE_VERSION}


def check_stopped_registry(path):
    if path.name != "service-1.4.sqlite3" or not path.is_file():
        raise ValueError("Expected the disposable service registry.")
    if any(path.with_name(path.name + suffix).exists() for suffix in ("-journal", "-wal", "-shm")):
        raise ValueError("The disposable registry still has SQLite sidecars.")


def index_requests(path):
    """Read durable index requests without opening a writer or creating sidecars."""
    check_stopped_registry(path)
    with closing(sqlite3.connect(path.resolve().as_uri() + "?mode=ro&immutable=1", uri=True)) as db:
        if db.execute("PRAGMA user_version").fetchone()[0] != CURRENT_VERSION:
            raise ValueError("The stopped fixture registry has an unexpected format.")
        rows = db.execute(
            "SELECT seq, id, kind, project FROM service_jobs "
            "WHERE kind IN ('index', 'rebuild') ORDER BY seq"
        ).fetchall()
    return {"jobs": rows}


def main():
    mode, raw_path = sys.argv[1:]
    path = Path(raw_path)
    if mode == "compare":
        compare_controls(path)
        observation = {"equal": True}
    elif mode == "future-registry":
        observation = future_registry(path)
    elif mode == "index-requests":
        observation = index_requests(path)
    else:
        raise ValueError(f"Unknown operation {mode!r}.")
    print(json.dumps(observation))


if __name__ == "__main__":
    try:
        main()
    except (OSError, sqlite3.Error, ValueError) as error:
        raise SystemExit(str(error)) from None
