# SPDX-License-Identifier: Apache-2.0
"""Run one hidden pilot check and require that its tests really executed.

``dotnet test`` and ``pytest`` both exit 0 when a filter selects nothing, so a
check that only read the exit code would pass on a tree where the hidden tests
never ran. Each subcommand writes the runner's machine-readable result file,
counts executed, passed and failed tests, and exits 0 only when at least
``--min-passed`` tests passed and none failed or was skipped unexpectedly.

Exit codes: 0 pass, 1 the tests failed or too few ran, 2 the build or the
runner itself failed.
"""
from __future__ import annotations

import argparse
import os
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path


def run_bounded(argv: list[str], timeout: int, env: dict | None = None) -> int:
    """Run the runner; on a timeout stop its whole process tree and report 124."""
    process = subprocess.Popen(argv, env=env)
    try:
        return process.wait(timeout=timeout)
    except subprocess.TimeoutExpired:
        if os.name == "nt":
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(process.pid)], capture_output=True, check=False)
        else:
            process.kill()
        process.wait()
        print(f"[pilot-check] runner exceeded {timeout} seconds and was stopped")
        return 124


def verdict(kind: str, passed: int, failed: int, skipped: int, minimum: int, allow_skipped: bool) -> int:
    print(f"[pilot-check] {kind}: passed={passed} failed={failed} skipped={skipped} required>={minimum}")
    if failed or passed < minimum or (skipped and not allow_skipped):
        return 1
    return 0


def dotnet_test(args: argparse.Namespace) -> int:
    with tempfile.TemporaryDirectory(prefix="pilot-check-") as results:
        argv = ["dotnet", "test", args.project, "--nologo", "--logger", "trx;LogFileName=check.trx",
                "--results-directory", results, "-p:UseSharedCompilation=false", "-nodeReuse:false"]
        if args.framework:
            argv += ["-f", args.framework]
        if args.filter:
            argv += ["--filter", args.filter]
        argv += args.extra
        code = run_bounded(argv, args.timeout)
        reports = sorted(Path(results).rglob("*.trx"))
        if not reports:
            print(f"[pilot-check] dotnet-test: no result file (exit {code}); build or runner failure")
            return 2
        passed = failed = skipped = 0
        for report in reports:
            root = ET.parse(report).getroot()
            namespace = root.tag[: root.tag.index("}") + 1] if root.tag.startswith("{") else ""
            for counters in root.iter(f"{namespace}Counters"):
                passed += int(counters.get("passed", 0))
                failed += int(counters.get("failed", 0)) + int(counters.get("error", 0)) + int(counters.get("timeout", 0))
                skipped += int(counters.get("notExecuted", 0))
        return verdict("dotnet-test", passed, failed, skipped, args.min_passed, args.allow_skipped)


def pytest(args: argparse.Namespace) -> int:
    with tempfile.TemporaryDirectory(prefix="pilot-check-") as results:
        report = Path(results) / "check.xml"
        env = dict(os.environ)
        if args.pythonpath:
            env["PYTHONPATH"] = os.pathsep.join(args.pythonpath)
        argv = [args.python, "-B", "-m", "pytest", "-p", "no:cacheprovider", "-q", f"--junitxml={report}",
                *args.selectors, *args.extra]
        code = run_bounded(argv, args.timeout, env)
        if not report.is_file():
            print(f"[pilot-check] pytest: no result file (exit {code}); collection or runner failure")
            return 2
        root = ET.parse(report).getroot()
        suites = [root] if root.tag == "testsuite" else list(root.iter("testsuite"))
        total = sum(int(s.get("tests", 0)) for s in suites)
        failed = sum(int(s.get("failures", 0)) + int(s.get("errors", 0)) for s in suites)
        skipped = sum(int(s.get("skipped", 0)) for s in suites)
        return verdict("pytest", total - failed - skipped, failed, skipped, args.min_passed, args.allow_skipped)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    for name, handler in (("dotnet-test", dotnet_test), ("pytest", pytest)):
        sub = commands.add_parser(name)
        sub.set_defaults(handler=handler)
        sub.add_argument("--min-passed", type=int, required=True, help="fewest passed tests that count as a pass")
        sub.add_argument("--allow-skipped", action="store_true", help="tolerate skipped tests")
        sub.add_argument("--timeout", type=int, default=420, help="seconds before the runner is abandoned")
        sub.add_argument("extra", nargs="*", help="arguments passed through to the runner after --")
        if name == "dotnet-test":
            sub.add_argument("--project", required=True)
            sub.add_argument("--framework")
            sub.add_argument("--filter")
        else:
            sub.add_argument("--python", default=sys.executable)
            sub.add_argument("--pythonpath", action="append")
            sub.add_argument("--selectors", nargs="+", required=True)
    args = parser.parse_args()
    return args.handler(args)


if __name__ == "__main__":
    sys.exit(main())
