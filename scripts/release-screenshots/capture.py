# SPDX-License-Identifier: Apache-2.0
"""Capture the four product screenshots from an installed AIRK. See README.md.

The run creates a disposable index of the fictional payout fixture from the
integrated suite, captures Workbench in the browser, VS Code and the console,
then retires the fixture. The installed Admin project Records view shows the
same fictional project. Each capture checks visible text before writing.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time
from types import SimpleNamespace
from uuid import uuid4

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "scripts" / "integrated-suite"))
import agent_turn_suite  # noqa: E402

# Published names; they match site/screenshots, the downloads page and the release assets.
SHOTS = ("airk-admin-web.png", "airk-workbench-web.png", "airk-workbench-vscode.png", "airk-workbench-console.png")
QUERY = "negative amounts"
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
MAX_BYTES = 2_097_152


class Fixture(agent_turn_suite.Suite):
    """The integrated suite's fictional payout fixture, under a presentable name."""

    def __init__(self, directory, airk):
        super().__init__(SimpleNamespace(directory=directory, airk=airk))
        self.fixture_name = "payout-demo-" + uuid4().hex[:6]


def rows(document, kind):
    return agent_turn_suite.rows_of(document, kind)


def forbidden_text(fixture, airk):
    """Visible strings that would disclose the user's other indexes, projects or profile."""
    catalog = fixture.native("screenshot-catalog", "library", "list", "--all")
    projects = fixture.native("screenshot-projects", "library", "list", "--kind", "projects", "--all")
    values = set()
    for row in rows(catalog, "index"):
        if row["id"] == fixture.fixture_entry["id"] or row.get("tombstone"):
            continue
        values.update(value for value in (row.get("name"), (row.get("backing") or {}).get("root")) if value)
    for row in rows(projects, "project"):
        if row.get("id") != fixture.fixture_project and row.get("name"):
            values.add(row["name"])
    for name in ("USERNAME", "USERPROFILE"):
        if os.environ.get(name):
            values.add(os.environ[name])
    return sorted(value for value in values if len(value) >= 3)


def check_png(path):
    data = path.read_bytes()
    if path.is_symlink() or not 0 < len(data) <= MAX_BYTES or data[:8] != PNG_SIGNATURE:
        raise ValueError(f"{path.name} is not a bounded PNG")
    return hashlib.sha256(data).hexdigest()


def run(command, label, directory, timeout):
    started = time.monotonic()
    process = subprocess.run(command, cwd=directory, capture_output=True, encoding="utf-8",
                             errors="replace", timeout=timeout)
    (directory / f"{label}.log").write_text(
        json.dumps({"command": command, "exit": process.returncode, "elapsed_seconds": time.monotonic() - started,
                    "stdout": process.stdout[-20000:], "stderr": process.stderr[-20000:]}, indent=2), encoding="utf-8")
    if process.returncode:
        raise RuntimeError(f"{label} failed; see {label}.log")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--airk", type=Path, required=True, help="The installed airk.exe")
    parser.add_argument("--disposable-install-id", required=True, help="The private seed setup receipt ID")
    parser.add_argument("--sign-in-airk", type=Path, required=True,
                        help="The matching test-support debug client used by the browser suite (-SignInAirk)")
    parser.add_argument("--edge", type=Path, required=True, help="Absolute path to msedge.exe for the private browser")
    parser.add_argument("--vsix", type=Path, required=True)
    parser.add_argument("--vsix-sha256", required=True)
    parser.add_argument("--editor", type=Path, required=True, help="Code.exe of the VS Code installation to drive")
    parser.add_argument("--directory", type=Path, required=True,
                        help="A new run folder outside your user profile; it holds the fixture and receipts")
    parser.add_argument("--output", type=Path, default=ROOT / "site" / "screenshots")
    parser.add_argument("--replace", action="store_true", help="Replace screenshots already in --output")
    parser.add_argument("--what-if", action="store_true", help="Print the plan and change nothing")
    args = parser.parse_args()
    if args.edge.name.casefold() != "msedge.exe" or not args.edge.is_absolute():
        parser.error("--edge must name the absolute path to msedge.exe")
    if sys.platform != "win32":
        parser.error("The capture harnesses run on Windows")
    directory = args.directory.resolve()
    profile = os.environ.get("USERPROFILE", "")
    if profile and str(directory).casefold().startswith(str(Path(profile).resolve()).casefold()):
        parser.error("--directory must be outside your user profile so no private path appears on screen")
    existing = [name for name in SHOTS if (args.output / name).exists()]
    if existing and not args.replace:
        parser.error("Screenshots already exist in --output; pass --replace to recapture them")
    plan = {"directory": str(directory), "output": str(args.output.resolve()), "shots": SHOTS, "edge": str(args.edge),
            "fixture": sorted(agent_turn_suite.FIXTURE), "query": QUERY}
    if args.what_if:
        print(json.dumps(plan, indent=2))
        return 0
    edge = args.edge.resolve()
    if edge.name.casefold() != "msedge.exe" or not edge.is_file():
        parser.error("--edge must name the Microsoft Edge executable")
    subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-File",
                    str(HERE.parent / "integrated-suite/SuiteBinding.ps1"), "-Airk", str(args.airk),
                    "-DisposableInstallId", args.disposable_install_id], check=True, timeout=30)
    directory.mkdir(parents=True, exist_ok=False)
    staging = directory / "shots"
    staging.mkdir()
    fixture = Fixture(directory, args.airk.resolve(strict=True))
    summary = {"plan": plan, "captured": {}, "errors": []}
    try:
        index = fixture.setup_fixture()
        project = fixture.fixture_project
        forbidden = directory / "forbidden-text.json"
        forbidden.write_text(json.dumps(forbidden_text(fixture, args.airk)), encoding="utf-8")
        common = {"airk": str(args.airk.resolve()), "fixtureRoot": str(fixture.fixture), "index": index,
                  "project": project, "query": QUERY, "forbidden": str(forbidden), "staging": str(staging)}
        web = directory / "web-input.json"
        web.write_text(json.dumps({**common, "projectName": fixture.fixture_name,
                                   "signInAirk": str(args.sign_in_airk.resolve(strict=True)),
                                   "edge": str(edge), "profile": str(directory / "edge-profile")}), encoding="utf-8")
        (directory / "edge-profile").mkdir()
        steps = [
            (["node", str(HERE / "capture-web.mjs"), str(web)], "web", 300),
            (["node", str(HERE / "capture-vscode.cjs"), str(directory / "vscode-input.json")], "vscode", 420),
            ([sys.executable, "-B", str(HERE / "capture-console.py"), str(args.airk.resolve()), str(fixture.fixture),
              str(directory / "console"), project, index, QUERY, str(forbidden), str(staging)], "console", 240),
        ]
        (directory / "vscode-input.json").write_text(json.dumps({
            **common, "run": str(directory / "vscode"), "editor": str(args.editor.resolve(strict=True)),
            "vsix": str(args.vsix.resolve(strict=True)), "vsixSha256": args.vsix_sha256}), encoding="utf-8")
        (directory / "vscode").mkdir()
        (directory / "console").mkdir()
        for command, label, timeout in steps:
            try:
                run(command, label, directory, timeout)
            except Exception as error:  # Keep going so every surface reports its own result.
                summary["errors"].append(f"{label}: {error}")
        for name in SHOTS:
            if (staging / name).is_file():
                summary["captured"][name] = check_png(staging / name)
        if summary["errors"] or set(summary["captured"]) != set(SHOTS):
            raise RuntimeError("Not every screenshot was captured; nothing was copied to --output")
        args.output.mkdir(parents=True, exist_ok=True)
        for name in SHOTS:
            shutil.copyfile(staging / name, args.output / name)
            if check_png(args.output / name) != summary["captured"][name]:
                raise RuntimeError(f"{name} changed while copying")
    except Exception as error:
        summary["errors"].append(f"{type(error).__name__}: {error}")
    finally:
        try:
            fixture.retire_fixture()
            summary["retired_fixture"] = fixture.state.get("retired_fixture")
        except Exception as error:
            summary["errors"].append(f"Fixture retirement: {error}")
        (directory / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    print(json.dumps(summary, indent=2))
    return int(bool(summary["errors"]))


if __name__ == "__main__":
    raise SystemExit(main())
