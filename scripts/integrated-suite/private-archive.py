# SPDX-License-Identifier: Apache-2.0
"""Check the native archive marker or exercise historical markers in the empty 15.5 slot."""
import argparse
from contextlib import closing
from hashlib import sha256
import json
from pathlib import Path
import sqlite3
import subprocess


def observed_version(path):
    with closing(sqlite3.connect(path.resolve(strict=True).as_uri() + "?mode=ro&immutable=1", uri=True, timeout=2)) as db:
        return db.execute("SELECT singleton, version FROM wb_import_format ORDER BY singleton").fetchall()


def old_markers(cli, state, slot):
    if state.resolve(strict=True) != slot.resolve(strict=True) / "state" / "service" or slot.name != "15.5":
        raise ValueError("archive_fixture_binding: use the freshly seeded 15.5 state directory")
    status = json.loads(subprocess.run([cli, "service", "inventory", "--output", "json"], check=True,
                                       capture_output=True, timeout=12).stdout)
    actual = [row["path"] for row in status["inventory"]["locations"] if row["kind"] == "state"]
    if len(actual) != 1 or Path(actual[0]).resolve(strict=True) != state.resolve(strict=True):
        raise ValueError("archive_service_mismatch: the installed service has a different state root")
    archive = state / "workbench-records" / "imports.sqlite3"
    archive.parent.mkdir(exist_ok=True)
    if archive.parent.resolve(strict=True) != state.resolve(strict=True) / "workbench-records":
        raise ValueError("archive_parent_aliased")
    request = {"action": "reopen_import", "key": {"origin_scope": "a" * 64, "kind": "record", "id": "b" * 32}}
    outcomes = []
    for version in (1, 2, 3):
        # Exclusive creation is essential. An existing archive belongs to its original owner.
        with archive.open("xb"):
            pass
        with sqlite3.connect(archive, timeout=2) as db:
            db.execute("CREATE TABLE wb_import_format(singleton INTEGER PRIMARY KEY CHECK(singleton=1), version TEXT NOT NULL) STRICT")
            db.execute("INSERT INTO wb_import_format VALUES(1, ?)", (f"airk.workbench.import-store/{version}",))
        db.close()
        before = sha256(archive.read_bytes()).hexdigest()
        result = subprocess.run([cli, "records", "owner", "--output", "json"], input=json.dumps(request),
                                capture_output=True, text=True, timeout=15)
        after = sha256(archive.read_bytes()).hexdigest()
        error = json.loads(result.stderr or result.stdout)
        if result.returncode == 0 or error.get("code") != "unsupported_archive_version" or before != after:
            raise AssertionError(f"private_archive_refusal: version {version}, native code {error.get('code')}, preserved {before == after}")
        outcomes.append({"version": version, "code": error["code"], "sha256": before})
        archive.unlink()
    return outcomes


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--read", type=Path)
    group.add_argument("--empty-slot", type=Path)
    parser.add_argument("--cli", type=Path)
    parser.add_argument("--state", type=Path)
    args = parser.parse_args()
    if args.read:
        actual = observed_version(args.read)
        if actual != [(1, "airk.workbench.import-store/4")]:
            raise ValueError(f"private_archive_version: {actual}")
        print(json.dumps(actual))
    else:
        print(json.dumps(old_markers(args.cli, args.state, args.empty_slot)))


if __name__ == "__main__":
    main()
