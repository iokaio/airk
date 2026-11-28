# SPDX-License-Identifier: Apache-2.0
"""Verify the test-run catalog by reading one well-known public repository per language family.

Evaluation tooling for ``docs/arbiter/back-to-rust.md`` Phase 1 step 1.8
(question 10 of section 6.10). For each family: a shallow clone (depth 1) of a
public repository into a private folder; the native kernel indexes it and the
catalog classifies every file (``airk-kernel/tests/covering_tests_measure.rs``,
``measure_test_recognition_on_a_repository_copy``); and the lines of the
repository's own CI definitions and contributor documentation that run tests
are collected, so a reader can compare the catalog's commands with them.
Nothing from a clone is built, installed or run.

    python -B catalog_verify.py clone --out <folder> [--only id ...]
    python -B catalog_verify.py measure --out <folder>        (runs Cargo; one owner per target)
    python -B catalog_verify.py evidence --out <folder>       (writes evidence.json for the reader)
    python -B catalog_verify.py clean --out <folder>          (removes clones and index data, keeps reports)
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
REPO_ROOT = HERE.parent.parent

# Catalog entry id -> public repository (GitHub owner/name). Chosen as small, well-known projects
# that use the entry's main framework.
REPOSITORIES = {
    "dotnet": "jbogard/MediatR",
    "rust": "serde-rs/json",
    "python": "psf/requests",
    "javascript": "expressjs/express",
    "go": "spf13/cobra",
    "jvm": "google/gson",
    "native": "fmtlib/fmt",
    "apple": "apple/swift-argument-parser",
    "ruby": "rack/rack",
    "php": "guzzle/guzzle",
    "dart": "dart-lang/args",
    "beam": "elixir-plug/plug",
    "ml": "commercialhaskell/path",
    "lisp": "clojure/data.json",
    "julia": "JuliaLang/Example.jl",
    "r": "tidyverse/glue",
    "perl": "libwww-perl/URI",
    "lua": "lunarmodules/penlight",
    "zig": "karlseguin/http.zig",
    "powershell": "pester/Pester",
    "shell": "bats-core/bats-core",
    "solidity": "transmissions11/solmate",
    "salesforce": "trailheadapps/apex-recipes",
    "fortran": "fortran-lang/stdlib",
    "pascal": "VSoftTechnologies/DUnitX",
    "hdl": "VUnit/vunit",
    "cobol": "openmainframeproject/cobol-check",
    "vendor-sql": "utPLSQL/utPLSQL",
}
TEST_LINE = re.compile(r"\b(dotnet test|cargo (?:test|nextest)|pytest|npm (?:run )?test|yarn test|go test|mvn|gradle|ctest|swift test|"
                       r"rspec|rake test|phpunit|dart test|mix test|cabal test|stack test|dune test|clojure -X|lein test|Pkg\.test|"
                       r"devtools::test|testthat|prove |busted|zig build test|Invoke-Pester|bats |forge test|sf apex|fpm test|"
                       r"run\.py|cobolcheck|utplsql)", re.I)
EVIDENCE_FILES = re.compile(r"^(\.github/workflows/[^/]+\.ya?ml|\.gitlab-ci\.yml|azure-pipelines\.yml|README(\.\w+)?|CONTRIBUTING(\.\w+)?|"
                            r"Makefile|justfile|tox\.ini|noxfile\.py|package\.json|Rakefile|build\.zig|fpm\.toml)$", re.I)


def clone_main(args: argparse.Namespace) -> int:
    args.out.mkdir(parents=True, exist_ok=True)
    for entry, repo in REPOSITORIES.items():
        if args.only and entry not in args.only:
            continue
        target = args.out / entry / "tree"
        if target.exists():
            continue
        target.parent.mkdir(exist_ok=True)
        result = subprocess.run(["git", "clone", "--depth", "1", "--quiet", f"https://github.com/{repo}.git", str(target)],
                                capture_output=True, text=True)
        size = sum(p.stat().st_size for p in target.rglob("*") if p.is_file()) if target.exists() else 0
        head = subprocess.run(["git", "-C", str(target), "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
        record = {"entry": entry, "repository": repo, "exit": result.returncode, "error": result.stderr[-400:], "bytes": size, "head": head}
        (args.out / entry / "clone.json").write_text(json.dumps(record, indent=1), encoding="utf-8")
        print(f"{entry}: {repo} exit={result.returncode} {size / 1e6:.1f} MB", flush=True)
        if target.exists():
            # The git folder is not needed for reading and is not indexed.
            shutil.rmtree(target / ".git", ignore_errors=True)
    return 0


def measure_main(args: argparse.Namespace) -> int:
    for entry in sorted(REPOSITORIES):
        folder = args.out / entry
        report = folder / "recognition.json"
        if not (folder / "tree").is_dir() or report.is_file():
            continue
        env = {**os.environ, "AIRK_MEASURE_ROOT": str(folder / "tree"), "AIRK_MEASURE_OUT": str(report)}
        command = ["cargo", "test", "-p", "airk-kernel", "--no-default-features", "--locked", "--test", "covering_tests_measure",
                   "--", "--ignored", "--nocapture", "--exact", "measure_test_recognition_on_a_repository_copy"]
        result = subprocess.run(command, cwd=REPO_ROOT, env=env, capture_output=True, text=True, encoding="utf-8", errors="replace")
        print(f"{entry}: exit={result.returncode}", flush=True)
        if result.returncode:
            (folder / "recognition-error.txt").write_text(result.stdout[-4000:] + result.stderr[-4000:], encoding="utf-8")
    return 0


def evidence_main(args: argparse.Namespace) -> int:
    catalog = json.loads((REPO_ROOT / "crates/airk-core/src/agent_assist/test_catalog.json").read_text(encoding="utf-8"))
    by_id = {entry["id"]: entry for entry in catalog["entries"]}
    rows = []
    for entry_id, repo in REPOSITORIES.items():
        folder = args.out / entry_id
        tree = folder / "tree"
        lines = []
        if tree.is_dir():
            for path in sorted(tree.rglob("*")):
                rel = path.relative_to(tree).as_posix()
                if path.is_file() and EVIDENCE_FILES.match(rel):
                    for number, line in enumerate(path.read_text(encoding="utf-8", errors="replace").splitlines(), 1):
                        if TEST_LINE.search(line) and len(lines) < 25:
                            lines.append(f"{rel}:{number}: {line.strip()[:200]}")
        recognition = json.loads((folder / "recognition.json").read_text(encoding="utf-8")) if (folder / "recognition.json").is_file() else None
        clone = json.loads((folder / "clone.json").read_text(encoding="utf-8")) if (folder / "clone.json").is_file() else None
        rows.append({"entry": entry_id, "repository": repo, "head": (clone or {}).get("head"), "clone_bytes": (clone or {}).get("bytes"),
                     "catalog_commands": by_id[entry_id].get("commands"), "recognition": (recognition or {}).get("entries", {}).get(entry_id),
                     "project_files": (recognition or {}).get("project_files"), "repository_test_lines": lines})
    (args.out / "evidence.json").write_text(json.dumps(rows, indent=1), encoding="utf-8")
    for row in rows:
        rec = row["recognition"] or {}
        print(f"{row['entry']}: files={rec.get('files')} tests={rec.get('tests')} frameworks={rec.get('frameworks')} lines={len(row['repository_test_lines'])}")
    return 0


def clean_main(args: argparse.Namespace) -> int:
    for entry in REPOSITORIES:
        for name in ("tree", "recognition.data"):
            target = args.out / entry / name
            if target.exists():
                shutil.rmtree(target)
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="cmd", required=True)
    for name in ("clone", "measure", "evidence", "clean"):
        command = sub.add_parser(name)
        command.add_argument("--out", type=pathlib.Path, required=True)
        if name == "clone":
            command.add_argument("--only", nargs="*", default=[])
    args = parser.parse_args(argv)
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    return {"clone": clone_main, "measure": measure_main, "evidence": evidence_main, "clean": clean_main}[args.cmd](args)


if __name__ == "__main__":
    sys.exit(main())
