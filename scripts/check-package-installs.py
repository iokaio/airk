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
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import platform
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


def load(name, filename):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts" / filename)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


standalone = load("package_install_names", "standalone-installer-contract.py")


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
                "written_unix_ms": pointer["written_unix_ms"], "locations": record["locations"], **images}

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

    def adopt(self, locations, result=None):
        """Bind the installation that this run's own setup just created or changed.

        `locations` are the folders that the setup reviewed.
        """
        seen = self.installation()
        held(seen is not None, "Setup finished, but there is no installation")
        held(self.identity(seen)[1] == {name: path_key(path) for name, path in locations.items()},
             f"The installation is not in the folders that this run reviewed: {seen['locations']}")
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
            held(seen["written_unix_ms"] >= self.since, "The installation is older than this run's setup")
            self.owned = self.identity(seen)
        held(self.identity(seen) == self.owned, "Setup changed another installation than the one of this run")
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
    folder.mkdir(mode=0o700)
    copies = {}
    for kind, path in packages.items():
        copies[kind] = folder / path.name
        with path.open("rb") as source, copies[kind].open("xb") as output:
            shutil.copyfileobj(source, output, 1 << 20)
    return copies, {kind: {"file": path.name, "bytes": path.stat().st_size, "sha256": digest(path)}
                    for kind, path in copies.items()}


def extract(entries, folder):
    """Write (name, is_folder, bytes, mode, stream) entries below `folder`, and nothing anywhere else."""
    seen, total = set(), 0
    for name, is_folder, size, mode, stream in entries:
        parts = name.removesuffix("/").split("/") if is_folder else name.split("/")
        require(all(part not in ("", ".", "..") and not set(part) & set('\\:\0') for part in parts),
                f"An archive member is outside its folder: {name!r}")
        path = folder.joinpath(*parts)
        if is_folder:
            path.mkdir(mode=0o700, parents=True, exist_ok=True)
            continue
        key, total = name.casefold(), total + size
        require(key not in seen, f"An archive holds {name!r} twice")
        seen.add(key)
        require(len(seen) <= MAX_ENTRIES and total <= MAX_BYTES, "An archive is larger than any AIRK package")
        path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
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
    folder.mkdir(mode=0o700)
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
        return {"index": index, "generation": member(status, "generation"), "watch": member(watch, "enabled"),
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

    def __init__(self, packages, version, work, setup, editor, standalone_route, custody, earlier=None):
        self.packages, self.version, self.work, self.setup = packages, version, work, setup
        self.editor, self.standalone, self.custody, self.earlier = editor, standalone_route, custody, earlier
        self.portables = 0

    def begin(self, route, action, environment=None):
        """Start an approved setup, directly after the check that the account is still this run's."""
        self.custody.begin()
        return route.start(action, environment)

    def attempt(self, route, action, environment=None):
        """Run an approved setup. A completed one becomes, or stays, the installation of this run."""
        locations = route.review()["locations"]
        process, path = self.begin(route, action, environment)
        code, result = finished(process), read_result(path)
        if code == 0 and result and result["state"] == "complete":
            require(result["package_version"] == self.version, f"Another release answered: {result}")
            self.custody.adopt(locations, result)
        return code, result

    def approve(self, route, action, environment=None):
        code, result = self.attempt(route, action, environment)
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

    def indexed(self, name):
        """Add that folder to the installation, with sign-in startup and watching turned away from their defaults."""
        cli, folder = self.cli(), self.source(name)
        index = cli.add(folder, name)
        if member(cli.login(), "supported"):
            cli.login_off()
        wait_until(lambda: cli.cite(index), "The known passage was not indexed")
        kept = cli.observe(index)
        require(kept["generation"] and kept["watch"] is False and not kept["login"]
                and kept["citation"] == ("notes/ledger.md", digest(folder / "notes/ledger.md")),
                f"The approved source was not indexed as expected: {kept}")
        return kept

    def purge(self):
        """Remove this run's installation and its data through its own public removal."""
        seen = self.custody.check()
        require(self.custody.operation is None, "A setup of this run is unfinished")
        if seen is None:
            return
        subprocess.run([str(seen["cli"]), "service", "uninstall", "--yes", "--purge-indexes"],
                       stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, check=True, timeout=SETUP_SECONDS)
        # On Windows the client must exit before Setup can remove it.
        wait_until(lambda: not os.path.lexists(self.custody.base / "current.json") and not seen["cli"].exists()
                   and self.custody.settled(), "The uninstall did not finish")
        self.custody.owned = None
        offer = self.standalone.review()
        require(offer["action"] == "install" and offer["installed"] is None, f"The uninstall left an installation: {offer}")

    def portable(self):
        """A new extracted copy of the ZIP and its launcher."""
        self.portables += 1
        folder = self.work / f"portable-{self.portables}"
        folder.mkdir(mode=0o700)
        extract_zip(self.packages["portable"], folder)
        inside = list(folder.iterdir())
        root = inside[0] if len(inside) == 1 and inside[0].is_dir() else folder
        return root, Cli([str(root / ("rk.cmd" if WINDOWS else "rk"))])


def wait_until(reached, message, seconds=None):
    deadline = time.monotonic() + (seconds or SETUP_SECONDS)
    while not reached():
        require(time.monotonic() < deadline, message)
        time.sleep(POLL_SECONDS)


CASES, NEEDS_EARLIER = {}, set()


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
    machine.custody.adopt(locations, next(result for _, result in ended if result["state"] == "complete"))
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


def bind_unfinished(machine, locations, begun):
    """Bind the operation of the setup that this run just started, when it still owns the account."""
    pending = machine.custody.unfinished()
    if pending is not None:
        held(pending["created_unix_ms"] >= begun - 1000 and
             {name: path_key(path) for name, path in pending["locations"].items()}
             == {name: path_key(path) for name, path in locations.items()}, "Another setup owns this account now")
        machine.custody.operation = pending["operation_id"]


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
    bind_unfinished(machine, locations, begun)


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


def recover(machine, route):
    """Run the same package again, as the guide says, until the installation is healthy."""
    for _ in range(4):
        code, offer = route.run()
        if code == 0 and offer["action"] == "reuse":
            if machine.custody.operation:
                machine.custody.adopt(offer["locations"])
            return
        if code == 0 and machine.attempt(route, offer["action"])[0] == 0:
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


def upgrade_offer(machine):
    """What this release offers for the 1.9.201 of this run. It names the same installation."""
    seen, offer = machine.custody.check(), machine.standalone.review()
    require(offer["action"] == "upgrade" and offer["installed"]["version"] == EARLIER_VERSION
            and path_key(offer["installed"]["cli"]) == path_key(seen["cli"]), f"Expected an upgrade: {offer}")
    return offer


def require_kept(machine, before, offer):
    """After an upgrade: one healthy pair with the same shortcut, settings, index and citation."""
    require(machine.healthy()["shortcut"] == offer["installed"]["shortcut"], "The upgrade changed the shortcut")
    after = machine.cli().observe(before["index"])
    require(after == before, f"The upgrade changed what it must keep: {before} became {after}")


@with_earlier
def upgrade_keeps_everything(machine):
    """1.9.201 becomes this release in place. Its index, settings, shortcut and known citation stay."""
    machine.install_earlier()
    before, offer = machine.indexed("approved source"), upgrade_offer(machine)
    machine.approve(machine.standalone, "upgrade")
    require_kept(machine, before, offer)


@with_earlier
def interrupted_upgrade(machine):
    """An upgrade that is killed after it took over setup finishes later and keeps the same things."""
    machine.install_earlier()
    before, offer = machine.indexed("interrupted source"), upgrade_offer(machine)
    interrupt(machine, machine.standalone, "upgrade")
    recover(machine, machine.standalone)
    require_kept(machine, before, offer)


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
    machine.install_earlier()
    before, offer = machine.indexed("takeover source"), upgrade_offer(machine)
    program = Path(offer["installed"]["program"])
    files, begun = program_files(program), time.time_ns() // 1_000_000
    with hung_session(machine.custody.check()["cli"]) as session:
        process, path = machine.begin(machine.standalone, "upgrade")
        code, result = finished(process), read_result(path)
        bind_unfinished(machine, offer["locations"], begun)
        require(session.poll() is None, "The session ended, so nothing kept the installed programs in use")
    require(code != 0 and result and result["state"] == "failed" and result["code"] == "installation_files_in_use",
            f"Setup did not stop at the programs in use ({code}): {result or machine.standalone.output()}")
    require(machine.custody.operation, "Setup failed before its operation owned the installation")
    require(program_files(program) == files, f"The failed upgrade changed the files of {EARLIER_VERSION}")
    recover(machine, machine.standalone)
    require_kept(machine, before, offer)


@with_earlier
def failed_replacement(machine):
    """A replacement that stops before it takes over leaves 1.9.201 working. The upgrade can be made later."""
    machine.install_earlier()
    before, offer = machine.indexed("rollback source"), upgrade_offer(machine)
    frozen, known = machine.frozen(), recovery_folders(machine.custody)
    program = Path(offer["installed"]["program"])

    def prepared():
        # Linux and macOS stage the new files first. Windows writes its request first.
        if not WINDOWS:
            return any(program.glob(".airk-replacement-*"))
        return any(any(folder.glob("airk-setup-*/operation.json")) for folder in recovery_folders(machine.custody) - known)
    stop_when(machine, machine.standalone, "upgrade", prepared)
    require(machine.custody.operation is None, "The replacement already owned the installation. Run this case again.")
    after = machine.frozen()
    after["program"] = program_files(program)
    require(after == frozen, "A failed replacement changed the installed release")
    cli = machine.cli()
    require(cli.earlier and cli.running() and cli.observe(before["index"]) == before,
            f"{EARLIER_VERSION} does not work after a failed replacement")
    require(upgrade_offer(machine)["installed"] == offer["installed"], "The upgrade is no longer offered")
    machine.approve(machine.standalone, "upgrade")
    require_kept(machine, before, offer)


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


@case
def portable_direct_start(machine):
    """The extracted ZIP starts its own pair and changes nothing outside its folder."""
    before = account_state(machine.custody.folders)
    root, rk = machine.portable()
    version = rk("version")
    require(machine.version in json.dumps(version), f"The launcher ran another version: {version}")
    rk("service", "start")
    try:
        report = rk("doctor")
        require(report["service"]["state"] == "running", f"The portable service is not running: {report['service']}")
        require(Path(report["location"]["program"]).resolve() == root.resolve(), "The launcher ran another copy")
        require(account_state(machine.custody.folders) == before, "Portable AIRK changed this account")
    finally:
        rk("service", "stop")


def require_private(root, rk):
    location, private = rk("doctor")["location"], (root / ".airk-portable").resolve()
    for role in ("data", "state", "cache", "logs"):
        require(Path(location[role]).resolve().is_relative_to(private), f"Portable {role} is outside its folder")
    require(WINDOWS or private.stat().st_mode & 0o077 == 0, "Portable storage is readable by others")


@case
def portable_private_storage(machine):
    """All portable storage is in that extracted copy. It is empty at first and survives a restart."""
    root, rk = machine.portable()
    rk("service", "start")
    try:
        require_private(root, rk)
        require(rk("folder", "list")["folders"] == [], "A new portable copy already has folders")
        index = rk.add(machine.source("portable source"), "portable source")
        wait_until(lambda: rk.cite(index), "The portable copy did not index its source")
        citation = rk.cite(index)
        rk("service", "stop")
        rk("service", "start")
        require(rk.cite(index) == citation, "A restart lost the citation of the portable copy")
    finally:
        rk("service", "stop")


@case
def portable_two_copies(machine):
    """Two extracted copies have their own service and storage. Stopping one leaves the other running."""
    (first_root, first), (second_root, second) = machine.portable(), machine.portable()
    first("service", "start")
    try:
        index = first.add(machine.source("first copy source"), "first copy source")
        wait_until(lambda: first.cite(index), "The first copy did not index its source")
        second("service", "start")
        try:
            require_private(first_root, first)
            require_private(second_root, second)
            require(second("folder", "list")["folders"] == [], "The second copy sees the folders of the first")
        finally:
            second("service", "stop")
        require(first.running() and first.cite(index), "Stopping the second copy changed the first")
    finally:
        first("service", "stop")


@case
def portable_beside_installation(machine):
    """A running installation is named and left alone. The portable copy does not start beside it."""
    installed = machine.install()
    _, rk = machine.portable()
    refused = rk("service", "start", accepted=range(1, 256))
    require("portable_service_conflict" in json.dumps(refused), f"Expected a named conflict: {refused}")
    require(machine.healthy() == installed, "The refused copy changed the installation")
    machine.cli()("service", "stop")
    rk("service", "start")
    rk("service", "stop")
    machine.cli()("service", "start")
    require(machine.healthy() == installed, "The portable copy changed the installation")


@case
def portable_stop_and_remove(machine):
    """A stopped copy is removed by deleting its folder. Nothing of it stays behind."""
    before = account_state(machine.custody.folders)
    root, rk = machine.portable()
    rk("service", "start")
    rk("service", "stop")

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


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--packages", type=Path, required=True, help="folder that holds the three packages of this target")
    parser.add_argument("--earlier", type=Path, help=f"the {EARLIER_VERSION} standalone installer, for the upgrade cases")
    parser.add_argument("--earlier-sha256", help="its SHA-256 from the record of that release, not from the file")
    parser.add_argument("--work", type=Path, required=True, help="new private folder for extracted copies and logs")
    parser.add_argument("--report", type=Path, required=True)
    parser.add_argument("--case", action="append", choices=tuple(CASES), help="run only this case (repeat for more)")
    parser.add_argument("--delete-airk-from-this-account", action="store_true", required=True,
                        help="the account has no AIRK, and nothing else installs, repairs or removes AIRK there during the run")
    args = parser.parse_args(argv)
    names = args.case or [name for name in CASES if args.earlier or name not in NEEDS_EARLIER]
    if not (args.earlier and args.earlier_sha256) and (args.earlier or args.earlier_sha256 or NEEDS_EARLIER & set(names)):
        parser.error("the upgrade cases need both --earlier and --earlier-sha256")
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    target = this_target()
    custody = Custody(account_folders())
    custody.require_empty()
    packages = find_packages(args.packages, version, target)
    if args.earlier:
        require(args.earlier.name == standalone.artifact(EARLIER_VERSION, target),
                f"--earlier is not {standalone.artifact(EARLIER_VERSION, target)}")
        packages["earlier"] = args.earlier.resolve(strict=True)
    args.work.mkdir(mode=0o700)
    work = args.work.resolve()
    packages, facts = private_copies(packages, work / "packages")
    require(not args.earlier or facts["earlier"]["sha256"] == args.earlier_sha256.lower(),
            "--earlier is not the file with that SHA-256")
    setup, bundled = extract_vsix(packages["vsix"], work / "vsix", target, version)
    require(digest(bundled) == facts["installer"]["sha256"], "The VSIX holds another installer than the standalone package")
    # As the extension does, run a private copy of the bundled installer.
    copied = work / "from-vsix" / bundled.name
    copied.parent.mkdir(mode=0o700)
    shutil.copyfile(bundled, copied)
    invocation = standalone.setup_invocation(target)
    with contextlib.ExitStack() as stack:
        def route(name, installer):
            return Route(name, stack.enter_context(opened(installer, work / ("opened-" + name), invocation)), invocation, work)
        machine = Machine(packages, version, work, setup, route("vsix-setup", copied),
                          route("standalone", packages["installer"]), custody,
                          route("earlier", packages["earlier"]) if args.earlier else None)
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
