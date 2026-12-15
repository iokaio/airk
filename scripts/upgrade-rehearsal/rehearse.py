# SPDX-License-Identifier: Apache-2.0
"""Prepare and drive a real standalone-package upgrade on a disposable target."""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import platform
import re
import shutil
import stat
import subprocess
import sys
import tarfile

ROOT = Path(__file__).resolve().parents[2]
ARTIFACTS = ROOT / "artifacts"
TARGETS = {
    ("Windows", "amd64"): ("exe", "16270116f971d2a1dee1ce9de18e9dc197cd35d0e5bc446e78f7196a463160f9"),
    ("Linux", "x86_64"): ("tar.gz", "3d39141562967e9ed17d3f30897f9a4c9129425cfca8b1d1425579dbca853ba1"),
    ("Darwin", "arm64"): ("dmg", "a0271e8d56b633590b6b72738082e82f64ce3ae4a37fa9e9714ab39c04509230"),
    ("Darwin", "x86_64"): ("dmg", "7fc89b212e11208ba0a74caed22b021fd9ab3e87c61bc36d59dd9db06094da42"),
}
ROLES = ("program", "data", "state", "cache", "logs")
WITNESS = "airkrehearsalwitness"
FOREIGN = "airk-rehearsal-foreign.txt"


def load_existing(name, file):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts" / file)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


mac = load_existing("mac_install", "check-current-macos-install.py")
require = mac.require
digest = mac.digest


def checked_file(path):
    require(path.is_absolute() and path.resolve(strict=True) == path,
            f"Use a canonical absolute file path: {path}")
    info = mac.regular(path)
    require(not getattr(info, "st_file_attributes", 0) & 0x400, f"Reparse point refused: {path}")
    return info


def validate_packages(args, suffix, published):
    inputs = (args.old, args.new)
    expected = (args.old_sha256.lower(), args.new_sha256.lower())
    require(expected[0] == published, "Predecessor digest differs from the published 1.9.0 package.")
    require(expected[0] != expected[1], "Select distinct predecessor and candidate packages.")
    for path, sha in zip(inputs, expected):
        require(path.name.lower().endswith("." + suffix) and mac.SHA.fullmatch(sha),
                f"Expected a standalone .{suffix} package and a SHA-256.")
        checked_file(path)
        require(digest(path) == sha, f"Package SHA-256 mismatch: {path}")
    return expected


def read_command(argv, allowed=(0,)):
    done = subprocess.run(argv, capture_output=True, text=True, timeout=30, stdin=subprocess.DEVNULL)
    require(done.returncode in allowed, f"Read-only probe refused: {argv[0]}")
    return done


def unix_preflight(system):
    uid = os.getuid()
    require(uid != 0 and uid == os.geteuid() and os.getgid() == os.getegid(),
            "Use the same non-root human without elevation.")
    home = mac.native_home()
    if system == "Darwin":
        mac.verify_human(system, uid, Path("/dev/console").stat().st_uid)
        pointer = mac.pointer_path(home)
        paths = [pointer.parent.parent, home / "Library/Caches/AIRK", home / "Library/Logs/AIRK",
                 home / "Applications/AIRK.app", Path("/Applications/AIRK.app")]
        tools = ("hdiutil", "bash", "launchctl", "codesign", "spctl")
        jobs = read_command(["launchctl", "list"]).stdout
        for channel in ("stable", "preview"):
            label = f"io.iokaio.airk.service.{channel}"
            job = read_command(["launchctl", "print", f"gui/{uid}/{label}"], allowed=(0, 113))
            if job.returncode == 0:
                jobs += "\n" + label
            else:
                require(f'Could not find service "{label}"' in job.stderr,
                        "Fixed macOS login registration absence is unverified.")
        for folder in (home / "Library/LaunchAgents", Path("/Library/LaunchAgents"), Path("/Library/LaunchDaemons")):
            if folder.exists():
                paths.extend(entry for entry in folder.iterdir() if "airk" in entry.name.lower())
    else:
        virt = read_command(["systemd-detect-virt"], (0, 1)).stdout.strip()
        require(virt in {"kvm", "qemu", "vmware", "oracle", "microsoft", "docker", "podman", "lxc", "systemd-nspawn"}
                and "microsoft" not in platform.release().lower(),
                "Linux rehearsal requires a disposable VM/container with systemd user services. WSL is refused.")
        require(read_command(["logname"]).stdout.strip() == read_command(["id", "-un"]).stdout.strip(),
                "Linux login and effective account differ.")
        pointer = home / ".config/airk/install-pointer/current.json"
        paths = [pointer.parent.parent, home / ".local/lib/airk-service",
                 home / ".local/share/airk", home / ".local/state/airk", home / ".cache/airk"]
        for key in ("XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"):
            if os.environ.get(key):
                require(Path(os.environ[key]).is_absolute(), "An XDG location is relative.")
                paths.append(Path(os.environ[key]) / "airk")
        tools = ("sh", "systemctl", "find", "sha256sum", "stat")
        jobs = read_command(["systemctl", "--user", "list-unit-files", "--no-legend", "--no-pager"]).stdout
        jobs += read_command(["systemctl", "--user", "list-units", "--all", "--no-legend", "--no-pager"]).stdout
    require(all(shutil.which(tool) for tool in tools), "A required Unix installer or preflight tool is unavailable.")
    census = mac.process_census(read_command(["ps", "-axo", "pid=,uid=,comm="]).stdout, uid)
    return {"pointer": str(pointer), "identity": str(uid),
            "paths": [str(path) for path in (*paths, home / ".local/bin/airk") if os.path.lexists(path)],
            "jobs": [row for row in jobs.splitlines() if "airk" in row.lower()],
            "processes": census["same_user_airk"]}


def windows_probe(sid, path=None, created=False):
    action = "preflight" if path is None else "audit" if created else "parent"
    command = ["pwsh", "-NoProfile", "-NonInteractive", "-File",
               str(Path(__file__).with_name("preflight-windows.ps1")), "-Action", action, "-HumanSid", sid]
    if path is not None:
        command += ["-Path", str(path)]
    return json.loads(read_command(command).stdout)


def read_install(pointer):
    checked_file(pointer)
    selected = json.loads(pointer.read_bytes())
    program = Path(selected["program"])
    record = program / "install-record.json"
    checked_file(record)
    value = json.loads(record.read_bytes())
    require(selected["record"] == record.name and selected["record_sha256"] == digest(record)
            and value["schema"] == "airk-install-record/2"
            and selected["install_id"] == value["install_id"]
            and selected["version"] == value["version"]
            and Path(value["locations"]["program"]) == program,
            "The installation pointer and record do not agree.")
    return value


def choose_install(probe, existing, system=None):
    pointer = Path(probe["pointer"])
    occupied = any(probe[key] for key in ("paths", "jobs", "processes", "commands")) or os.path.lexists(pointer)
    if not occupied:
        require(existing is None, "The named predecessor does not exist.")
        return None
    require(existing is not None and pointer.is_file(),
            "Existing AIRK or retained integration found. Name an exact recorded installation or leave it alone.")
    previous = read_install(pointer)
    require(Path(previous["locations"]["program"]) == existing and previous["version"] == "1.9.0",
            "The named installation must be the exact recorded standalone 1.9.0 predecessor.")
    if system is not None:
        kind = {"Windows": "inno", "Linux": "install_sh", "Darwin": "dmg"}[system]
        require(previous["installed_by"]["installer"] == kind, "The predecessor is a different package kind.")
    return previous


def preflight(args):
    system = platform.system()
    key = system, platform.machine().lower()
    require(key in TARGETS, "Unsupported host/architecture.")
    require(args.disposable == platform.node(), "Name this disposable target explicitly with --disposable.")
    require(re.fullmatch(r"[A-Za-z0-9_-]+", args.name), "Use a simple fresh receipt name.")
    require(sys.version_info >= (3, 13), "Python 3.13 or newer is required.")
    require(not (getattr(args, "foreign", False) and getattr(args, "checkpoint", None)),
            "Use a separate run for the foreign-file case.")
    require(system != "Windows" or getattr(args, "checkpoint", None) != "before-record",
            "A supported pre-record Windows interruption is not established.")
    require(shutil.which("git"), "Git is required for the generated source fixture.")
    require(system != "Windows" or args.human_sid, "Supply the verified Windows human SID.")
    suffix, published = TARGETS[key]
    hashes = validate_packages(args, suffix, published)
    probe = windows_probe(args.human_sid) if system == "Windows" else unix_preflight(system)
    probe["commands"] = [str(found) for name in ("airk", "airksvc") if (found := shutil.which(name))]
    previous = choose_install(probe, args.existing_program, system)
    out = ARTIFACTS / ("upgrade-" + args.name)
    require(not os.path.lexists(out), "That receipt name is already in use.")
    require(ARTIFACTS.is_dir() and ARTIFACTS.resolve() == ARTIFACTS,
            "Create a checked, unlinked artifacts directory first.")
    volume_paths = [ARTIFACTS]
    if previous:
        volume_paths.extend(Path(previous["locations"][key]) for key in ROLES)
    volume_paths.append(Path(probe["pointer"]).parent)
    if system == "Windows":
        volume_paths.append(Path(os.environ["TEMP"]))
    elif system == "Darwin":
        volume_paths.extend((Path("/Volumes"), Path("/private/tmp")))
    volume_paths.append(mac.native_home() if system != "Windows" else Path(os.environ["LOCALAPPDATA"]))
    space = {}
    require(args.min_free_bytes > 0, "Supply the reviewed positive free-space floor.")
    budget = args.min_free_bytes + 8 * (args.old.stat().st_size + args.new.stat().st_size)
    for path in volume_paths:
        anchor = next(parent for parent in (path, *path.parents) if parent.is_dir())
        space[str(anchor)] = shutil.disk_usage(anchor).free
        require(space[str(anchor)] >= budget, f"Insufficient reserved space at {anchor}.")
    return system, hashes, probe, previous, out, space


def unpack(archive, folder):
    # The release owner emits one directory of ordinary files.
    with tarfile.open(archive, "r:gz") as package:
        members = package.getmembers()
        paths = [Path(item.name) for item in members]
        require(paths and len({path.parts[0] for path in paths if path.parts}) == 1
                and all(path.parts and not path.is_absolute() and ".." not in path.parts
                        and "\\" not in item.name and (item.isfile() or item.isdir())
                        for item, path in zip(members, paths))
                and len(set(paths)) == len(paths), "Unexpected or unsafe Linux package roster.")
        total = sum(item.size for item in members)
        require(total <= archive.stat().st_size * 4, "Unexpected Linux expansion budget.")
        package.extractall(folder, members, filter="data")
    return folder / paths[0].parts[0] / "install.sh"


def locations(program, out, system):
    if system == "Windows":
        data, cache = out / "data-home", out / "cache-home"
        return {"program": program, "data": data / "data/indexes", "state": data / "state/service",
                "cache": cache / "cache/service", "logs": cache / "logs/service"}
    return {"program": program, **{role: out / role for role in ROLES if role != "program"}}


def verified_placed_file(program, description, expected):
    require(Path(description["path"]) == Path(expected), "Unexpected placed executable name.")
    path = program / expected
    info = checked_file(path)
    require(info.st_size == description["bytes"] and digest(path) == description["sha256"],
            "Placed file differs from the installation record.")
    return path


def install_command(system, package, roots, log):
    if system == "Windows":
        return [package, "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", f"/LOG={log}",
                f"/DIR={roots['program']}", f"/DATA={roots['data'].parents[1]}",
                f"/CACHE={roots['cache'].parents[1]}"]
    options = ["--silent"]
    if system == "Darwin":
        options.append("--no-login-startup")
    for role in ROLES:
        options += [f"--{role}-dir", roots[role]]
    return ["/bin/bash" if system == "Darwin" else "/bin/sh", package, *options]


class Journey:
    def __init__(self, args, observation):
        self.args = args
        self.system, self.hashes, probe, self.previous, self.out, space = observation
        self.pointer = Path(probe["pointer"])
        self.report = {"preflight": probe, "free_bytes": space, "packages": [
            {"path": str(path), "sha256": sha} for path, sha in zip((args.old, args.new), self.hashes)],
            "commands": [], "cases": {}, "mounts": []}
        self.commands = mac.Commands(self.out, self.report)
        if self.system == "Windows":
            windows_probe(args.human_sid, self.out)
        else:
            for parent in (self.out.parent, ROOT):
                info = parent.stat()
                require(info.st_uid == os.getuid() and not info.st_mode & 0o022, "Unsafe evidence parent.")
        self.out.mkdir(mode=0o777 if self.system == "Windows" else 0o700)
        if self.system == "Windows":
            windows_probe(args.human_sid, self.out, created=True)
        self.commands.retain()

    def package(self, which, package):
        require(digest(package) == self.hashes[which], "Package changed after admission.")
        if self.system == "Windows":
            return package
        folder = self.out / ("package-old" if which == 0 else "package-new")
        folder.mkdir(mode=0o700)
        if self.system == "Linux":
            return unpack(package, folder)
        self.report["mounts"].append({"path": str(folder), "detached": False})
        self.commands.retain()
        self.commands.run(["hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", folder, package])
        return folder / "Install AIRK.command"

    def record(self, version, program):
        value = read_install(self.pointer)
        require(value["version"] == version and Path(value["locations"]["program"]) == program,
                "Installed version or program root differs from the rehearsal.")
        return value

    def native(self, cli, *args):
        return self.commands.run([cli, *args, "--output", "json"], json_result=True)

    def fixture(self, cli):
        source = self.out / "source"
        store = self.out / "index"
        source.mkdir()
        store.mkdir()
        self.commands.run(["git", "init", "--quiet", "--template=", source])
        (source / "witness.md").write_text(f"# Upgrade rehearsal\n\n{WITNESS}\n", encoding="utf-8")
        draft = self.native(cli, "library", "setup", "--name", "AIRK upgrade rehearsal",
                            "--root", source, "--data-dir", store)
        request = draft["draft"]["request"]
        require(Path(request["registration"]["root"]) == source
                and Path(request["registration"]["data_root"]) == store
                and len(request["sources"]) == 1
                and Path(request["sources"][0]["canonical_path"]) == source,
                "Native draft differs from the generated fixture.")
        review = self.out / "index-draft.json"
        review.write_text(json.dumps(draft), encoding="utf-8")
        receipt = self.native(cli, "library", "setup-apply", "--draft-file", review)["receipt"]
        require(receipt["stage"] == "ready" and receipt["request_digest"] == draft["request_digest"],
                "Index setup did not confirm the reviewed draft.")
        index = receipt["index_id"]
        self.native(cli, "index", "watch", "off", "--index", index)
        print(f"Wait for the index to be Ready. Open Workbench for {index}, search for {WITNESS},")
        print("save a review note from its citation, reopen it, and enter the note ID.")
        saved = input("Review note ID: ").strip()
        require(re.fullmatch(r"[a-zA-Z0-9_-]+", saved), "A real saved review note ID is required.")
        return index, saved

    def snapshot(self, cli, index, saved):
        status = self.native(cli, "index", "status", "--index", index)
        status = status.get("structuredContent", status)
        if status.get("schema") == "airk.combined-read/1":
            member, = status["members"]
            status = member["result"].get("structuredContent", member["result"])
        require(status.get("publication") and status["discovery_readiness"]["state"] == "ready",
                "The original index has no ready publication.")
        settings = self.native(cli, "index", "watch", "status", "--index", index)
        observation = settings["observation"]
        require(observation["configuration_observed"] and observation["enabled"] is False,
                "The explicit watch-off setting was not observed.")
        found = self.native(cli, "search", "--index", index, "--mode", "lexical", WITNESS)
        require("witness.md" in json.dumps(found), "The lexical read did not cite the generated source.")
        note = self.native(cli, "records", "show", "review-note", saved, "--index", index)
        return {"publication": status["publication"], "watch_enabled": observation["enabled"], "review_note": note,
                "source_sha256": digest(self.out / "source" / "witness.md")}

    def checkpoint(self, command, cli, original, index, saved, baseline):
        case = self.args.checkpoint
        active = self.pointer.with_name("active-setup.json")
        earlier_owner = active.read_bytes() if active.is_file() else None
        if case == "before-record":
            self.native(cli, "service", "stop")
        instruction = self.out / "checkpoint-command.json"
        instruction.write_text(json.dumps(list(map(str, command))), encoding="utf-8")
        print(f"Run the command in {instruction} using the reviewed fault controller.")
        print(f"Wait for the installer and children to settle. Save actual output and exit in {self.out}.")
        require(input(f"Enter the checkpoint name ({case}) after observing it: ").strip() == case,
                "Checkpoint was not confirmed.")
        log = self.out / "checkpoint.log"
        checked_file(log)
        checkpoint_log = log.read_text(encoding="utf-8", errors="replace")
        require(checkpoint_log.strip(), "Missing checkpoint diagnostics.")
        self.report["checkpoint_log_sha256"] = digest(log)
        current_owner = active.read_bytes() if active.is_file() else None
        if case == "before-record":
            require(current_owner == earlier_owner and read_install(self.pointer) == original,
                    "The operation recorded ownership or changed the original installation.")
            self.native(cli, "service", "start")
            require(self.snapshot(cli, index, saved) == baseline, "The restarted predecessor changed.")
            self.commands.run(command, timeout=300)
        else:
            require(current_owner and current_owner != earlier_owner, "No new recorded setup owner was observed.")
            state = json.loads(current_owner)
            operation = state["operation"]
            require(operation["kind"] == "upgrade" and operation["locations"] == original["locations"],
                    "The active operation differs from this rehearsal.")
            if case == "start-failure":
                require("service_not_healthy" in checkpoint_log,
                        "No explicit native service startup failure was observed.")
            self.report["checkpoint_operation"] = {"id": operation["operation_id"],
                                                   "sha256": state["operation_sha256"]}
            self.commands.retain()
            print("Remove the fault, run the exact same package again and capture its recovery guidance.")
            print("Follow the native command verbatim. Preserve the original operation request and logs.")
            require(input("Type resumed after that operation completes: ").strip() == "resumed",
                    "Recovery was not confirmed.")
            expected = read_install(self.pointer)
            require(expected["installed_by"]["operation_id"] == operation["operation_id"],
                    "The resulting installation belongs to a different operation.")
        self.report["cases"][case] = "observed; review checkpoint logs against the expected boundary"

    def detach(self):
        for mount in reversed(self.report["mounts"]):
            if not mount["detached"]:
                self.commands.run(["hdiutil", "detach", mount["path"]])
                mount["detached"] = True
                self.commands.retain()

    def run(self):
        program = Path(self.previous["locations"]["program"]) if self.previous else self.out / "program"
        roots = locations(program, self.out, self.system)
        old = self.package(0, self.args.old)
        new = self.package(1, self.args.new)
        if not self.previous:
            require(not os.path.lexists(self.pointer), "An installation appeared after preflight.")
            self.commands.run(install_command(self.system, old, roots, self.out / "install.log"), timeout=300)
        original = self.record("1.9.0", program)
        roots = {key: Path(original["locations"][key]) for key in ROLES}
        cli = program / {"Windows": "bin/airk.exe", "Linux": "bin/airk", "Darwin": mac.CLI}[self.system]
        cli = verified_placed_file(program, original["executables"]["airkctl"], cli.relative_to(program))
        self.report.update(install_id=original["install_id"], roots={key: str(value) for key, value in roots.items()},
                           admitted_existing=bool(self.previous), cli=str(cli))
        self.commands.retain()
        index, saved = self.fixture(cli)
        baseline = self.snapshot(cli, index, saved)
        self.report["baseline"] = baseline
        self.commands.retain()
        sentinel = program / FOREIGN
        if self.args.foreign:
            with sentinel.open("xb") as stream:
                stream.write(b"AIRK rehearsal foreign file\n")
            info = sentinel.lstat()
            self.report["foreign"] = {"identity": [info.st_dev, info.st_ino], "sha256": digest(sentinel)}
            self.commands.retain()
        require(digest(self.args.new) == self.hashes[1], "Candidate package changed before execution.")
        command = install_command(self.system, new, roots, self.out / "upgrade.log")
        if self.args.checkpoint:
            self.checkpoint(command, cli, original, index, saved, baseline)
        else:
            self.report["cases"]["upgrade_exit"] = self.commands.run(
                command, timeout=300, allowed=tuple(range(256)) if self.args.foreign else (0,)).returncode
        if self.args.foreign:
            require(sentinel.read_bytes() == b"AIRK rehearsal foreign file\n", "Foreign content changed.")
            self.report["cases"]["foreign_content_preserved"] = True
            if self.report["cases"]["upgrade_exit"]:
                require(self.record("1.9.0", program) == original
                        and self.snapshot(cli, index, saved) == baseline, "Foreign-file refusal changed the predecessor.")
                self.commands.retain()
                return
        candidate = self.record("1.9.1", program)
        require(candidate["install_id"] == original["install_id"] and candidate["locations"] == original["locations"],
                "Upgrade changed the installation identity or roots.")
        verified_placed_file(program, candidate["executables"]["airkctl"], cli.relative_to(program))
        require(self.snapshot(cli, index, saved) == baseline, "Upgrade changed the publication, settings or saved note.")
        self.report["cases"]["upgrade_preserved"] = True
        require(digest(self.args.old) == self.hashes[0], "Predecessor package changed before downgrade.")
        before = program_state(program, self.pointer)
        refused = self.commands.run(install_command(self.system, old, roots, self.out / "downgrade.log"),
                                    timeout=300, allowed=tuple(range(256)))
        require(refused.returncode != 0 and program_state(program, self.pointer) == before
                and self.snapshot(cli, index, saved) == baseline, "Downgrade completed or changed installed evidence.")
        self.report["cases"]["downgrade_refused_without_observed_change"] = True
        self.report["cases"]["downgrade_diagnosis_requires_review"] = True
        self.commands.retain()


def program_state(program, pointer):
    rows = {"pointer": digest(pointer)}
    def unreadable(error):
        raise error

    for folder, children, files in os.walk(program, followlinks=False, onerror=unreadable):
        for name in children + files:
            path = Path(folder) / name
            info = path.lstat()
            require(not path.is_symlink() and not getattr(info, "st_file_attributes", 0) & 0x400,
                    "Cannot establish an unaliased program census.")
            require(stat.S_ISREG(info.st_mode) or stat.S_ISDIR(info.st_mode), "Unknown program object.")
            rows[path.relative_to(program).as_posix()] = digest(path) if stat.S_ISREG(info.st_mode) else None
    return rows


def cleanup(args):
    require(args.disposable == platform.node() and re.fullmatch(r"[A-Za-z0-9_-]+", args.name),
            "Cleanup requires the original named disposable host and receipt.")
    system = platform.system()
    probe = windows_probe(args.human_sid) if system == "Windows" else unix_preflight(system)
    folder = ARTIFACTS / ("upgrade-" + args.name)
    path = folder / "receipt.json"
    checked_file(path)
    report = json.loads(path.read_bytes())
    require(not report["admitted_existing"] and report["preflight"]["identity"] == probe["identity"],
            "Cleanup cannot uninstall an operator-supplied installation or use a different identity.")
    pointer = Path(probe["pointer"])
    require(str(pointer) == report["preflight"]["pointer"], "The fixed install pointer has moved.")
    installed = read_install(pointer)
    require(installed["install_id"] == report["install_id"] and installed["locations"] == report["roots"]
            and all(Path(value).is_relative_to(folder) for value in report["roots"].values()),
            "Cleanup refuses an installation outside this run's identity or roots.")
    if system == "Windows":
        windows_probe(args.human_sid, path)
    else:
        require(folder.stat().st_uid == os.getuid() and not folder.stat().st_mode & 0o022,
                "Unsafe cleanup receipt folder.")
    program = Path(report["roots"]["program"])
    sentinel = program / FOREIGN
    if os.path.lexists(sentinel) and "foreign" in report:
        info = checked_file(sentinel)
        require([info.st_dev, info.st_ino] == report["foreign"]["identity"]
                and digest(sentinel) == report["foreign"]["sha256"], "Foreign canary changed; preserving it.")
        sentinel.unlink()
    commands = mac.Commands(folder, report)
    if system == "Windows":
        handoff_path = program / "wrapper-handoff.json"
        checked_file(handoff_path)
        handoff = json.loads(handoff_path.read_bytes())
        name = handoff["uninstaller"]["path"]
        require(re.fullmatch(r"unins[0-9]{3}\.exe", name)
                and handoff["schema"] == "airk-inno-handoff/1"
                and handoff["install_id"] == installed["install_id"]
                and handoff["version"] == installed["version"]
                and handoff["operation_id"] == installed["installed_by"]["operation_id"],
                "The sealed Windows uninstaller does not belong to this installation.")
        uninstaller = verified_placed_file(program, handoff["uninstaller"], name)
        verified_placed_file(program, handoff["data"], Path(name).with_suffix(".dat"))
        command = [uninstaller, "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART",
                   "/PURGE=1", "/ACKNOWLEDGE-RESET=1", f"/LOG={folder / 'uninstall.log'}"]
    else:
        cli = verified_placed_file(program, installed["executables"]["airkctl"],
                                   "bin/airk" if system == "Linux" else mac.CLI)
        command = [cli, "service", "uninstall", "--yes", "--purge-indexes"]
    commands.run(command, timeout=300)
    require(not os.path.lexists(pointer), "The native installation pointer still exists.")
    for mount in reversed(report["mounts"]):
        if not mount["detached"]:
            require(Path(mount["path"]).parent == folder, "Unrecognized mount location.")
            commands.run(["hdiutil", "detach", mount["path"]])
            mount["detached"] = True
            commands.retain()
    report["cleanup"] = "native uninstaller completed; receipts and generated fixture retained"
    commands.retain()


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("preflight", "run", "cleanup"))
    parser.add_argument("--name", required=True)
    parser.add_argument("--disposable", required=True, help="exact hostname of the reviewed disposable target")
    parser.add_argument("--min-free-bytes", type=int, help="reviewed free-space floor after reservation")
    parser.add_argument("--human-sid")
    parser.add_argument("--existing-program", type=Path, help="explicit exception for a disposable 1.9.0 installation")
    for tag in ("old", "new"):
        parser.add_argument(f"--{tag}", type=Path)
        parser.add_argument(f"--{tag}-sha256")
    parser.add_argument("--foreign", action="store_true", help="use a dedicated run for the unrelated-file case")
    parser.add_argument("--checkpoint", choices=("before-record", "after-record", "start-failure"),
                        help="operator-controlled fault; requires an observed native checkpoint")
    args = parser.parse_args(argv)
    try:
        if args.action == "cleanup":
            cleanup(args)
            return 0
        require(all((args.old, args.new, args.old_sha256, args.new_sha256, args.min_free_bytes)),
                "Preflight and run require both packages, both hashes and a free-space floor.")
        observation = preflight(args)
        if args.action == "preflight":
            print(json.dumps({"platform": observation[0], "hashes": observation[1], "host": observation[2],
                              "receipt": str(observation[4]), "free_bytes": observation[5]}, indent=2))
            return 0
        journey = Journey(args, observation)
        try:
            journey.run()
            journey.detach()
        except BaseException:
            journey.report["outcome"] = "unfinished; preserve installation and recovery receipts"
            journey.commands.retain()
            raise
        journey.report["outcome"] = "observations complete; review receipts, then clean up"
        journey.commands.retain()
        print(journey.out)
        return 0
    except (OSError, ValueError, KeyError, TypeError, EOFError, subprocess.SubprocessError) as error:
        print(f"Rehearsal refused or interrupted: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
