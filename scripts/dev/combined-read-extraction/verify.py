# SPDX-License-Identifier: Apache-2.0
"""Verify the source moved in phase 2 of Workbench decision 89."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[3]
SOURCE = "crates/airk-frontend/src/combined_frontend"


def read_source(path, revision):
    if revision is None:
        return (ROOT / path).read_text(encoding="utf-8")
    return subprocess.check_output(
        ["git", "show", f"{revision}:{path}"], cwd=ROOT, encoding="utf-8"
    )


def section(source, first, following):
    start = source.index(first)
    return source[start:source.index(following, start)].strip("\n")


def formatted(source):
    result = subprocess.run(
        ["rustfmt", "--edition", "2024", "--config", "skip_children=true", "--emit", "stdout"],
        cwd=ROOT, input=source, encoding="utf-8", capture_output=True, check=True,
    )
    return result.stdout.strip()


def compare(label, before, after):
    if before != after:
        raise SystemExit(f"{label} differs between the original and extracted source")
    return hashlib.sha256(before.encode()).hexdigest()


def verify(parent, revision):
    base = read_source(SOURCE + ".rs", parent)
    frontend = read_source(SOURCE + ".rs", revision)

    def extracted(module):
        source = read_source(f"{SOURCE}/{module}.rs", revision)
        return source.split("use super::*;\n", 1)[1].replace("pub(super) ", "").strip()

    def old(first, following):
        return section(base, first, following)

    backend = "impl<S: Session> Backend<S> {"
    read_inputs = "/// The read-wide inputs every member"
    snapshot = old("/// Each read project's current non-empty membership", "fn now_ms()")
    delivery = "\n\n".join((
        old("/// The in-process final delivery", "/// Admits one open member"),
        backend + "\n" + old("    async fn finalize(\n", "    fn request_selection(") + "\n}",
    ))
    execution = "\n\n".join((
        old(read_inputs, "#[cfg(test)]\nmod tests;"),
        old("async fn observe_member(\n", backend),
        backend + "\n" + old("    /// One member of a combined read (U107", read_inputs),
    ))
    result = {}
    for module, original in [("snapshot", snapshot), ("delivery", delivery), ("execution", execution)]:
        result[module] = {
            "declarations": len(re.findall(r"\bfn\s+\w+\s*[(<]", original)),
            "sha256": compare(module, formatted(original), formatted(extracted(module))),
        }

    # Discovery binds continuation identity in the frontend that remains after the move.
    begin, end = "    async fn discover(\n", "    async fn parse(\n"
    result["discovery_sha256"] = compare("discovery", old(begin, end), section(frontend, begin, end))

    dispatch = extracted("invocation")
    start = "            let dispatch_started = Instant::now();"
    errors = "            match result {\n                Ok(result) => Ok(result),"
    result["invocation"] = {
        "validation_to_help_sha256": compare(
            "dispatch validation", old(start, "            let result = match native.as_str()"),
            section(dispatch, start, "            let result = self"),
        ),
        "error_mapping_sha256": compare(
            "dispatch error mapping", old(errors, "        })"), section(dispatch, errors, "        })"),
        ),
    }
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--after", metavar="REV", help="phase 2 Git revision (default: working tree)")
    parser.add_argument("--before", metavar="REV", help="override the original Git revision")
    args = parser.parse_args()
    parent = args.before or (f"{args.after}^" if args.after else "HEAD")
    print(json.dumps(verify(parent, args.after), indent=2))
