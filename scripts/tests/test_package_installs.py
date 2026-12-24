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
