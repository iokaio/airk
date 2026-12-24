# SPDX-License-Identifier: Apache-2.0
"""Capture the three product screenshots from an installed AIRK. See README.md.

The run indexes one folder with a fictional payout export, captures the
Workbench in the browser and VS Code, and Admin in the browser, then removes the folder and
its stored index. Each capture checks its visible text before writing.
"""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]


def release_module(name):
    path = HERE.parent / (name + ".py")
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


publication = release_module("publication-contract")
media = release_module("release-media")
SHOTS = tuple(publication.SCREENSHOTS)
INDEXING_SECONDS = 300
FIXTURE = json.loads((HERE / "payout-fixture.json").read_text(encoding="utf-8"))


def installed(airk):
    """The commands of the installed AIRK. Each call returns the native document of the reply."""
    def command(*words):
        reply = subprocess.run([str(airk), *words, "--json"], capture_output=True, encoding="utf-8",
                               errors="replace", timeout=120)
        try:
            document = json.loads(reply.stdout)
        except ValueError:
            raise RuntimeError(f"airk {' '.join(words[:2])} gave no JSON reply (exit {reply.returncode})") from None
        if reply.returncode or document.get("ok") is not True:
            code = (document.get("error") or {}).get("code")
            raise RuntimeError(f"airk {' '.join(words[:2])} failed: {code} (exit {reply.returncode})")
        return document["data"]
    return command


def reviewed(command, *words, confirm=None):
    """Preview a change, then apply exactly the previewed request."""
    preview = command(*words, "--preview")
    confirmation = confirm or preview.get("confirm")
    return command(*words, "--apply", preview["request_id"], *(("--confirm", confirmation) if confirmation else ()))


class Folder:
    """One fictional folder, its index and its source files."""

    def __init__(self, command, directory, fixture):
        self.command = command
        self.root = directory / fixture["directory"]
        self.name, self.files, self.share = fixture["name"], fixture["files"], fixture["share"]
        self.id = None
        self.created = []
        self.owns_root = False

    def add(self):
        self.root.mkdir()
        self.owns_root = True
        for name, source in self.files.items():
            file = self.root / name
            with file.open("x", encoding="utf-8", newline="\n") as stream:
                self.created.append(file)
                stream.write(source)
        applied = reviewed(self.command, "folder", "add", str(self.root), "--name", self.name, "--watch", "on")
        self.id = applied["receipt"]["index_id"]
        if self.share:
            reviewed(self.command, "folder", "edit", self.name, "--mcp", "on")

    def current(self, clock=time.monotonic, rest=time.sleep):
        until = clock() + INDEXING_SECONDS
        while True:
            rows = self.command("index", "status", "--in", self.id)["folders"]
            status = (rows[0].get("index_status") if rows else None) or {}
            freshness = status.get("freshness") or {}
            if status.get("index_state") == "available" and freshness.get("state") == "current":
                return
            if clock() >= until:
                raise RuntimeError(f"{self.name} had no current index within {INDEXING_SECONDS} seconds: {freshness}")
            rest(1)

    def remove(self):
        """Remove only this capture's index and source files."""
        rows = self.command("folder", "list")["folders"]
        own = next((row["index"] for row in rows if row["index"]["id"] == self.id or (
            row["index"]["name"] == self.name and Path((row["index"].get("backing") or {}).get("root", "")) == self.root)), None)
        if own is not None:
            reviewed(self.command, "folder", "remove", own["id"], confirm=self.name)
            reviewed(self.command, "index", "purge", "--in", own["id"], confirm=self.name)
        for file in self.created:
            file.unlink()
        if self.owns_root:
            self.root.rmdir()


def forbidden_text(command, folders):
    """Visible strings that would disclose another folder, another group or the profile."""
    values, ids = set(), {folder.id for folder in folders}
    for row in command("folder", "list")["folders"]:
        if row["index"]["id"] not in ids:
            values.update((row["index"]["name"], (row["index"].get("backing") or {}).get("root")))
    names = {FIXTURE["scope"], *(folder.name for folder in folders)}
    values.update(row["group"]["name"] for row in command("group", "list")["groups"] if row["group"]["name"] not in names)
    values.update(os.environ.get(name) for name in ("USERNAME", "USERPROFILE"))
    return sorted(value for value in values if value and len(value) >= 3)

def check_png(path):
    if path.is_symlink() or not path.is_file() or not 0 < path.stat().st_size <= media.SCREENSHOT_BYTES:
        raise ValueError(f"{path.name} is not a bounded PNG")
    data = path.read_bytes()
    media.png_size(data)
    return hashlib.sha256(data).hexdigest()


def run(words, label, directory, timeout):
    started = time.monotonic()
    process = subprocess.run(words, cwd=directory, capture_output=True, encoding="utf-8",
                             errors="replace", timeout=timeout)
    (directory / f"{label}.log").write_text(
        json.dumps({"command": words, "exit": process.returncode, "elapsed_seconds": time.monotonic() - started,
                    "stdout": process.stdout[-20000:], "stderr": process.stderr[-20000:]}, indent=2), encoding="utf-8")
    if process.returncode:
        raise RuntimeError(f"{label} failed; see {label}.log")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--airk", type=Path, required=True, help="The installed airk.exe")
    parser.add_argument("--disposable-install-id", required=True, help="The private seed setup receipt ID")
    parser.add_argument("--sign-in-airk", type=Path, required=True,
                        help="The matching test-support debug client, which gives the private browser its sign-in address")
    parser.add_argument("--version", required=True, help="Expected installed CLI and candidate VSIX version")
    parser.add_argument("--vsix", type=Path, required=True)
    parser.add_argument("--vsix-sha256", required=True)
    parser.add_argument("--editor", type=Path, required=True, help="Code.exe of the VS Code installation to drive")
    parser.add_argument("--directory", type=Path, required=True,
                        help="A new run folder outside your user profile; it holds the screenshots and receipts")
    parser.add_argument("--fixture-directory", type=Path, required=True, help="New short fictional folder outside the user profile")
    parser.add_argument("--output", type=Path, default=ROOT / "site" / "screenshots")
    parser.add_argument("--replace", action="store_true", help="Replace screenshots already in --output")
    parser.add_argument("--vscode-only", action="store_true", help="Capture only the Workbench in the private VS Code window")
    parser.add_argument("--what-if", action="store_true", help="Print the plan and change nothing")
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("The capture harnesses run on Windows")
    if tuple(map(int, args.version.split("."))) < publication.CURRENT_SCREENSHOT_VERSION:
        parser.error("This capture path is for AIRK 1.10.0 and later")
    publication.listing_screens(args.version)
    directory = args.directory.resolve()
    demo = args.fixture_directory.resolve()
    profile = os.environ.get("USERPROFILE", "")
    if profile and any(path.is_relative_to(Path(profile).resolve()) for path in (directory, demo)):
        parser.error("--directory must be outside your user profile so no private path appears on screen")
    if directory.exists() or demo.exists() or demo.is_relative_to(directory) or directory.is_relative_to(demo):
        parser.error("--directory and --fixture-directory must name separate new directories")
    shots = ("airk-workbench-vscode.png",) if args.vscode_only else SHOTS
    existing = [name for name in shots if (args.output / name).exists()]
    if existing and not args.replace:
        parser.error("Screenshots already exist in --output; pass --replace to recapture them")
    browser = os.environ.get("AIRK_BROWSER", "")
    plan = {"directory": str(directory), "output": str(args.output.resolve()), "shots": shots, "browser": browser,
            "fixture_directory": str(demo), "folders": [item["name"] for item in FIXTURE["folders"]],
            "query": FIXTURE["query"], "version": args.version}
    if args.what_if:
        print(json.dumps(plan, indent=2))
        return 0
    if not Path(browser).is_absolute() or not Path(browser).is_file():
        parser.error("Set AIRK_BROWSER to the absolute path of Playwright Chromium")
    subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-File",
                    str(HERE.parent / "integrated-suite/SuiteBinding.ps1"), "-Airk", str(args.airk),
                    "-DisposableInstallId", args.disposable_install_id], check=True, timeout=30)
    command = installed(args.airk.resolve(strict=True))
    observation = command("version")
    if observation["version"] != args.version or observation["installation"]["install_id"] != args.disposable_install_id:
        parser.error("The bound CLI did not report the requested release and disposable installation")
    if command("folder", "list")["folders"] or command("group", "list")["groups"]:
        parser.error("Capture requires a fresh disposable installation with an empty library")
    state = (command("doctor").get("location") or {}).get("state")
    if not isinstance(state, str) or not Path(state).is_absolute() or not Path(state).is_dir():
        parser.error("The bound CLI did not report an absolute service state directory")
    directory.mkdir(exist_ok=False)
    staging = directory / "shots"
    staging.mkdir()
    demo.mkdir(exist_ok=False)
    folders = [Folder(command, demo, fixture) for fixture in FIXTURE["folders"]]
    scope = FIXTURE["scope"]
    editor_file = folders[0].root / FIXTURE["file"]
    summary = {"plan": plan, "captured": {}, "errors": []}
    try:
        for folder in folders:
            folder.add()
        for folder in folders:
            folder.current()
        reviewed(command, "group", "create", scope, *(word for folder in folders for word in ("--member", folder.name)))
        forbidden = directory / "forbidden-text.json"
        forbidden.write_text(json.dumps(forbidden_text(command, folders)), encoding="utf-8")
        common = {"folders": [{"name": folder.name, "share": folder.share} for folder in folders],
                  "fixtureRoots": [str(folder.root) for folder in folders], "scope": scope, "query": FIXTURE["query"],
                  "file": FIXTURE["file"], "forbidden": str(forbidden), "staging": str(staging), "fullPage": True}
        inputs = {
            "web": {**common, "previewResult": True, "signInAirk": str(args.sign_in_airk.resolve(strict=True)),
                    "serviceState": state},
            "vscode": {**common, "workspace": str(folders[0].root), "editorFile": str(editor_file),
                       "run": str(directory / "vscode"), "editor": str(args.editor.resolve(strict=True)),
                       "vsix": str(args.vsix.resolve(strict=True)), "vsixSha256": args.vsix_sha256, "version": args.version},
        }
        if args.vscode_only:
            del inputs["web"]
        (directory / "vscode").mkdir()
        for label, values in inputs.items():
            file = directory / f"{label}-input.json"
            file.write_text(json.dumps(values), encoding="utf-8")
            try:
                run(["node", str(HERE / f"capture-{label}.mjs"), str(file)], label, directory, 420)
            except Exception as error:  # Keep going so every surface reports its own result.
                summary["errors"].append(f"{label}: {error}")
        for name in shots:
            if (staging / name).is_file():
                summary["captured"][name] = check_png(staging / name)
        if summary["errors"] or set(summary["captured"]) != set(shots):
            raise RuntimeError("Not every screenshot was captured; nothing was copied to --output")
        args.output.mkdir(parents=True, exist_ok=True)
        for name in shots:
            shutil.copyfile(staging / name, args.output / name)
            if check_png(args.output / name) != summary["captured"][name]:
                raise RuntimeError(f"{name} changed while copying")
    except Exception as error:
        summary["errors"].append(f"{type(error).__name__}: {error}")
    finally:
        try:
            if any(row["group"]["name"] == scope for row in command("group", "list")["groups"]):
                reviewed(command, "group", "remove", scope)
        except Exception as error:
            summary["errors"].append(f"Group removal: {error}")
        for folder in folders:
            try:
                folder.remove()
            except Exception as error:
                summary["errors"].append(f"Folder removal ({folder.name}): {error}")
        try:
            demo.rmdir()
        except OSError as error:
            summary["errors"].append(f"Fixture directory cleanup: {error}")
        (directory / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    print(json.dumps(summary, indent=2))
    return int(bool(summary["errors"]))


if __name__ == "__main__":
    raise SystemExit(main())
