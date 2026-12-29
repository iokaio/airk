# SPDX-License-Identifier: Apache-2.0
"""The clean-install driver against a scripted installer; no AIRK package is run or installed."""
import contextlib
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock
import zipfile

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("package_installs", ROOT / "scripts/check-package-installs.py")
driver = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(driver)
LINUX = "x86_64-unknown-linux-gnu"

# Follows the public installer options, airk-installer-result/1 and the native pointer and record. `mode` selects a fault.
INSTALLER = '''
import hashlib, json, pathlib, sys, time
base, program, mode, target, options = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]), sys.argv[3], sys.argv[4], sys.argv[5:]
installed = (base / "current.json").exists()
healthy = installed and (program / "NOTICE").exists()
action = "reuse" if healthy else "repair" if installed else "install"
locations = {name: str(program if name == "program" else program.parent / "airk" / name)
             for name in ("program", "data", "state", "cache", "logs")}
if mode.startswith("fresh") and not installed:
    install_id = "a" * 32 if "--approve" in options else "b" * 32
    for role in ("data", "state", "cache", "logs"):
        root = program.parent / "airk"
        leaf = "indexes" if role == "data" else "service"
        if "--approve" in options and role == "data":
            if mode == "fresh other base":
                root = program.parent / "other"
            if mode == "fresh other leaf":
                leaf = "foreign-indexes"
        locations[role] = str(root / "trim" / install_id / "state-3" / role / leaf)
    if "--approve" in options:
        if mode == "fresh swapped roles":
            locations["state"], locations["logs"] = locations["logs"], locations["state"]
        elif mode in ("fresh other id", "fresh preview id"):
            wrong_id = ("b" if mode == "fresh preview id" else "c") * 32
            locations = {role: path.replace("a" * 32, wrong_id) for role, path in locations.items()}
elif mode.startswith("fresh") and installed:
    locations = json.loads((program / "installation.json").read_bytes())["locations"]
pair = {"version": "9.9.9", "program": str(program), "service": str(program / "airksvc"), "cli": str(program / "airk"),
        "shortcut": {"name": "rk", "path": "x"}}
result = {"schema": "airk-installer-result/1", "state": "reviewed", "action": action, "locations": locations,
          "package_version": "9.9.9", "installed": pair if installed else None,
          "damage": None if healthy or not installed else "NOTICE is missing"}
code = 0
if "--approve" in options:
    approved = options[options.index("--approve") + 1]
    if approved == action or (approved, action) == ("repair", "reuse"):
        base.mkdir(parents=True, exist_ok=True)
        program.mkdir(exist_ok=True)
        (program / "NOTICE").write_text("notice")
        images = {}
        for key, name in (("airk", "airksvc"), ("airkctl", "airk")):
            (program / name).write_text(name)
            images[key] = {"path": name, "sha256": hashlib.sha256(name.encode()).hexdigest()}
        facts = {"install_id": "a" * 32, "version": "9.9.9", "target": target, "executables": images, "locations": locations}
        if mode.startswith("fresh"):
            facts["contracts"] = {"state": "airk-state/3"}
        record = json.dumps(facts).encode()
        (program / "installation.json").write_bytes(record)
        (base / "current.json").write_text(json.dumps({
            "install_id": "a" * 32, "version": "9.9.9", "program": str(program), "record": "installation.json",
            "record_sha256": hashlib.sha256(record).hexdigest(), "written_unix_ms": time.time_ns() // 1000000}))
        if mode.startswith("foreign "):
            foreign = str(program.parent / "foreign")
            result["locations"] = dict(locations, **({"data": foreign} if mode == "foreign data" else {}))
            pair = dict(pair, **({"program": foreign} if mode == "foreign program" else {}))
        if mode == "fresh reported other id":
            result["locations"] = {role: path.replace("a" * 32, "c" * 32) for role, path in locations.items()}
        result.update(state="complete", action=approved, installed=pair)
    elif action != "reuse":
        code = 1
        if mode == "stale approval":
            (program / "NOTICE").write_text("notice")
pathlib.Path(options[options.index("--result") + 1]).write_text(json.dumps(result))
sys.exit(code)
'''


class PackageInstalls(unittest.TestCase):
    def setUp(self):
        holder = tempfile.TemporaryDirectory()
        self.addCleanup(holder.cleanup)
        self.root = Path(holder.name).resolve()
        self.account = self.root / "account"
        self.account.mkdir()
        self.program = self.account / "program"
        names = ("USERPROFILE", "LOCALAPPDATA", "APPDATA") if driver.WINDOWS else ("HOME",)
        self.folders = {name: self.account for name in names}
        self.environment = {name: str(self.account) for name in names}
        self.commands = []

        def client(command, *arguments, **_):
            self.commands.append([str(command[0]), *map(str, arguments)])
            return {"service": {"state": "running"}}
        for name, value in (("native_folders", lambda: self.folders), ("account_state", lambda *_: {}),
                            ("client", client), ("service_processes", lambda _: 1), ("SETUP_SECONDS", 20)):
            patch = mock.patch.object(driver, name, value)
            patch.start()
            self.addCleanup(patch.stop)
        self.custody = driver.Custody(self.folders)

    def test_portable_fixture_inherits_the_windows_parent_acl(self):
        archive = self.root / "portable.zip"
        with zipfile.ZipFile(archive, "w") as portable:
            portable.writestr("nested/", "")

        mkdir = Path.mkdir
        for windows, expected_mode in ((True, 0o777), (False, 0o700)):
            with self.subTest(windows=windows):
                work = self.root / ("windows" if windows else "unix")
                work.mkdir()
                machine = driver.Machine({"portable": archive}, "9.9.9", work,
                                         None, None, None, self.custody)
                with (mock.patch.object(driver, "WINDOWS", windows),
                      mock.patch.object(Path, "mkdir", autospec=True, side_effect=mkdir) as create):
                    machine.portable()
                modes = {call.args[0]: call.kwargs.get("mode", 0o777) for call in create.call_args_list}
                fixture = work / "portable-1"
                self.assertEqual(modes[fixture], expected_mode)
                self.assertEqual(modes[fixture / "nested"], expected_mode)

    def test_windows_signature_check_uses_only_the_inbox_module_path(self):
        system = self.root / "Windows"
        windows_shell = system / "System32" / "WindowsPowerShell" / "v1.0"
        signing = {"publisher": "fixture", "identity_eku": "1.2.3"}
        with mock.patch.dict(os.environ, {"SystemRoot": str(system), "PSModulePath": "private-other",
                                          "FIXTURE_OTHER": "preserved"}), mock.patch.object(driver.subprocess, "run") as run:
            run.return_value.returncode = 0
            driver.verify_windows_signature(self.root / "package.exe", signing)
            args, kwargs = run.call_args
            self.assertEqual(Path(args[0][0]), windows_shell / "powershell.exe")
            self.assertEqual(kwargs["env"]["PSModulePath"], str(windows_shell / "Modules"))
            self.assertEqual(kwargs["env"]["FIXTURE_OTHER"], "preserved")
            self.assertEqual(os.environ["PSModulePath"], "private-other")

    def machine(self, mode="correct"):
        script, work = self.root / "installer.py", self.root / "work"
        script.write_text(INSTALLER, encoding="utf-8")
        work.mkdir()
        invocation = driver.standalone.setup_invocation(LINUX)
        command = [sys.executable, str(script), str(self.custody.base), str(self.program), mode, driver.this_target()]
        routes = [driver.Route(name, command, invocation, work) for name in ("vsix-setup", "standalone")]
        pair = {key: {"name": name, "sha256": hashlib.sha256(name.encode()).hexdigest()}
                for key, name in (("airk", "airksvc"), ("airkctl", "airk"))}
        return driver.Machine({}, "9.9.9", work, {"pair": pair}, *routes, self.custody)

    def foreign(self):
        """Another AIRK of this account, with a source folder. The digests of all its files."""
        program = self.account / "foreign"
        for path, text in (("airksvc", "x"), ("airk", "y"), ("source/kept.md", "kept")):
            (program / path).parent.mkdir(parents=True, exist_ok=True)
            (program / path).write_text(text, encoding="utf-8")
        locations = {name: str(program / name) if name != "program" else str(program)
                     for name in ("program", "data", "state", "cache", "logs")}
        images = {key: {"path": name, "sha256": driver.digest(program / name)}
                  for key, name in (("airk", "airksvc"), ("airkctl", "airk"))}
        record = program / "installation.json"
        record.write_text(json.dumps({"install_id": "b" * 32, "version": "9.9.9", "target": driver.this_target(),
                                      "executables": images, "locations": locations}), encoding="utf-8")
        self.custody.base.mkdir(parents=True, exist_ok=True)
        (self.custody.base / "current.json").write_text(json.dumps({
            "install_id": "b" * 32, "version": "9.9.9", "program": str(program), "record": record.name,
            "record_sha256": driver.digest(record), "written_unix_ms": 1}), encoding="utf-8")
        return driver.tree_state(self.account)

    def run_quietly(self, machine, names):
        with contextlib.redirect_stdout(io.StringIO()):
            return driver.run_cases(machine, names)

    def test_a_correct_installer_passes_the_order_and_repair_cases(self):
        machine = self.machine()
        for name in ("decline", "vsix-first", "repair-damage"):
            with self.subTest(case=name):
                driver.CASES[name](machine)

    def test_fresh_setup_accepts_its_own_install_id_after_separate_review(self):
        machine = self.machine("fresh")
        preview = machine.editor.review()["locations"]
        result = machine.approve(machine.editor, "install")
        verified = self.custody.check()
        self.assertEqual(verified["install_id"], "a" * 32)
        self.assertEqual(preview["program"], verified["locations"]["program"])
        for role in ("data", "state", "cache", "logs"):
            self.assertIn("b" * 32, Path(preview[role]).parts)
            self.assertIn("a" * 32, Path(verified["locations"][role]).parts)
        self.assertEqual(result["locations"], verified["locations"])
        self.assertEqual(machine.healthy(), result["installed"])

    def test_fresh_setup_rejects_other_reviewed_location_changes(self):
        for mode in ("fresh other base", "fresh other leaf", "fresh swapped roles", "fresh other id", "fresh preview id"):
            with self.subTest(mode=mode):
                self.setUp()
                machine = self.machine(mode)
                with mock.patch.object(driver.subprocess, "run", wraps=driver.subprocess.run) as commands:
                    rows = self.run_quietly(machine, ["vsix-first", "decline"])
                self.assertEqual([(row["case"], row["result"]) for row in rows], [("vsix-first", "stopped")])
                self.assertIn("not in the folders", rows[0]["detail"])
                self.assertIsNone(self.custody.owned)
                self.assertFalse(any("uninstall" in call.args[0] for call in commands.call_args_list))

    def test_fresh_setup_rejects_a_completed_result_with_another_id(self):
        machine = self.machine("fresh reported other id")
        with self.assertRaisesRegex(driver.CustodyLost, "Setup reported another installation"):
            machine.approve(machine.editor, "install")
        self.assertIsNone(self.custody.owned)

    def test_repair_and_replace_keep_the_exact_reviewed_install_id(self):
        machine = self.machine("fresh")
        preview = machine.editor.review()["locations"]
        self.custody.begin()
        process, path = machine.editor.start("install")
        self.assertEqual(driver.finished(process), 0)
        result = driver.read_result(path)
        other_program = {**preview, "program": str(self.account / "another-program")}
        with self.assertRaisesRegex(driver.CustodyLost, "not in the folders"):
            self.custody.adopt(other_program, result, action="install")
        for action in ("repair", "replace"):
            with self.subTest(action=action):
                with self.assertRaisesRegex(driver.CustodyLost, "not in the folders"):
                    self.custody.adopt(preview, result, action=action)
                self.assertIsNone(self.custody.owned)

    def test_a_setup_that_acts_on_a_stale_approval_fails(self):
        with self.assertRaisesRegex(driver.Failed, "stale approval"):
            driver.CASES["repair-damage"](self.machine("stale approval"))

    def test_another_account_home_in_the_environment_stops_the_run(self):
        other = self.root / "other"
        other.mkdir()
        arguments = ["--packages", str(self.root), "--work", str(self.root / "new"), "--report", str(self.root / "report.json"),
                     "--delete-airk-from-this-account"]
        for name in self.environment:
            with self.subTest(name=name), mock.patch.dict(os.environ, {**self.environment, name: str(other)}), \
                    mock.patch.object(driver.subprocess, "Popen") as started, \
                    self.assertRaisesRegex(driver.Failed, name + " does not name the folder of this account"):
                driver.main(arguments)
            started.assert_not_called()
        self.assertEqual((list(other.iterdir()), list(self.account.iterdir())), ([], []))
        self.assertFalse((self.root / "new").exists())

    def test_an_installation_that_appears_later_is_neither_changed_nor_removed(self):
        for first_install in (False, True):
            with self.subTest(after_this_runs_install=first_install):
                self.setUp()
                machine, files = self.machine(), {}

                def appears(_):
                    if first_install:
                        machine.install()
                    files.update(self.foreign())
                    self.commands.clear()
                    machine.approve(machine.editor, "repair")
                with mock.patch.dict(driver.CASES, {"one": appears, "two": appears}, clear=True):
                    rows = self.run_quietly(machine, ["one", "two"])
                self.assertEqual([(row["case"], row["result"]) for row in rows], [("one", "stopped")])
                self.assertIn("another AIRK installation", rows[0]["detail"])
                self.assertEqual((driver.tree_state(self.account), self.commands), (files, []))

    def test_an_installation_that_appears_before_the_cleanup_is_not_removed(self):
        machine, files = self.machine(), {}
        with mock.patch.dict(driver.CASES, {"one": lambda _: files.update(self.foreign())}, clear=True), \
                mock.patch.object(driver.subprocess, "run") as removal:
            rows = self.run_quietly(machine, ["one"])
        self.assertEqual([(row["case"], row["result"]) for row in rows], [("one", "passed"), ("one (cleanup)", "stopped")])
        removal.assert_not_called()
        self.assertEqual(driver.tree_state(self.account), files)

    def test_a_result_that_names_foreign_folders_is_not_adopted(self):
        kept = self.account / "foreign/source/kept.md"
        for mode in ("foreign program", "foreign data"):
            with self.subTest(mode=mode):
                self.setUp()
                kept = self.account / "foreign/source/kept.md"
                kept.parent.mkdir(parents=True)
                kept.write_text("kept", encoding="utf-8")
                before = driver.tree_state(self.account / "foreign")
                with mock.patch.object(driver.subprocess, "run") as removal:
                    rows = self.run_quietly(self.machine(mode), ["vsix-first", "decline"])
                self.assertEqual([(row["case"], row["result"]) for row in rows], [("vsix-first", "stopped")])
                self.assertIn("another installation", rows[0]["detail"])
                removal.assert_not_called()
                self.assertEqual((driver.tree_state(self.account / "foreign"), self.custody.owned), (before, None))

    def test_a_changed_program_is_not_run(self):
        machine = self.machine()
        machine.install()
        (self.program / "airk").write_text("another program", encoding="utf-8")
        self.commands.clear()
        with self.assertRaisesRegex(driver.CustodyLost, "The installed cli was changed"):
            machine.cli()
        with self.assertRaises(driver.CustodyLost):
            machine.purge()
        self.assertEqual(self.commands, [])

    def removal(self, *steps, reply=None, program="unins000.exe", launched=None, copy=None, windows=True, review=None,
                listing_fails=None):
        """Purge an installation while the uninstaller goes through `steps`, one at each wait.

        A step names what has happened: "copy" is seen, "removed" program and pointer, "started ended", "copy ended".
        Returns what the driver did, in order.
        """
        machine, done, seen, held_open = self.machine(), set(), [], []
        self.foreign()
        target, installed = driver.this_target(), self.custody.installation()
        self.custody.owned = self.custody.identity(installed)
        launched = {"path": str(Path(installed["locations"]["program"], program)), "start": "5000000007", "user": "me"} \
            | (launched or {})
        copies = [{"path": str(self.root / "is-1-uninstall.tmp" / "_unins.tmp"), "start": "5000000107", "user": "me"}
                  | facts for facts in (copy or [{}])]

        class Process:
            def __init__(process, pid):
                if pid == 71 and "started gone" in done:
                    raise OSError("The parameter is incorrect")
                process.pid, process.facts = pid, launched if pid == 71 else copies[pid - 72]
                held_open.append(process)

            def observation(process):
                if "unreadable" in process.facts:
                    raise process.facts["unreadable"]
                return process.facts

            def gone(process):
                return ("started ended" if process.pid == 71 else "copy ended") in done

            def close(process):
                held_open.remove(process)
                if "close fails" in process.facts:
                    raise process.facts["close fails"]

        def children(parent):
            self.assertEqual(parent, 71)
            if listing_fails:
                raise listing_fails
            # A child ID that was given to another process is no longer listed once that process is held.
            return [pid for pid, facts in enumerate(copies, 72) if "copy" in done
                    and not (facts.get("given away") and pid in [process.pid for process in held_open])]

        def advance():
            self.assertTrue(pending, "The driver waited after the last step")
            step = pending.pop(0)
            done.add(step)
            if step == "removed":
                (self.custody.base / "current.json").unlink()
                installed["cli"].unlink()

        def run(command, **options):

            self.assertEqual(command, [str(installed["cli"]), "service", "uninstall", "--yes", "--purge-indexes"])
            seen.append("uninstall")
            advance()
            said = {"started": True, "kind": "uninstall", "delete_indexes": "purge", "process_id": 71} | (reply or {})
            return mock.Mock(stdout=json.dumps(said).encode() if options["stdout"] == driver.subprocess.PIPE else None)

        def reviewed():
            # The setup lock is held until the copy has finished its cleanup.
            driver.require(not windows or "copy ended" in done, "standalone: review failed: installation_in_progress")
            seen.append("review")
            return review or {"action": "install", "installed": None}

        def sleep(seconds):
            seen.append("wait")
            clock[0] += seconds
            advance()
        pending, clock = list(steps), [0]
        with mock.patch.object(driver, "WINDOWS", windows), mock.patch.object(driver, "this_target", lambda: target), \
                mock.patch.object(driver.subprocess, "run", run), \
                mock.patch.object(driver.processes, "_backend", lambda: mock.Mock(open=Process, user="me")), \
                mock.patch.object(driver, "windows_children", children), \
                mock.patch.object(driver.time, "sleep", sleep), \
                mock.patch.object(driver.time, "monotonic", lambda: clock[0]), \
                mock.patch.object(machine.standalone, "review", reviewed):
            try:
                machine.purge()
            finally:
                self.assertEqual(held_open, [])
                self.seen, self.unused = seen, pending
        self.assertIsNone(self.custody.owned)
        return seen

    def test_the_first_review_after_a_removal_waits_for_the_uninstallers_own_cleanup(self):
        # The failed run: pointer and program are gone and the started process has ended, but its copy still works.
        self.assertEqual(self.removal("started", "copy", "removed", "started ended", "cleaning up", "copy ended"),
                         ["uninstall", *["wait"] * 5, "review"])
        self.assertEqual(self.unused, [])

    def test_the_end_of_the_uninstaller_does_not_replace_the_custody_checks(self):
        self.assertEqual(self.removal("copy", "started ended", "copy ended", "removed"),
                         ["uninstall", *["wait"] * 3, "review"])
        self.setUp()
        with self.assertRaisesRegex(driver.Failed, "The uninstall left an installation"):
            self.removal("copy", "removed", "copy ended", review={"action": "repair", "installed": {}})
        # The one wait still has its limit, also while the copy works.
        self.setUp()
        with self.assertRaisesRegex(driver.Failed, "The uninstall did not finish"):
            self.removal("copy", "removed", *["cleaning up"] * 1_000)
        self.assertEqual(self.seen, ["uninstall", *["wait"] * int(driver.SETUP_SECONDS / driver.POLL_SECONDS)])

    def test_a_removal_that_cannot_be_followed_stops_the_run_before_a_review(self):
        for name, steps, options in (
                ("not started", ["copy"], {"reply": {"started": False}}),
                ("another kind", ["copy"], {"reply": {"kind": "repair"}}),
                ("indexes kept", ["copy"], {"reply": {"delete_indexes": "keep"}}),
                ("no process", ["copy"], {"reply": {"process_id": None}}),
                ("already over", ["started gone"], {}),
                ("another folder", ["copy"], {"launched": {"path": str(Path("elsewhere", "unins000.exe"))}}),
                ("another program", ["copy"], {"program": "airk.exe"}),
                ("another user", ["copy"], {"launched": {"user": "other"}}),
                ("copy never seen", ["started", "removed", "started ended"], {}),
                ("only an older child", ["copy", "started ended"], {"copy": [{"start": "4999999990"}]}),
                ("two children", ["copy"], {"copy": [{}, {}]}),
                ("child is another program", ["copy"], {"copy": [{"path": str(Path("elsewhere", "unins000.exe"))}]}),
                ("child of another user", ["copy"], {"copy": [{"user": "other"}]}),
                ("child one tick older", ["copy", "started ended"], {"copy": [{"start": "5000000006"}]}),
                ("child ID used again", ["copy"], {"copy": [{"given away": True}]}),
                ("no listing", ["copy"], {"listing_fails": OSError("The listing is incomplete")}),
                ("child that cannot be read", ["copy"], {"copy": [{"unreadable": PermissionError("Access is denied")}, {}]})):
            with self.subTest(name):
                self.setUp()
                with self.assertRaisesRegex(driver.CustodyLost, "The uninstaller could not be followed"):
                    self.removal(*steps, **options)
                self.assertNotIn("review", self.seen)
                self.assertIsNotNone(self.custody.owned)

    def test_only_children_that_are_not_older_than_the_uninstaller_count(self):
        # Another process had this ID before. Its child still runs, and is as old as the clock can tell.
        self.assertEqual(self.removal("copy", "removed", "copy ended", copy=[{"start": "5000000007"}, {"start": "5000000006"}]),
                         ["uninstall", *["wait"] * 2, "review"])

    def test_a_reply_without_a_process_id_reaches_no_process(self):
        reply = {"started": True, "kind": "uninstall", "delete_indexes": "purge"}
        with mock.patch.object(driver.processes, "_backend") as backend:
            for pid in (None, True, False, 0, -1, 1 << 32, (1 << 32) + 71, 1 << 64, 71.0, 1e999, "71", [71], {"id": 71}):
                with self.subTest(pid=pid), self.assertRaisesRegex(driver.CustodyLost, "named no process ID"):
                    driver.Uninstaller(self.root, json.dumps(reply | {"process_id": pid}))
            for text in (json.dumps(reply), "[]", "", b"\xff", None):
                with self.subTest(text=text), self.assertRaisesRegex(driver.CustodyLost, "could not be followed"):
                    driver.Uninstaller(self.root, text)
            self.assertEqual(backend.mock_calls, [])
            # The largest ID that Windows can name is not cut.
            backend.return_value.open.side_effect = OSError("The parameter is incorrect")
            with self.assertRaisesRegex(driver.CustodyLost, "The parameter is incorrect"):
                driver.Uninstaller(self.root, json.dumps(reply | {"process_id": (1 << 32) - 1}))
            backend.return_value.open.assert_called_once_with((1 << 32) - 1)

    def test_every_held_process_is_closed_whatever_stops_the_run(self):
        # `removal` checks that nothing stays open. A stop by the user or an unknown error keeps its own type.
        for error in (KeyboardInterrupt(), SystemExit(3), MemoryError()):
            for name, steps, options in (
                    ("started", ["copy"], {"launched": {"unreadable": error}}),
                    ("listing", ["copy"], {"listing_fails": error}),
                    ("copy", ["copy"], {"copy": [{"unreadable": error}]}),
                    ("after an older child", ["copy"], {"copy": [{"start": "1"}, {"unreadable": error}]}),
                    ("after the copy", ["copy"], {"copy": [{}, {"unreadable": error}]}),
                    ("closing one", ["copy", "removed", "copy ended"], {"copy": [{"close fails": error}]}),
                    ("closing the other", ["copy", "removed", "copy ended"], {"launched": {"close fails": error}})):
                with self.subTest(name, error=type(error).__name__):
                    self.setUp()
                    with self.assertRaises(type(error)) as raised:
                        self.removal(*steps, **options)
                    self.assertIs(raised.exception, error)
                    self.assertNotIn("review", self.seen)
                    self.assertIsNotNone(self.custody.owned)

    @unittest.skipUnless(driver.WINDOWS, "only Windows has this process listing")
    def test_an_incomplete_process_listing_is_refused(self):
        self.assertEqual(driver.windows_children(0xFFFFFFFC), [])
        for name, listing, first, following, code in (
                ("no listing", driver.ctypes.c_void_p(-1).value, 1, 0, 8), ("no first process", 5, 0, 0, 24),
                ("ends early", 5, 1, 0, 8), ("ends without a reason", 5, 1, 0, 0)):
            kernel = mock.Mock()
            kernel.CreateToolhelp32Snapshot.return_value = listing
            kernel.Process32FirstW.return_value, kernel.Process32NextW.return_value = first, following
            with self.subTest(name), mock.patch.object(driver.ctypes, "WinDLL", return_value=kernel), \
                    mock.patch.object(driver.ctypes, "get_last_error", return_value=code):
                with self.assertRaises(OSError) as refused:
                    driver.windows_children(71)
                self.assertEqual(refused.exception.winerror, code)
                self.assertEqual(kernel.CloseHandle.call_count, listing == 5)

    def test_other_systems_wait_for_a_removal_as_before(self):
        self.assertEqual(self.removal("started", "removed", windows=False), ["uninstall", "wait", "review"])

    @unittest.skipUnless(driver.WINDOWS, "Inno's uninstaller runs only on Windows")
    def test_a_real_uninstaller_process_is_followed_through_its_copy(self):
        python, program = Path(sys.base_prefix), self.root / "program"
        program.mkdir()
        started, copy = program / "unins000.exe", self.root / "_unins.tmp"
        for image in (started, copy):
            image.write_bytes((python / "pythonw.exe").read_bytes())
        # Each process ends when its file appears, or by itself after a minute.
        wait = ("import pathlib, subprocess, sys, time\n"
                "if len(sys.argv) > 2: subprocess.Popen([sys.argv[2], '-I', '-c', sys.argv[3], sys.argv[4]])\n"
                "until = time.monotonic() + 60\n"
                "while time.monotonic() < until and not pathlib.Path(sys.argv[1]).exists(): time.sleep(0.02)\n")
        environment = {**os.environ, "PYTHONHOME": str(python), "PATH": str(python) + os.pathsep + os.environ["PATH"]}
        environment.pop("PYTHONPATH", None)
        ends = [self.root / "end started", self.root / "end copy"]
        process = driver.subprocess.Popen([started, "-c", wait, ends[0], copy, wait, ends[1]], env=environment)
        reply = json.dumps({"started": True, "kind": "uninstall", "delete_indexes": "purge", "process_id": process.pid})
        try:
            with contextlib.closing(driver.Uninstaller(program, reply)) as uninstaller:
                self.assertIn(process.pid, driver.windows_children(os.getpid()))
                driver.wait_until(lambda: uninstaller.ended() or uninstaller.copy, "The copy was not found")
                ends[0].touch()
                process.wait(timeout=60)
                self.assertFalse(uninstaller.ended())
                self.assertEqual(driver.windows_children(process.pid), [uninstaller.copy.pid])
                self.assertGreaterEqual(int(uninstaller.copy.observation()["start"]), int(uninstaller.facts["start"]))
                ends[1].touch()
                driver.wait_until(uninstaller.ended, "The copy did not end")
                # Holding the ended processes does not keep their files, which Setup removes.
                for image in (started, copy):
                    driver.wait_until(lambda: self.removed(image), "A held process keeps its file")
                # Windows no longer names the image of an ended process, so it proves nothing.
                with self.assertRaisesRegex(driver.CustodyLost, "could not be followed"):
                    driver.Uninstaller(program, reply)
        finally:
            for end in ends:
                end.touch()
            process.wait(timeout=60)
            driver.wait_until(lambda: self.removed(copy), "The copy still runs")

    @staticmethod
    def removed(image):
        with contextlib.suppress(PermissionError):
            image.unlink(missing_ok=True)
        return not image.exists()

    def test_a_member_outside_the_archive_folder_is_refused(self):
        outside = self.root / "outside.txt"
        outside.write_text("kept", encoding="utf-8")
        archives = {"parent": "../outside.txt", "deep": "a/../../outside.txt", "absolute": "/outside.txt", "drive": "C:/outside.txt",
                    "backslash": "a\\..\\..\\outside.txt", "twice": "Same.txt"}
        for name, entry in archives.items():
            path, folder = self.root / (name + ".zip"), self.root / name
            folder.mkdir()
            with zipfile.ZipFile(path, "w") as archive:
                archive.writestr("same.txt", "first")
                member = zipfile.ZipInfo("placeholder")
                member.filename = entry
                archive.writestr(member, "changed")
            with self.subTest(name=name), self.assertRaisesRegex(driver.Failed, "outside its folder|twice"):
                driver.extract_zip(path, folder)
            self.assertEqual((outside.read_text(encoding="utf-8"), [entry.name for entry in folder.iterdir()]),
                             ("kept", ["same.txt"]))

    def test_an_archive_link_is_refused(self):
        path, folder = self.root / "linked.tar.gz", self.root / "linked"
        folder.mkdir()
        with driver.tarfile.open(path, "w:gz") as archive:
            member = driver.tarfile.TarInfo("package/link")
            member.type, member.linkname = driver.tarfile.SYMTYPE, "../../outside.txt"
            archive.addfile(member)
        with self.assertRaisesRegex(driver.Failed, "not a plain file"):
            driver.extract_tar(path, folder)
        self.assertEqual(list(folder.iterdir()), [])

    def test_only_one_of_two_setups_may_complete(self):
        complete, reuse = {"state": "complete", "action": "install"}, {"state": "reviewed", "action": "reuse"}
        busy = {"state": "failed", "code": "installation_in_progress"}
        for expected, second in ((True, (0, reuse)), (True, (1, busy)), (True, (1, {"state": "reviewed", "action": "install"})),
                                 (False, (0, complete)), (False, (1, None)), (False, (1, {"state": "failed", "code": "setup_failed"})),
                                 (False, (0, {"state": "reviewed", "action": "install"}))):
            for ended in ([(0, complete), second], [second, (0, complete)]):
                self.assertEqual(driver.one_winner(ended), expected, ended)
        self.assertFalse(driver.one_winner([(0, reuse), (0, reuse)]))

    def install_locations(self, install_id):
        base = self.account / "storage" / "trim" / install_id / "state-3"
        return {"program": str(self.program), "data": str(base / "data" / "indexes"),
                "state": str(base / "state" / "service"), "cache": str(base / "cache" / "service"),
                "logs": str(base / "logs" / "service")}

    def pending_install(self):
        # The native retained I4 vector for sixteen 0x0e bytes in setup_role/tests.rs.
        return {"kind": "install", "operation_id": "0e" * 16, "created_unix_ms": 1_000,
                "locations": self.install_locations("50f73cff9b207cfe2e80e6c17013d9ad")}

    def interrupt_with_request(self, action, pending, preview):
        custody = self.custody
        machine, route = mock.Mock(custody=custody), mock.Mock()
        route.review.return_value = {"locations": preview}
        process = mock.Mock()
        machine.begin.return_value = process, None
        with mock.patch.object(custody, "unfinished", return_value=pending), \
                mock.patch.object(driver.time, "time_ns", return_value=1_000_000_000), \
                mock.patch.object(driver, "stop_tree") as stop:
            driver.interrupt(machine, route, action)
        machine.begin.assert_called_once_with(route, action)
        stop.assert_called_once_with(process)

    def test_interrupted_fresh_install_binds_to_its_operation_id(self):
        pending = self.pending_install()
        self.interrupt_with_request("install", pending, self.install_locations("b" * 32))
        self.assertEqual(self.custody.operation, pending["operation_id"])
        self.assertIsNone(self.custody.owned)

    def test_interrupted_fresh_install_refuses_changed_paths_or_id(self):
        pending = self.pending_install()
        original = pending["locations"]
        changed = (
            {"locations": {**original, "data": original["data"].replace("storage", "another-base")}},
            {"locations": {**original, "data": str(Path(original["data"]).with_name("another-leaf"))}},
            {"locations": self.install_locations("b" * 32)},
            {"locations": {**original, "program": str(self.account / "another-program")}},
            {"operation_id": "01" * 16},
            {"operation_id": "not-an-incarnation"},
            {"created_unix_ms": -1},
            {"kind": "repair", "locations": self.install_locations("b" * 32)},
        )
        for mutation in changed:
            with self.subTest(mutation=mutation), self.assertRaisesRegex(driver.CustodyLost, "Another setup"):
                self.interrupt_with_request("install", {**pending, **mutation}, self.install_locations("b" * 32))
            self.assertIsNone(self.custody.operation)

    def test_interrupted_repair_and_replacement_require_exact_locations(self):
        for action, kind in (("repair", "repair"), ("replace", "upgrade")):
            with self.subTest(action=action):
                pending = {**self.pending_install(), "kind": kind}
                with self.assertRaisesRegex(driver.CustodyLost, "Another setup"):
                    self.interrupt_with_request(action, pending, self.install_locations("b" * 32))
                self.assertIsNone(self.custody.operation)
                self.interrupt_with_request(action, pending, pending["locations"])
                self.assertEqual(self.custody.operation, pending["operation_id"])
                self.custody.operation = None

    def test_interrupted_install_checks_the_published_pointer_and_completed_id(self):
        pending = self.pending_install()
        install_id = "50f73cff9b207cfe2e80e6c17013d9ad"
        self.custody.operation = pending["operation_id"]
        def pointer(incarnation):
            return {"program": str(self.program), "install_id": incarnation}

        with mock.patch.object(self.custody, "unfinished", return_value=pending), \
                mock.patch.object(driver, "read_document", return_value=pointer("b" * 32)) as read:
            with self.assertRaisesRegex(driver.CustodyLost, "another AIRK installation"):
                self.custody.check()
            read.return_value = pointer(install_id)
            self.assertIsNone(self.custody.check())

        seen = {"install_id": "b" * 32, "locations": pending["locations"], "written_unix_ms": 1_000}
        with mock.patch.object(self.custody, "installation", return_value=seen):
            with self.assertRaisesRegex(driver.CustodyLost, "not from this run's original operation"):
                self.custody.adopt(pending["locations"])
            self.assertIsNone(self.custody.owned)
            seen["install_id"] = install_id
            self.assertEqual(self.custody.adopt(pending["locations"]), seen)
            self.assertIsNone(self.custody.operation)

    def test_unix_recovery_checks_reuse_against_the_admitted_locations(self):
        pending = self.pending_install()
        custody = mock.Mock(operation=pending["operation_id"])
        custody.unfinished.return_value = pending
        machine, route = mock.Mock(custody=custody), mock.Mock()
        with mock.patch.object(driver, "WINDOWS", False):
            route.run.return_value = (0, {"action": "reuse", "locations": self.install_locations("b" * 32)})
            with self.assertRaisesRegex(driver.Failed, "did not finish the original setup"):
                driver.recover(machine, route)
            custody.adopt.assert_not_called()
            route.run.return_value = (0, {"action": "reuse", "locations": pending["locations"]})
            driver.recover(machine, route)
        custody.adopt.assert_called_once_with(pending["locations"], replacing=False)

    def test_unix_recovery_runs_the_original_request_instead_of_approving_a_new_preview(self):
        pending = self.pending_install()
        request = self.account / "operation-owned" / "operation-request.json"
        command = ["/bin/sh", "install.sh", "--silent", "--resume", str(request)]
        custody = mock.Mock(operation=pending["operation_id"])
        custody.unfinished.return_value = pending
        machine, route = mock.Mock(custody=custody), mock.Mock()
        route.run.side_effect = [(0, {"action": "install", "locations": self.install_locations("b" * 32)}),
                                 (0, {"action": "reuse", "locations": pending["locations"]})]
        route.output.return_value = f"Resume {request}"
        with mock.patch.object(driver, "WINDOWS", False), \
                mock.patch.object(driver, "recovery_command", return_value=command), \
                mock.patch.object(driver.subprocess, "run", return_value=mock.Mock(returncode=0)) as run:
            driver.recover(machine, route)
        machine.attempt.assert_not_called()
        custody.check.assert_called_once()
        custody.adopt.assert_called_once_with(pending["locations"], replacing=False)
        self.assertEqual(run.call_args.args[0], command)

    def test_recovery_is_built_from_the_private_request_of_this_run(self):
        machine = self.machine()
        operation = {"operation_id": "c" * 32, "locations": {"program": str(self.program)}, "created_unix_ms": 1}
        self.custody.operation = operation["operation_id"]
        self.custody.base.mkdir(parents=True)
        (self.custody.base / "active-setup.json").write_text(json.dumps({"stage": "prepared", "operation": operation}), encoding="utf-8")
        kept, other = self.root / "kept/operation-1", self.root / "kept/operation-2"
        for folder, document in ((kept, operation), (other, {**operation, "operation_id": "d" * 32})):
            folder.mkdir(parents=True)
            (folder / "operation-request.json").write_text(json.dumps(document), encoding="utf-8")
        with mock.patch.object(driver, "recovery_folders", lambda _: {self.root / "kept"}):
            self.assertEqual(driver.recovery_command(machine, machine.editor),
                             [*machine.editor.command, "--silent", "--resume", str(kept / "operation-request.json")])
            stage = self.program / (".airk-replacement-" + "c" * 32)
            (stage / "payload/service").mkdir(parents=True)
            (stage / "operation-request.json").write_text(json.dumps(operation), encoding="utf-8")
            image = stage / "payload/service/airksvc"
            image.write_text("another program", encoding="utf-8")
            with self.assertRaisesRegex(driver.Failed, "no verified service"):
                driver.recovery_command(machine, machine.editor)
            image.write_text("airksvc", encoding="utf-8")
            self.assertEqual(driver.recovery_command(machine, machine.editor),
                             [str(image), "__airk_role", "setup", "--operation", str(stage / "operation-request.json")])
            self.custody.operation = "e" * 32
            with self.assertRaisesRegex(driver.CustodyLost, "Another setup owns this account"):
                driver.recovery_command(machine, machine.editor)

    def test_a_missing_or_doubled_package_stops_the_run(self):
        names = [name("1.9.201", LINUX) for name in (driver.standalone.artifact, driver.standalone.vsix_artifact,
                                                     driver.standalone.portable_artifact)]
        for name in names[:2]:
            (self.root / name).write_bytes(b"x")
        with self.assertRaisesRegex(driver.Failed, "found 0"):
            driver.find_packages(self.root, "1.9.201", LINUX)
        (self.root / names[2]).write_bytes(b"x")
        self.assertEqual({kind: path.name for kind, path in driver.find_packages(self.root, "1.9.201", LINUX).items()},
                         dict(zip(("installer", "vsix", "portable"), names)))
        (self.root / "copy").mkdir()
        (self.root / "copy" / names[0]).write_bytes(b"x")
        with self.assertRaisesRegex(driver.Failed, "found 2"):
            driver.find_packages(self.root, "1.9.201", LINUX)

    def test_a_vsix_with_another_installer_is_refused(self):
        entry = driver.standalone.artifact("1.9.201", LINUX)

        def vsix(name, installer, **changed):
            facts = {"schema": "airk-extension-setup/1", "version": "1.9.201", "target": LINUX, "guide": "guide.md",
                     "installer": {"file": entry, "bytes": 5, "sha256": hashlib.sha256(b"setup").hexdigest()},
                     "invocation": driver.standalone.setup_invocation(LINUX), **changed}
            path = self.root / (name + ".vsix")
            with zipfile.ZipFile(path, "w") as archive:
                for file, data in (("setup.json", json.dumps(facts)), ("guide.md", "guide"), (entry, installer)):
                    archive.writestr("extension/installer/" + file, data)
            return path
        setup, installer = driver.extract_vsix(vsix("good", b"setup"), self.root / "good", LINUX, "1.9.201")
        self.assertEqual((setup["target"], installer.read_bytes()), (LINUX, b"setup"))
        with self.assertRaisesRegex(driver.Failed, "differs from its setup facts"):
            driver.extract_vsix(vsix("changed", b"other"), self.root / "changed", LINUX, "1.9.201")
        invocation = {**driver.standalone.setup_invocation(LINUX), "interpreter": "/tmp/other"}
        with self.assertRaisesRegex(driver.Failed, "name another package"):
            driver.extract_vsix(vsix("launch", b"setup", invocation=invocation), self.root / "launch", LINUX, "1.9.201")

    def test_a_run_stops_when_an_installation_cannot_be_removed(self):
        machine = mock.Mock()
        machine.purge.side_effect = driver.Failed("still installed")
        with mock.patch.dict(driver.CASES, {"one": lambda _: None, "two": lambda _: None}, clear=True), \
                contextlib.redirect_stdout(io.StringIO()):
            rows = driver.run_cases(machine, ["one", "two"])
        self.assertEqual([(row["case"], row["result"]) for row in rows], [("one", "passed"), ("one (cleanup)", "stopped")])

    def test_an_existing_or_unfinished_installation_stops_the_run_before_any_file(self):
        arguments = ["--packages", str(self.root), "--work", str(self.root / "new"), "--report", str(self.root / "report.json")]
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            driver.main(arguments)
        self.custody.base.mkdir(parents=True)
        for name, text, expected in (("current.json", "{}", "already installed"), ("current.json", "not a record", "already installed"),
                                     ("replacing.json", "{}", "being set up"),
                                     ("active-setup.json", '{"stage": "prepared", "operation": {}}', "unfinished AIRK setup"),
                                     ("active-setup.json", "not a record", "could not be read")):
            path = self.custody.base / name
            path.write_text(text, encoding="utf-8")
            with self.subTest(name=name, text=text), mock.patch.dict(os.environ, self.environment), \
                    mock.patch.object(driver.subprocess, "Popen") as started, \
                    self.assertRaisesRegex((driver.Failed, driver.CustodyLost), expected):
                driver.main([*arguments, "--delete-airk-from-this-account"])
            started.assert_not_called()
            path.unlink()
        self.assertFalse((self.root / "new").exists())

    def test_the_upgrade_cases_need_the_earlier_installer_and_its_digest(self):
        arguments = ["--packages", ".", "--work", str(self.root / "new"), "--report", "r", "--delete-airk-from-this-account"]
        for added in (["--earlier", "x"], ["--earlier-sha256", "0" * 64], ["--case", "interrupted-upgrade"]):
            errors = io.StringIO()
            with self.subTest(added=added), contextlib.redirect_stderr(errors), self.assertRaises(SystemExit):
                driver.main([*arguments, *added])
            self.assertIn("need both --earlier and --earlier-sha256", errors.getvalue())
        self.assertFalse((self.root / "new").exists())


    def test_replacement_custody_requires_the_same_install_id_and_program(self):
        old = {"install_id": "a" * 32, "locations": {"program": str(self.program), "data": str(self.account / "old")}}
        new = {**old, "locations": {"program": str(self.program), "data": str(self.account / "fresh")},
               "storage_contract": "airk-state/3"}
        self.custody.owned = self.custody.identity(old)
        with mock.patch.object(self.custody, "installation", return_value=new):
            with self.assertRaises(driver.CustodyLost):
                self.custody.adopt(new["locations"])
            self.assertEqual(self.custody.adopt(new["locations"], replacing=True), new)
        self.custody.owned = self.custody.identity(old)
        with mock.patch.object(self.custody, "installation", return_value={**new, "install_id": "b" * 32}):
            with self.assertRaisesRegex(driver.CustodyLost, "identity"):
                self.custody.adopt(new["locations"], replacing=True)

    def test_replacement_requires_empty_approvals_and_unchanged_index_bytes(self):
        machine = mock.Mock()
        old = {role: str(self.account / role) for role in driver.STORAGE_ROLES}
        old["program"] = str(self.program)
        for role in driver.STORAGE_ROLES:
            Path(old[role]).mkdir()
        file = Path(old["data"]) / "index"
        file.write_bytes(b"held publication")
        census = driver.tree_state(file.parent)
        new = {role: str(self.account / ("next-" + role)) for role in driver.STORAGE_ROLES}
        new["program"] = old["program"]
        before = {"install_id": "id", "locations": old}
        machine.custody.check.return_value = {"install_id": "id", "locations": new, "storage_contract": "airk-state/3"}
        machine.cli.return_value.side_effect = [{"folders": []}, {"groups": []}]
        driver.require_replaced(machine, before, {"locations": new}, census)
        machine.cli.return_value.side_effect = [{"folders": [{"index": "old"}]}, {"groups": []}]
        with self.assertRaisesRegex(driver.Failed, "automatically"):
            driver.require_replaced(machine, before, {"locations": new}, census)
        file.write_bytes(b"changed publication")
        with self.assertRaisesRegex(driver.Failed, "changed the predecessor"):
            driver.require_replaced(machine, before, {"locations": new}, census)

    def test_the_predecessors_read_may_change_only_its_usage_ledger(self):
        before = {"collections-1.4/source/usage.sqlite3": "a", "collections-1.4/source/index": "b"}
        driver.require_usage_only(before, {**before, "collections-1.4/source/usage.sqlite3": "c"})
        driver.require_usage_only({"collections-1.4/source/index": "b"}, before)
        for after in (
            {**before, "collections-1.4/source/index": "c"},
            {**before, "collections-1.4/source/added": "c"},
            {"collections-1.4/source/usage.sqlite3": "a"},
            {**before, "collections-1.4/source/old-usage.sqlite3": "c"},
        ):
            with self.assertRaisesRegex(driver.Failed, "more than its usage ledger"):
                driver.require_usage_only(before, after)

    # Two reviews of one Windows replacement, written by hand. Only the two IDs of the last line differ.
    offer_folders = {"LOCALAPPDATA": r"C:\Users\Example\AppData\Local"}
    offer_warning = (
        "AIRK Service 1.9.201 is installed in C:\\Users\\Example\\AppData\\Local\\AIRK Service\\program. "
        "This setup replaces the program and creates fresh storage in the folders shown.\r\n"
        "Earlier AIRK programs, registrations, or possible restart risks\r\n"
        "  - C:\\Users\\Example\\AppData\\Local\\AIRK Service\\program\\bin\\rk.cmd — AIRK kept this unlisted file\r\n"
        "Files kept in place and other setup observations\r\n"
        "  - 5 items in C:\\Users\\Example\\AppData\\Local\\AIRK Service\\program — kept for their original owner.\r\n")
    first_details = (
        "Summary only. Full details: C:\\Users\\Example\\AppData\\Local"
        "\\airk-setup-recovery-0123456789abcdef0123456789abcdef"
        "\\airk-setup-00112233445566778899aabbccddeeff\\plan.json\r\n")
    second_details = (
        "Summary only. Full details: C:\\Users\\Example\\AppData\\Local"
        "\\airk-setup-recovery-fedcba9876543210fedcba9876543210"
        "\\airk-setup-ffeeddccbbaa99887766554433221100\\plan.json\r\n")

    def replacement_offer(self, summary, **changed):
        home = r"C:\Users\Example\AppData\Local\AIRK Service"
        return {"schema": "airk-installer-result/1", "state": "reviewed", "action": "replace", "blockers": [],
                "damage": None, "needs_acknowledgement": False, "package_version": "9.9.9", "placement_kind": "upgrade",
                "installed": {"version": "1.9.201", "program": home + r"\program", "cli": home + r"\program\bin\airk.exe",
                              "shortcut": {"name": "rk", "path": home + r"\program\bin\rk.cmd"}},
                "locations": {"program": home + r"\program", "data": home + r"\trim\id\state-3\data\indexes",
                              "state": home + r"\trim\id\state-3\state\service"},
                "summary": summary, **changed}

    def test_a_second_windows_review_may_change_only_its_two_folder_ids(self):
        first = self.replacement_offer(self.offer_warning + self.first_details)
        second = self.replacement_offer(self.offer_warning + self.second_details)
        self.assertNotEqual(first, second)
        with mock.patch.object(driver, "WINDOWS", True):
            self.assertTrue(driver.same_replacement_offer(first, second, self.offer_folders))
            self.assertTrue(driver.same_replacement_offer(second, first, self.offer_folders))
        for windows, folders in ((True, self.offer_folders), (False, {"HOME": "/home/example"})):
            with self.subTest(windows=windows), mock.patch.object(driver, "WINDOWS", windows):
                self.assertTrue(driver.same_replacement_offer(first, json.loads(json.dumps(first)), folders))
        with mock.patch.object(driver, "WINDOWS", False):
            self.assertFalse(driver.same_replacement_offer(first, second, {"HOME": "/home/example"}))
            self.assertFalse(driver.same_replacement_offer(first, second, self.offer_folders))

    def test_a_second_windows_review_with_another_offer_is_refused(self):
        warning, details = self.offer_warning, self.second_details
        first = self.replacement_offer(warning + self.first_details)
        second = self.replacement_offer(warning + details)
        without_summary = {key: value for key, value in second.items() if key != "summary"}
        cases = {
            "action": {**second, "action": "resume"},
            "blocker": {**second, "blockers": ["AIRK is running"]},
            "damage": {**second, "damage": "NOTICE is missing"},
            "acknowledgement": {**second, "needs_acknowledgement": True},
            "package version": {**second, "package_version": "9.9.10"},
            "placement": {**second, "placement_kind": "install"},
            "state": {**second, "state": "complete"},
            "installed version": {**second, "installed": {**second["installed"], "version": "1.9.202"}},
            "shortcut": {**second, "installed": {**second["installed"], "shortcut": None}},
            "data folder": {**second, "locations": {**second["locations"], "data": r"C:\Other\indexes"}},
            "missing folder": {**second, "locations": {"program": second["locations"]["program"]}},
            "added field": {**second, "note": ""},
            "missing field": {key: value for key, value in second.items() if key != "damage"},
            "missing summary": without_summary,
            "empty summary": {**second, "summary": ""},
            "null summary": {**second, "summary": None},
            "list summary": {**second, "summary": [warning + details]},
        }
        summaries = {
            "changed warning": warning.replace("fresh storage", "new storage") + details,
            "changed count": warning.replace("5 items", "6 items") + details,
            "changed file": warning.replace("rk.cmd", "ak.cmd") + details,
            "changed dash": warning.replace("—", "-") + details,
            "changed letter case": warning.replace("AIRK kept", "airk kept") + details,
            "missing notice": warning[:warning.index("Files kept")] + details,
            "missing warning": details,
            "added notice": warning + "  - and 1 more folders\r\n" + details,
            "added blank line": warning + "\r\n" + details,
            "warning line endings": warning.replace("\r\n", "\n") + details,
            "missing details": warning,
            "details without a path": warning + "Summary only. Full details: plan.json in the retained setup operation folder\r\n",
            "changed label": warning + details.replace("Summary only.", "Summary Only."),
            "indented details": warning + "  " + details,
            "details on the warning line": warning.removesuffix("\r\n") + details,
            "line feed at the end": warning + details.replace("\r\n", "\n"),
            "no line ending": warning + details.removesuffix("\r\n"),
            "carriage return at the end": warning + details.removesuffix("\n"),
            "added line feed": warning + details + "\n",
            "text after the details": warning + details + "Setup cannot continue yet:\r\n",
            "second line ending": warning + details + "\r\n",
            "other account": warning + details.replace("Example", "Another"),
            "other folder": warning + details.replace(r"AppData\Local", r"AppData\Roaming"),
            "other drive": warning + details.replace("C:", "D:"),
            "root letter case": warning + details.replace("Example", "example"),
            "root dot": warning + details.replace("AppData", "AppDat."),
            "extended root": warning + details.replace("C:", "\\\\?\\C:"),
            "forward slashes": warning + details.replace("\\", "/"),
            "doubled separator": warning + details.replace(r"\plan", r"\\plan"),
            "parent folder": warning + details.replace(r"\plan", r"\..\plan"),
            "added folder": warning + details.replace(r"\airk-setup-recovery", r"\Temp\airk-setup-recovery"),
            "missing setup folder": warning + details.replace(r"\airk-setup-ffeeddccbbaa99887766554433221100", ""),
            "other recovery folder": warning + details.replace("airk-setup-recovery-", "airk-setup-cleanup-"),
            "other setup folder": warning + details.replace(r"\airk-setup-f", r"\airk-operation-f"),
            "other file": warning + details.replace("plan.json", "leftovers.txt"),
            "file letter case": warning + details.replace("plan.json", "Plan.json"),
            "file dot": warning + details.replace("plan.json", "plan_json"),
            "file suffix": warning + details.replace("plan.json", "plan.json.partial"),
        }
        recovery, setup = "fedcba9876543210fedcba9876543210", "ffeeddccbbaa99887766554433221100"
        for name, folder_id in (("recovery", recovery), ("setup", setup)):
            for fault, other in (("short", folder_id[:-1]), ("long", folder_id + "0"), ("uppercase", folder_id.upper()),
                                 ("not hexadecimal", folder_id[:-1] + "g"), ("wide digit", folder_id[:-1] + "\uff10"),
                                 ("hyphenated", folder_id[:8] + "-" + folder_id[9:]), ("empty", "")):
                summaries[f"{fault} {name} ID"] = warning + details.replace(folder_id, other)
        # Each review makes both folders, so an ID of the first review is not a new one.
        summaries["repeated recovery ID"] = warning + details.replace(recovery, "0123456789abcdef0123456789abcdef")
        summaries["repeated setup ID"] = warning + details.replace(setup, "00112233445566778899aabbccddeeff")
        summaries["earlier lookalike"] = details + warning + details
        summaries["repeated details"] = warning + details + details
        cases |= {name: self.replacement_offer(summary) for name, summary in summaries.items()}
        with mock.patch.object(driver, "WINDOWS", True):
            for name, other in cases.items():
                with self.subTest(name=name):
                    self.assertNotEqual(other, second, "The control changes nothing")
                    self.assertFalse(driver.same_replacement_offer(first, other, self.offer_folders))
                    self.assertFalse(driver.same_replacement_offer(other, first, self.offer_folders))
            # The details must be a line of their own in both reviews.
            joined = warning.removesuffix("\r\n")
            self.assertFalse(driver.same_replacement_offer(
                self.replacement_offer(joined + self.first_details), self.replacement_offer(joined + details), self.offer_folders))
            # The same words in the warning are no details line, so their IDs may not change either.
            self.assertFalse(driver.same_replacement_offer(
                self.replacement_offer(self.first_details + warning + self.first_details),
                self.replacement_offer(details + warning + details), self.offer_folders))
            self.assertFalse(driver.same_replacement_offer(
                self.replacement_offer(self.first_details + warning), self.replacement_offer(details + warning),
                self.offer_folders))
            self.assertFalse(driver.same_replacement_offer(first, second, {"LOCALAPPDATA": r"C:\Users\Another\AppData\Local"}))

    def test_a_failed_replacement_is_approved_again_only_for_the_same_offer(self):
        first = self.replacement_offer(self.offer_warning + self.first_details)
        second = self.replacement_offer(self.offer_warning + self.second_details)
        data = self.account / "indexes"
        data.mkdir()
        (data / "index").write_bytes(b"held publication")
        before, seen, held = {"index": "id"}, {"locations": {"data": str(data)}}, driver.tree_state(data)
        for again, refused in ((second, False), (first, False), ({**second, "blockers": ["AIRK is running"]}, True)):
            with self.subTest(blockers=again["blockers"], refused=refused):
                machine = mock.Mock(work=self.root)
                machine.frozen.side_effect = lambda: {"program": "files"}
                machine.custody.folders, machine.custody.operation = self.offer_folders, None
                machine.cli.return_value.observe.return_value = before
                machine.standalone.review.return_value = again
                with (mock.patch.object(driver, "WINDOWS", True), mock.patch.object(driver, "stop_when"),
                      mock.patch.object(driver, "recovery_folders", return_value=set()),
                      mock.patch.object(driver, "program_files", return_value="files"),
                      mock.patch.object(driver, "replacement_baseline", return_value=(before, seen, first, held)),
                      mock.patch.object(driver, "require_replaced") as replaced):
                    if refused:
                        with self.assertRaisesRegex(driver.Failed, "no longer offered"):
                            driver.failed_replacement(machine)
                        machine.approve.assert_not_called()
                        replaced.assert_not_called()
                    else:
                        driver.failed_replacement(machine)
                        machine.approve.assert_called_once_with(machine.standalone, "replace", replacement=first["locations"])
                        replaced.assert_called_once_with(machine, seen, first, held)

    def test_the_retention_case_needs_the_second_installer_and_digest(self):
        arguments = ["--packages", str(self.root), "--work", str(self.root / "new"),
                     "--report", str(self.root / "report.json"), "--delete-airk-from-this-account"]
        for flags in (["--case", "upgrade-keeps-everything"], ["--same-format-earlier", "x"],
                      ["--same-format-earlier-sha256", "0" * 64]):
            with self.subTest(flags=flags), contextlib.redirect_stderr(io.StringIO()) as errors:
                with self.assertRaises(SystemExit) as caught:
                    driver.main(arguments + flags)
                self.assertEqual(caught.exception.code, 2)
                self.assertIn("needs --same-format-earlier", errors.getvalue())
        self.assertFalse((self.root / "new").exists())

    def test_inno_recovery_ignores_stale_requests_and_reparse_points(self):
        pending = {"operation_id": "c" * 32}

        def make_request(name, contents):
            file = self.account / f"airk-setup-recovery-{name}" / "airk-setup-session" / "operation-request.json"
            file.parent.mkdir(parents=True)
            file.write_text(contents, encoding="utf-8")
            return file

        expected = make_request("owned", json.dumps(pending))
        make_request("stale", "{")
        make_request("other", json.dumps({"operation_id": "d" * 32}))
        linked_file = make_request("linked-file", json.dumps(pending))
        linked_parent = make_request("linked-parent", json.dumps(pending)).parent
        linked_root = make_request("linked-root", json.dumps(pending)).parent.parent
        original = Path.lstat

        def lstat(path, *args, **kwargs):
            value = original(path, *args, **kwargs)
            if path in (linked_file, linked_parent, linked_root):
                attrs = value.st_file_attributes if hasattr(value, "st_file_attributes") else 0
                return mock.Mock(st_mode=value.st_mode, st_file_attributes=attrs | driver.stat.FILE_ATTRIBUTE_REPARSE_POINT)
            return value

        with mock.patch.object(driver, "WINDOWS", True), mock.patch.object(Path, "lstat", lstat):
            custody = mock.Mock(folders={"LOCALAPPDATA": self.account})
            self.assertEqual(driver.inno_recovery_request(custody, pending), expected)
            make_request("duplicate", json.dumps(pending))
            with self.assertRaisesRegex(driver.Failed, "not kept uniquely"):
                driver.inno_recovery_request(custody, pending)

    def test_inno_resume_uses_silent_original_request_and_retains_logs(self):
        request = self.account / "operation-request.json"
        custody = mock.Mock(operation="op", **{"unfinished.return_value": {
            "operation_id": "op", "locations": {"program": str(self.program)},
        }})
        machine = mock.Mock(custody=custody)
        route = mock.Mock(name="route", work=self.root, runs=3)
        route.name = "standalone"
        route.output.return_value = "Inno failure details"
        log = self.root / "standalone-4.inno.log"
        with mock.patch.object(driver, "WINDOWS", True), mock.patch.object(driver, "inno_recovery_request", return_value=request), \
                mock.patch.object(driver, "finished", return_value=11):
            with self.assertRaisesRegex(driver.Failed, r"11.*standalone-4.inno.log.*Inno failure details"):
                driver.recover(machine, route)
        route.spawn.assert_called_once_with(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-",
                                             f"/AIRKOPERATION={request}", f"/LOG={log}"])
        custody.check.assert_called_once()
        custody.adopt.assert_not_called()

    def test_same_format_retention_enables_and_observes_sign_in_startup(self):
        machine = self.machine()
        cli = mock.Mock()
        cli.add.return_value = "idx-owned"
        cli.login.return_value = {"supported": True, "registered": False}
        cli.cite.return_value = ("notes/ledger.md", "cited")
        publication = {"generation": 1, "watch": False, "login": False,
                       "citation": ("notes/ledger.md", hashlib.sha256(driver.SOURCE_FILES["notes/ledger.md"].encode()).hexdigest())}
        cli.observe.return_value = publication

        def turn_on(*words):
            self.assertEqual(words, ("service", "settings", "--login", "on"))
            publication["login"] = True

        cli.side_effect = turn_on
        with mock.patch.object(machine, "cli", return_value=cli):
            self.assertTrue(machine.indexed("first", login_on=True)["login"])
            cli.assert_called_once()
            publication["login"] = False
            cli.side_effect = None
            with self.assertRaisesRegex(driver.Failed, "not indexed as expected"):
                machine.indexed("second", login_on=True)

    def test_two_portable_copies_reopen_the_first_folder_page_before_reading_again(self):
        events = []
        source = self.root / "source"
        first, second = mock.Mock(), mock.Mock()
        witness = {"known": "passage"}
        first.start.side_effect = lambda: events.append("first folders")
        second.start.side_effect = lambda: events.append("second folders")
        second.stop.side_effect = lambda: events.append("second stopped")
        first.side_effect = lambda *words: {"url": "first"} if words[0] == "open" else {"service": {"state": "running"}}
        second.side_effect = lambda *words: {"url": "second"} if words[0] == "open" else {"service": {"state": "running"}}

        def browse(mode, path, profile):
            if mode == "read":
                self.assertEqual(events[-2:], ["second stopped", "first folders"])
            events.append(mode)
            return witness

        first.browser.side_effect = browse
        second.browser.return_value = {"empty": True}
        machine = mock.Mock(browser_profile=self.root / "profile")
        machine.portable.side_effect = [(self.root / "first", first), (self.root / "second", second)]
        machine.source.return_value = source
        with mock.patch.object(driver, "require_private") as verify:
            driver.portable_two_copies(machine)
        self.assertEqual(events, ["first folders", "seed", "second folders", "second stopped", "first folders", "read"])
        self.assertEqual(verify.call_count, 2)
        first.stop.assert_called_once()

    def test_portable_start_and_stop_use_only_the_supported_launcher(self):
        launcher = driver.Portable(self.root)
        with mock.patch.object(driver, "client", side_effect=[
            {"opened": True}, {}, {"service": {"state": "not_running"}},
        ]) as run:
            launcher.start()
            launcher.stop()
        self.assertEqual([call.args for call in run.call_args_list], [
            ([launcher.shortcut], "open", "admin"), ([launcher.shortcut], "service", "stop"),
            ([launcher.shortcut], "doctor"),
        ])

    def test_portable_storage_does_not_accept_another_copys_paths(self):
        root = self.root / "portable"
        private = root / ".airk-portable"
        private.mkdir(parents=True, mode=0o700)
        locations = [{"kind": role, "path": str(private / role)} for role in driver.STORAGE_ROLES]
        report = {"location": {"program": str(root), "cache": None, "logs": None},
                  "storage": {"state": "available", "inventory": {"locations": locations}}}
        launcher = mock.Mock(return_value=report)
        driver.require_private(root, launcher)
        if driver.WINDOWS:
            # The signed portable Doctor reports verbatim Windows paths.
            report["location"]["program"] = "\\\\?\\" + str(root)
            for row in locations:
                row["path"] = "\\\\?\\" + row["path"]
            driver.require_private(root, launcher)
        locations[-1]["path"] = str(self.root / "other" / ".airk-portable" / "logs")
        with self.assertRaisesRegex(driver.Failed, "outside its folder"):
            driver.require_private(root, launcher)

    def test_a_hung_session_keeps_the_program_in_use_until_the_case_ends(self):
        script = self.root / "session"
        script.write_text("import sys\nsys.stdin.read()\n", encoding="utf-8")
        with contextlib.chdir(self.root):
            with self.assertRaises(ZeroDivisionError), driver.hung_session(sys.executable) as session:
                self.assertIsNone(session.poll())
                _ = 1 / 0
        self.assertIsNotNone(session.poll())

    def test_the_known_citation_is_read_from_both_command_lines(self):
        digest = "f" * 64
        earlier = {"hits": [{"citation": {"path": "notes\\ledger.md", "start_line": 3, "end_line": 6, "content_hash": digest}}]}
        now = {"results": [{"citation": {"at": {"path": "notes/ledger.md"}, "content_hash": "sha256:" + digest,
                                         "location": {"Lines": {"start": 5, "end": 5}}}}]}
        for document, is_earlier in ((earlier, True), (now, False)):
            with mock.patch.object(driver, "client", return_value=document):
                self.assertEqual(driver.Cli(["airk"], is_earlier).cite("idx"), ("notes/ledger.md", digest))
        with mock.patch.object(driver, "client", return_value={"ok": False}):
            self.assertIsNone(driver.Cli(["airk"]).cite("idx"))
        now["results"][0]["citation"]["location"]["Lines"]["start"] = 6
        with mock.patch.object(driver, "client", return_value=now), self.assertRaisesRegex(driver.Failed, "known line"):
            driver.Cli(["airk"]).cite("idx")


if __name__ == "__main__":
    unittest.main()
