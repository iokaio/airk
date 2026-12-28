# SPDX-License-Identifier: Apache-2.0
"""Install, repair, interrupt and remove AIRK with the three real packages of this computer.

It runs the packages as a user or VS Code would: the standalone installer directly, the installer
in the VSIX as the extension runs it, and the portable ZIP through its rk launcher.

An AIRK installation belongs to the whole account, and the run deletes the installation, indexes and
settings that it creates. It therefore starts only when the account has no AIRK. It then changes and
removes only the installation that it created: the one with the identity and folders that it recorded
after its own setup. If the account holds anything else, the run stops, removes nothing and keeps its
files. Use it only on an account where that is acceptable, with networking off for the offline cases.
Nothing else may install, repair or remove AIRK on that account during the run:

  python -B scripts/check-package-installs.py --packages artifacts/local-packages/<time> \
      --work <new private folder> --report <new file> --delete-airk-from-this-account \
      --earlier <the 1.9.201 installer> --earlier-sha256 <its published SHA-256>
"""
import argparse
import contextlib
import ctypes
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import stat
import subprocess
import sys
import tarfile
import time
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parent.parent
WINDOWS, MAC = os.name == "nt", sys.platform == "darwin"
SETUP_SECONDS, POLL_SECONDS = 900, 0.25
MAX_ENTRIES, MAX_BYTES, MAX_RECORD = 20_000, 4 << 30, 4 << 20
# The last release before review, approval and result options existed.
EARLIER_VERSION = "1.9.201"
SAME_FORMAT_VERSION = "1.9.202"
STORAGE_ROLES = ("data", "state", "cache", "logs")


def load(name, filename):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts" / filename)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


standalone = load("package_install_names", "standalone-installer-contract.py")
processes = load("package_install_processes", "owned-runtime-processes.py")


class Failed(Exception):
    """A case did not behave as specified."""


class CustodyLost(Exception):
    """The account does not hold what this run created. Nothing more is changed or removed."""


def require(condition, message):
    if not condition:
        raise Failed(message)


def held(condition, message):
    if not condition:
        raise CustodyLost(message)


def digest(path):
    with Path(path).open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def this_target():
    if WINDOWS:
        return "x86_64-pc-windows-msvc"
    if MAC:
        return ("aarch64" if platform.machine().lower() == "arm64" else "x86_64") + "-apple-darwin"
    return "x86_64-unknown-linux-gnu"


def native_folders():
    """This account's folders as the operating system records them, never from the environment."""
    if not WINDOWS:
        import pwd
        return {"HOME": Path(pwd.getpwuid(os.getuid()).pw_dir)}
    import ctypes
    import uuid

    def known(folder):
        found = ctypes.c_wchar_p()
        code = ctypes.windll.shell32.SHGetKnownFolderPath(
            (ctypes.c_ubyte * 16).from_buffer_copy(uuid.UUID(folder).bytes_le), 0, None, ctypes.byref(found))
        try:
            require(code == 0 and found.value, "Windows did not name a folder of this account")
            return Path(found.value)
        finally:
            ctypes.windll.ole32.CoTaskMemFree(found)
    return {"USERPROFILE": known("5e6c858f-0e22-4760-9afe-ea3317b67173"),
            "LOCALAPPDATA": known("f1b32785-6fba-4fcf-9d55-7b8e7f157091"),
            "APPDATA": known("3eb685db-65f9-4cf6-a03a-e3ef65729f3d")}


def path_key(path):
    return os.path.normcase(os.path.normpath(str(path).removeprefix("\\\\?\\")))


def fresh_operation_install_id(operation_id):
    """The retained native fresh-install derivation in setup_role/plan.rs."""
    held(isinstance(operation_id, str) and re.fullmatch(r"[0-9a-f]{32}", operation_id),
         "Another setup owns this account now: invalid operation ID")
    digest = hashlib.sha256(b"AIRK-DIGEST-1\0")
    for field in (b"airk/install-id/1", bytes.fromhex(operation_id)):
        digest.update(len(field).to_bytes(8, "big"))
        digest.update(field)
    return digest.hexdigest()[:32]


def fresh_install_locations_match(reviewed, installed, install_id):
    """A fresh setup has a different operation ID than the independent preview."""
    roles = {"program", *STORAGE_ROLES}
    if (reviewed.keys() != roles or installed.keys() != roles
            or not isinstance(install_id, str) or not re.fullmatch(r"[0-9a-f]{32}", install_id)
            or path_key(reviewed["program"]) != path_key(installed["program"])):
        return False

    preview_ids = set()
    for role in STORAGE_ROLES:
        before, after = (Path(os.path.normcase(roots[role].removeprefix("\\\\?\\"))) for roots in (reviewed, installed))
        leaf = "indexes" if role == "data" else "service"
        parts = before.parts
        if not before.is_absolute() or ".." in parts or len(parts) < 6:
            return False
        prefix, preview_id, suffix = parts[:-4], parts[-4], parts[-3:]
        if (prefix[-1] != "trim" or suffix != ("state-3", role, leaf)
                or not re.fullmatch(r"[0-9a-f]{32}", preview_id)
                or after.parts != (*prefix, install_id, *suffix)):
            return False
        preview_ids.add(preview_id)
    return len(preview_ids) == 1


def account_folders():
    """The native folders. A process whose environment names others would set up another account."""
    folders = native_folders()
    for name, folder in folders.items():
        require(path_key(os.environ.get(name, "")) == path_key(folder),
                f"{name} does not name the folder of this account, {folder}. Run this as the signed-in user.")
    require(WINDOWS or os.getuid() == os.geteuid() != 0, "Run this as the signed-in user, not as root.")
    return folders


def home_folder(folders):
    return folders["USERPROFILE" if WINDOWS else "HOME"]


def pointer_folder(folders):
    if WINDOWS:
        return folders["LOCALAPPDATA"] / "AIRK/install-pointer"
    return folders["HOME"] / ("Library/Application Support/AIRK" if MAC else ".config/airk") / "install-pointer"


def read_document(path):
    """One small private JSON record, or None when there is none. Anything unreadable stops the run."""
    try:
        facts = os.lstat(path)
    except FileNotFoundError:
        return None
    held(stat.S_ISREG(facts.st_mode) and facts.st_size <= MAX_RECORD, f"{path} is not a plain AIRK record")
    try:
        document = json.loads(path.read_bytes())
    except (OSError, ValueError) as error:
        raise CustodyLost(f"{path} could not be read: {error}") from None
    held(isinstance(document, dict), f"{path} is not an AIRK record")
    return document


class Custody:
    """The one installation that this run may change: the one that it created."""

    def __init__(self, folders):
        self.folders, self.base = folders, pointer_folder(folders)
        self.owned = self.operation = None
        self.since = 0

    def installation(self):
        """What the native pointer and its record name now. The record and both programs are verified."""
        pointer = read_document(self.base / "current.json")
        if pointer is None:
            return None
        try:
            program = Path(pointer["program"])
            held(program.is_absolute() and not program.is_symlink() and Path(pointer["record"]).name == pointer["record"],
                 "The install pointer names no plain program folder")
            source = program / pointer["record"]
            record = read_document(source)
            held(record is not None and digest(source) == pointer["record_sha256"], "The install record was changed")
            held(record["install_id"] == pointer["install_id"] and record["version"] == pointer["version"]
                 and record["target"] == this_target() and path_key(record["locations"]["program"]) == path_key(program),
                 "The install pointer and record name different installations")
            images = {}
            for name, key in (("service", "airk"), ("cli", "airkctl")):
                image = program / record["executables"][key]["path"]
                held(image.resolve().is_relative_to(program.resolve()) and image.is_file()
                     and digest(image) == record["executables"][key]["sha256"], f"The installed {name} was changed")
                images[name] = image
        except (KeyError, TypeError, OSError) as error:
            raise CustodyLost(f"The installation could not be identified: {type(error).__name__}: {error}") from None
        return {"install_id": pointer["install_id"], "version": pointer["version"],
                "written_unix_ms": pointer["written_unix_ms"], "locations": record["locations"],
                "storage_contract": record.get("contracts", {}).get("state"), **images}

    def active(self):
        return read_document(self.base / "active-setup.json")

    def unfinished(self):
        """The setup operation that still owns this account, or None."""
        active = self.active()
        return None if active is None or active.get("stage") == "settled" else active["operation"]

    def settled(self):
        """No setup owns the account. While setup replaces its record, a reading can fail."""
        with contextlib.suppress(CustodyLost):
            return self.unfinished() is None
        return False

    def require_empty(self):
        """Before the first package runs: no installation, and no setup that is under way."""
        for name in ("current.json", "replacing.json"):
            require(not os.path.lexists(self.base / name),
                    f"AIRK is already installed or being set up ({self.base / name}). This run never replaces it. "
                    "Remove it first.")
        require(self.unfinished() is None, "An unfinished AIRK setup owns this account. Finish or remove it first.")

    @staticmethod
    def identity(seen):
        return (seen["install_id"], {name: path_key(path) for name, path in seen["locations"].items()})

    def check(self):
        """Call this directly before every change. Returns this run's installation, or None without a usable one."""
        pending = self.unfinished()
        held(pending is None or pending["operation_id"] == self.operation, "Another setup owns this account now")
        if pending is not None:
            # This run's own setup was stopped, perhaps between two files. Only the pointer can be compared.
            pointer = read_document(self.base / "current.json")
            held(pointer is None or path_key(pointer.get("program", "")) == path_key(pending["locations"]["program"])
                 and (self.owned is None or pointer.get("install_id") == self.owned[0]),
                 "This account now holds another AIRK installation")
            if pointer is not None and self.owned is None and pending.get("kind") == "install":
                held(pointer.get("install_id") == fresh_operation_install_id(self.operation),
                     "This account now holds another AIRK installation")
            return None
        seen = self.installation()
        held((self.identity(seen) if seen else None) == self.owned,
             f"This account now holds another AIRK installation: {seen and (seen['install_id'], seen['locations'])}")
        held(not os.path.lexists(self.base / "replacing.json"), "Another setup is replacing AIRK now")
        return seen

    def begin(self):
        """The check before a setup. The installation that a first setup creates must be newer than this moment."""
        self.check()
        if self.owned is None and self.operation is None:
            self.since = time.time_ns() // 1_000_000

    def adopt(self, locations, result=None, *, action=None, replacing=False):
        """Bind the installation that this run's own setup just created or changed.

        `locations` are the folders that the setup reviewed.
        """
        seen = self.installation()
        held(seen is not None, "Setup finished, but there is no installation")
        matches_review = same_locations(seen["locations"], locations)
        if (action == "install" and result is not None
                and result["state"] == "complete" and result["action"] == "install"
                and self.owned is None and self.operation is None and not replacing
                and seen["storage_contract"] == "airk-state/3"):
            matches_review = fresh_install_locations_match(locations, seen["locations"], seen["install_id"])
        held(matches_review, f"The installation is not in the folders that this run reviewed: {seen['locations']}")
        home = home_folder(self.folders).resolve()
        held(all(Path(path).resolve().is_relative_to(home) for path in seen["locations"].values()),
             "The installation has a folder outside this account")
        if result is not None:
            named = result["installed"]
            held({name: path_key(named[name]) for name in ("service", "cli")}
                 == {name: path_key(seen[name]) for name in ("service", "cli")}
                 and path_key(named["program"]) == path_key(seen["locations"]["program"])
                 and self.identity({**seen, "locations": result["locations"]}) == self.identity(seen)
                 and named["version"] == seen["version"],
                 f"Setup reported another installation than the one on this account: {named}")
        if self.owned is None:
            held(not replacing, "Replacement has no verified predecessor custody")
            held(seen["written_unix_ms"] >= self.since, "The installation is older than this run's setup")
            if self.operation is not None:
                held(seen["install_id"] == fresh_operation_install_id(self.operation),
                     "The installation is not from this run's original operation")
            self.owned = self.identity(seen)
        identity = self.identity(seen)
        if replacing:
            held(self.owned is not None and identity[0] == self.owned[0]
                 and identity[1]["program"] == self.owned[1]["program"]
                 and seen["storage_contract"] == "airk-state/3",
                 "Replacement did not keep this run's program and installation identity")
            self.owned = identity
        held(identity == self.owned, "Setup changed another installation than the one of this run")
        self.operation = None
        return seen


def find_packages(folder, version, target):
    """The three exact packages of this target. Anything missing or doubled stops the run."""
    found = {}
    for kind, name in (("installer", standalone.artifact), ("vsix", standalone.vsix_artifact),
                       ("portable", standalone.portable_artifact)):
        matches = [path for path in Path(folder).rglob(name(version, target)) if path.is_file()]
        require(len(matches) == 1, f"Expected one {name(version, target)} below {folder}, found {len(matches)}")
        found[kind] = matches[0].resolve()
    return found


def private_copies(packages, folder):
    """Copies that only this run uses, and their digests. Both are fixed before the first case."""
    make_work_directory(folder)
    copies = {}
    for kind, path in packages.items():
        copies[kind] = folder / path.name
        with path.open("rb") as source, copies[kind].open("xb") as output:
            shutil.copyfileobj(source, output, 1 << 20)
    return copies, {kind: {"file": path.name, "bytes": path.stat().st_size, "sha256": digest(path)}
                    for kind, path in copies.items()}


def make_work_directory(path, *, parents=False, exist_ok=False):
    """Inherit the parent ACL on Windows and keep a private mode on POSIX."""
    # Python 3.13 applies an explicit OWNER RIGHTS ACL for mode 0o700 on Windows.
    if WINDOWS:
        path.mkdir(parents=parents, exist_ok=exist_ok)
    else:
        path.mkdir(mode=0o700, parents=parents, exist_ok=exist_ok)


def extract(entries, folder):
    """Write (name, is_folder, bytes, mode, stream) entries below `folder`, and nothing anywhere else."""
    seen, total = set(), 0
    for name, is_folder, size, mode, stream in entries:
        parts = name.removesuffix("/").split("/") if is_folder else name.split("/")
        require(all(part not in ("", ".", "..") and not set(part) & set('\\:\0') for part in parts),
                f"An archive member is outside its folder: {name!r}")
        path = folder.joinpath(*parts)
        if is_folder:
            make_work_directory(path, parents=True, exist_ok=True)
            continue
        key, total = name.casefold(), total + size
        require(key not in seen, f"An archive holds {name!r} twice")
        seen.add(key)
        require(len(seen) <= MAX_ENTRIES and total <= MAX_BYTES, "An archive is larger than any AIRK package")
        make_work_directory(path.parent, parents=True, exist_ok=True)
        with stream() as source, path.open("xb") as output:
            shutil.copyfileobj(source, output, 1 << 20)
            require(output.tell() == size, f"An archive member has another size: {name!r}")
            if not WINDOWS:
                os.fchmod(output.fileno(), mode & 0o777 or 0o600)


def extract_zip(path, folder):
    with zipfile.ZipFile(path) as archive:
        def entries():
            for member in archive.infolist():
                kind = stat.S_IFMT(member.external_attr >> 16)
                require(kind in (0, stat.S_IFDIR if member.is_dir() else stat.S_IFREG),
                        f"An archive member is not a plain file: {member.filename!r}")
                yield (member.filename, member.is_dir(), member.file_size, member.external_attr >> 16,
                       lambda member=member: archive.open(member))
        extract(entries(), folder)


def extract_tar(path, folder):
    with tarfile.open(path, "r:gz") as archive:
        def entries():
            for member in archive:
                require(member.isreg() or member.isdir(), f"An archive member is not a plain file: {member.name!r}")
                yield member.name, member.isdir(), member.size, member.mode, lambda member=member: archive.extractfile(member)
        extract(entries(), folder)


class Route:
    """One way to run the installer. Only `Machine` starts one that may change the account."""

    def __init__(self, name, command, invocation, work):
        self.name, self.command, self.invocation, self.work, self.runs = name, command, invocation, work, 0

    def spawn(self, arguments, environment=None):
        self.runs += 1
        options = {"creationflags": subprocess.CREATE_NEW_PROCESS_GROUP} if WINDOWS else {"start_new_session": True}
        with (self.work / f"{self.name}-{self.runs}.log").open("xb") as log:
            return subprocess.Popen([*self.command, *arguments], stdin=subprocess.DEVNULL, stdout=log, stderr=log,
                                    env=environment, **options)

    def start(self, action=None, environment=None):
        result = self.work / f"{self.name}-{self.runs + 1}.json"
        parts = [*self.invocation["unattended"], *self.invocation["review" if action is None else "approve"],
                 *self.invocation["result"]]
        if action == "install":
            parts += self.invocation["shortcut"]["automatic"]
        return self.spawn([part.format(action=action, path=result) for part in parts], environment), result

    def output(self):
        return (self.work / f"{self.name}-{self.runs}.log").read_text(encoding="utf-8", errors="replace")

    def run(self):
        """A review. It changes nothing."""
        process, result = self.start()
        return finished(process), read_result(result)

    def review(self):
        code, result = self.run()
        require(code == 0 and result and result["state"] == "reviewed",
                f"{self.name}: review failed ({code}): {result or self.output()}")
        return result


def finished(process):
    """The exit code of a setup. A setup that does not end may still change the account."""
    try:
        return process.wait(timeout=SETUP_SECONDS)
    except subprocess.TimeoutExpired:
        raise CustodyLost("Setup did not end and may still be running") from None


def read_result(path):
    if not path.is_file():
        return None
    result = json.loads(path.read_text(encoding="utf-8"))
    require(result.get("schema") == "airk-installer-result/1", "Unknown installer result")
    return result


@contextlib.contextmanager
def opened(installer, folder, setup):
    """The command that runs one installer file, as `setup_invocation` describes it."""
    make_work_directory(folder)
    if setup["entry"] is None:
        yield [str(installer)]
        return
    if installer.name.endswith(".dmg"):
        subprocess.run(["/usr/bin/hdiutil", "attach", str(installer), "-mountpoint", str(folder), "-readonly",
                        "-nobrowse", "-noautoopen"], check=True, stdout=subprocess.DEVNULL)
        try:
            yield [setup["interpreter"], str(folder / setup["entry"])]
        finally:
            subprocess.run(["/usr/bin/hdiutil", "detach", str(folder)], check=False, stdout=subprocess.DEVNULL)
        return
    extract_tar(installer, folder)
    inside = list(folder.iterdir())
    require(len(inside) == 1 and inside[0].is_dir(), "The installer archive does not hold one folder")
    yield [setup["interpreter"], str(inside[0] / setup["entry"])]


def extract_vsix(vsix, folder, target, version):
    """What VS Code leaves on disk, and the checks the extension makes before it runs setup."""
    extract_zip(vsix, folder)
    setup_folder = folder / "extension/installer"
    setup = json.loads((setup_folder / "setup.json").read_text(encoding="utf-8"))
    name = standalone.artifact(version, target)
    require((setup["schema"], setup["version"], setup["target"], setup["installer"]["file"], setup["guide"]) ==
            ("airk-extension-setup/1", version, target, name, "guide.md")
            and setup["invocation"] == standalone.setup_invocation(target), "The VSIX setup facts name another package")
    installer = setup_folder / name
    require((installer.stat().st_size, digest(installer)) == (setup["installer"]["bytes"], setup["installer"]["sha256"]),
            "The VSIX installer differs from its setup facts")
    require((setup_folder / "guide.md").is_file(), "The VSIX has no installation guide")
    return setup, installer


def folder_names(path):
    return sorted(entry.name for entry in path.iterdir()) if path.is_dir() else None


def file_state(path):
    return digest(path) if path.is_file() else None


def tree_state(folder):
    return {path.relative_to(folder).as_posix(): digest(path) for path in sorted(folder.rglob("*")) if path.is_file()}


def windows_settings(folders):
    import winreg

    def read(name, count, entry):
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, name) as key:
                return sorted(str(entry(key, index)) for index in range(winreg.QueryInfoKey(key)[count]))
        except FileNotFoundError:
            return None
    tasks = subprocess.run(["schtasks", "/query", "/fo", "csv", "/nh"], capture_output=True, text=True, check=True).stdout
    versions = r"Software\Microsoft\Windows\CurrentVersion"
    return {"environment": read("Environment", 1, winreg.EnumValue),
            "startup": read(versions + r"\Run", 1, winreg.EnumValue),
            "programs": read(versions + r"\Uninstall", 0, winreg.EnumKey),
            "tasks": sorted({line.split('","')[0].strip('"') for line in tasks.splitlines() if "airk" in line.lower()}),
            "menu": folder_names(folders["APPDATA"] / "Microsoft/Windows/Start Menu/Programs")}


def account_state(folders):
    """Settings that a portable copy must never change. File content is compared by digest only."""
    home = home_folder(folders)
    state = {"installation": file_state(pointer_folder(folders) / "current.json"),
             "extensions": folder_names(home / ".vscode/extensions"),
             "agents": {name: file_state(home / name)
                        for name in (".claude.json", ".claude/settings.json", ".codex/config.toml")}}
    if WINDOWS:
        return state | windows_settings(folders)
    state |= {name: file_state(home / name) for name in (".profile", ".bashrc", ".bash_profile", ".zshrc", ".zprofile")}
    return state | {name: folder_names(home / name) for name in (
        ".local/bin", ".config/systemd/user", "Library/LaunchAgents", ".local/share/applications")}


def service_processes(image):
    """How many processes of this account run exactly this service file."""
    if WINDOWS:
        query = "Get-CimInstance Win32_Process -Filter \"Name='airksvc.exe'\" | ForEach-Object ExecutablePath"
        running = subprocess.run(["powershell", "-NoProfile", "-NonInteractive", "-Command", query], capture_output=True,
                                 text=True, check=True, timeout=60).stdout.splitlines()
    elif MAC:
        running = subprocess.run(["/bin/ps", "-axo", "comm="], capture_output=True, text=True, check=True).stdout.splitlines()
    else:
        running = []
        for process in Path("/proc").glob("[0-9]*/exe"):
            with contextlib.suppress(OSError):
                running.append(os.readlink(process))
    return [path_key(line.strip()) for line in running].count(path_key(image))


def windows_children(parent):
    """The IDs of all processes that name this ID as their parent. An older process can have had the same ID."""
    from ctypes import wintypes as w

    class Entry(ctypes.Structure):  # PROCESSENTRY32W
        _fields_ = [("size", w.DWORD), ("usage", w.DWORD), ("pid", w.DWORD), ("heap", ctypes.c_size_t),
                    ("module", w.DWORD), ("threads", w.DWORD), ("parent", w.DWORD), ("priority", w.LONG),
                    ("flags", w.DWORD), ("image", w.WCHAR * 260)]
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.CreateToolhelp32Snapshot.argtypes, kernel.CreateToolhelp32Snapshot.restype = [w.DWORD, w.DWORD], w.HANDLE
    kernel.CloseHandle.argtypes = [w.HANDLE]
    for step in (kernel.Process32FirstW, kernel.Process32NextW):
        step.argtypes, step.restype = [w.HANDLE, ctypes.POINTER(Entry)], w.BOOL
    listing = kernel.CreateToolhelp32Snapshot(2, 0)  # TH32CS_SNAPPROCESS
    if listing == w.HANDLE(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        entry, children = Entry(size=ctypes.sizeof(Entry)), []
        more = kernel.Process32FirstW(listing, ctypes.byref(entry))
        while more:
            if entry.parent == parent:
                children.append(entry.pid)
            more = kernel.Process32NextW(listing, ctypes.byref(entry))
        if ctypes.get_last_error() != 18:  # ERROR_NO_MORE_FILES: only then the listing is complete.
            raise ctypes.WinError(ctypes.get_last_error())
        return children
    finally:
        kernel.CloseHandle(listing)


class Uninstaller:
    """The Windows uninstaller that this run's removal command started, until all its work is done.

    Inno runs a copy of itself, `_unins.tmp`. The started process ends when the program files are gone, but the
    copy then still cleans up AIRK's setup files under the setup lock and waits for that. No file says when it is
    finished; only the end of the copy does. While a process is held open, Windows gives its ID to no other. Before
    that an ID proves nothing, so each opened process must show what it is.
    """

    def __init__(self, program, reply):
        self.started = self.copy = None
        try:
            with self.evidence():
                reply = json.loads(reply)
                require(reply["started"] is True and (reply["kind"], reply["delete_indexes"]) == ("uninstall", "purge"),
                        f"the command did not start this removal: {reply}")
                pid = reply["process_id"]
                # ctypes would cut a larger number down to the ID of another process.
                require(type(pid) is int and 0 < pid < 1 << 32, f"the command named no process ID: {reply}")
                self.windows = processes._backend()
                self.started = self.windows.open(pid)
                self.facts = self.started.observation()
                image = Path(self.facts["path"])
                require(path_key(image.parent) == path_key(program) and re.fullmatch(r"unins[0-9]{3}\.exe", image.name)
                        and self.facts["user"] == self.windows.user, f"another program has its process ID: {self.facts}")
        except BaseException:
            self.close()
            raise

    @staticmethod
    @contextlib.contextmanager
    def evidence():
        """Without proof of these processes, the uninstaller may still be at work."""
        try:
            yield
        except (Failed, OSError, RuntimeError, KeyError, TypeError, ValueError) as error:
            raise CustodyLost(f"The uninstaller could not be followed: {type(error).__name__}: {error}") from None

    def ended(self):
        """Whether the copy has ended. The copy is found while the process that started it is still known."""
        with self.evidence():
            if self.copy is None:
                over = self.started.gone()
                self.find_copy()
                require(self.copy or not over, "it ended before its copy was seen")
            return self.copy is not None and self.copy.gone()

    def find_copy(self):
        """Hold the one process that the started process created."""
        with contextlib.ExitStack() as opened:
            created = []
            for pid in windows_children(self.started.pid):
                try:
                    process = self.windows.open(pid)
                    opened.callback(lambda process=process: process is self.copy or process.close())
                    facts = process.observation()
                except OSError as error:
                    raise Failed(f"process {pid} names it as its parent, but cannot be read, so it can be"
                                 f" a child of an older process with the same ID: {error}") from None
                # Such an older process ended before this one started, so its children are older too.
                if int(facts["start"]) >= int(self.facts["start"]):
                    created.append((process, facts))
            if not created:
                return
            require(len(created) == 1, f"it started more than one process: {[facts for _, facts in created]}")
            (process, facts), = created
            # The ID may have passed to another process before it was opened. Now it cannot.
            require(process.pid in windows_children(self.started.pid), f"its child ended before it was held: {facts}")
            require(Path(facts["path"]).name == "_unins.tmp" and facts["user"] == self.windows.user,
                    f"it started another program: {facts}")
            self.copy = process

    def close(self):
        with contextlib.ExitStack() as opened:  # The second is closed also when the first fails.
            for process in (self.started, self.copy):
                if process is not None:
                    opened.callback(process.close)


def client(command, *arguments, accepted=(0,), timeout=180, option=("--json",)):
    """Run a public command that prints JSON. Returns its data, or the whole document when it refused."""
    ran = subprocess.run([*map(str, command), *map(str, arguments), *option], stdin=subprocess.DEVNULL,
                         capture_output=True, encoding="utf-8", timeout=timeout)
    text = " ".join(map(str, arguments))
    try:
        document = json.loads(ran.stdout)
    except ValueError:
        raise Failed(f"{text}: exit {ran.returncode} without a JSON document: {ran.stderr[-2000:]}") from None
    require(ran.returncode in accepted, f"{text}: exit {ran.returncode}: {document}")
    return document["data"] if ran.returncode == 0 and option == ("--json",) else document


def member(document, name):
    """The first value of this name, at any depth. The two command lines nest their documents differently."""
    if isinstance(document, dict) and document.get(name) is not None:
        return document[name]
    for value in document.values() if isinstance(document, dict) else document if isinstance(document, list) else ():
        found = member(value, name)
        if found is not None:
            return found
    return None


SOURCE_PHRASE, SOURCE_LINE = "heliotrope reconciliation 7319", 5
SOURCE_FILES = {"notes/ledger.md": f"# Ledger\n\nEntries for the closed quarter.\n\nThe {SOURCE_PHRASE} was approved on 3 May.\n",
                "readme.txt": "A small approved source for the install checks.\n"}


class Cli:
    """The commands that the source checks need, as this release and 1.9.201 spell them."""

    def __init__(self, command, earlier=False):
        self.command, self.earlier = command, earlier

    def __call__(self, *arguments, **options):
        return client(self.command, *arguments, option=("--output", "json") if self.earlier else ("--json",), **options)

    def running(self):
        return self("service", "status")["service"]["state"] == "running"

    def add(self, folder, name):
        """Approve one folder without watching it. Returns its index ID."""
        if self.earlier:
            applied = self("library", "setup", "--name", name, "--root", folder, "--watch", "off", "--apply")
        else:
            words = ("folder", "add", folder, "--name", name, "--watch", "off")
            applied = self(*words, "--apply", self(*words, "--preview")["request_id"])
        index = member(applied.get("outcome") or applied, "index_id")
        require(index, f"The folder was not added: {applied}")
        return index

    def login(self):
        return self(*(("service", "login", "status") if self.earlier else ("service", "settings")))

    def login_off(self):
        self(*(("service", "login", "uninstall") if self.earlier else ("service", "settings", "--login", "off")))

    def observe(self, index):
        """What an upgrade must keep: the index, its content and both settings."""
        if self.earlier:
            status = self("index", "status", "--index", index)
            watch = self("index", "watch", "status", "--index", index)
        else:
            status = self("index", "status", "--in", index)
            watch = member(status, "watch")
        return {"index": index, "generation": member(status, "generation"), "publication": member(status, "publication"),
                "watch": member(watch, "enabled"),
                "login": member(self.login(), "registered"), "citation": self.cite(index)}

    def cite(self, index):
        """File and content digest of the known passage's citation, or None while there is none."""
        if self.earlier:
            options, lines = ("--index", index, "--mode", "lexical", "--limit", "8"), ("start_line", "end_line")
        else:
            options, lines = ("--in", index), ("start", "end")
        citation = member(self("search", SOURCE_PHRASE, *options, accepted=range(256)), "citation")
        if not citation:
            return None
        start, end = (member(citation, name) for name in lines)
        require(isinstance(start, int) and start <= SOURCE_LINE <= (end or start),
                f"The citation does not hold the known line: {citation}")
        return (citation.get("path") or citation["at"]["path"]).replace("\\", "/"), citation["content_hash"][-64:]


class Machine:
    """The packages under test and this account's one installation."""

    def __init__(self, packages, version, work, setup, editor, standalone_route, custody, earlier=None, same_format=None, browser_profile=None):
        self.packages, self.version, self.work, self.setup = packages, version, work, setup
        self.editor, self.standalone, self.custody, self.earlier = editor, standalone_route, custody, earlier
        self.same_format, self.browser_profile = same_format, browser_profile
        self.portables = 0

    def begin(self, route, action, environment=None):
        """Start an approved setup, directly after the check that the account is still this run's."""
        self.custody.begin()
        return route.start(action, environment)

    def attempt(self, route, action, environment=None, *, replacement=None):
        """Run an approved setup. A completed one becomes, or stays, the installation of this run."""
        review = route.review()
        locations = review["locations"]
        if replacement is not None:
            require(review["action"] in ("replace", "resume") and same_locations(locations, replacement),
                    "Setup no longer offers the reviewed replacement roots")
        process, path = self.begin(route, action, environment)
        code, result = finished(process), read_result(path)
        if code == 0 and result and result["state"] == "complete":
            require(result["package_version"] == self.version, f"Another release answered: {result}")
            self.custody.adopt(locations, result, action=action, replacing=replacement is not None)
        return code, result

    def approve(self, route, action, environment=None, *, replacement=None):
        code, result = self.attempt(route, action, environment, replacement=replacement)
        require(code == 0 and result and result["state"] == "complete",
                f"{route.name}: approved {action} failed ({code}): {result or route.output()}")
        return result

    def install(self):
        """Bring the account to one healthy installation of this version."""
        self.approve(self.standalone, self.standalone.review()["action"])
        return self.healthy()

    def install_earlier(self):
        """Run the authenticated 1.9.201 installer as it was published. It knows no review or result."""
        require(self.earlier, "This case needs --earlier and --earlier-sha256")
        self.custody.begin()
        require(self.custody.owned is None, "An earlier release is installed only on an empty account")
        code = finished(self.earlier.spawn(["--silent"]))
        require(code == 0, f"The {EARLIER_VERSION} setup failed ({code}): {self.earlier.output()}")
        seen = self.custody.installation()
        held(seen is not None and seen["version"] == EARLIER_VERSION, f"{EARLIER_VERSION} is not what was installed: {seen}")
        return self.custody.adopt(seen["locations"])

    def install_same_format(self):
        """Install the explicitly authenticated state-3 predecessor using its reviewed route."""
        require(self.same_format, "This case needs --same-format-earlier and --same-format-earlier-sha256")
        self.custody.begin()
        require(self.custody.owned is None, "A predecessor requires an empty account")
        offer = self.same_format.review()
        require(offer["action"] == "install" and offer["installed"] is None, "Same-format seed is not a fresh install")
        process, path = self.begin(self.same_format, "install")
        code, result = finished(process), read_result(path)
        require(code == 0 and result and result["state"] == "complete",
                f"The same-format seed did not finish ({code}): {result}")
        require(result["package_version"] == SAME_FORMAT_VERSION, "Same-format seed returned another version")
        installed = self.custody.adopt(offer["locations"], result, action="install")
        require(installed["storage_contract"] == "airk-state/3", "The same-format seed is not state-3")
        return installed

    def cli(self):
        """The installed command, verified and still this run's."""
        seen = self.custody.check()
        require(seen is not None, "AIRK is not installed")
        return Cli([seen["cli"]], seen["version"] == EARLIER_VERSION)

    def healthy(self):
        """One verified pair of this release and one running service."""
        offer = self.standalone.review()
        require(offer["action"] == "reuse" and offer["installed"]["version"] == self.version,
                f"Expected one healthy {self.version} installation: {offer}")
        require(self.cli().running(), "The service is not running")
        seen, pair = self.custody.check(), self.setup["pair"]
        require([digest(seen["service"]), digest(seen["cli"])] == [pair[key]["sha256"] for key in ("airk", "airkctl")],
                "The installed pair differs from the pair the VSIX names")
        require(service_processes(seen["service"]) == 1, "There is not exactly one AIRK service")
        return offer["installed"]

    def frozen(self):
        """Everything of the installation that a refused or failed setup must leave as it is."""
        seen, base = self.custody.check(), self.custody.base
        return {"pointer": digest(base / "current.json"), "active": file_state(base / "active-setup.json"),
                "program": tree_state(Path(seen["locations"]["program"])), "account": account_state(self.custody.folders)}

    def source(self, name):
        """A small approved folder with one known passage."""
        folder = self.work / name
        for path, text in SOURCE_FILES.items():
            (folder / path).parent.mkdir(parents=True, exist_ok=True)
            (folder / path).write_text(text, encoding="utf-8", newline="")
        return folder

    def indexed(self, name, *, login_on=False):
        """Publish an unwatched folder with the requested sign-in startup choice."""
        cli, folder = self.cli(), self.source(name)
        index = cli.add(folder, name)
        login = cli.login()
        if login_on:
            require(member(login, "supported") is True and member(login, "registered") is False,
                    f"Expected sign-in startup available but off on the fresh seed: {login}")
            cli("service", "settings", "--login", "on")
        elif member(login, "supported") and member(login, "registered"):
            cli.login_off()
        wait_until(lambda: cli.cite(index), "The known passage was not indexed")
        kept = cli.observe(index)
        login_matches = kept["login"] is True if login_on else not kept["login"]
        require(kept["generation"] and kept["watch"] is False and login_matches
                and kept["citation"] == ("notes/ledger.md", digest(folder / "notes/ledger.md")),
                f"The approved source was not indexed as expected: {kept}")
        return kept

    def purge(self):
        """Remove this run's installation and its data through its own public removal."""
        seen = self.custody.check()
        require(self.custody.operation is None, "A setup of this run is unfinished")
        if seen is None:
            return
        removal = subprocess.run([str(seen["cli"]), "service", "uninstall", "--yes", "--purge-indexes"],
                                 stdin=subprocess.DEVNULL, stdout=subprocess.PIPE if WINDOWS else subprocess.DEVNULL,
                                 check=True, timeout=SETUP_SECONDS)
        # On Windows the client must exit before Setup can remove it, and the uninstaller works on after the removal.
        with (contextlib.closing(Uninstaller(seen["locations"]["program"], removal.stdout)) if WINDOWS
              else contextlib.nullcontext()) as uninstaller:
            wait_until(lambda: (uninstaller is None or uninstaller.ended())
                       and not os.path.lexists(self.custody.base / "current.json") and not seen["cli"].exists()
                       and self.custody.settled(), "The uninstall did not finish")
        self.custody.owned = None
        offer = self.standalone.review()
        require(offer["action"] == "install" and offer["installed"] is None, f"The uninstall left an installation: {offer}")

    def portable(self):
        """A new extracted copy of the ZIP and its launcher."""
        self.portables += 1
        folder = self.work / f"portable-{self.portables}"
        make_work_directory(folder)
        extract_zip(self.packages["portable"], folder)
        inside = list(folder.iterdir())
        root = inside[0] if len(inside) == 1 and inside[0].is_dir() else folder
        return root, Portable(root)


def wait_until(reached, message, seconds=None):
    deadline = time.monotonic() + (seconds or SETUP_SECONDS)
    while not reached():
        require(time.monotonic() < deadline, message)
        time.sleep(POLL_SECONDS)


CASES, NEEDS_EARLIER, NEEDS_SAME_FORMAT, NEEDS_BROWSER = {}, set(), set(), set()


def case(function):
    """A named case. It starts without an installation and may leave one of this run."""
    CASES[function.__name__.replace("_", "-")] = function
    return function


def with_earlier(function):
    NEEDS_EARLIER.add(function.__name__.replace("_", "-"))
    return case(function)


@case
def decline(machine):
    """Reviewing and declining setup in VS Code installs nothing."""
    before = account_state(machine.custody.folders)
    offer = machine.editor.review()
    require(offer["action"] == "install" and offer["installed"] is None, f"A clean account must offer install: {offer}")
    require(account_state(machine.custody.folders) == before, "A review changed this account")


@case
def vsix_first(machine):
    """The VSIX installs AIRK. The standalone installer then reuses that installation."""
    result = machine.approve(machine.editor, machine.editor.review()["action"])
    installed, before = machine.healthy(), machine.frozen()
    require(result["installed"] == installed, "Setup reported another installation than the one it left")
    code, again = machine.attempt(machine.standalone, "install")
    require(code == 0 and again["state"] == "reviewed" and again["action"] == "reuse", f"Expected reuse: {again}")
    require(again["installed"] == installed and machine.frozen() == before, "Reuse changed the installation")


@case
def standalone_first(machine):
    """The standalone installer installs AIRK. The VSIX then reuses that installation."""
    installed, before = machine.install(), machine.frozen()
    offer = machine.editor.review()
    require(offer["action"] == "reuse" and offer["installed"] == installed, f"Expected reuse: {offer}")
    require(machine.frozen() == before, "Reuse changed this account")


@case
def concurrent(machine):
    """Both routes start at once. One installs; the other reuses it or stops without a change."""
    locations = machine.editor.review()["locations"]
    machine.custody.begin()
    started = [route.start("install") for route in (machine.editor, machine.standalone)]
    ended = [(finished(process), read_result(result)) for process, result in started]
    require(one_winner(ended), f"Two setups interfered: {ended}")
    completed = next(result for _, result in ended if result["state"] == "complete")
    machine.custody.adopt(locations, completed, action="install")
    machine.healthy()


def one_winner(ended):
    """One setup completed. The other reused it, found it still working, or was not admitted."""
    def settled(code, result):
        if result is None:
            return False
        if code == 0:
            return result["state"] == "reviewed" and result["action"] == "reuse"
        return result["state"] == "reviewed" or result.get("code") == "installation_in_progress"
    completed = [code == 0 and result is not None and result["state"] == "complete" for code, result in ended]
    return completed.count(True) == 1 and settled(*ended[completed.index(False)])


@case
def shortcut_collision(machine):
    """Another program named rk keeps its name and content. AIRK selects a different shortcut."""
    folder = machine.work / "other tools"
    folder.mkdir()
    foreign = folder / ("rk.cmd" if WINDOWS else "rk")
    foreign.write_text("@exit /b 7\r\n" if WINDOWS else "#!/bin/sh\nexit 7\n", encoding="ascii", newline="")
    foreign.chmod(0o755)
    before = digest(foreign)
    environment = {**os.environ, "PATH": str(folder) + os.pathsep + os.environ["PATH"]}
    machine.approve(machine.standalone, "install", environment)
    selected = machine.healthy()["shortcut"]
    require(selected and selected["name"] != "rk", f"AIRK took an occupied name: {selected}")
    machine.approve(machine.editor, "repair", environment)
    require(machine.healthy()["shortcut"] == selected, "A repair changed the shortcut")
    machine.purge()
    require(digest(foreign) == before and not Path(selected["path"]).exists(), "Removal touched the wrong shortcut")


def damage(machine):
    """Remove one installed file that no process holds open. Returns its path and content digest."""
    program = Path(machine.custody.check()["locations"]["program"])
    found = sorted(path for path in program.rglob("*") if path.is_file() and "NOTICE" in path.name.upper())
    require(found and found[0].resolve().is_relative_to(program.resolve()), "The installation has no notices file to damage")
    content = digest(found[0])
    found[0].unlink()
    return found[0], content


@case
def repair_damage(machine):
    """A missing file is named and restored. A stale approval changes nothing."""
    installed, locations = machine.install(), machine.standalone.review()["locations"]
    missing, content = damage(machine)
    offer = machine.editor.review()
    require(offer["action"] == "repair" and missing.name in (offer["damage"] or ""), f"Damage was not named: {offer}")
    code, result = machine.attempt(machine.editor, "upgrade")
    require(code != 0 and result["state"] == "reviewed" and not missing.exists(), f"A stale approval was used: {result}")
    machine.approve(machine.editor, "repair")
    require(digest(missing) == content, "Repair restored other content")
    require(machine.healthy() == installed and machine.standalone.review()["locations"] == locations,
            "Repair moved the installation")


@case
def service_repair_command(machine):
    """`airk service repair` names the damage and lets the authenticated released installer repair it."""
    machine.install()
    installer = machine.packages["installer"]
    healthy = machine.cli()("service", "repair")
    require(healthy["damage"] == [] and healthy["installer"] == installer.name,
            f"A healthy installation was reported as damaged: {healthy}")
    missing, content = damage(machine)
    damaged = machine.cli()("service", "repair")
    require(len(damaged["damage"]) == 1 and missing.name in damaged["damage"][0], f"Damage was not named: {damaged}")
    words = ("service", "repair", "--installer", installer, "--yes")
    refused = machine.cli()(*words, "--sha256", "0" * 64, accepted=range(1, 256))
    require(refused["ok"] is False and not missing.exists(), f"A file with another digest was accepted: {refused}")
    if not WINDOWS and not MAC:
        refused = machine.cli()(*words, accepted=range(1, 256))
        require("installer_digest_required" in json.dumps(refused) and not missing.exists(),
                f"An unauthenticated installer was accepted: {refused}")
    machine.cli()(*words, "--sha256", digest(installer), timeout=SETUP_SECONDS)

    # On Windows the command ends before the installer replaces it.
    def repaired():
        code, offer = machine.standalone.run()
        return code == 0 and offer["action"] == "reuse"
    wait_until(repaired, "The repair did not finish")
    require(digest(missing) == content, "Repair restored other content")
    machine.healthy()


def stop_tree(process):
    if WINDOWS:
        subprocess.run(["taskkill", "/t", "/f", "/pid", str(process.pid)], stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL, check=False)
    else:
        with contextlib.suppress(ProcessLookupError):
            os.killpg(process.pid, signal.SIGKILL)
    process.wait(timeout=60)


def bind_unfinished(machine, locations, begun, action):
    """Bind the original admitted operation to the review that allowed its launch."""
    custody = machine.custody
    pending = custody.unfinished()
    if pending is None:
        return
    operation_id = pending["operation_id"]
    held(pending["created_unix_ms"] >= begun - 1000 and custody.operation in (None, operation_id),
         "Another setup owns this account now")
    actual = pending["locations"]
    if action == "install" and custody.owned is None and custody.operation is None:
        held(pending.get("kind") == "install", "Another setup owns this account now")
        matches_review = fresh_install_locations_match(locations, actual, fresh_operation_install_id(operation_id))
    else:
        matches_review = same_locations(locations, actual)
    held(matches_review, "Another setup owns this account now")
    custody.operation = operation_id


def stop_when(machine, route, action, reached):
    """Start an approved setup and kill it as soon as `reached`. Bind its operation when it owns the account."""
    locations = route.review()["locations"]
    begun = time.time_ns() // 1_000_000
    process, _ = machine.begin(route, action)
    deadline = time.monotonic() + SETUP_SECONDS
    while not reached():
        require(process.poll() is None, f"Setup ended before it could be stopped: {route.output()}")
        held(time.monotonic() < deadline, "Setup did not begin and may still be running")
        time.sleep(0.01)
    stop_tree(process)
    bind_unfinished(machine, locations, begun, action)


def interrupt(machine, route, action):
    """Kill an approved setup when its operation owns the account."""
    stop_when(machine, route, action, lambda: not machine.custody.settled())
    require(machine.custody.operation, "Setup finished before it could be interrupted")


def recovery_folders(custody):
    """The private folders in which installers keep their original requests."""
    if WINDOWS:
        return set(custody.folders["LOCALAPPDATA"].glob("airk-setup-recovery-*"))
    return set(custody.folders["HOME"].glob(".airk-setup-recovery.*"))


def recovery_command(machine, route):
    """How to finish this run's own setup on Linux and macOS.

    It is built from the private request of that exact operation and from a program whose digest is
    known. The command that setup prints is for people. It is never run from here.
    """
    pending = machine.custody.unfinished()
    require(pending is not None, "Setup refused to go on, but no setup is unfinished")
    held(pending["operation_id"] == machine.custody.operation, "Another setup owns this account now")

    def same(request):
        return request.is_file() and not request.is_symlink() and read_document(request) == pending
    stage = Path(pending["locations"]["program"]) / (".airk-replacement-" + pending["operation_id"])
    if same(stage / "operation-request.json"):
        service = machine.setup["pair"]["airk"]
        images = [path for path in stage.rglob(service["name"])
                  if path.is_file() and not path.is_symlink() and digest(path) == service["sha256"]]
        require(len(images) == 1, "The staged replacement has no verified service")
        return [str(images[0]), "__airk_role", "setup", "--operation", str(stage / "operation-request.json")]
    requests = [request for folder in recovery_folders(machine.custody) if not folder.is_symlink()
                for request in folder.glob("operation-*/operation-request.json") if same(request)]
    require(len(requests) == 1, "The private request of this setup was not kept")
    return [*route.command, *route.invocation["unattended"], "--resume", str(requests[0])]


def inno_recovery_request(custody, pending):
    """Find the exact admitted request in plain Windows recovery folders."""
    def plain(path, kind):
        try:
            info = path.lstat()
        except OSError:
            return False
        return kind(info.st_mode) and not getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT

    requests = []
    for folder in recovery_folders(custody):
        if not plain(folder, stat.S_ISDIR):
            continue
        for operation in folder.glob("airk-setup-*"):
            request = operation / "operation-request.json"
            if not plain(operation, stat.S_ISDIR) or not plain(request, stat.S_ISREG):
                continue
            # A stale or unreadable unrelated request cannot prove custody.
            with contextlib.suppress(OSError, CustodyLost):
                if read_document(request) == pending:
                    requests.append(request)
    require(len(requests) == 1, "The exact original Inno recovery request was not kept uniquely")
    return requests[0]


def recover(machine, route, *, replacement=None):
    """Resume the exact operation on Windows; preserve the Unix wrapper recovery path."""
    locations = None
    if machine.custody.operation:
        pending = machine.custody.unfinished()
        held(pending and pending["operation_id"] == machine.custody.operation, "The original setup no longer owns recovery")
        locations = pending["locations"]
        require(replacement is None or same_locations(replacement, locations), "Recovery names other roots")
    if WINDOWS and locations is not None:
        request = inno_recovery_request(machine.custody, pending)
        log = route.work / f"{route.name}-{route.runs + 1}.inno.log"
        machine.custody.check()
        process = route.spawn(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-",
                               f"/AIRKOPERATION={request}", f"/LOG={log}"])
        code = finished(process)
        require(code == 0, f"The original Inno setup could not be finished ({code}); see {log}: {route.output()}")
        offer = route.review()
        require(offer["action"] == "reuse" and same_locations(offer["locations"], locations),
                "Recovery did not finish the original Inno setup")
        machine.custody.adopt(locations, replacing=replacement is not None)
        return
    for _ in range(4):
        code, offer = route.run()
        if code == 0 and offer["action"] == "reuse":
            if locations is not None:
                require(same_locations(offer["locations"], locations), "Recovery did not finish the original setup")
                machine.custody.adopt(locations, replacing=replacement is not None)
            return
        if code == 0 and locations is None and machine.attempt(route, offer["action"], replacement=replacement)[0] == 0:
            continue
        require(not WINDOWS, f"Setup gave no way to continue: {offer or route.output()}")
        said, command = json.dumps(offer) + route.output(), recovery_command(machine, route)
        machine.custody.check()
        require(Path(command[-1]).parent.name in said, f"Setup did not tell the user how to continue: {said}")
        ran = subprocess.run(command, stdin=subprocess.DEVNULL, timeout=SETUP_SECONDS)
        require(ran.returncode == 0, "The original setup could not be finished")
    raise Failed("Setup did not recover")


@case
def interrupted_install(machine):
    """A killed first installation is finished by running the same package again."""
    interrupt(machine, machine.editor, "install")
    recover(machine, machine.editor)
    machine.healthy()


@case
def interrupted_repair(machine):
    """A killed repair is finished by running the same package again."""
    machine.install()
    interrupt(machine, machine.standalone, "repair")
    recover(machine, machine.standalone)
    machine.healthy()


def same_locations(a, b):
    return {name: path_key(path) for name, path in a.items()} == {name: path_key(path) for name, path in b.items()}


def replacement_baseline(machine, name):
    """A live 1.9.201 source and its published data before native replacement."""
    machine.install_earlier()
    approved = machine.indexed(name)
    seen = machine.custody.check()
    offer = machine.standalone.review()
    require(offer["action"] == "replace" and offer["installed"]["version"] == EARLIER_VERSION
            and path_key(offer["installed"]["cli"]) == path_key(seen["cli"]),
            f"Expected replacement of the verified 1.9.201 installation: {offer}")
    old, new = seen["locations"], offer["locations"]
    require(path_key(new["program"]) == path_key(old["program"]), "Replacement changed the program location")
    proposed = [Path(new[role]) for role in STORAGE_ROLES]
    require(all(path.is_absolute() and not os.path.lexists(path) for path in proposed),
            "Replacement did not review absent absolute roots")
    paths = [path.resolve() for path in proposed]
    protected = [Path(old[role]).resolve() for role in STORAGE_ROLES] + [machine.work.resolve()]
    require(all(not os.path.lexists(path) and not any(path.is_relative_to(other) or other.is_relative_to(path)
                 for other in protected + [p for p in paths if p != path]) for path in paths)
            and len(set(paths)) == len(STORAGE_ROLES), "Replacement did not review fresh, isolated roots")
    before_data = tree_state(Path(old["data"]))
    require(before_data, "The predecessor has no on-disk index to protect")
    return approved, seen, offer, before_data


def require_replaced(machine, seen, offer, before_data):
    """New state-3 storage with no approvals. The old published index remains untouched."""
    machine.healthy()
    installed = machine.custody.check()
    require(installed["install_id"] == seen["install_id"] and installed["storage_contract"] == "airk-state/3"
            and same_locations(installed["locations"], offer["locations"]), "Replacement identity or roots changed")
    require(all(Path(seen["locations"][role]).is_dir() for role in STORAGE_ROLES)
            and tree_state(Path(seen["locations"]["data"])) == before_data, "Replacement changed the predecessor's kept index")
    require(machine.cli()("folder", "list")["folders"] == [] and machine.cli()("group", "list")["groups"] == [],
            "Replacement automatically opened or approved predecessor sources")


@with_earlier
def replace_earlier(machine):
    _, seen, offer, before_data = replacement_baseline(machine, "replacement source")
    machine.approve(machine.standalone, "replace", replacement=offer["locations"])
    require_replaced(machine, seen, offer, before_data)


@case
def upgrade_keeps_everything(machine):
    """Same-format upgrade retains the source, publication, citation and choices."""
    machine.install_same_format()
    before = machine.indexed("approved source", login_on=True)
    seen, offer = machine.custody.check(), machine.standalone.review()
    require(offer["action"] == "upgrade" and offer["installed"]["version"] == SAME_FORMAT_VERSION
            and same_locations(offer["locations"], seen["locations"]), "The state-3 upgrade does not keep its reviewed roots")
    machine.approve(machine.standalone, "upgrade")
    require(machine.healthy()["shortcut"] == offer["installed"]["shortcut"], "The upgrade changed the shortcut")
    after = machine.cli().observe(before["index"])
    require(before["publication"] and after == before, f"The upgrade changed what it must keep: {before} became {after}")


NEEDS_SAME_FORMAT.add("upgrade-keeps-everything")


@with_earlier
def interrupted_upgrade(machine):
    """Interrupt after custody transfers, then resume the same replacement."""
    _, seen, offer, before_data = replacement_baseline(machine, "interrupted source")
    interrupt(machine, machine.standalone, "replace")
    recover(machine, machine.standalone, replacement=offer["locations"])
    require_replaced(machine, seen, offer, before_data)


@contextlib.contextmanager
def hung_session(cli):
    """An editor session of the installed release that hangs. It cannot react to setup, so its program stays in use."""
    options = {"creationflags": 0x4} if WINDOWS else {}  # CREATE_SUSPENDED
    process = subprocess.Popen([str(cli), "session"], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                               stderr=subprocess.DEVNULL, **options)
    try:
        if not WINDOWS:
            process.send_signal(signal.SIGSTOP)
        yield process
    finally:
        process.kill()
        process.stdin.close()
        process.wait(timeout=60)


def program_files(program):
    """The installed files, without the staged replacement of an unfinished setup."""
    return {path: value for path, value in tree_state(program).items() if not path.startswith(".airk-replacement-")}


@with_earlier
def rollback_after_takeover(machine):
    """An upgrade that fails after it took over places nothing. The documented recovery keeps the same things.

    The fault is a hung editor session: setup stops the 1.9.201 service, waits for its programs to end and gives up.
    """
    _, seen, offer, before_data = replacement_baseline(machine, "takeover source")
    program = Path(offer["installed"]["program"])
    files, begun = program_files(program), time.time_ns() // 1_000_000
    with hung_session(machine.custody.check()["cli"]) as session:
        process, path = machine.begin(machine.standalone, "replace")
        code, result = finished(process), read_result(path)
        bind_unfinished(machine, offer["locations"], begun, "replace")
        require(session.poll() is None, "The session ended, so nothing kept the installed programs in use")
    require(code != 0 and result and result["state"] == "failed" and result["code"] == "installation_files_in_use",
            f"Setup did not stop at the programs in use ({code}): {result or machine.standalone.output()}")
    require(machine.custody.operation, "Setup failed before its operation owned the installation")
    require(program_files(program) == files, f"The failed upgrade changed the files of {EARLIER_VERSION}")
    require(tree_state(Path(seen["locations"]["data"])) == before_data,
            "The failed replacement changed the old index")
    recover(machine, machine.standalone, replacement=offer["locations"])
    require_replaced(machine, seen, offer, before_data)


def require_usage_only(before, after):
    """The predecessor's cited search writes its usage ledger and no other file of its data."""
    other = sorted(path for path in before.keys() | after.keys()
                   if before.get(path) != after.get(path) and path.rsplit("/", 1)[-1] != "usage.sqlite3")
    require(not other, f"The predecessor's read changed more than its usage ledger: {other}")


def same_replacement_offer(reviewed, current, folders):
    """Every Windows review runs in two new folders and names them in the last line of its summary.
    Their two IDs must both be new. Everything else of the offer must be unchanged."""
    if current == reviewed:
        return True
    if not WINDOWS or not all(isinstance(offer.get("summary"), str) for offer in (reviewed, current)):
        return False
    details = re.compile(
        re.escape(f"\r\nSummary only. Full details: {folders['LOCALAPPDATA']}\\airk-setup-recovery-")
        + r"([0-9a-f]{32})\\airk-setup-([0-9a-f]{32})\\plan\.json\r\n\Z")
    before, after = (details.search(offer["summary"]) for offer in (reviewed, current))
    return (before is not None and after is not None
            and before[1] != after[1] and before[2] != after[2]
            and reviewed["summary"][:before.start()] == current["summary"][:after.start()]
            and {**current, "summary": reviewed["summary"]} == reviewed)


@with_earlier
def failed_replacement(machine):
    """A replacement that stops before it takes over leaves 1.9.201 working. The upgrade can be made later."""
    before, seen, offer, before_data = replacement_baseline(machine, "rollback source")
    frozen, known = machine.frozen(), recovery_folders(machine.custody)
    program = Path(offer["installed"]["program"])
    old_data = Path(seen["locations"]["data"])
    census_path = machine.work / "failed-replacement-data.jsonl"

    def census(phase, current, baseline=before_data):
        changed = {path: {"before": baseline.get(path), "observed": current.get(path)}
                   for path in sorted(baseline.keys() | current.keys())
                   if baseline.get(path) != current.get(path)}
        with census_path.open("a", encoding="utf-8", newline="\n") as receipt:
            print(json.dumps({"phase": phase, "root": str(old_data), "sha256_changes": changed}),
                  file=receipt)

    census("baseline", before_data)

    def prepared():
        # Linux and macOS stage the new files first. Windows writes its request first.
        if not WINDOWS:
            return any(program.glob(".airk-replacement-*"))
        return any(any(folder.glob("airk-setup-*/operation.json")) for folder in recovery_folders(machine.custody) - known)
    stop_when(machine, machine.standalone, "replace", prepared)
    interrupted_data = tree_state(old_data)
    census("after-interruption", interrupted_data)
    require(machine.custody.operation is None, "The replacement already owned the installation. Run this case again.")
    require(interrupted_data == before_data, "The interrupted replacement changed the predecessor's kept index")
    after = machine.frozen()
    after["program"] = program_files(program)
    require(after == frozen, "A failed replacement changed the installed release")
    cli = machine.cli()
    require(cli.earlier and cli.running() and cli.observe(before["index"]) == before,
            f"{EARLIER_VERSION} does not work after a failed replacement")
    # The predecessor records usage when its cited search succeeds.
    retry_data = tree_state(old_data)
    census("after-predecessor-read", retry_data)
    require_usage_only(before_data, retry_data)
    require(same_replacement_offer(offer, machine.standalone.review(), machine.custody.folders),
            "The original replacement is no longer offered")
    census("after-second-preview", tree_state(old_data), retry_data)
    machine.approve(machine.standalone, "replace", replacement=offer["locations"])
    census("after-approved-replacement", tree_state(old_data), retry_data)
    require_replaced(machine, seen, offer, retry_data)


@with_earlier
def earlier_over_newer(machine):
    """The unchanged 1.9.201 installer refuses to replace this release and changes nothing.

    It cannot give a typed answer. A native test with two versions covers that answer.
    """
    installed = machine.install()
    kept = machine.indexed("newer source")
    before = machine.frozen()
    code = finished(machine.earlier.spawn(["--silent"]))
    require(code != 0, f"{EARLIER_VERSION} did not refuse to replace {machine.version}: {machine.earlier.output()}")
    require(machine.frozen() == before and machine.healthy() == installed
            and machine.cli().observe(kept["index"]) == kept, "The refused earlier release changed the installation")


class Portable:
    """The extracted package's public launcher, with no managed CLI fallback."""

    def __init__(self, root):
        self.root = root
        self.shortcut = root / ("rk.cmd" if WINDOWS else "rk")

    def __call__(self, *args, **options):
        return client([self.shortcut], *args, **options)

    def version(self):
        return subprocess.run([str(self.shortcut), "--version"], check=True, capture_output=True,
                              encoding="utf-8", timeout=60).stdout.strip()

    def start(self):
        result = self("open", "admin")
        require(result.get("opened") is True, f"The portable Management page did not open: {result}")

    def stop(self):
        self("service", "stop")
        require(self("doctor")["service"]["state"] == "not_running", "The portable service stayed running")

    def browser(self, mode, fixture, profile):
        url = self("open", "admin", "--url")["url"]
        args = [str(ROOT / "scripts/ui-review/portable-evidence.mjs"), str(profile), url, mode, str(fixture)]
        run = subprocess.run(["node", *args], stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8",
                             timeout=SETUP_SECONDS)
        require(run.returncode == 0, f"Portable browser {mode} failed: {run.stderr[-4000:]}")
        return json.loads(run.stdout)


def portable_path(path):
    """Compare resolved paths even when Windows Doctor reports a verbatim name."""
    return Path(path_key(Path(path).resolve()))


@case
def portable_direct_start(machine):
    """The extracted ZIP starts its own pair and changes nothing outside its folder."""
    before = account_state(machine.custody.folders)
    root, rk = machine.portable()
    require(rk.version() == f"airk {machine.version}", "The launcher ran another version")
    try:
        rk.start()
        report = rk("doctor")
        require(report["service"]["state"] == "running", f"The portable service is not running: {report['service']}")
        require(portable_path(report["location"]["program"]) == portable_path(root), "The launcher ran another copy")
        require(account_state(machine.custody.folders) == before, "Portable AIRK changed this account")
    finally:
        if rk("doctor")["service"]["state"] == "running":
            rk.stop()
    require(account_state(machine.custody.folders) == before, "Portable stop changed this account")


def require_private(root, rk):
    report, private = rk("doctor"), portable_path(root / ".airk-portable")
    storage = report["storage"]
    require(storage["state"] == "available" and portable_path(report["location"]["program"]) == portable_path(root),
            "Portable diagnostics did not identify this copy and its storage")
    for role in STORAGE_ROLES:
        matches = [portable_path(row["path"]) for row in storage["inventory"]["locations"] if row["kind"] == role]
        require(len(matches) == 1 and matches[0].is_relative_to(private), f"Portable {role} is outside its folder")
    require(WINDOWS or private.stat().st_mode & 0o077 == 0, "Portable storage is readable by others")


@case
def portable_private_storage(machine):
    """A reviewed source remains private and the browser cites it after a restart."""
    root, rk = machine.portable()
    source = machine.source("portable source")
    try:
        rk.start()
        require_private(root, rk)
        before = rk.browser("seed", source, machine.browser_profile)
        rk.stop()
        rk.start()
        after = rk.browser("read", source, machine.browser_profile)
        require(before == after, "A restart lost or changed the portable citation")
    finally:
        if rk("doctor")["service"]["state"] == "running":
            rk.stop()


@case
def portable_two_copies(machine):
    """Two extracted copies have separate catalogs; stopping one leaves the first reading."""
    (first_root, first), (second_root, second) = machine.portable(), machine.portable()
    source = machine.source("first copy source")
    try:
        first.start()
        before = first.browser("seed", source, machine.browser_profile)
        try:
            second.start()
            require_private(first_root, first)
            require_private(second_root, second)
            require(first("open", "admin", "--url")["url"] != second("open", "admin", "--url")["url"],
                    "Both portable copies selected the same endpoint")
            require(second.browser("empty", source, machine.browser_profile) == {"empty": True},
                    "The second copy did not show an empty catalog")
        finally:
            if second("doctor")["service"]["state"] == "running":
                second.stop()
        first.start()
        require(first.browser("read", source, machine.browser_profile) == before,
                "Stopping the second copy changed the first")
    finally:
        if first("doctor")["service"]["state"] == "running":
            first.stop()


NEEDS_BROWSER.update(("portable-private-storage", "portable-two-copies"))


@case
def portable_beside_installation(machine):
    """A running managed installation is named and left alone."""
    installed = machine.install()
    account = account_state(machine.custody.folders)
    _, rk = machine.portable()
    refused = rk("open", "admin", accepted=range(1, 256))
    require(refused["error"]["code"] == "portable_service_conflict", f"Expected a named conflict: {refused}")
    require(rk("doctor")["service"]["state"] == "not_running", "The refused copy started a portable service")
    require(machine.healthy() == installed and account_state(machine.custody.folders) == account,
            "The refused copy changed the installation")
    machine.cli()("service", "stop")
    try:
        rk.start()
        require(rk("doctor")["service"]["state"] == "running", "The portable copy did not start beside a stopped installation")
    finally:
        if rk("doctor")["service"]["state"] == "running":
            rk.stop()
        machine.cli()("service", "start")
    require(machine.healthy() == installed and account_state(machine.custody.folders) == account,
            "The portable copy changed the installation")


@case
def portable_stop_and_remove(machine):
    """A stopped copy is removed by deleting its folder. Nothing of it stays behind."""
    before = account_state(machine.custody.folders)
    root, rk = machine.portable()
    try:
        rk.start()
    finally:
        if rk("doctor")["service"]["state"] == "running":
            rk.stop()

    def removed():
        # Windows keeps an image locked until its process has ended.
        with contextlib.suppress(PermissionError):
            shutil.rmtree(root)
        return not root.exists()
    wait_until(removed, "The stopped portable service still holds its folder", seconds=60)
    require(account_state(machine.custody.folders) == before, "The removed copy left settings behind")


@case
def remove_either_part(machine):
    """The installation works without the extension, and the extension can set it up again."""
    machine.approve(machine.editor, machine.editor.review()["action"])
    installed, extension = machine.healthy(), machine.work / "vsix"
    aside = extension.with_name("vsix-removed")
    extension.rename(aside)
    try:
        require(machine.healthy() == installed, "Removing the extension changed the installation")
    finally:
        aside.rename(extension)
    machine.purge()
    offer = machine.editor.review()
    require(offer["action"] == "install" and offer["installed"] is None, f"Expected a new installation: {offer}")


def run_cases(machine, names):
    """Run the cases. After any doubt about whose installation this is, nothing more is run or removed."""
    rows, handled = [], (Failed, OSError, KeyError, TypeError, ValueError, subprocess.SubprocessError)

    def record(name, started, result, detail=""):
        rows.append({"case": name, "seconds": round(time.monotonic() - started, 1), "result": result}
                    | ({"detail": detail} if detail else {}))
        print(f"{result:>7}  {name}  {detail}", flush=True)
    for name in names:
        started, step = time.monotonic(), name
        try:
            try:
                CASES[name](machine)
                record(name, started, "passed")
            except handled as error:
                record(name, started, "failed", f"{type(error).__name__}: {error}")
            started, step = time.monotonic(), name + " (cleanup)"
            machine.purge()
        except (CustodyLost, *handled) as error:
            record(step, started, "stopped", str(error))
            print(f"Stopped. Nothing more is removed. The files of this run are kept in {machine.work}.", flush=True)
            break
    return rows


def verify_windows_signature(binary, signing):
    shell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0"
    require(shell.is_absolute(), "Expected an absolute Windows PowerShell system path")
    verified = subprocess.run([
        str(shell / "powershell.exe"), "-NoProfile", "-File", str(ROOT / "scripts/verify-authenticode.ps1"),
        "-Binary", str(binary), "-Publisher", signing["publisher"],
        "-IdentityEku", signing["identity_eku"],
    ], env={**os.environ, "PSModulePath": str(shell / "Modules")},
       capture_output=True, text=True, timeout=SETUP_SECONDS)
    require(verified.returncode == 0, f"The same-format predecessor has no accepted signature: {verified.stderr.strip()}")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--packages", type=Path, required=True, help="folder that holds the three packages of this target")
    parser.add_argument("--earlier", type=Path, help=f"the {EARLIER_VERSION} standalone installer, for the replacement and rollback cases")
    parser.add_argument("--earlier-sha256", help="its SHA-256 from the record of that release, not from the file")
    parser.add_argument("--same-format-earlier", type=Path, help=f"the signed {SAME_FORMAT_VERSION} installer for retention")
    parser.add_argument("--same-format-earlier-sha256", help="its SHA-256 from the accepted installed receipt")
    parser.add_argument("--portable-browser-profile", type=Path, help="private Chromium profile receiving rk open; needed for portable browser cases")
    parser.add_argument("--work", type=Path, required=True, help="new private folder for extracted copies and logs")
    parser.add_argument("--report", type=Path, required=True)
    parser.add_argument("--case", action="append", choices=tuple(CASES), help="run only this case (repeat for more)")
    parser.add_argument("--delete-airk-from-this-account", action="store_true", required=True,
                        help="the account has no AIRK, and nothing else installs, repairs or removes AIRK there during the run")
    args = parser.parse_args(argv)
    names = args.case or [name for name in CASES
                          if (args.earlier or name not in NEEDS_EARLIER)
                          and (args.same_format_earlier or name not in NEEDS_SAME_FORMAT)
                          and (args.portable_browser_profile or name not in NEEDS_BROWSER)]
    if not (args.earlier and args.earlier_sha256) and (args.earlier or args.earlier_sha256 or NEEDS_EARLIER & set(names)):
        parser.error("the upgrade cases need both --earlier and --earlier-sha256")
    if not (args.same_format_earlier and args.same_format_earlier_sha256) and (
            args.same_format_earlier or args.same_format_earlier_sha256 or NEEDS_SAME_FORMAT & set(names)):
        parser.error("the retain-everything case needs --same-format-earlier and --same-format-earlier-sha256")
    if NEEDS_BROWSER & set(names) and not args.portable_browser_profile:
        parser.error("the portable citation cases need --portable-browser-profile")
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    target = this_target()
    custody = Custody(account_folders())
    custody.require_empty()
    packages = find_packages(args.packages, version, target)
    if args.earlier:
        require(args.earlier.name in {standalone.artifact(EARLIER_VERSION, target),
                 "airk-service-" + standalone.artifact(EARLIER_VERSION, target).removeprefix("airk-")},
                f"--earlier is not {standalone.artifact(EARLIER_VERSION, target)}")
        packages["earlier"] = args.earlier.resolve(strict=True)
    if args.same_format_earlier:
        require(args.same_format_earlier.name in {standalone.artifact(SAME_FORMAT_VERSION, target),
                 "airk-service-" + standalone.artifact(SAME_FORMAT_VERSION, target).removeprefix("airk-")},
                f"--same-format-earlier is not the {SAME_FORMAT_VERSION} installer for this target")
        packages["same_format"] = args.same_format_earlier.resolve(strict=True)
    make_work_directory(args.work)
    work = args.work.resolve()
    packages, facts = private_copies(packages, work / "packages")
    require(not args.earlier or facts["earlier"]["sha256"] == args.earlier_sha256.lower(),
            "--earlier is not the file with that SHA-256")
    require(not args.same_format_earlier or facts["same_format"]["sha256"] == args.same_format_earlier_sha256.lower(),
            "--same-format-earlier is not the file with that SHA-256")
    if args.same_format_earlier and WINDOWS:
        signing = json.loads((ROOT / "scripts/signing-identity.json").read_text(encoding="utf-8"))["windows"]
        verify_windows_signature(packages["same_format"], signing)
    setup, bundled = extract_vsix(packages["vsix"], work / "vsix", target, version)
    require(digest(bundled) == facts["installer"]["sha256"], "The VSIX holds another installer than the standalone package")
    # As the extension does, run a private copy of the bundled installer.
    copied = work / "from-vsix" / bundled.name
    make_work_directory(copied.parent)
    shutil.copyfile(bundled, copied)
    invocation = standalone.setup_invocation(target)
    with contextlib.ExitStack() as stack:
        def route(name, installer):
            return Route(name, stack.enter_context(opened(installer, work / ("opened-" + name), invocation)), invocation, work)
        machine = Machine(packages, version, work, setup, route("vsix-setup", copied),
                          route("standalone", packages["installer"]), custody,
                          route("earlier", packages["earlier"]) if args.earlier else None,
                          route("same-format", packages["same_format"]) if args.same_format_earlier else None,
                          args.portable_browser_profile)
        offer = machine.standalone.review()
        require(offer["action"] == "install" and offer["installed"] is None, f"This account is not empty: {offer}")
        rows = run_cases(machine, names)
    if any(digest(path) != facts[kind]["sha256"] for kind, path in packages.items()):
        rows.append({"case": "packages", "seconds": 0, "result": "failed", "detail": "A package changed during the run"})
    skipped = [name for name in CASES if name not in {row["case"] for row in rows}]
    report = {"schema": "airk-package-installs/1", "version": version, "target": target, "packages": facts,
              "cases": rows, "not_run": skipped}
    with args.report.open("x", encoding="utf-8", newline="\n") as output:
        output.write(json.dumps(report, indent=2) + "\n")
    if skipped:
        print("Not run: " + ", ".join(skipped))
    return int(any(row["result"] != "passed" for row in rows))


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (Failed, CustodyLost) as error:
        raise SystemExit(f"check-package-installs: {error}") from None
