# SPDX-License-Identifier: Apache-2.0
"""Exercise a single Unix installer checkpoint in a named rehearsal."""

import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import signal
import stat
import subprocess
import sys
import tempfile
from threading import Event
import time

import rehearse

CASES = ("before-record", "after-record", "start-failure")
STAGE = re.compile(r"\.airk-replacement-([0-9a-f]{32})(?:\.partial)?")
MAX_RECORD = 4 * 1024 * 1024
MAX_OUTPUT = 1024 * 1024


def metadata(path):
    try:
        return path.lstat()
    except FileNotFoundError:
        return None


def owned_dir(path):
    info = path.lstat()
    rehearse.require(stat.S_ISDIR(info.st_mode) and info.st_uid == os.getuid() and not info.st_mode & 0o022,
                     f"Unsafe rehearsal directory: {path}")
    rehearse.require(path.resolve(strict=True) == path, f"Aliased rehearsal directory: {path}")
    return info


def read_record(path):
    if metadata(path) is None:
        return None
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as stream:
        info = os.fstat(stream.fileno())
        rehearse.require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_uid == os.getuid()
                         and not info.st_mode & 0o022, f"Unsafe checkpoint record: {path}")
        content = stream.read(MAX_RECORD + 1)
    rehearse.require(len(content) == info.st_size and len(content) <= MAX_RECORD,
                     f"Unstable or oversized checkpoint record: {path}")
    return content


def sha(content):
    return None if content is None else hashlib.sha256(content).hexdigest()


def stage_ids(program):
    return {match[1] for child in program.iterdir() if (match := STAGE.fullmatch(child.name))}


def upgrade_id(operation, roots):
    operation_id = operation.get("operation_id", "")
    if (operation.get("schema") == "airk-setup-operation/1" and operation.get("kind") == "upgrade"
            and operation.get("locations") == roots and re.fullmatch(r"[0-9a-f]{32}", operation_id)):
        return operation_id
    return None


class Boundary:
    def __init__(self, instruction, pointer, roots):
        self.case = instruction["case"]
        self.pointer = pointer
        self.active = pointer.with_name("active-setup.json")
        self.roots = roots
        self.program = Path(roots["program"])
        self.original_active = read_record(self.active)
        self.original_pointer = read_record(self.pointer)
        rehearse.require(sha(self.original_active) == instruction["active_sha256"]
                         and self.original_pointer is not None
                         and sha(self.original_pointer) == instruction["pointer_sha256"],
                         "Install pointer or active owner changed since the checkpoint was issued.")
        self.old_operation = (json.loads(self.original_active)["operation"]["operation_id"]
                              if self.original_active else None)
        self.old_stages = stage_ids(self.program)

    def stage(self):
        for stage in self.program.iterdir():
            match = STAGE.fullmatch(stage.name)
            info = metadata(stage)
            if not match or match[1] in self.old_stages or info is None:
                continue
            try:
                owned_dir(stage)
                content = read_record(stage / "operation-request.json")
            except FileNotFoundError:
                # Native staging can atomically rename .partial between observations.
                continue
            if content and upgrade_id(json.loads(content), self.roots) == match[1]:
                return {"operation_id": match[1], "stage": stage.name, "request_sha256": sha(content)}
        return None

    def active_upgrade(self, content):
        if content is None or content == self.original_active:
            return None
        owner = json.loads(content)
        if owner.get("schema") == "airk-active-setup/1":
            operation_id = upgrade_id(owner["operation"], self.roots)
            if operation_id and operation_id != self.old_operation:
                return {"operation_id": operation_id, "active_sha256": sha(content)}

    def interrupt(self):
        if read_record(self.pointer) != self.original_pointer:
            return None
        if self.case == "before-record":
            evidence = self.stage()
            if evidence and read_record(self.active) == self.original_active:
                return dict(evidence, active_sha256=sha(self.original_active))
        if self.case == "after-record":
            return self.active_upgrade(read_record(self.active))
        return None

    def failed_start(self):
        owner = read_record(self.active)
        active = self.active_upgrade(owner)
        if active is None:
            return None
        receipt = Path(self.roots["state"]) / "setup" / (active["operation_id"] + ".json")
        raw = read_record(receipt)
        if raw is None:
            return None
        failed = json.loads(raw)
        if (failed["schema"] != "airk-setup-receipt/1" or not failed["closed"]
                or failed["operation_id"] != active["operation_id"]
                or failed["operation_sha256"] != json.loads(owner)["operation_sha256"]
                or (failed["failure"] or {}).get("code") != "service_not_healthy"):
            return None
        installed = rehearse.read_install(self.pointer)
        original = json.loads(self.original_pointer)
        if (active and installed["version"] == rehearse.CANDIDATE_VERSION and installed["locations"] == self.roots
                and installed["install_id"] == original["install_id"]
                and installed["installed_by"]["operation_id"] == active["operation_id"]):
            return dict(active, failure_receipt=str(receipt), failure_receipt_sha256=sha(raw))
        return None


def live_group(group):
    # Keep the leader waitable until all other group members have stopped. The
    # kernel cannot reuse its PID while it is still our unreaped child.
    rows = subprocess.check_output(
        ["/bin/ps", "-axo", "pid=,pgid=,stat="], text=True, timeout=3).splitlines()
    members = set()
    for line in rows:
        pid, pgid, status = line.split()
        if int(pgid) == group and not status.startswith("Z"):
            members.add(int(pid))
    return members


def kill_group(group):
    try:
        os.killpg(group, signal.SIGKILL)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        # Darwin may refuse a signal when only a zombie group leader remains.
        if not live_group(group):
            return False
        raise


def run_group(argv, folder, timeout, interrupt=None, result=None):
    wait = Event().wait
    deadline = time.monotonic() + timeout
    if result is None:
        result = {}
    result.update(boundary=None, settled=True, exit_code=None,
                  reason="installer exit before boundary", output="")
    with tempfile.TemporaryFile(dir=folder) as output:
        rehearse.require(os.fstat(output.fileno()).st_uid == os.getuid(), "Capture file has unexpected owner.")
        child = subprocess.Popen(argv, cwd=folder, stdin=subprocess.DEVNULL,
                                 stdout=output, stderr=subprocess.STDOUT, start_new_session=True)
        result["settled"] = False
        try:
            while time.monotonic() < deadline:
                if child.pid not in live_group(child.pid):
                    break
                if interrupt is not None and (sample := interrupt()) is not None:
                    if time.monotonic() < deadline and kill_group(child.pid):
                        result["boundary"] = sample
                    break
                wait(min(0.01, max(0, deadline - time.monotonic())))
            else:
                result["reason"] = "checkpoint deadline elapsed"
        finally:
            # Signal the pinned group even if the last process census failed.
            kill_group(child.pid)
            settle_deadline = time.monotonic() + 10
            while live_group(child.pid) and time.monotonic() < settle_deadline:
                wait(min(0.02, max(0, settle_deadline - time.monotonic())))
            if not live_group(child.pid):
                result["exit_code"] = child.wait(timeout=max(0.01, settle_deadline - time.monotonic()))
                result["settled"] = True
            else:
                result["reason"] = "installer group settlement deadline elapsed"
            size = os.fstat(output.fileno()).st_size
            output.seek(max(0, size - MAX_OUTPUT))
            result["output"] = output.read(MAX_OUTPUT).decode("utf-8", "replace")
            result["output_truncated"] = size > MAX_OUTPUT
    return result


def endpoint_processes(program):
    rows = rehearse.read_command(["/bin/ps", "-axo", "pid=,uid=,comm="]).stdout
    found = []
    for row in rehearse.mac.process_census(rows, os.getuid())["same_user_airk"]:
        image = Path(row["executable"])
        if platform.system() == "Linux":
            try:
                image = Path(os.readlink(f'/proc/{row["pid"]}/exe'))
            except FileNotFoundError:
                if not os.path.lexists(f'/proc/{row["pid"]}'):
                    continue
        if not image.is_absolute() or image.is_relative_to(program):
            found.append(row)
    return found


@contextmanager
def obstruct_endpoint(state, program, result):
    path = state / "control/http-1/endpoint.json"
    backup = path.with_name("endpoint.json.airk-rehearsal-original")
    for parent in (state, path.parent.parent, path.parent):
        owned_dir(parent)
    saved = read_record(path)
    rehearse.require(saved is not None and metadata(backup) is None and not endpoint_processes(program),
                     "Need an intact endpoint descriptor, a free backup name and a stopped predecessor.")
    original = path.lstat()
    path.rename(backup)
    result["fault"] = {"descriptor": str(path), "backup": str(backup), "sha256": sha(saved),
                       "restored": False}
    blocker = None
    try:
        path.mkdir(mode=0o700)
        blocker = owned_dir(path)
        yield
    finally:
        if result.get("settled") and not endpoint_processes(program):
            current = metadata(path)
            kept = backup.lstat()
            rehearse.require((kept.st_dev, kept.st_ino) == (original.st_dev, original.st_ino)
                             and read_record(backup) == saved, "Preserved endpoint backup changed.")
            if blocker is not None:
                rehearse.require(current and (current.st_dev, current.st_ino) == (blocker.st_dev, blocker.st_ino),
                                 "Endpoint obstruction changed; preserve the backup.")
                path.rmdir()
            rehearse.require(metadata(path) is None, "Endpoint destination unexpectedly occupied.")
            backup.rename(path)
            result["fault"]["restored"] = True


def admit(command, hostname):
    system = platform.system()
    rehearse.require(system in ("Linux", "Darwin") and hostname == platform.node(),
                     "Use the exact named Linux or macOS rehearsal host.")
    folder = command.parent
    rehearse.require(command.name == "checkpoint-command.json"
                     and folder.parent == rehearse.ARTIFACTS
                     and re.fullmatch(r"upgrade-[a-zA-Z0-9_-]+", folder.name),
                     "Command must belong to a rehearsal receipt in this checkout.")
    for directory in (rehearse.ROOT, rehearse.ARTIFACTS, folder):
        owned_dir(directory)
    raw = read_record(command)
    instruction = json.loads(raw)
    receipt = json.loads(read_record(folder / "receipt.json"))
    rehearse.require(instruction["schema"] == "airk-rehearsal-checkpoint/1" and instruction["case"] in CASES
                     and instruction["host"] == hostname
                     and receipt["checkpoint_command_sha256"] == sha(raw)
                     and receipt["admitted_existing"] is False,
                     "Checkpoint command is unbound or belongs to a supplied installation.")
    probe = rehearse.unix_preflight(system, instruction.get("wsl_distro"), instruction.get("human_sid"))
    pointer = Path(probe["pointer"])
    rehearse.require(receipt["preflight"]["identity"] == probe["identity"]
                     and receipt["preflight"].get("wsl_distro") == probe.get("wsl_distro")
                     and receipt["preflight"]["pointer"] == str(pointer),
                     "The native account, distribution or pointer differs from rehearsal preflight.")
    installed = rehearse.read_install(pointer)
    roots = receipt["roots"]
    expected = rehearse.locations(folder / "program", folder, system)
    rehearse.require(roots == {role: str(path) for role, path in expected.items()}
                     and installed["locations"] == roots and installed["install_id"] == receipt["install_id"]
                     and installed["version"] == "1.9.0", "Checkpoint target is not this run's 1.9.0 installation.")
    for path in expected.values():
        if metadata(path) is not None:
            owned_dir(path)
    wrapper = Path(instruction["argv"][1])
    package = folder / "package-new"
    rehearse.require((system == "Darwin" and wrapper == package / "Install AIRK.command")
                     or (system == "Linux" and wrapper.parent.parent == package and wrapper.name == "install.sh"),
                     "Unexpected staged candidate wrapper.")
    rehearse.checked_file(wrapper)
    rehearse.require(rehearse.digest(wrapper) == instruction["wrapper_sha256"]
                     and instruction["argv"] == list(map(str, rehearse.install_command(
                         system, wrapper, expected, folder / "upgrade.log"))),
                     "Candidate wrapper bytes or argv changed.")
    return instruction, pointer, roots


def execute(command, hostname, timeout):
    instruction, pointer, roots = admit(command, hostname)
    boundary = Boundary(instruction, pointer, roots)
    folder = command.parent
    result = {"case": boundary.case, "status": "inconclusive", "observation": None}
    log_path = folder / "checkpoint.log"
    fd = os.open(log_path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as log:
        rehearse.require(os.fstat(log.fileno()).st_uid == os.getuid(), "Checkpoint log has unexpected owner.")
        try:
            if boundary.case == "start-failure":
                with obstruct_endpoint(Path(roots["state"]), boundary.program, result):
                    run_group(instruction["argv"], folder, timeout, result=result)
                if (result["settled"] and result["exit_code"] > 0 and result["fault"]["restored"]
                        and result["reason"] != "checkpoint deadline elapsed"):
                    result["observation"] = boundary.failed_start()
            else:
                run_group(instruction["argv"], folder, timeout, boundary.interrupt, result)
                before = result["boundary"]
                if result["settled"] and result["exit_code"] == -signal.SIGKILL and before:
                    after = boundary.interrupt()
                    if after and before["operation_id"] == after["operation_id"]:
                        result["observation"] = after
            if result["observation"] is not None:
                result["status"] = "observed"
                result["reason"] = "native boundary verified after installer group settlement"
            elif result.get("boundary"):
                result["reason"] = "interruption boundary changed or installer exited before the signal"
        except BaseException as error:
            result["reason"] = str(error) or type(error).__name__
            raise
        finally:
            json.dump(result, log, indent=2)
            log.write("\n")
            log.flush()
            os.fsync(log.fileno())
    return result


def interrupted(_signal, _frame):
    raise InterruptedError("Checkpoint controller received SIGTERM")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", type=Path)
    parser.add_argument("--disposable", required=True)
    parser.add_argument("--timeout-seconds", type=int, default=300)
    args = parser.parse_args()
    try:
        rehearse.require(0 < args.timeout_seconds <= 900, "Use a deadline between 1 and 900 seconds.")
        signal.signal(signal.SIGTERM, interrupted)
        result = execute(args.command, args.disposable, args.timeout_seconds)
        print(f'{result["status"]}: {result["reason"]}')
        return 0 if result["status"] == "observed" else 1
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError, KeyboardInterrupt) as error:
        print(f"Checkpoint refused or inconclusive: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
