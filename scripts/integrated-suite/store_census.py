# SPDX-License-Identifier: Apache-2.0
"""Record the files of an earlier AIRK store and check that a replacement left them unchanged.

    store_census.py record DATA STATE CACHE LOGS
    store_census.py compare RECORDED DATA STATE CACHE LOGS

RECORDED is the saved output of `record`. Stop the service of the store first.
"""

import hashlib
import json
import os
from pathlib import Path
import sys

# Setup writes its own receipts and login registration here, also for a replacement.
SETUP_OWNED = ("state/setup/", "state/login/")


def census(data, state, cache, logs):
    """Each file by role and relative path.

    State, cache and log files carry
    a digest. Index files are large and carry their size, time and file identity.
    """
    rows = {}

    def unreadable(error):
        raise error

    for role, path in (("data", data), ("state", state), ("cache", cache), ("logs", logs)):
        root = Path(path)
        if not root.is_dir():
            raise ValueError(f"The earlier {role} folder is missing: {root}")
        for folder, _, names in os.walk(root, onerror=unreadable):
            for name in names:
                # SQLite removes and recreates these beside a database that is at rest.
                if role in ("data", "state") and name.endswith(("-wal", "-shm", "-journal")):
                    continue
                path = Path(folder) / name
                info = path.lstat()
                row = {"bytes": info.st_size}
                if role != "data":
                    with path.open("rb") as stream:
                        digest = hashlib.sha256()
                        for chunk in iter(lambda: stream.read(1 << 20), b""):
                            digest.update(chunk)
                    row["sha256"] = digest.hexdigest()
                else:
                    row.update(modified_ns=info.st_mtime_ns, identity=[info.st_dev, info.st_ino])
                rows[f"{role}/{path.relative_to(root).as_posix()}"] = row
    for role in ("data", "state"):
        if not any(name.startswith(role + "/") for name in rows):
            raise ValueError(f"The earlier {role} folder holds no file.")
    if not any(name.startswith("state/") and name.endswith(".sqlite3") for name in rows):
        raise ValueError("The earlier state folder holds no registry database.")
    return rows


def compare(before, after):
    """Refuse a removed file, and a changed one that setup does not own."""
    if not before:
        raise ValueError("The recorded census is empty.")
    removed = [name for name in before if name not in after]
    changed = [name for name, row in before.items()
               if name in after and after[name] != row and not name.startswith(SETUP_OWNED)]
    if removed or changed:
        raise ValueError(f"The replacement removed {removed[:5]} ({len(removed)}) "
                         f"and changed {changed[:5]} ({len(changed)}) of the earlier store.")
    return {"files": len(before), "added": sorted(name for name in after if name not in before)}


def main(argv):
    if argv[:1] == ["record"] and len(argv) == 5:
        print(json.dumps(census(*argv[1:]), indent=1))
    elif argv[:1] == ["compare"] and len(argv) == 6:
        before = json.loads(Path(argv[1]).read_text(encoding="utf-8-sig"))
        print(json.dumps(compare(before, census(*argv[2:])), indent=1))
    else:
        raise ValueError(__doc__)


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except (OSError, ValueError) as error:
        raise SystemExit(str(error)) from None
