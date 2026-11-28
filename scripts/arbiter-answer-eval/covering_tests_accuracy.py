# SPDX-License-Identifier: Apache-2.0
"""Accuracy of the native code-to-test map on the study repositories (back-to-rust.md Phase 1 step 1.7).

The tests that fail when a change is taken out are known for every proven study
task: they are the task's check files, and the proof shows them failing on the
starting copy and passing on the solution. This script turns those tasks into
measurement cases, has the native kernel answer ``covering_tests`` for each
source file the change touched (``airk-kernel/tests/covering_tests_measure.rs``,
run on a clean export of the solution commit, where the check files exist), and
scores the replies: the share of failing test files the map names, and how many
files it names that the change does not fail.

    python -B covering_tests_accuracy.py cases --tasks <task.json> ... --repos <folder> --out <new folder>
    python -B covering_tests_accuracy.py measure --out <same folder>      (runs Cargo; one owner per target)
    python -B covering_tests_accuracy.py score --out <same folder>

``cases`` writes one export and one ``cases.json`` per repository and solution
commit; ``measure`` runs the ignored kernel test once per export; ``score``
prints the table and writes ``score.json``. Exports are private inputs and are
removed by ``score --clean`` once the report is written.
"""

from __future__ import annotations

import argparse
import io
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tarfile

HERE = pathlib.Path(__file__).resolve().parent
REPO_ROOT = HERE.parent.parent
REPOSITORY_FOLDER = {"servicewire": "ServiceWire"}
SOURCE_SUFFIXES = (".cs", ".py", ".rs", ".ts", ".js", ".java", ".go")


def is_test(path: str) -> bool:
    name = path.rsplit("/", 1)[-1]
    return "/tests/" in f"/{path}" or name.startswith("test_") or name.endswith(("Tests.cs", "Test.cs", "_test.py", "_tests.rs"))


def targets(task: dict) -> list[str]:
    paths = [edit["path"] for edit in task.get("start_edits", [])]
    paths += (task.get("revert") or {}).get("paths", [])
    paths += [path for path in task.get("start_delete", []) if not is_test(path)]
    return sorted({p for p in paths if p.endswith(SOURCE_SUFFIXES) and not is_test(p)})


def cases_main(args: argparse.Namespace) -> int:
    args.out.mkdir(parents=True)
    groups: dict[tuple[str, str], list[dict]] = {}
    for task_file in args.tasks:
        task = json.loads(task_file.read_text(encoding="utf-8"))
        check = task.get("check") or {}
        if task.get("kind") == "research" or check.get("kind") == "mutation" or not check.get("overlay"):
            continue
        found = targets(task)
        if not found:
            continue
        expected = sorted(entry["path"] for entry in check["overlay"])
        repo = REPOSITORY_FOLDER.get(task["repository"].lower(), task["repository"])
        groups.setdefault((repo, task["solution_commit"]), []).append(
            {"id": task["id"], "targets": found, "expected": expected})
    manifest = []
    for (repo, commit), cases in sorted(groups.items()):
        name = f"{repo}-{commit[:10]}"
        export = args.out / name / "tree"
        export.mkdir(parents=True)
        tar = subprocess.run(["git", "-C", str(args.repos / repo), "archive", "--format=tar", commit], capture_output=True, check=True).stdout
        with tarfile.open(fileobj=io.BytesIO(tar)) as archive:
            archive.extractall(export, filter="data")
        (args.out / name / "cases.json").write_text(json.dumps(cases, indent=1), encoding="utf-8")
        manifest.append({"name": name, "repository": repo, "commit": commit, "cases": len(cases)})
        print(f"{name}: {len(cases)} cases")
    (args.out / "manifest.json").write_text(json.dumps(manifest, indent=1), encoding="utf-8")
    return 0


def measure_main(args: argparse.Namespace) -> int:
    for row in json.loads((args.out / "manifest.json").read_text(encoding="utf-8")):
        folder = args.out / row["name"]
        report = folder / "report.json"
        if report.is_file():
            continue
        env = {**os.environ, "AIRK_MEASURE_ROOT": str(folder / "tree"), "AIRK_MEASURE_CASES": str(folder / "cases.json"),
               "AIRK_MEASURE_OUT": str(report)}
        command = ["cargo", "test", "-p", "airk-kernel", "--no-default-features", "--locked", "--test", "covering_tests_measure",
                   "--", "--ignored", "--nocapture", "--exact", "measure_covering_tests_on_a_repository_copy"]
        print(f"{row['name']}: indexing and asking", flush=True)
        result = subprocess.run(command, cwd=REPO_ROOT, env=env, capture_output=True, text=True, encoding="utf-8", errors="replace")
        if result.returncode:
            print(result.stdout[-2000:], result.stderr[-2000:])
            return result.returncode
    return 0


def score_main(args: argparse.Namespace) -> int:
    rows_out = []
    for row in json.loads((args.out / "manifest.json").read_text(encoding="utf-8")):
        folder = args.out / row["name"]
        cases = {case["id"]: case for case in json.loads((folder / "cases.json").read_text(encoding="utf-8"))}
        report = json.loads((folder / "report.json").read_text(encoding="utf-8"))
        named: dict[str, set[str]] = {case: set() for case in cases}
        commands: dict[str, int] = {case: 0 for case in cases}
        slowest: dict[str, float] = {case: 0.0 for case in cases}
        errors: dict[str, list[str]] = {case: [] for case in cases}
        for item in report["rows"]:
            case = item["case"]
            slowest[case] = max(slowest[case], item["milliseconds"])
            if item.get("error"):
                errors[case].append(item["error"][:200])
                continue
            reply = item["reply"]
            named[case] |= {link["path"] for link in reply["links"]}
            commands[case] += len(reply["commands"])
        for case_id, case in cases.items():
            expected = set(case["expected"])
            hit = expected & named[case_id]
            rows_out.append({"repository": row["repository"], "case": case_id, "targets": case["targets"],
                             "expected": sorted(expected), "named": sorted(named[case_id]), "hit": len(hit),
                             "share": len(hit) / len(expected), "extra": len(named[case_id] - expected),
                             "commands": commands[case_id], "slowest_ms": round(slowest[case_id], 1), "errors": errors[case_id],
                             "index_seconds": round(report["index_seconds"], 1)})
    total_expected = sum(len(r["expected"]) for r in rows_out)
    total_hit = sum(r["hit"] for r in rows_out)
    summary = {"cases": len(rows_out), "failing_test_files": total_expected, "named": total_hit,
               "share": total_hit / total_expected if total_expected else None,
               "cases_over_ten_named": sum(1 for r in rows_out if len(r["named"]) > 10),
               "median_extra": sorted(r["extra"] for r in rows_out)[len(rows_out) // 2] if rows_out else None}
    (args.out / "score.json").write_text(json.dumps({"summary": summary, "rows": rows_out}, indent=1), encoding="utf-8")
    print("| Case | Failing test files named | Other files named | Commands | Slowest ms |")
    print("| --- | ---: | ---: | ---: | ---: |")
    for r in rows_out:
        print(f"| {r['case']} | {r['hit']} of {len(r['expected'])} | {r['extra']} | {r['commands']} | {r['slowest_ms']} |")
    print(json.dumps(summary))
    if args.clean:
        for row in json.loads((args.out / "manifest.json").read_text(encoding="utf-8")):
            for name in ("tree", "report.data"):
                target = args.out / row["name"] / name
                if target.exists():
                    shutil.rmtree(target)
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="cmd", required=True)
    cases = sub.add_parser("cases")
    cases.add_argument("--tasks", nargs="+", type=pathlib.Path, required=True)
    cases.add_argument("--repos", type=pathlib.Path, required=True)
    cases.add_argument("--out", type=pathlib.Path, required=True)
    measure = sub.add_parser("measure")
    measure.add_argument("--out", type=pathlib.Path, required=True)
    score = sub.add_parser("score")
    score.add_argument("--out", type=pathlib.Path, required=True)
    score.add_argument("--clean", action="store_true")
    args = parser.parse_args(argv)
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    return {"cases": cases_main, "measure": measure_main, "score": score_main}[args.cmd](args)


if __name__ == "__main__":
    sys.exit(main())
