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
        record = json.dumps({"install_id": "a" * 32, "version": "9.9.9", "target": target, "executables": images,
                             "locations": locations}).encode()
        (program / "installation.json").write_bytes(record)
        (base / "current.json").write_text(json.dumps({
            "install_id": "a" * 32, "version": "9.9.9", "program": str(program), "record": "installation.json",
            "record_sha256": hashlib.sha256(record).hexdigest(), "written_unix_ms": time.time_ns() // 1000000}))
        if mode.startswith("foreign "):
            foreign = str(program.parent / "foreign")
            result["locations"] = dict(locations, **({"data": foreign} if mode == "foreign data" else {}))
            pair = dict(pair, **({"program": foreign} if mode == "foreign program" else {}))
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
