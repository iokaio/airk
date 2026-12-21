# SPDX-License-Identifier: Apache-2.0
"""Capture the four product screenshots from an installed AIRK. See README.md.

The run indexes one folder with a fictional payout export, captures the
Workbench and Admin in the browser and in VS Code, then removes the folder and
its stored index. Each capture checks its visible text before writing.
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
from uuid import uuid4

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
# Published names; they match site/screenshots, the downloads page and the release assets.
SHOTS = ("airk-admin-web.png", "airk-workbench-web.png", "airk-workbench-vscode.png", "airk-admin-vscode.png")
QUERY = "negative amounts"
EVIDENCE = "payout_export.py"
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
MAX_BYTES = 2_097_152
INDEXING_SECONDS = 300
FIXTURE = {
    "payout_export.py": (
        "# Fictional payout export\n"
        "def export_payout(amount_cents: int, destination: str) -> str:\n"
        "    if amount_cents < 0:\n"
        "        raise ValueError('negative amounts are rejected')\n"
        "    if not destination.strip():\n"
        "        raise ValueError('blank destinations are rejected')\n"
        "    return f'{amount_cents},{destination}\\n'\n"
    ),
    "payout-spec.md": (
        "# Fictional payout export\n\n"
        "The export writes amount in cents and destination. It rejects negative amounts "
        "and blank destinations. Zero is permitted.\n"
    ),
    "test_payout_export.py": (
        "import unittest\n\n"
        "from payout_export import export_payout\n\n\n"
        "class ExportTests(unittest.TestCase):\n"
        "    def test_rejects_negative_amount(self):\n"
        "        with self.assertRaisesRegex(ValueError, 'negative'):\n"
        "            export_payout(-1, 'Juniper')\n\n"
        "    def test_rejects_blank_destination(self):\n"
        "        with self.assertRaisesRegex(ValueError, 'blank'):\n"
        "            export_payout(2, ' ')\n"
    ),
}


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
    request = command(*words, "--preview")["request_id"]
    return command(*words, "--apply", request, *(("--confirm", confirm) if confirm else ()))


class Folder:
    """The one folder of a run: its sources, its index and their removal."""

    def __init__(self, command, directory, name=None):
        self.command, self.root = command, directory / "payout"
        self.name = name or "payout-demo-" + uuid4().hex[:6]
        self.id = None

    def add(self, clock=time.monotonic, rest=time.sleep):
        self.root.mkdir()
        for name, text in FIXTURE.items():
            (self.root / name).write_text(text, encoding="utf-8", newline="\n")
        applied = reviewed(self.command, "folder", "add", str(self.root), "--name", self.name, "--watch", "off")
        self.id = applied["receipt"]["index_id"]
        until = clock() + INDEXING_SECONDS
        while True:
            status = self.command("index", "status", "--in", self.id)["folders"][0]["index_status"]
            if (status or {}).get("index_state") == "available":
                return
            if clock() >= until:
                raise RuntimeError(f"The folder was not indexed within {INDEXING_SECONDS} seconds")
            rest(1)

    def remove(self):
        """A folder that this run added is removed, and then the index that a removal keeps."""
        rows = self.command("folder", "list")["folders"]
        own = next((row["index"] for row in rows if row["index"]["name"] == self.name), None)
        if own is None:
            return
        reviewed(self.command, "folder", "remove", own["id"], confirm=self.name)
        reviewed(self.command, "index", "purge", "--in", own["id"], confirm=self.name)


def forbidden_text(command, own):
    """Visible strings that would disclose another folder, another group or the profile."""
    values = set()
    for row in command("folder", "list")["folders"]:
        if row["index"]["id"] != own.id:
            values.update((row["index"]["name"], (row["index"].get("backing") or {}).get("root")))
    # A new folder has a group with its own name.
    values.update(row["group"]["name"] for row in command("group", "list")["groups"] if row["group"]["name"] != own.name)
    values.update(os.environ.get(name) for name in ("USERNAME", "USERPROFILE"))
    return sorted(value for value in values if value and len(value) >= 3)


def check_png(path):
    data = path.read_bytes()
    if path.is_symlink() or not 0 < len(data) <= MAX_BYTES or data[:8] != PNG_SIGNATURE:
        raise ValueError(f"{path.name} is not a bounded PNG")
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
    parser.add_argument("--vsix", type=Path, required=True)
    parser.add_argument("--vsix-sha256", required=True)
    parser.add_argument("--editor", type=Path, required=True, help="Code.exe of the VS Code installation to drive")
    parser.add_argument("--directory", type=Path, required=True,
                        help="A new run folder outside your user profile; it holds the fixture and receipts")
    parser.add_argument("--output", type=Path, default=ROOT / "site" / "screenshots")
    parser.add_argument("--replace", action="store_true", help="Replace screenshots already in --output")
    parser.add_argument("--what-if", action="store_true", help="Print the plan and change nothing")
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("The capture harnesses run on Windows")
    directory = args.directory.resolve()
    profile = os.environ.get("USERPROFILE", "")
    if profile and str(directory).casefold().startswith(str(Path(profile).resolve()).casefold()):
        parser.error("--directory must be outside your user profile so no private path appears on screen")
    existing = [name for name in SHOTS if (args.output / name).exists()]
    if existing and not args.replace:
        parser.error("Screenshots already exist in --output; pass --replace to recapture them")
    browser = os.environ.get("AIRK_BROWSER", "")
    plan = {"directory": str(directory), "output": str(args.output.resolve()), "shots": SHOTS, "browser": browser,
            "fixture": sorted(FIXTURE), "query": QUERY}
    if args.what_if:
        print(json.dumps(plan, indent=2))
        return 0
    if not Path(browser).is_absolute() or not Path(browser).is_file():
        parser.error("Set AIRK_BROWSER to the absolute path of Playwright Chromium")
    subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-File",
                    str(HERE.parent / "integrated-suite/SuiteBinding.ps1"), "-Airk", str(args.airk),
                    "-DisposableInstallId", args.disposable_install_id], check=True, timeout=30)
    directory.mkdir(parents=True, exist_ok=False)
    staging = directory / "shots"
    staging.mkdir()
    command = installed(args.airk.resolve(strict=True))
    folder = Folder(command, directory)
    summary = {"plan": plan, "captured": {}, "errors": []}
    try:
        folder.add()
        forbidden = directory / "forbidden-text.json"
        forbidden.write_text(json.dumps(forbidden_text(command, folder)), encoding="utf-8")
        common = {"airk": str(args.airk.resolve()), "fixtureRoot": str(folder.root), "folder": folder.name,
                  "query": QUERY, "forbidden": str(forbidden), "staging": str(staging)}
        inputs = {
            "web": {**common, "file": EVIDENCE, "signInAirk": str(args.sign_in_airk.resolve(strict=True))},
            "vscode": {**common, "run": str(directory / "vscode"), "editor": str(args.editor.resolve(strict=True)),
                       "vsix": str(args.vsix.resolve(strict=True)), "vsixSha256": args.vsix_sha256,
                       "disposableInstallId": args.disposable_install_id},
        }
        (directory / "vscode").mkdir()
        for label, values in inputs.items():
            file = directory / f"{label}-input.json"
            file.write_text(json.dumps(values), encoding="utf-8")
            try:
                run(["node", str(HERE / f"capture-{label}.mjs"), str(file)], label, directory, 420)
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
            folder.remove()
            summary["removed_folder"] = folder.name
        except Exception as error:
            summary["errors"].append(f"Folder removal: {error}")
        (directory / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    print(json.dumps(summary, indent=2))
    return int(bool(summary["errors"]))


if __name__ == "__main__":
    raise SystemExit(main())
