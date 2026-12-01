# SPDX-License-Identifier: Apache-2.0
"""Capture real `dotnet test` console output for the fixture projects.

Usage: python capture.py <work-dir>

Copies the fixture projects into <work-dir> (so bin/obj never enter the
repository), restores and builds them once, then runs each case through
`bash -c` (as Claude Code's Bash tool does) and writes, per case:
  captures/<framework>/<case>/command.txt   exact command line
  captures/<framework>/<case>/exit_code.txt exit code (or signal note)
  captures/<framework>/<case>/stdout.bin    raw stdout bytes
  captures/<framework>/<case>/stderr.bin    raw stderr bytes

The only change to the raw bytes: the work-dir path becomes <ROOT> and the
user-profile path becomes <HOME> (backslash, doubled-backslash and forward-slash
spellings), so no machine-local path or user name is stored.
`python capture.py --normalize-only <work-dir>` re-applies this to existing captures.
"""
import os
import shutil
import signal
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
BASH = r"C:\Program Files\Git\bin\bash.exe"  # Git Bash, not the WSL stub on PATH

CASES = {
    "fail": 'dotnet test --no-build --filter "FullyQualifiedName~BasicTests"',
    "filter-partial": 'dotnet test --no-build --filter "FullyQualifiedName~Adds_Passes|FullyQualifiedName~Upper_Passes" --logger "console;verbosity=normal"',
    "huge-output": 'dotnet test --no-build --filter "FullyQualifiedName~HugeTests"',
    "killed-midrun": 'dotnet test --no-build --filter "FullyQualifiedName~SlowTests"',
    "ctrl-break": 'dotnet test --no-build --filter "FullyQualifiedName~SlowTests"',
    "timeout": 'timeout 15 dotnet test --no-build --filter "FullyQualifiedName~SlowTests"',
}


def normalize(data, work):
    home = Path(os.path.expanduser("~"))
    for root, token in ((work, b"<ROOT>"), (home, b"<HOME>")):
        s = str(root)
        for variant in (s.replace("\\", "\\\\"), s, s.replace("\\", "/")):
            data = data.replace(variant.encode(), token)
    return data


def kill_tree(pid):
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(pid)], capture_output=True)


def run_case(name, cmd, cwd, out, work):
    out.mkdir(parents=True, exist_ok=True)
    (out / "command.txt").write_text(cmd, encoding="utf-8", newline="")
    flags = subprocess.CREATE_NEW_PROCESS_GROUP if os.name == "nt" else 0
    p = subprocess.Popen([BASH, "-c", cmd], cwd=cwd, stdout=subprocess.PIPE,
                         stderr=subprocess.PIPE, creationflags=flags)
    note = ""
    if name in ("killed-midrun", "ctrl-break"):
        time.sleep(25)  # the slow test is running by now
        if name == "killed-midrun":
            kill_tree(p.pid)
            note = "killed with taskkill /F /T after 25s"
        else:
            os.kill(p.pid, signal.CTRL_BREAK_EVENT)
            note = "CTRL_BREAK_EVENT sent to process group after 25s"
    try:
        so, se = p.communicate(timeout=120)
    except subprocess.TimeoutExpired:
        kill_tree(p.pid)
        so, se = p.communicate()
        note += " (harness hard-killed after 120s)"
    (out / "stdout.bin").write_bytes(normalize(so, work))
    (out / "stderr.bin").write_bytes(normalize(se, work))
    (out / "exit_code.txt").write_text(f"{p.returncode}\n" + (note + "\n" if note else ""), encoding="utf-8", newline="")
    print(name, p.returncode, len(so), len(se))


def main():
    if sys.argv[1] == "--normalize-only":
        work = Path(sys.argv[2]).resolve()
        for f in (HERE / "captures").rglob("*"):
            if f.is_file():
                f.write_bytes(normalize(f.read_bytes(), work))
        return
    work = Path(sys.argv[1]).resolve()
    for fw in ("xunit", "nunit"):
        dst = work / fw
        if dst.exists():
            shutil.rmtree(dst)
        shutil.copytree(HERE / fw, dst)
        proj = dst / "FixtureTests"
        subprocess.run(["dotnet", "build"], cwd=proj, check=True, capture_output=True)
        ver = subprocess.run(["dotnet", "--version"], cwd=proj, capture_output=True, text=True).stdout
        (HERE / "captures" / fw).mkdir(parents=True, exist_ok=True)
        (HERE / "captures" / fw / "environment.txt").write_text(
            f"dotnet SDK: {ver.strip()}\nframework: {fw}\nshell: {BASH} -c\n", encoding="utf-8", newline="")
        for name, cmd in CASES.items():
            run_case(name, cmd, proj, HERE / "captures" / fw / name, work)


if __name__ == "__main__":
    main()
