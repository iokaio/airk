# SPDX-License-Identifier: Apache-2.0
"""Check the version marker of the native private archive."""
import argparse
from contextlib import closing
import json
from pathlib import Path
import sqlite3


def observed_version(path):
    with closing(sqlite3.connect(path.resolve(strict=True).as_uri() + "?mode=ro&immutable=1", uri=True, timeout=2)) as db:
        return db.execute("SELECT singleton, version FROM wb_import_format ORDER BY singleton").fetchall()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--read", type=Path, required=True)
    actual = observed_version(parser.parse_args().read)
    if actual != [(1, "airk.workbench.import-store/4")]:
        raise ValueError(f"private_archive_version: {actual}")
    print(json.dumps(actual))


if __name__ == "__main__":
    main()
