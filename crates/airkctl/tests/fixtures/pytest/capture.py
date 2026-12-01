# SPDX-License-Identifier: Apache-2.0
"""Capture pytest's actual output through Git Bash on Windows."""

import os
import shutil
import signal
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
BASH = Path(os.environ["ProgramFiles"], "Git", "bin", "bash.exe")
PYTEST = "pytest --color=no -p no:cacheprovider"
SLOW = f"{PYTEST} -k slow"
CASES = {
    "fail": (f'{PYTEST} -k "not slow and not huge"', 1),
    "fail-quiet": (f'python -m {PYTEST} -q -k "not slow and not huge"', 1),
    "filter-partial": (f"{PYTEST} -k passes", 0),
    "huge-output": (f"{PYTEST} -k huge", 1),
    "killed-midrun": (SLOW, 1),
    "ctrl-break": (SLOW, 0xC000013A),
    "timeout": (f"timeout 5 {SLOW}", 124),
}
REVIEW_CASES = {
    "review-ambiguous-id": (f"python -m {PYTEST} -q -rA test_ids.py", 1),
    "review-early-exit": (f"python -m {PYTEST} test_early.py", 1),
}


def normalize(data, work):
    for path, token in ((work, b"<ROOT>"), (Path.home(), b"<HOME>")):
        native = str(path)
        for spelling in (native.replace("\\", "\\\\"), native, path.as_posix()):
            data = data.replace(spelling.encode(), token)
    return data


def kill_tree(pid):
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(pid)], capture_output=True)


def run_case(name, command, expected_exit, project, output, work, env):
    marker = project / "slow-started"
    marker.unlink(missing_ok=True)
    with subprocess.Popen(
        [BASH, "-c", command], cwd=project, env=env,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        creationflags=subprocess.CREATE_NEW_PROCESS_GROUP,
    ) as child:
        note = ""
        try:
            if name in ("killed-midrun", "ctrl-break"):
                deadline = time.monotonic() + 10
                while not marker.exists():
                    if child.poll() is not None or time.monotonic() >= deadline:
                        raise RuntimeError(f"{name}: slow test never started")
                    time.sleep(0.05)
                if name == "ctrl-break":
                    child.send_signal(signal.CTRL_BREAK_EVENT)
                    note = "CTRL_BREAK_EVENT sent after slow test started\n"
                else:
                    kill_tree(child.pid)
                    note = "killed with taskkill /F /T after slow test started\n"
            stdout, stderr = child.communicate(timeout=25)
        except BaseException:
            if child.poll() is None:
                kill_tree(child.pid)
            raise

    if child.returncode != expected_exit:
        raise RuntimeError(f"{name}: expected exit {expected_exit}, got {child.returncode}")
    output.mkdir(parents=True, exist_ok=True)
    (output / "command.txt").write_bytes(command.encode() + b"\n")
    (output / "exit_code.txt").write_bytes(f"{child.returncode}\n{note}".encode())
    (output / "stdout.bin").write_bytes(normalize(stdout, work))
    (output / "stderr.bin").write_bytes(normalize(stderr, work))
    print(name, child.returncode, len(stdout), len(stderr), flush=True)


def main(work, output):
    project = work / "pytest-receipt-project"
    shutil.copytree(HERE / "project", project, dirs_exist_ok=True)
    review_project = work / "pytest-review-project"
    shutil.copytree(HERE / "review", review_project, dirs_exist_ok=True)
    env = dict(os.environ, PYTEST_DISABLE_PLUGIN_AUTOLOAD="1", PYTHONUNBUFFERED="1",
               PYTHONDONTWRITEBYTECODE="1")
    env.pop("PYTEST_ADDOPTS", None)
    env.pop("PYTEST_PLUGINS", None)
    version = subprocess.check_output([BASH, "-c", "pytest --version"], cwd=project, env=env)
    output.mkdir(parents=True, exist_ok=True)
    (output / "environment.txt").write_bytes(
        version.strip() + f"\nPython {sys.version.split()[0]}\nshell: Git Bash -c (Windows)\n".encode()
    )
    for name, (command, status) in CASES.items():
        run_case(name, command, status, project, output / name, work, env)
    for name, (command, status) in REVIEW_CASES.items():
        run_case(name, command, status, review_project, output / name, work, env)


if __name__ == "__main__":
    main(*(Path(arg).resolve() for arg in sys.argv[1:]))
