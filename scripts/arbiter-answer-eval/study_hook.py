# SPDX-License-Identifier: Apache-2.0
"""Claude Code hook for the Gecko series: a repository map at session start, covering tests after an edit.

Evaluation tooling for ``docs/arbiter/back-to-rust.md`` Phase 0 step 0.4. It
stands in for the AIRK hooks of section 6.10 so that the paid series can test
the help before the product builds it, delivered the way the product will
deliver it: by the client calling a hook command (step 0.1 showed this works
headless in a session folder with no trust record).

The client runs ``python -B study_hook.py --config <file>`` for each event and
passes the event as JSON on standard input. The config (written by
``agent_cost_run.py --study-hooks``) names:

- ``map``: a hand-written map file. ``[[path|name]]`` entries are rendered as
  ``name`` only when ``path`` exists in the session's working folder, so a map
  never names a file the session's checkout lacks.
- ``tests``: whether to add covering tests after an edit.
- ``profile``: the session's test profile, to phrase the command as a
  ``run_tests`` selector the session can actually use.
- ``state``: a per-session file recording what was already added (never twice).
- ``log``: where each event, its addition and its time are appended.

Covering tests are found mechanically, never from a task's answer: the names a
changed source file defines (types, functions) are looked up in the working
folder's test files; the test files that use the most of them, at most three,
are named with the names they use, and the selector that runs only them. When
nothing references the file, nothing is added. A hook that fails adds nothing.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import time
from pathlib import Path

DEFINES = {
    ".cs": re.compile(r"\b(?:class|struct|interface|record|enum)\s+([A-Z]\w{2,})"),
    ".py": re.compile(r"^(?:class|def|async def)\s+([A-Za-z]\w{2,})", re.M),
    ".rs": re.compile(r"\b(?:pub(?:\([^)]*\))?\s+)?(?:fn|struct|enum|trait|type|const)\s+([A-Za-z]\w{2,})"),
    ".java": re.compile(r"\b(?:class|interface|record|enum)\s+([A-Z]\w{2,})"),
}
TEST_FILE = re.compile(r"(^|/)(tests?|__tests__)(/|$)|(^|/)test_[^/]+\.py$|Tests?\.cs$|_tests?\.rs$|Test\.java$", re.I)
SKIP_DIRS = {"bin", "obj", "target", "node_modules", ".git", "__pycache__", ".venv", "venv", ".pytest_cache"}
COMMON = {"Main", "Program", "Tests", "Test", "Options", "Settings", "Result", "Error", "Value", "Config", "Default", "new",
          "default", "from", "into", "main", "test", "Self", "self", "None", "init", "__init__", "run", "get", "set"}


def render_map(text: str, work: Path) -> str:
    def entry(match: re.Match) -> str:
        path, name = match.group(1), match.group(2)
        return name if (work / path).is_file() else ""
    rendered = re.sub(r"\[\[([^|\]]+)\|([^\]]+)\]\]", entry, text)
    # Tidy the separators a dropped entry leaves behind.
    rendered = re.sub(r"(,\s*)+(?=[,;.)\n])", "", rendered)
    rendered = re.sub(r"([:;(])\s*,\s*", lambda m: m.group(1) + " ", rendered)
    rendered = re.sub(r",\s*,", ",", rendered)
    return rendered.strip()


def test_files(work: Path) -> list[Path]:
    found = []
    for path in work.rglob("*"):
        if any(part in SKIP_DIRS for part in path.relative_to(work).parts[:-1]):
            continue
        rel = path.relative_to(work).as_posix()
        if path.suffix in DEFINES and path.is_file() and TEST_FILE.search(rel):
            found.append(path)
    return found


def selector(test: Path, work: Path, profile: dict) -> str | None:
    rel = test.relative_to(work).as_posix()
    kind = profile.get("kind")
    if kind == "pytest":
        return rel if rel in profile.get("modules", []) else None
    if kind == "dotnet-test":
        for project in profile.get("projects", []):
            folder = project.rsplit("/", 1)[0] + "/"
            if rel.startswith(folder):
                return f"{project}::{test.stem}"
        return None
    if kind == "cargo-test":
        for parent in test.parents:
            manifest = parent / "Cargo.toml"
            if manifest.is_file() and parent != work:
                found = re.search(r'^\s*name\s*=\s*"([^"]+)"', manifest.read_text(encoding="utf-8", errors="replace"), re.M)
                if found and found.group(1) in profile.get("packages", []):
                    return found.group(1)
                return None
    return None


def covering(rel: str, work: Path, profile: dict) -> str | None:
    source = work / rel
    pattern = DEFINES.get(source.suffix)
    if pattern is None or not source.is_file() or TEST_FILE.search(rel):
        return None
    names = {name for name in pattern.findall(source.read_text(encoding="utf-8", errors="replace")) if name not in COMMON}
    if not names:
        return None
    word = re.compile(r"\b(" + "|".join(sorted(map(re.escape, names))) + r")\b")
    scored = []
    for test in test_files(work):
        used = set(word.findall(test.read_text(encoding="utf-8", errors="replace")))
        if used:
            scored.append((len(used), test.relative_to(work).as_posix(), sorted(used), test))
    if not scored:
        return None
    scored.sort(key=lambda row: (-row[0], row[1]))
    top = scored[:3]
    lines = [f"Tests that cover {rel} (they use names it defines):"]
    selectors = []
    for _, test_rel, used, test in top:
        shown = ", ".join(used[:4]) + (f" and {len(used) - 4} more" if len(used) > 4 else "")
        lines.append(f"- {test_rel}: uses {shown}")
        chosen = selector(test, work, profile)
        if chosen and chosen not in selectors:
            selectors.append(chosen)
    if len(scored) > 3:
        lines.append(f"- {len(scored) - 3} more test files use fewer of its names.")
    if selectors:
        lines.append("To run only those: run_tests with selectors " + json.dumps(selectors) + ".")
    else:
        lines.append("None of them is a selector the session's run_tests accepts.")
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--config", required=True, type=Path)
    args = parser.parse_args(argv)
    started = time.monotonic()
    event: dict = {}
    addition = None
    error = None
    try:
        event = json.loads(sys.stdin.buffer.read().decode("utf-8") or "{}")
        config = json.loads(args.config.read_text(encoding="utf-8"))
        work = Path(event.get("cwd") or ".").resolve()
        state_path = Path(config["state"])
        state = json.loads(state_path.read_text(encoding="utf-8")) if state_path.is_file() else {"given": []}
        name = event.get("hook_event_name")
        if name == "SessionStart" and config.get("map") and "map" not in state["given"]:
            addition = render_map(Path(config["map"]).read_text(encoding="utf-8"), work)
            state["given"].append("map")
        elif name == "PostToolUse" and config.get("tests") and event.get("tool_name") in ("Edit", "Write"):
            target = Path((event.get("tool_input") or {}).get("file_path") or "")
            target = target if target.is_absolute() else work / target
            try:
                rel = target.resolve().relative_to(work).as_posix()
            except ValueError:
                rel = None
            if rel and f"tests:{rel}" not in state["given"]:
                profile = json.loads(Path(config["profile"]).read_text(encoding="utf-8")) if config.get("profile") else {}
                addition = covering(rel, work, profile)
                state["given"].append(f"tests:{rel}")
        state_path.write_text(json.dumps(state), encoding="utf-8")
    except Exception as failure:  # noqa: BLE001 - a hook fails open
        error = f"{type(failure).__name__}: {failure}"
        addition = None
    if addition:
        print(json.dumps({"hookSpecificOutput": {"hookEventName": event.get("hook_event_name"), "additionalContext": addition}}))
    try:
        config_log = json.loads(args.config.read_text(encoding="utf-8")).get("log")
        if config_log:
            with Path(config_log).open("a", encoding="utf-8", newline="\n") as log:
                log.write(json.dumps({"event": event.get("hook_event_name"), "tool": event.get("tool_name"),
                                      "file": (event.get("tool_input") or {}).get("file_path"),
                                      "added_bytes": len(addition.encode("utf-8")) if addition else 0, "addition": addition,
                                      "error": error, "seconds": round(time.monotonic() - started, 3)}) + "\n")
    except Exception:  # noqa: BLE001
        pass
    return 0


if __name__ == "__main__":
    sys.exit(main())
