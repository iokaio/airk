# SPDX-License-Identifier: Apache-2.0
"""Prepare and drive a real standalone-package upgrade on a disposable target."""

import argparse
import base64
import hashlib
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
from threading import Event
import time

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
# release-version.py checks that Admin, the extension and Cargo share one
# version. Read JSON so this rehearsal still runs with Python 3.9.
CANDIDATE_VERSION = json.loads((ROOT / "packages/admin/package.json").read_text(encoding="utf-8"))["version"]
require(mac.version_tuple(CANDIDATE_VERSION) > (1, 9, 0), "Check out the candidate source before rehearsal.")
sys.path.insert(0, str(ROOT / "scripts" / "user-scenarios"))
try:
    settings_guard = load_existing("settings_guard", "user-scenarios/settings_guard.py")
finally:
    sys.path.pop(0)


def digest(path):
    result = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            result.update(chunk)
    return result.hexdigest()


def checked_file(path):
    require(path.is_absolute() and path.resolve(strict=True) == path,
            f"Use a canonical absolute file path: {path}")
    info = mac.regular(path)
    require(not getattr(info, "st_file_attributes", 0) & 0x400, f"Reparse point refused: {path}")
    return info


def same_recorded_path(recorded, expected):
    r"""Compare a path in a native receipt. Windows can record C:\folder as \\?\C:\folder."""
    recorded, expected = str(recorded), Path(expected)
    if Path(recorded) == expected:
        return True
    plain = recorded[4:]
    return (recorded.startswith("\\\\?\\") and re.match(r"[A-Za-z]:\\", plain) is not None
            and Path(plain) == expected
            # A completed removal leaves no folder to compare.
            and (not os.path.lexists(recorded) or os.path.samefile(recorded, expected)))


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


def wsl_identity(distribution, sid, uid):
    require(distribution and re.fullmatch(r"S-\d+(?:-\d+)+", sid or ""),
            "Supply the exact WSL distribution and its Windows human SID.")
    requested = base64.b64encode(distribution.encode()).decode("ascii")
    # Query the launched Windows token and its own per-user registration.
    script = r"""
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$session = [Diagnostics.Process]::GetCurrentProcess().SessionId
$owners = @(Get-CimInstance Win32_Process -Filter "Name = 'explorer.exe' AND SessionId = $session" |
    ForEach-Object {
        $result = Invoke-CimMethod -InputObject $_ -MethodName GetOwnerSid
        if ($result.ReturnValue -ne 0) { throw 'No Explorer owner' }
        $result.Sid
    } | Sort-Object -Unique)
if ($session -le 0 -or $identity.User.Value -ne 'SID_VALUE' -or $identity.Owner.Value -ne 'SID_VALUE' -or
    $owners.Count -ne 1 -or $owners[0] -ne 'SID_VALUE') { throw 'Windows login identity mismatch' }
$name = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('DISTRO_VALUE'))
$matches = @(Get-ChildItem 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Lxss' |
    Where-Object { $_.GetValue('DistributionName') -ceq $name })
if ($matches.Count -ne 1) { throw 'Distribution registration absent or ambiguous' }
$registration = $matches[0]
[pscustomobject]@{name=$name; version=$registration.GetValue('Version')
    default_uid=$registration.GetValue('DefaultUid'); sid=$identity.User.Value} | ConvertTo-Json -Compress
"""
    script = script.replace("SID_VALUE", sid).replace("DISTRO_VALUE", requested)
    encoded = base64.b64encode(script.encode("utf-16-le")).decode("ascii")
    executable = "/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe"
    output = read_command([executable, "-NoProfile", "-NonInteractive", "-EncodedCommand", encoded]).stdout
    observed = json.loads(output)
    require(observed == {"name": distribution, "version": 2, "default_uid": uid, "sid": sid},
            "WSL 2 registration, default human UID or Windows SID did not match.")
    return f"{sid}/{uid}"


def linux_identity(virt, distribution, sid, uid):
    observed = os.environ.get("WSL_DISTRO_NAME")
    if observed is not None or virt == "wsl" or "microsoft" in platform.release().lower():
        require(uid != 0 and distribution and observed == distribution and virt == "wsl"
                and "wsl2" in platform.release().lower(),
                "Use WSL 2 and name the exact running distribution with --wsl-distro.")
        return wsl_identity(distribution, sid, uid)
    require(distribution is None, "--wsl-distro is only valid in the named WSL 2 distribution.")
    require(virt in {"kvm", "qemu", "vmware", "oracle", "microsoft", "docker", "podman", "lxc", "systemd-nspawn"},
            "Linux rehearsal requires WSL 2 or a reviewed VM/container with systemd user services.")
    require(read_command(["logname"]).stdout.strip() == read_command(["id", "-un"]).stdout.strip(),
            "Linux login and effective account differ.")
    return str(uid)


def unix_preflight(system, wsl_distro=None, human_sid=None):
    uid = os.getuid()
    require(uid != 0 and uid == os.geteuid() and os.getgid() == os.getegid(),
            "Use the same non-root human without elevation.")
    home = mac.native_home()
    identity = str(uid)
    if system == "Darwin":
        require(wsl_distro is None, "--wsl-distro is not valid on macOS.")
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
        identity = linux_identity(virt, wsl_distro, human_sid, uid)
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
    return {"pointer": str(pointer), "identity": identity, "wsl_distro": wsl_distro,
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


def choose_install(probe, existing, system=None, remove=None):
    pointer = Path(probe["pointer"])
    require(not (existing and remove), "Choose either reuse or removal of the recorded installation.")
    named = existing or remove
    require(system != "Darwin" or named is None, "The Mac Neo must have no existing AIRK installation.")
    require(remove is None or system == "Windows" or probe.get("wsl_distro"),
            "Removal of a supplied installation is scoped to Windows and the named WSL distribution.")
    occupied = any(probe[key] for key in ("paths", "jobs", "processes", "commands")) or os.path.lexists(pointer)
    if named is None and not os.path.lexists(pointer) and not any(probe[key] for key in ("jobs", "processes", "commands")):
        occupied = bool(probe["paths"]) and not settled_purge(pointer, probe["paths"])
    if not occupied:
        require(named is None, "The named installation does not exist.")
        return None
    require(named is not None and pointer.is_file(),
            "Existing AIRK or retained integration found. An explicit matching recorded installation is required.")
    previous = read_install(pointer)
    require(Path(previous["locations"]["program"]) == named,
            "The named installation must be the exact recorded program folder.")
    if existing:
        require(previous["version"] == "1.9.0", "Reuse requires the recorded standalone 1.9.0 predecessor.")
        if system is not None:
            kind = {"Windows": "inno", "Linux": "install_sh"}[system]
            require(previous["installed_by"]["installer"] == kind, "The predecessor is a different package kind.")
    return previous


def empty_directory_tree(path):
    return (path.is_absolute() and path.is_dir() and path.resolve() == path
            and all(empty_directory_tree(child) for child in path.iterdir()))


def settled_purge(pointer, observed_paths, expected_operation=None):
    # Recognize native history after a purge without treating an unknown
    # program, integration, or an unfinished removal as permission to proceed.
    history = pointer.with_name("active-setup.json")
    try:
        checked_file(history)
        owner = json.loads(history.read_bytes())
        operation = owner["operation"]
        if (owner["schema"] != "airk-active-setup/1" or owner["stage"] != "settled"
                or operation["kind"] not in ("uninstall", "purge")
                or operation["options"]["delete_indexes"] != "purge"
                or not re.fullmatch(r"[0-9a-f]{32}", operation["operation_id"])
                or (expected_operation is not None and
                    (operation["operation_id"], owner["operation_sha256"]) != expected_operation)):
            return False
        roots = [Path(path) for path in operation["locations"].values()]
        state = Path(operation["locations"]["state"])
        receipt = state / "setup" / (operation["operation_id"] + ".json")
        checked_file(receipt)
        result = json.loads(receipt.read_bytes())
        if (result["operation_id"] != operation["operation_id"] or result["kind"] != operation["kind"]
                or result["operation_sha256"] != owner["operation_sha256"] or not result["closed"]
                or result["failure"] is not None):
            return False
        metadata = {pointer.parent, state / "setup"}
        # Examine only recorded ancestors and empty recorded roots. The
        # installer still authenticates removal history and admits new roots.
        def known_directory(path):
            if not path.is_absolute() or not path.is_dir() or path.resolve() != path:
                return False
            if path in metadata:
                return True
            if not any(root == path or root.is_relative_to(path) for root in (*roots, *metadata)):
                return False
            return all(known_directory(child) for child in path.iterdir())
        # Earlier Windows versions left empty folders in the roaming profile.
        roaming = os.environ.get("APPDATA") if os.name == "nt" else None
        return all(known_directory(Path(path)) or
                   (roaming is not None and Path(path) == Path(roaming) / "AIRK" and empty_directory_tree(Path(path)))
                   for path in observed_paths)
    except (OSError, ValueError, KeyError, TypeError):
        return False


def verify_settings_baselines(baselines, sid):
    require(baselines, "Settings baselines are required before removal. Supply --settings-baseline ROOT RUN for each reviewed root.")
    try:
        settings_guard.verify_identity(sid)
        for root, run in baselines:
            settings_guard.verify_baseline(Path(root), run, sid)
    except (settings_guard.Refused, settings_guard.GuardError, OSError, ValueError, KeyError, TypeError,
            subprocess.SubprocessError) as error:
        raise ValueError(f"Settings baseline verification failed: {error}") from error


def preflight(args):
    system = platform.system()
    key = system, platform.machine().lower()
    require(key in TARGETS, "Unsupported host/architecture.")
    require(args.disposable == platform.node(), "Name this disposable target explicitly with --disposable.")
    require(re.fullmatch(r"[A-Za-z0-9_-]+", args.name), "Use a simple fresh receipt name.")
    require(sys.version_info >= (3, 9), "Python 3.9 or newer is required.")
    require(system != "Linux" or hasattr(tarfile, "data_filter"),
            "Linux requires Python with the standard-library tar extraction safety filter.")
    require(not (getattr(args, "foreign", False) and getattr(args, "checkpoint", None)),
            "Use a separate run for the foreign-file case.")
    require(system != "Windows" or not getattr(args, "checkpoint", None),
            "The fault controller supports Linux and macOS; Windows checkpoints remain open.")
    require(not (getattr(args, "checkpoint", None) and args.existing_program),
            "Fault checkpoints require a fresh installation owned by this run.")
    require(system != "Windows" or not getattr(args, "wsl_distro", None), "--wsl-distro is only valid in Linux.")
    require(shutil.which("git"), "Git is required for the generated source fixture.")
    require(system != "Windows" or args.human_sid, "Supply the verified Windows human SID.")
    suffix, published = TARGETS[key]
    hashes = validate_packages(args, suffix, published)
    probe = windows_probe(args.human_sid) if system == "Windows" else unix_preflight(system, getattr(args, "wsl_distro", None), args.human_sid)
    probe["commands"] = [str(found) for name in ("airk", "airksvc") if (found := shutil.which(name))]
    previous = choose_install(probe, args.existing_program, system, getattr(args, "remove_existing_program", None))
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
    if getattr(args, "remove_existing_program", None):
        plan = uninstall_command(system, previous, out / "remove-predecessor.log")
        if previous["installed_by"]["installer"] == "inno":
            inno_installation_targets(previous)
        probe["planned_purge"] = {"version": previous["version"], "id": previous["install_id"],
                                  "roots": previous["locations"], "argv": list(map(str, plan))}
        verify_settings_baselines(args.settings_baseline, args.human_sid)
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
        self.system, self.hashes, probe, previous, self.out, space = observation
        self.removing = previous if args.remove_existing_program else None
        self.previous = None if self.removing else previous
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
        # Use the installed CLI default. A separate store blocks native purge.
        store = Path(self.report["roots"]["data"])
        source.mkdir()
        self.commands.run(["git", "init", "--quiet", "--template=", source])
        (source / "witness.md").write_text(f"# Upgrade rehearsal\n\n{WITNESS}\n", encoding="utf-8")
        draft = self.native(cli, "library", "setup", "--name", "AIRK upgrade rehearsal",
                            "--root", source)
        request = draft["draft"]["request"]
        require(same_recorded_path(request["registration"]["root"], source)
                and same_recorded_path(request["registration"]["data_root"], store)
                and len(request["sources"]) == 1
                and same_recorded_path(request["sources"][0]["canonical_path"], source),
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
        if case in ("before-record", "start-failure"):
            self.native(cli, "service", "stop")
        earlier_owner = active.read_bytes() if active.is_file() else None
        instruction = self.out / "checkpoint-command.json"
        document = {"schema": "airk-rehearsal-checkpoint/1", "case": case,
                    "host": self.args.disposable, "wsl_distro": self.args.wsl_distro,
                    "human_sid": self.args.human_sid, "argv": list(map(str, command)),
                    "wrapper_sha256": digest(Path(command[1])),
                    "pointer_sha256": digest(self.pointer),
                    "active_sha256": hashlib.sha256(earlier_owner).hexdigest() if earlier_owner else None}
        instruction.write_text(json.dumps(document), encoding="utf-8")
        self.report["checkpoint_command_sha256"] = digest(instruction)
        self.commands.retain()
        log = self.out / "checkpoint.log"
        controller = Path(__file__).with_name("fault_controller.py")
        # The controller owns its deadline and process-group drain.
        controller_exit = subprocess.run([sys.executable, "-B", controller, instruction,
                                          "--disposable", self.args.disposable], check=False).returncode
        checked_file(log)
        observed = json.loads(log.read_bytes())
        self.report["checkpoint_log_sha256"] = digest(log)
        self.commands.retain()
        require(controller_exit == 0 and observed["status"] == "observed" and observed["case"] == case,
                "The controlled fault was inconclusive. Preserve the original recovery evidence.")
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
            require(operation["kind"] == "upgrade" and operation["locations"] == original["locations"]
                    and operation["operation_id"] == observed["observation"]["operation_id"],
                    "The active operation differs from this rehearsal.")
            self.report["checkpoint_operation"] = {"id": operation["operation_id"],
                                                   "sha256": state["operation_sha256"]}
            self.commands.retain()
            print("Run the exact same package again, record its guidance, and follow the native recovery command.")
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
        if self.removing:
            require(read_install(self.pointer) == self.removing, "Recorded installation changed before removal.")
            self.report["removed_predecessor"] = {"version": self.removing["version"],
                                                  "id": self.removing["install_id"], "result": "pending"}
            self.commands.retain()
            removal = self.report["removed_predecessor"]
            try:
                result = native_purge(self.system, self.removing, self.pointer, self.commands,
                                      self.out / "remove-predecessor.log",
                                      self.args.settings_baseline, self.args.human_sid)
                removal["result"] = dict(result, status="settled")
            except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
                removal["result"] = unconfirmed_removal(error)
                raise
            finally:
                self.commands.retain()
            print("Compare each settings guard run after native removal: "
                  + ", ".join(run for _, run in self.args.settings_baseline))
            require(input("Type checked after reviewing the settings comparison: ").strip() == "checked",
                    "Settings comparison after native removal has not been confirmed.")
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
        candidate = self.record(CANDIDATE_VERSION, program)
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


def uninstall_command(system, installed, log):
    program = Path(installed["locations"]["program"])
    kind = installed["installed_by"]["installer"]
    require(kind in {"Windows": {"inno", "portable"}, "Linux": {"install_sh", "portable"},
                     "Darwin": {"dmg"}}[system], "Unsupported recorded uninstaller kind.")
    if kind != "inno":
        relative = installed["executables"]["airkctl"]["path"]
        require(not Path(relative).is_absolute() and ".." not in Path(relative).parts,
                "Recorded AIRK CLI path escapes its program folder.")
        cli = verified_placed_file(program, installed["executables"]["airkctl"], relative)
        return [cli, "service", "uninstall", "--yes", "--purge-indexes", "--output", "json"]

    handoff_path = program / "wrapper-handoff.json"
    checked_file(handoff_path)
    handoff = json.loads(handoff_path.read_bytes())
    name = handoff["uninstaller"]["path"]
    require(re.fullmatch(r"unins[0-9]{3}\.exe", name)
            and handoff["schema"] == "airk-inno-handoff/1"
            and handoff["capability"] == "original-operation/1"
            and handoff["install_id"] == installed["install_id"]
            and handoff["version"] == installed["version"]
            and handoff["operation_id"] == installed["installed_by"]["operation_id"],
            "The sealed Windows uninstaller does not belong to this installation.")
    uninstaller = verified_placed_file(program, handoff["uninstaller"], name)
    verified_placed_file(program, handoff["data"], Path(name).with_suffix(".dat"))
    return [uninstaller, "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART",
            "/PURGE=1", "/ACKNOWLEDGE-RESET=1", f"/LOG={log}"]


def await_removal(pending, installed, pointer, timeout=300):
    operation = pending["operation_id"]
    require(pending["started"] is True and pending["kind"] == "uninstall" and pending["delete_indexes"] == "purge"
            and re.fullmatch(r"[0-9a-f]{32}", operation), "Native uninstaller did not admit this purge.")
    receipt = Path(installed["locations"]["state"]) / "setup" / (operation + ".json")
    require(same_recorded_path(pending["receipt"], receipt), "Native removal receipt is outside its recorded state root.")
    deadline = time.monotonic() + timeout
    wait = Event().wait
    while time.monotonic() < deadline:
        if os.path.lexists(receipt):
            checked_file(receipt)
            document = json.loads(receipt.read_bytes())
            require(document["operation_id"] == operation and document["kind"] == "uninstall",
                    "Removal receipt belongs to a different operation.")
            if document["closed"]:
                if document["failure"] is not None:
                    raise RemovalFailed(f"Native purge closed with failure. Preserve {receipt}.")
                if not os.path.lexists(pointer):
                    return {"operation_id": operation, "receipt": str(receipt), "sha256": digest(receipt)}
        wait(min(0.05, max(0, deadline - time.monotonic())))
    raise ValueError("Native removal did not settle before the deadline.")


class RemovalFailed(ValueError):
    """The owner returned a terminal removal failure."""


def unconfirmed_removal(error):
    return {"status": "failed" if isinstance(error, RemovalFailed) else "not confirmed",
            "detail": str(error)}


def inno_recovery_folders(local):
    return {entry for entry in local.iterdir() if re.fullmatch(r"airk-setup-recovery-[0-9a-f]{32}", entry.name)}


def inno_removal_requests(local, before, installed):
    for folder in sorted(inno_recovery_folders(local) - before):
        require(folder.is_dir() and folder.resolve() == folder, "Windows removal recovery folder is unsafe.")
        for operation in folder.iterdir():
            match = re.fullmatch(r"airk-setup-([0-9a-f]{32})", operation.name)
            if not match:
                continue
            request = operation / "operation-request.json"
            if not os.path.lexists(request):
                continue
            require(checked_file(request).st_size <= 65536, "Windows removal request is too large.")
            raw = request.read_bytes()
            if not raw.endswith(b"\n"):
                continue
            observed = json.loads(raw)
            if (observed["schema"] == "airk-setup-operation/1" and observed["requested_by"] == "inno"
                    and observed["kind"] == "uninstall" and observed["operation_id"] == match[1]
                    and observed["options"]["delete_indexes"] == "purge"
                    and observed["locations"].keys() == installed["locations"].keys()
                    and all(same_recorded_path(path, installed["locations"][role])
                            for role, path in observed["locations"].items())):
                yield (request, match[1], hashlib.sha256(raw).hexdigest())


def await_inno_removal(installed, pointer, local, before, timeout=300,
                       clock=time.monotonic, wait=None):
    wait = Event().wait if wait is None else wait
    deadline = clock() + timeout
    selected = None
    outcome = None
    while clock() < deadline:
        matches = list(inno_removal_requests(local, before, installed))
        require(len(matches) <= 1, "Windows removal not confirmed. More than one matching request was found.")
        if matches:
            require(selected is None or matches[0] == selected,
                    "Windows removal not confirmed. Its retained request changed.")
            selected = matches[0]
            request, operation, expected = selected
            outcome = request.parent.parent / "wrapper-outcome.txt"
            if os.path.lexists(outcome):
                require(checked_file(outcome).st_size <= 65536, "Windows removal result is too large.")
                raw = outcome.read_bytes()
                lines = raw.decode("utf-8-sig").splitlines()
                if lines and lines[0] == "failed":
                    raise RemovalFailed(f"Windows removal failed. Preserve {outcome}.")
                # Inno replaces the pending text in place. Wait for a complete write.
                if raw.endswith(b"\n") and lines and lines[0] in (
                        "native-complete-wrapper-removal-pending", "complete"):
                    require(lines[1:] == [f"operation_sha256={expected}"],
                            f"Windows removal not confirmed. The result at {outcome} belongs to a stale operation.")
                    if lines[0] == "complete":
                        require(not os.path.lexists(pointer) and
                                settled_purge(pointer, [], (operation, expected)),
                                f"Windows removal not confirmed. No matching settled native receipt for {outcome}.")
                        return {"operation_id": operation, "operation_sha256": expected,
                                "request": str(request), "wrapper_result": str(outcome)}
        wait(min(0.05, max(0, deadline - clock())))
    raise ValueError(f"Windows removal not confirmed before the deadline. Preserve receipts at {outcome or local}.")


def inno_installation_targets(installed):
    program = Path(installed["locations"]["program"])
    login_receipt = Path(installed["locations"]["state"]) / "login" / "login-owner.json"
    task = None
    path_entry = None
    if os.path.lexists(login_receipt):
        checked_file(login_receipt)
        owner = json.loads(login_receipt.read_bytes())
        require(owner["schema"] == 1 and re.fullmatch(r"airk-service-[0-9a-f]{32}", owner["id"])
                and same_recorded_path(owner["data_root"], login_receipt.parent.parent),
                "Windows startup task ownership could not be established.")
        task = owner["id"]
    path_receipt = program / "user-path-owner.txt"
    if os.path.lexists(path_receipt):
        checked_file(path_receipt)
        lines = path_receipt.read_text(encoding="utf-8-sig").splitlines()
        require(len(lines) == 6 and lines[:2] == ["airk-user-path/1", "owned"]
                and same_recorded_path(lines[2], program / "bin"), "Windows PATH ownership could not be established.")
        path_entry = lines[2]
    return program, task, path_entry


def windows_removal_probe(sid, program, task, path_entry):
    command = ["pwsh", "-NoProfile", "-NonInteractive", "-File",
               str(Path(__file__).with_name("preflight-windows.ps1")),
               "-Action", "removal", "-HumanSid", sid, "-Path", str(program)]
    if task is not None:
        command += ["-TaskName", task]
    if path_entry is not None:
        command += ["-PathEntry", path_entry]
    return json.loads(read_command(command).stdout)


def native_purge(system, installed, pointer, commands, log, baselines, sid, *, foreign_marker=None):
    command = uninstall_command(system, installed, log)
    inno = installed["installed_by"]["installer"] == "inno"
    if inno:
        local = pointer.parents[2]  # Fixed LocalAppData/AIRK/install-pointer/current.json.
        before = inno_recovery_folders(local)
        targets = inno_installation_targets(installed)
    verify_settings_baselines(baselines, sid)
    if foreign_marker is not None:
        marker = Path(installed["locations"]["program"]) / FOREIGN
        if os.path.lexists(marker):
            info = checked_file(marker)
            require([info.st_dev, info.st_ino] == foreign_marker["identity"]
                    and digest(marker) == foreign_marker["sha256"], "Foreign canary changed; preserving it.")
            marker.unlink()
    if inno:
        done = commands.run(command, timeout=300, allowed=range(256))
        if done.returncode:
            raise RemovalFailed(f"Windows removal launcher failed ({done.returncode}). Preserve {log}.")
        result = await_inno_removal(installed, pointer, local, before)
        left = windows_removal_probe(sid, *targets)
        expected = {"program", "startup_task", "user_path", "shortcut", "installed_app"}
        require(left.keys() == expected and all(value is False for value in left.values()),
                f"Windows removal not confirmed. Teardown observations: {left}. Preserve {result['wrapper_result']}.")
        return dict(result, exit_code=0, remaining=left)

    pending = commands.run(command, timeout=300, json_result=True)
    return await_removal(pending, installed, pointer)


def cleanup(args):
    require(args.disposable == platform.node() and re.fullmatch(r"[A-Za-z0-9_-]+", args.name),
            "Cleanup requires the original named disposable host and receipt.")
    system = platform.system()
    probe = windows_probe(args.human_sid) if system == "Windows" else unix_preflight(system, getattr(args, "wsl_distro", None), args.human_sid)
    folder = ARTIFACTS / ("upgrade-" + args.name)
    path = folder / "receipt.json"
    checked_file(path)
    report = json.loads(path.read_bytes())
    require(not report["admitted_existing"] and report["preflight"]["identity"] == probe["identity"]
            and report["preflight"].get("wsl_distro") == probe.get("wsl_distro"),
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
    commands = mac.Commands(folder, report)
    try:
        result = native_purge(system, installed, pointer, commands, folder / "uninstall.log",
                              args.settings_baseline, args.human_sid, foreign_marker=report.get("foreign"))
        report["cleanup_removal"] = dict(result, status="settled")
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        report["cleanup_removal"] = unconfirmed_removal(error)
        raise
    finally:
        commands.retain()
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
    parser.add_argument("--wsl-distro", help="exact running WSL 2 distribution name")
    parser.add_argument("--remove-existing-program", type=Path, help="purge this exact recorded Windows/WSL AIRK first")
    parser.add_argument("--settings-baseline", action="append", nargs=2, metavar=("ROOT", "RUN"),
                        help="absolute settings root and settings guard run name (repeat for each reviewed root)")
    parser.add_argument("--existing-program", type=Path, help="explicit exception for a disposable 1.9.0 installation")
    for tag in ("old", "new"):
        parser.add_argument(f"--{tag}", type=Path)
        parser.add_argument(f"--{tag}-sha256")
    parser.add_argument("--foreign", action="store_true", help="use a dedicated run for the unrelated-file case")
    parser.add_argument("--checkpoint", choices=("before-record", "after-record", "start-failure"),
                        help="controlled Unix fault requiring an observed native checkpoint")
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
