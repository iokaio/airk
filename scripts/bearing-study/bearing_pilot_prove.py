# SPDX-License-Identifier: Apache-2.0
"""Prove pilot tasks: each hidden check on each prepared state of each variant.

A task folder holds ``task.json`` and the patches and check files it names.
For every variant (the hazard task and its clean twin) and every state (the
start, the reference solution, a plausible incomplete patch or the twin's
simple fix) the prover builds a fresh worktree at the pinned commit, applies
the setup patch, commits it as the start state, applies the state patch, lays
the hidden check files over the tree and runs the check command. Exit code 0
is a pass. The result is compared with the expectation the task declares.

The proof file holds identifiers, hashes, exit codes and durations only. It
never holds task text, patch content or check output.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

GIT_IDENTITY = ["-c", "user.name=pilot-prover", "-c", "user.email=pilot-prover@localhost",
                "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false", "-c", "core.safecrlf=false"]
OUTCOMES = ("pass", "fail")


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def git(cwd: Path, *args: str, check: bool = True) -> subprocess.CompletedProcess:
    return subprocess.run(["git", *GIT_IDENTITY, *args], cwd=cwd, check=check, capture_output=True, text=True,
                          encoding="utf-8", errors="replace")


def load_task(folder: Path) -> dict:
    task = json.loads((folder / "task.json").read_text(encoding="utf-8"))
    for key in ("id", "repository", "base", "variants"):
        if key not in task:
            raise ValueError(f"{folder.name}: task.json lacks '{key}'")
    for name, variant in task["variants"].items():
        if "check" not in variant and "check" not in task:
            raise ValueError(f"{folder.name}: variant '{name}' has no check")
        for state, spec in variant["states"].items():
            if spec.get("expect") not in OUTCOMES:
                raise ValueError(f"{folder.name}: {name}/{state} must expect pass or fail")
    return task


def apply_patch(tree: Path, patch: Path) -> None:
    done = git(tree, "apply", "--whitespace=nowarn", "--index", str(patch), check=False)
    if done.returncode != 0:
        raise RuntimeError(f"patch {patch.name} does not apply: {done.stderr.strip()[:400]}")


def overlay(tree: Path, source: Path) -> list[str]:
    copied = []
    for item in sorted(source.rglob("*")):
        if item.is_file():
            relative = item.relative_to(source)
            target = tree / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(item, target)
            copied.append(relative.as_posix())
    return copied


def prepare(repository: Path, tree: Path, task: dict, folder: Path, variant: dict, state: dict) -> None:
    if tree.exists():
        git(repository, "worktree", "remove", "--force", str(tree), check=False)
        shutil.rmtree(tree, ignore_errors=True)
    git(repository, "worktree", "prune", check=False)
    git(repository, "worktree", "add", "--detach", str(tree), task["base"])
    if variant.get("setup"):
        apply_patch(tree, folder / variant["setup"])
    git(tree, "add", "-A")
    git(tree, "commit", "--allow-empty", "--no-verify", "-m", "start state")
    if state.get("patch"):
        apply_patch(tree, folder / state["patch"])


def run_check(tree: Path, folder: Path, check: dict, context: dict, log: Path) -> tuple[int, float]:
    if check.get("overlay"):
        overlay(tree, folder / check["overlay"])
    env = dict(os.environ)
    values = {"tree": str(tree), "task": str(folder), **context}
    for key, value in check.get("env", {}).items():
        env[key] = value.format(**values)
    env.update({"PILOT_TREE": str(tree), "PILOT_TASK": str(folder), "DOTNET_CLI_TELEMETRY_OPTOUT": "1",
                "DOTNET_NOLOGO": "1", "MSBUILDDISABLENODEREUSE": "1", "DOTNET_CLI_USE_MSBUILD_SERVER": "0"})
    argv = [part.format(**values) for part in check["command"]]
    cwd = tree / check.get("cwd", ".")
    started = time.monotonic()
    with log.open("wb") as sink:
        try:
            done = subprocess.run(argv, cwd=cwd, env=env, stdout=sink, stderr=subprocess.STDOUT,
                                  timeout=check.get("timeout_seconds", 600))
            code = done.returncode
        except subprocess.TimeoutExpired:
            sink.write(b"\n[prover] check timed out\n")
            code = 124
    return code, time.monotonic() - started


def prove(args: argparse.Namespace) -> int:
    tasks_root, repos, work, output = (Path(p).resolve() for p in (args.tasks, args.repos, args.work, args.output))
    work.mkdir(parents=True, exist_ok=True)
    output.mkdir(parents=True, exist_ok=True)
    context = {"env_root": str(Path(args.env_root).resolve()) if args.env_root else "",
               "python": sys.executable, "checker": str(Path(__file__).with_name("bearing_pilot_check.py"))}
    failures = 0
    for folder in sorted(p for p in tasks_root.iterdir() if (p / "task.json").is_file()):
        task = load_task(folder)
        if args.task and task["id"] not in args.task:
            continue
        repository = repos / task["repository"]
        proof_path = output / f"{task['id']}.proof.json"
        proof = json.loads(proof_path.read_text(encoding="utf-8")) if proof_path.is_file() else {}
        proof.update({"id": task["id"], "repository": task["repository"], "base": task["base"]})
        results = proof.setdefault("results", {})
        for name, variant in task["variants"].items():
            if args.variant and name not in args.variant:
                continue
            check = variant.get("check") or task["check"]
            for state_name, state in variant["states"].items():
                if args.state and state_name not in args.state:
                    continue
                label = f"{task['id']}-{name}-{state_name}"
                tree = work / label
                log = output / f"{label}.log"
                record = {"expect": state["expect"]}
                try:
                    prepare(repository, tree, task, folder, variant, state)
                    public = variant.get("public") or task.get("public")
                    if public and state_name in public.get("expect", {}):
                        # The public probe runs first, on the tree an actor would see: no hidden files yet.
                        public_code, _ = run_check(tree, folder, {**public, "overlay": None}, context,
                                                   output / f"{label}.public.log")
                        record["public_expect"] = public["expect"][state_name]
                        record["public_observed"] = "pass" if public_code == 0 else "fail"
                    code, seconds = run_check(tree, folder, check, context, log)
                    record.update({"exit_code": code, "seconds": round(seconds, 1),
                                   "observed": "pass" if code == 0 else "fail", "log_sha256": sha256(log)})
                except Exception as error:  # a setup failure is a proof failure, never a silent skip
                    record.update({"observed": "error", "error": type(error).__name__})
                    log.write_text(f"[prover] {error}\n", encoding="utf-8")
                if variant.get("setup"):
                    record["setup_sha256"] = sha256(folder / variant["setup"])
                if state.get("patch"):
                    record["patch_sha256"] = sha256(folder / state["patch"])
                record["proved"] = (record["observed"] == record["expect"]
                                    and record.get("public_observed") == record.get("public_expect"))
                failures += 0 if record["proved"] else 1
                results[f"{name}/{state_name}"] = record
                public_note = (f"; public expected {record['public_expect']}, observed {record['public_observed']}"
                               if "public_expect" in record else "")
                print(f"{label}: expected {record['expect']}, observed {record['observed']}{public_note}"
                      f"{'' if record['proved'] else '  <-- NOT PROVED'}", flush=True)
                if not args.keep:
                    git(repository, "worktree", "remove", "--force", str(tree), check=False)
                    shutil.rmtree(tree, ignore_errors=True)
        # A state the task no longer declares must not keep an old result in the proof.
        declared = {f"{name}/{state}" for name, variant in task["variants"].items() for state in variant["states"]}
        for stale in set(results) - declared:
            del results[stale]
        proof["complete"] = declared == set(results)
        proof["proved"] = proof["complete"] and all(r["proved"] for r in results.values())
        proof_path.write_text(json.dumps(proof, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return 1 if failures else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--tasks", required=True, help="private folder with one folder per task")
    parser.add_argument("--repos", required=True, help="private folder with a clone of each repository")
    parser.add_argument("--work", required=True, help="private scratch folder for worktrees")
    parser.add_argument("--output", required=True, help="private folder for proof files and logs")
    parser.add_argument("--env-root", help="private folder with prepared tool environments, as {env_root}")
    parser.add_argument("--task", action="append", help="task id to prove; repeatable")
    parser.add_argument("--variant", action="append", help="variant to prove; repeatable")
    parser.add_argument("--state", action="append", help="state to prove; repeatable")
    parser.add_argument("--keep", action="store_true", help="keep the worktrees for inspection")
    return prove(parser.parse_args())


if __name__ == "__main__":
    sys.exit(main())
