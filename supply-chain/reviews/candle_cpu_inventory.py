# SPDX-License-Identifier: Apache-2.0
"""Authenticate the new registry archives and emit reproducible source-review inputs."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tarfile
import tomllib

BASE = "3f2d6dbd814d48147d91854c80a62ad8b05a7469"


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def inventory(cache):
    old = tomllib.loads(subprocess.check_output(["git", "show", BASE + ":Cargo.lock"]).decode())
    existing = {(row["name"], row["version"]) for row in old["package"]}
    lock = tomllib.loads(Path("Cargo.lock").read_text(encoding="utf-8"))
    result = []
    for row in lock["package"]:
        name, version = row["name"], row["version"]
        if (name, version) in existing:
            continue
        stem = f"{name}-{version}"
        archive, = (cache / "registry/cache").glob(f"*/{stem}.crate")
        tree, = (cache / "registry/src").glob(f"*/{stem}")
        if sha(archive.read_bytes()) != row["checksum"]:
            raise ValueError(f"Archive checksum mismatch: {stem}")
        files = {}
        with tarfile.open(archive, "r:gz") as tgz:
            for member in tgz.getmembers():
                if member.isdir():
                    continue
                if not member.isfile() or not member.name.startswith(stem + "/"):
                    raise ValueError(f"Unexpected archive member: {member.name}")
                path = member.name[len(stem)+1:]
                if path in files or ".." in Path(path).parts or Path(path).is_absolute():
                    raise ValueError(f"Invalid archive member: {path}")
                raw = tgz.extractfile(member).read()
                if (tree / path).read_bytes() != raw:
                    raise ValueError(f"Cache content mismatch: {stem}/{path}")
                files[path] = sha(raw)
        package = tomllib.loads((tree / "Cargo.toml").read_text(encoding="utf-8"))
        result.append({
            "name": name, "version": version, "checksum": row["checksum"],
            "repository": package["package"]["repository"], "license": package["package"]["license"],
            "archive_bytes": archive.stat().st_size, "file_count": len(files),
            "tree_sha256": sha(json.dumps(files, sort_keys=True, separators=(",", ":")).encode()),
            "build_script": "build.rs" if "build.rs" in files else None,
            "proc_macro": package.get("lib", {}).get("proc-macro", False),
            "licenses_and_notices": {p: d for p,d in files.items()
                if any(key in Path(p).name.lower() for key in ("license","copying","notice","unlicense"))},
        })
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cargo_home", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    rows = inventory(args.cargo_home)
    with args.output.open("x", encoding="utf-8", newline="\n") as out:
        json.dump(rows, out, indent=2)
        out.write("\n")
